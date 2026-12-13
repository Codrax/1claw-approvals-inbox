// Turns the different things 1Claw asks a human about into one Item:
// the approval queue (/v1/approvals), consensus approvals for signing and
// transactions (/v1/pending-approvals), and the link-based reveal and
// delegation requests.

use crate::api::{Approval, LinkKind, LinkRequest, PendingApproval};
use crate::timing::parse_ts;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Source {
    /// /v1/approvals
    Approval,
    /// /v1/pending-approvals (consensus policy)
    Consensus,
    /// pasted /v1/reveal-approvals link
    Reveal,
    /// pasted /v1/delegation-approvals link
    Delegation,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Hash)]
pub enum Kind {
    /// access_request, reveal links
    SecretAccess,
    /// policy_request, policy_change
    Policy,
    /// binding_request
    Binding,
    /// agent.update, guardrail widenings
    AgentChange,
    /// agent_execution (a gated automation / intent step)
    Execution,
    /// delegation links: a platform asking for scopes
    Delegation,
    /// card_order, agent_transaction, money-ish business actions
    Payment,
    /// agent_sign_intent, consensus signing
    Signing,
    /// any other business action (namespace.verb)
    Business,
    Other,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::SecretAccess => "Secret access",
            Kind::Policy => "Policy change",
            Kind::Binding => "Binding",
            Kind::AgentChange => "Agent change",
            Kind::Execution => "Gated step",
            Kind::Delegation => "Delegation",
            Kind::Payment => "Payment",
            Kind::Signing => "Signing",
            Kind::Business => "Business action",
            Kind::Other => "Other",
        }
    }

    /// checked against the default egui fonts
    pub fn icon(self) -> &'static str {
        match self {
            Kind::SecretAccess => "🔑",
            Kind::Policy => "📜",
            Kind::Binding => "🔗",
            Kind::AgentChange => "⚙",
            Kind::Execution => "⏵",
            Kind::Delegation => "👤",
            Kind::Payment => "💲",
            Kind::Signing => "🔒",
            Kind::Business => "⚑",
            Kind::Other => "✋",
        }
    }

    /// Things that move money or sign for a wallet are never decided here.
    pub fn moves_money(self) -> bool {
        matches!(self, Kind::Payment | Kind::Signing)
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub enum Status {
    Pending,
    Approved,
    Rejected,
    Expired,
    Cancelled,
    Executed,
    Other(String),
}

impl Status {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "pending" | "awaiting_approval" | "pending_approval" | "" => Status::Pending,
            "approved" | "approve" | "revealed" => Status::Approved,
            "rejected" | "reject" | "denied" | "deny" => Status::Rejected,
            "expired" => Status::Expired,
            "cancelled" | "canceled" => Status::Cancelled,
            "executed" => Status::Executed,
            o => Status::Other(o.to_string()),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Status::Pending => "pending",
            Status::Approved => "approved",
            Status::Rejected => "rejected",
            Status::Expired => "expired",
            Status::Cancelled => "cancelled",
            Status::Executed => "executed",
            Status::Other(s) => s,
        }
    }

    pub fn is_pending(&self) -> bool {
        *self == Status::Pending
    }
}

/// What the human can do with an item from this app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// approve or reject here
    Decide,
    /// only reject here; approving needs the user's passkey in the browser
    RejectOnly,
    /// look but don't touch, decide on 1claw.co
    ReadOnly,
    /// already decided / expired
    Closed,
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub source: Source,
    pub kind: Kind,
    pub action: String,
    pub agent_id: Option<String>,
    /// for link requests: the connected platform's name
    pub requester: String,
    pub title: String,
    pub body: String,
    pub target: String,
    pub reason: String,
    /// enforced risk tier 1..3 when the server sends one
    pub risk: Option<u8>,
    pub declared_risk: Option<u8>,
    pub below_floor: bool,
    pub status: Status,
    pub created_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub decided_at: Option<DateTime<Utc>>,
    pub decided_by: Vec<String>,
    pub decision_reason: String,
    pub fields: Vec<(String, String)>,
    pub payload: Value,
    /// consensus: (current, required)
    pub signatures: Option<(i64, i64)>,
    /// link requests keep their token to deny with (memory only)
    #[serde(skip)]
    pub link: Option<String>,
}

