// Sorting, the history filters, per-agent counts and "what's new since the
// last poll".

use crate::inbox::{Item, Kind, Status};
use std::collections::{HashMap, HashSet};

/// newest first; items without a timestamp go last
pub fn sort_newest(items: &mut [Item]) {
    items.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| a.id.cmp(&b.id)));
}

/// decided ones: most recent decision first
pub fn sort_decided(items: &mut [Item]) {
    items.sort_by(|a, b| b.decided_at.or(b.created_at).cmp(&a.decided_at.or(a.created_at)).then_with(|| a.id.cmp(&b.id)));
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Outcome {
    #[default]
    All,
    Approved,
    Rejected,
    /// expired or cancelled: nobody said yes
    Lapsed,
}

impl Outcome {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "all" | "" => Some(Outcome::All),
            "approved" | "approve" | "yes" => Some(Outcome::Approved),
            "rejected" | "reject" | "denied" | "no" => Some(Outcome::Rejected),
            "expired" | "cancelled" | "lapsed" => Some(Outcome::Lapsed),
            _ => None,
        }
    }

    pub fn matches(self, s: &Status) -> bool {
        match self {
            Outcome::All => true,
            Outcome::Approved => matches!(s, Status::Approved | Status::Executed),
            Outcome::Rejected => *s == Status::Rejected,
            Outcome::Lapsed => matches!(s, Status::Expired | Status::Cancelled),
        }
    }
}

#[derive(Clone, Default, Debug)]
pub struct Filter {
    /// agent id, None = every agent
    pub agent: Option<String>,
    pub outcome: Outcome,
    pub kind: Option<Kind>,
    pub text: String,
}

impl Filter {
    /// `name` resolves an agent id to its display name for the text search
    pub fn matches(&self, i: &Item, name: &dyn Fn(&str) -> Option<String>) -> bool {
        if let Some(a) = &self.agent
            && i.agent_id.as_deref() != Some(a.as_str())
        {
            return false;
        }
        if !self.outcome.matches(&i.status) {
            return false;
        }
        if self.kind.is_some_and(|k| k != i.kind) {
            return false;
        }
        let q = self.text.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        let who = i.who(name);
        [&i.title, &i.action, &i.target, &i.reason, &i.decision_reason, &who, &i.id]
            .iter()
            .any(|f| f.to_lowercase().contains(&q))
    }

    pub fn is_default(&self) -> bool {
        self.agent.is_none() && self.outcome == Outcome::All && self.kind.is_none() && self.text.trim().is_empty()
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Stats {
    pub pending: usize,
    pub approved: usize,
    pub rejected: usize,
    pub lapsed: usize,
}

impl Stats {
    pub fn decided(&self) -> usize {
        self.approved + self.rejected
    }
}

/// per agent id, over everything we've seen (inbox + history, deduped by id)
pub fn stats<'a>(items: impl IntoIterator<Item = &'a Item>) -> HashMap<String, Stats> {
    let mut seen = HashSet::new();
    let mut out: HashMap<String, Stats> = HashMap::new();
    for i in items {
        let Some(a) = &i.agent_id else { continue };
        if !seen.insert(i.id.clone()) {
            continue;
        }
        let s = out.entry(a.clone()).or_default();
        match i.status {
            Status::Pending => s.pending += 1,
            Status::Approved | Status::Executed => s.approved += 1,
            Status::Rejected => s.rejected += 1,
            _ => s.lapsed += 1,
        }
    }
    out
}

/// What each agent has asked for, by kind, most frequent first.
pub fn asks_by_kind<'a>(items: impl IntoIterator<Item = &'a Item>, agent: &str) -> Vec<(Kind, usize)> {
    let mut seen = HashSet::new();
    let mut m: HashMap<Kind, usize> = HashMap::new();
    for i in items {
        if i.agent_id.as_deref() == Some(agent) && seen.insert(i.id.clone()) {
            *m.entry(i.kind).or_default() += 1;
        }
    }
    let mut v: Vec<_> = m.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.label().cmp(b.0.label())));
    v
}

/// Pending items whose id we haven't seen before. The first poll only fills
/// `seen` (pass first=true) so opening the app doesn't ring for old requests.
pub fn arrivals<'a>(seen: &mut HashSet<String>, items: &'a [Item], first: bool) -> Vec<&'a Item> {
    let mut new = vec![];
    for i in items.iter().filter(|i| i.status.is_pending()) {
        if seen.insert(i.id.clone()) && !first {
            new.push(i);
        }
    }
    new
}