const MONEY_NAMESPACES: &[&str] = &[
    "refund", "refunds", "payment", "payments", "pay", "payout", "payouts", "transfer", "transfers", "invoice", "charge", "purchase",
    "order", "orders", "spend", "card", "cards", "wallet", "tx", "transaction", "crypto", "swap", "trade", "withdraw", "withdrawal",
    "billing", "subscription",
];
const MONEY_KEYS: &[&str] = &["amount", "amount_usd", "amount_cents", "value_usd", "value_wei", "price", "total", "to_address", "chain"];

/// Classify an action name (+ its payload) into a Kind.
pub fn kind_of(action: &str, payload: &Value) -> Kind {
    let a = action.trim().to_ascii_lowercase();
    match a.as_str() {
        "access_request" | "secret_access" | "secret.reveal" | "reveal" => return Kind::SecretAccess,
        "policy_request" | "policy_change" => return Kind::Policy,
        "binding_request" => return Kind::Binding,
        "agent_execution" => return Kind::Execution,
        "card_order" | "agent_transaction" => return Kind::Payment,
        "agent_sign_intent" => return Kind::Signing,
        "delegation" | "delegation_request" => return Kind::Delegation,
        _ => {}
    }
    if a.starts_with("agent.") || a.contains("guardrail") {
        return Kind::AgentChange;
    }
    if a.contains("sign") && (a.contains("tx") || a.contains("transaction") || a.contains("intent") || a.contains("message")) {
        return Kind::Signing;
    }
    if let Some((ns, _verb)) = a.split_once('.') {
        if MONEY_NAMESPACES.contains(&ns) || has_money_key(payload) {
            return Kind::Payment;
        }
        return Kind::Business;
    }
    if has_money_key(payload) {
        return Kind::Payment;
    }
    Kind::Other
}

fn has_money_key(payload: &Value) -> bool {
    payload.as_object().is_some_and(|o| o.keys().any(|k| MONEY_KEYS.contains(&k.to_ascii_lowercase().as_str())))
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

/// summary.fields comes as {"k": "v"} or [{"label"/"key"/"name": .., "value": ..}];
/// anything else in the summary besides title and body is shown too.
pub fn summary_fields(summary: &Value) -> Vec<(String, String)> {
    let mut out = vec![];
    let Some(o) = summary.as_object() else { return out };
    match o.get("fields") {
        Some(Value::Object(m)) => out.extend(m.iter().map(|(k, v)| (k.clone(), s(v)))),
        Some(Value::Array(a)) => {
            for f in a {
                let k = ["label", "key", "name"].iter().find_map(|k| f.get(*k)).map(s).unwrap_or_default();
                let v = f.get("value").map(s).unwrap_or_else(|| s(f));
                out.push((k, v));
            }
        }
        _ => {}
    }
    for (k, v) in o {
        if !["title", "body", "fields"].contains(&k.as_str()) {
            out.push((k.clone(), s(v)));
        }
    }
    out
}

fn first_nonempty(opts: &[Option<String>]) -> String {
    opts.iter().flatten().map(|s| s.trim()).find(|s| !s.is_empty()).unwrap_or_default().to_string()
}

impl Item {
    pub fn from_approval(a: &Approval) -> Self {
        let kind = kind_of(&a.action, &a.payload);
        let target = match (a.target_type.as_str(), a.target_id.as_str()) {
            ("", "") => String::new(),
            ("", id) => id.to_string(),
            (t, "") => t.to_string(),
            (t, id) => format!("{t}: {id}"),
        };
        let summary_title = a.summary.get("title").map(s).filter(|t| !t.trim().is_empty());
        let fallback = if target.is_empty() { a.action.clone() } else { format!("{} · {target}", kind.label()) };
        let title = first_nonempty(&[summary_title.clone(), a.human_summary.clone(), Some(fallback)]);
        // the plain-language line goes in the body when the title came from the summary
        let body = first_nonempty(&[a.summary.get("body").map(s), summary_title.and(a.human_summary.clone())]);
        Item {
            id: a.id.clone(),
            source: Source::Approval,
            kind,
            action: a.action.clone(),
            agent_id: a.agent_id.clone().filter(|s| !s.is_empty()),
            requester: String::new(),
            title,
            body,
            target,
            reason: a.reason.clone().unwrap_or_default(),
            risk: a.risk_tier,
            declared_risk: a.declared_risk_tier,
            below_floor: a.declared_below_floor,
            status: Status::parse(&a.status),
            created_at: parse_ts(&a.created_at),
            expires_at: a.expires_at.as_deref().and_then(parse_ts),
            decided_at: a.decided_at.as_deref().and_then(parse_ts),
            decided_by: a.decided_by.iter().filter(|s| !s.is_empty()).cloned().collect(),
            decision_reason: a.decision_reason.clone().unwrap_or_default(),
            fields: summary_fields(&a.summary),
            payload: a.payload.clone(),
            signatures: None,
            link: None,
        }
    }

    pub fn from_consensus(p: &PendingApproval) -> Self {
        let mut kind = kind_of(&p.action, &p.action_payload);
        // the consensus queue is for signing and transactions by definition
        if !kind.moves_money() {
            kind = Kind::Signing;
        }
        let pl = &p.action_payload;
        let to = ["to", "to_address", "recipient"].iter().find_map(|k| pl.get(*k)).map(s).unwrap_or_default();
        let value = ["value", "amount"].iter().find_map(|k| pl.get(*k)).map(s).unwrap_or_default();
        let chain = pl.get("chain").map(s).unwrap_or_default();
        let mut title = p.action.replace('_', " ");
        if !value.is_empty() {
            title = format!("{title} {value}{}", if chain.is_empty() { String::new() } else { format!(" on {chain}") });
        }
        if !to.is_empty() {
            title = format!("{title} to {}", short(&to));
        }
        let agent = (p.submitted_by_type == "agent" && !p.submitted_by.is_empty()).then(|| p.submitted_by.clone());
        let decided_at = if Status::parse(&p.status).is_pending() { None } else { p.executed_at.clone().or(p.updated_at.clone()) };
        Item {
            id: p.id.clone(),
            source: Source::Consensus,
            kind,
            action: p.action.clone(),
            agent_id: agent,
            requester: if p.submitted_by_type == "agent" { String::new() } else { p.submitted_by_type.clone() },
            title,
            body: format!("Needs {} of {} signatures under a consensus policy.", p.required_approvals, p.required_approvals.max(p.current_approvals)),
            target: to,
            reason: String::new(),
            risk: None,
            declared_risk: None,
            below_floor: false,
            status: Status::parse(&p.status),
            created_at: parse_ts(&p.created_at),
            expires_at: p.expires_at.as_deref().and_then(parse_ts),
            decided_at: decided_at.as_deref().and_then(parse_ts),
            decided_by: p.signatures.iter().map(|g| g.approver_id.clone()).filter(|s| !s.is_empty()).collect(),
            decision_reason: p.signatures.iter().map(|g| g.reason.clone()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; "),
            fields: vec![("payload_hash".into(), p.payload_hash.clone()), ("policy_id".into(), p.policy_id.clone())],
            payload: pl.clone(),
            signatures: Some((p.current_approvals, p.required_approvals)),
            link: None,
        }
    }

    pub fn from_link(kind: LinkKind, id: &str, token: &str, r: &LinkRequest) -> Self {
        let (k, title, target) = match kind {
            LinkKind::Reveal => {
                let where_ = if r.vault_name.is_empty() { r.path.clone() } else { format!("{}/{}", r.vault_name, r.path) };
                (Kind::SecretAccess, format!("Show {where_}"), where_)
            }
            LinkKind::Delegation => (Kind::Delegation, format!("Grant {}", r.scopes.join(", ")), r.scopes.join(", ")),
        };
        let mut fields = vec![];
        if !r.user_code.is_empty() {
            fields.push(("user code".to_string(), r.user_code.clone()));
        }
        if !r.requester_ip.is_empty() {
            fields.push(("requester ip".to_string(), r.requester_ip.clone()));
        }
        if !r.current_scopes.is_empty() {
            fields.push(("current scopes".to_string(), r.current_scopes.join(", ")));
        }
        Item {
            id: id.to_string(),
            source: if kind == LinkKind::Reveal { Source::Reveal } else { Source::Delegation },
            kind: k,
            action: kind.path().trim_end_matches('s').to_string(),
            agent_id: None,
            requester: if r.platform_name.is_empty() { "connected platform".into() } else { r.platform_name.clone() },
            title,
            body: String::new(),
            target,
            reason: r.reason.clone(),
            risk: None,
            declared_risk: None,
            below_floor: false,
            status: Status::parse(&r.status),
            created_at: None,
            expires_at: r.expires_at.as_deref().and_then(parse_ts),
            decided_at: None,
            decided_by: vec![],
            decision_reason: String::new(),
            fields,
            payload: Value::Null,
            signatures: None,
            link: Some(token.to_string()),
        }
    }

    pub fn mode(&self) -> Mode {
        if !self.status.is_pending() {
            return Mode::Closed;
        }
        if self.kind.moves_money() || self.source == Source::Consensus {
            return Mode::ReadOnly;
        }
        match self.source {
            Source::Reveal | Source::Delegation => Mode::RejectOnly,
            _ => Mode::Decide,
        }
    }

    pub fn high_risk(&self) -> bool {
        self.risk.unwrap_or(1) >= 3
    }

    /// risk tier 2+ needs X-Auth-Confirm on approve
    pub fn needs_step_up(&self) -> bool {
        self.risk.unwrap_or(1) >= 2
    }

    pub fn risk_label(&self) -> &'static str {
        match self.risk {
            Some(1) => "low risk",
            Some(2) => "medium risk",
            Some(3) => "high risk",
            _ => "",
        }
    }

    pub fn who(&self, agent_name: impl Fn(&str) -> Option<String>) -> String {
        match &self.agent_id {
            Some(id) => agent_name(id).unwrap_or_else(|| format!("agent {}", short(id))),
            None if !self.requester.is_empty() => self.requester.clone(),
            None => "a person".into(),
        }
    }
}

/// first 8 chars of an id, or the ends of a long address
pub fn short(id: &str) -> String {
    if id.starts_with("0x") && id.len() > 14 {
        return format!("{}…{}", &id[..6], &id[id.len() - 4..]);
    }
    id.chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn approval(v: Value) -> Approval {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn kinds_from_action_names() {
        let none = Value::Null;
        assert_eq!(kind_of("access_request", &none), Kind::SecretAccess);
        assert_eq!(kind_of("policy_change", &none), Kind::Policy);
        assert_eq!(kind_of("binding_request", &none), Kind::Binding);
        assert_eq!(kind_of("agent.update", &none), Kind::AgentChange);
        assert_eq!(kind_of("guardrail_widening", &none), Kind::AgentChange);
        assert_eq!(kind_of("agent_execution", &none), Kind::Execution);
        assert_eq!(kind_of("card_order", &none), Kind::Payment);
        assert_eq!(kind_of("agent_transaction", &none), Kind::Payment);
        assert_eq!(kind_of("agent_sign_intent", &none), Kind::Signing);
        assert_eq!(kind_of("refund.create", &none), Kind::Payment);
        assert_eq!(kind_of("social.post", &none), Kind::Business);
        assert_eq!(kind_of("crm.update", &json!({"amount_usd": "20"})), Kind::Payment, "money in the payload");
        assert_eq!(kind_of("mystery", &none), Kind::Other);
        assert!(Kind::Payment.moves_money() && Kind::Signing.moves_money() && !Kind::SecretAccess.moves_money());
    }

    #[test]
    fn approval_becomes_item() {
        let a = approval(json!({
            "id": "a1", "agent_id": "ag-1", "action": "access_request", "target_type": "secret",
            "target_id": "production/stripe/secret_key", "risk_tier": 3, "declared_risk_tier": 1,
            "declared_below_floor": true, "status": "pending",
            "summary": {"title": "Read the Stripe key", "body": "Nightly reconcile job", "fields": {"vault": "production"}, "ttl": "15m"},
            "reason": "reconcile payouts", "expires_at": "2026-12-01T10:10:00Z", "created_at": "2026-12-01T10:00:00Z"
        }));
        let i = Item::from_approval(&a);
        assert_eq!(i.kind, Kind::SecretAccess);
        assert_eq!(i.title, "Read the Stripe key");
        assert_eq!(i.body, "Nightly reconcile job");
        assert_eq!(i.target, "secret: production/stripe/secret_key");
        assert_eq!(i.fields, vec![("vault".into(), "production".into()), ("ttl".into(), "15m".into())]);
        assert!(i.high_risk() && i.needs_step_up() && i.below_floor);
        assert_eq!(i.mode(), Mode::Decide);
        assert_eq!(i.agent_id.as_deref(), Some("ag-1"));
    }

    #[test]
    fn title_falls_back() {
        let a = approval(json!({"id": "a2", "action": "binding_request", "target_type": "binding", "target_id": "github", "status": "pending", "human_summary": "Agent wants a GitHub binding"}));
        let i = Item::from_approval(&a);
        assert_eq!(i.title, "Agent wants a GitHub binding");
        assert_eq!(i.body, "", "human summary already used as the title");
        let b = approval(json!({"id": "a3", "action": "binding_request", "target_type": "binding", "target_id": "github", "status": "pending"}));
        assert_eq!(Item::from_approval(&b).title, "Binding · binding: github");
        assert!(!Item::from_approval(&b).needs_step_up(), "no tier = tier 1");
    }

    #[test]
    fn money_is_read_only() {
        let a = approval(json!({"id": "a4", "action": "card_order", "status": "pending", "risk_tier": 2}));
        assert_eq!(Item::from_approval(&a).mode(), Mode::ReadOnly);
        let r = approval(json!({"id": "a5", "action": "refund.create", "status": "pending", "summary": {"title": "Refund $49.99"}}));
        assert_eq!(Item::from_approval(&r).mode(), Mode::ReadOnly);
        let done = approval(json!({"id": "a6", "action": "access_request", "status": "approved"}));
        assert_eq!(Item::from_approval(&done).mode(), Mode::Closed);
    }

    #[test]
    fn summary_field_shapes() {
        let f = summary_fields(&json!({"title": "x", "fields": [{"label": "Order", "value": "#1234"}, {"key": "n", "value": 3}]}));
        assert_eq!(f, vec![("Order".into(), "#1234".into()), ("n".into(), "3".into())]);
        assert!(summary_fields(&Value::Null).is_empty());
    }

    #[test]
    fn consensus_item() {
        let p: PendingApproval = serde_json::from_value(json!({
            "id": "p1", "action": "transaction", "action_payload": {"to": "0x1234567890abcdef1234", "value": "0.5", "chain": "base"},
            "submitted_by": "ag-9", "submitted_by_type": "agent", "status": "pending",
            "required_approvals": 2, "current_approvals": 1, "created_at": "2026-12-01T10:00:00Z",
            "signatures": [{"approver_id": "u1", "decision": "approve"}]
        }))
        .unwrap();
        let i = Item::from_consensus(&p);
        assert_eq!(i.kind, Kind::Payment);
        assert_eq!(i.title, "transaction 0.5 on base to 0x1234…1234");
        assert_eq!(i.signatures, Some((1, 2)));
        assert_eq!(i.mode(), Mode::ReadOnly);
        assert_eq!(i.agent_id.as_deref(), Some("ag-9"));
    }

    #[test]
    fn link_items() {
        let r: LinkRequest = serde_json::from_value(json!({"status": "pending", "platform_name": "Claude", "vault_name": "prod", "path": "db/pw", "reason": "migrate"})).unwrap();
        let i = Item::from_link(LinkKind::Reveal, "id1", "tok", &r);
        assert_eq!(i.title, "Show prod/db/pw");
        assert_eq!(i.mode(), Mode::RejectOnly);
        assert_eq!(i.who(|_| None), "Claude");
        let d: LinkRequest = serde_json::from_value(json!({"status": "denied", "scopes": ["vault:read", "secrets:list"]})).unwrap();
        let i = Item::from_link(LinkKind::Delegation, "id2", "tok", &d);
        assert_eq!(i.kind, Kind::Delegation);
        assert_eq!(i.status, Status::Rejected);
        assert_eq!(i.mode(), Mode::Closed);
    }

    #[test]
    fn statuses() {
        assert_eq!(Status::parse("Canceled"), Status::Cancelled);
        assert_eq!(Status::parse("denied"), Status::Rejected);
        assert_eq!(Status::parse("weird").label(), "weird");
    }
}