/// ids from `before` that are no longer pending in `now` (decided elsewhere,
/// expired or cancelled)
pub fn departed(before: &[Item], now: &[Item]) -> Vec<String> {
    let still: HashSet<&str> = now.iter().filter(|i| i.status.is_pending()).map(|i| i.id.as_str()).collect();
    before.iter().filter(|i| i.status.is_pending() && !still.contains(i.id.as_str())).map(|i| i.id.clone()).collect()
}

/// Find one item by full id or unique prefix (for the CLI).
pub fn find<'a>(items: &'a [Item], id: &str) -> Result<&'a Item, String> {
    if let Some(i) = items.iter().find(|i| i.id == id) {
        return Ok(i);
    }
    let hits: Vec<_> = items.iter().filter(|i| i.id.starts_with(id)).collect();
    match hits.len() {
        0 => Err(format!("no approval matching {id}")),
        1 => Ok(hits[0]),
        n => Err(format!("{id} matches {n} approvals, use more characters")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Approval;
    use serde_json::json;

    fn item(id: &str, agent: &str, status: &str, created: &str, action: &str) -> Item {
        let a: Approval = serde_json::from_value(json!({
            "id": id, "agent_id": agent, "action": action, "status": status, "created_at": created,
            "target_type": "secret", "target_id": format!("prod/{id}"), "summary": {"title": format!("t-{id}")}
        }))
        .unwrap();
        Item::from_approval(&a)
    }

    fn sample() -> Vec<Item> {
        vec![
            item("a1", "bot", "approved", "2026-12-01T10:00:00Z", "access_request"),
            item("a2", "bot", "rejected", "2026-12-01T11:00:00Z", "access_request"),
            item("a3", "ci", "expired", "2026-12-01T09:00:00Z", "binding_request"),
            item("a4", "ci", "pending", "2026-12-01T12:00:00Z", "policy_request"),
            item("a5", "bot", "cancelled", "", "social.post"),
        ]
    }

    #[test]
    fn newest_first() {
        let mut v = sample();
        sort_newest(&mut v);
        let ids: Vec<_> = v.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["a4", "a2", "a1", "a3", "a5"]);
    }

    #[test]
    fn filters() {
        let v = sample();
        let name = |id: &str| (id == "bot").then(|| "support-bot".to_string());
        let count = |f: &Filter| v.iter().filter(|i| f.matches(i, &name)).count();
        assert_eq!(count(&Filter::default()), 5);
        assert_eq!(count(&Filter { agent: Some("bot".into()), ..Default::default() }), 3);
        assert_eq!(count(&Filter { outcome: Outcome::Approved, ..Default::default() }), 1);
        assert_eq!(count(&Filter { outcome: Outcome::Lapsed, ..Default::default() }), 2);
        assert_eq!(count(&Filter { agent: Some("bot".into()), outcome: Outcome::Rejected, ..Default::default() }), 1);
        assert_eq!(count(&Filter { text: "SUPPORT".into(), ..Default::default() }), 3, "matches the agent name");
        assert_eq!(count(&Filter { text: "prod/a3".into(), ..Default::default() }), 1);
        assert_eq!(count(&Filter { kind: Some(Kind::Business), ..Default::default() }), 1);
        assert_eq!(Outcome::parse("denied"), Some(Outcome::Rejected));
        assert_eq!(Outcome::parse("nope"), None);
    }

    #[test]
    fn per_agent_stats() {
        let v = sample();
        let s = stats(v.iter().chain(v.iter()));
        assert_eq!(s["bot"], Stats { pending: 0, approved: 1, rejected: 1, lapsed: 1 });
        assert_eq!(s["ci"], Stats { pending: 1, approved: 0, rejected: 0, lapsed: 1 });
        let k = asks_by_kind(&v, "bot");
        assert_eq!(k[0], (Kind::SecretAccess, 2));
    }

    #[test]
    fn arrivals_and_departures() {
        let v = sample();
        let mut seen = HashSet::new();
        assert!(arrivals(&mut seen, &v, true).is_empty(), "first poll is quiet");
        let mut next = v.clone();
        next.push(item("a6", "bot", "pending", "2026-12-01T13:00:00Z", "access_request"));
        let new = arrivals(&mut seen, &next, false);
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].id, "a6");
        assert!(arrivals(&mut seen, &next, false).is_empty());
        let after: Vec<Item> = next.iter().filter(|i| i.id != "a4").cloned().collect();
        assert_eq!(departed(&next, &after), vec!["a4".to_string()]);
    }

    #[test]
    fn find_by_prefix() {
        let mut v = sample();
        v.push(item("b77", "x", "pending", "", "access_request"));
        assert_eq!(find(&v, "b7").unwrap().id, "b77");
        assert!(find(&v, "a").unwrap_err().contains("matches 5"));
        assert!(find(&v, "zz").is_err());
        assert_eq!(find(&v, "a1").unwrap().id, "a1");
    }
}
