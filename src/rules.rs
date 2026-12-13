// Reads an agent's approval settings into lines a person can scan:
// action_approval_policy (business actions), card orders, raw signing,
// the transaction HITL policy and spend caps. Read-only.

use crate::api::Agent;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// "refund.create", "card orders", "everything else", ...
    pub what: String,
    /// "approve" | "deny" | "allow" | other text from the server
    pub mode: String,
    /// extra condition, e.g. "above $50"
    pub when: String,
}

fn txt(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

/// action_approval_policy: `{default_mode, rules: [{action_type, mode, require_for_amount_above_usd}]}`
pub fn action_rules(policy: Option<&Value>) -> Vec<Rule> {
    let Some(p) = policy.and_then(|p| p.as_object()) else { return vec![] };
    let mut out = vec![];
    if let Some(rules) = p.get("rules").and_then(|r| r.as_array()) {
        for r in rules {
            let what = ["action_type", "action"].iter().find_map(|k| r.get(*k)).map(txt).unwrap_or_default();
            if what.is_empty() {
                continue;
            }
            let mode = r.get("mode").map(txt).unwrap_or_else(|| "approve".into());
            let mut when = vec![];
            if let Some(a) = r.get("require_for_amount_above_usd").map(txt).filter(|a| !a.is_empty()) {
                when.push(format!("above ${a}"));
            }
            if let Some(t) = r.get("summary_template").map(txt).filter(|a| !a.is_empty()) {
                when.push(format!("shown as \"{t}\""));
            }
            out.push(Rule { what, mode, when: when.join(", ") });
        }
    }
    if let Some(d) = p.get("default_mode").map(txt).filter(|d| !d.is_empty()) {
        out.push(Rule { what: "any other business action".into(), mode: d, when: String::new() });
    }
    out
}

/// Everything else on the agent record that decides what reaches the inbox.
pub fn other_gates(a: &Agent) -> Vec<Rule> {
    let mut out = vec![];
    if a.card_require_approval {
        out.push(Rule { what: "card orders".into(), mode: "approve".into(), when: String::new() });
    }
    if let Some(m) = a.raw_signing_policy.as_ref().filter(|m| !m.is_empty()) {
        out.push(Rule { what: "raw signing".into(), mode: m.clone(), when: String::new() });
    }
    if let Some(p) = a.tx_approval_policy.as_ref().and_then(|p| p.as_object()).filter(|p| !p.is_empty()) {
        let mut parts: Vec<String> = p.iter().map(|(k, v)| format!("{} {}", k.replace('_', " "), txt(v))).collect();
        parts.sort();
        out.push(Rule { what: "transactions".into(), mode: "approve".into(), when: parts.join(", ") });
    }
    let caps: Vec<String> = [("max per tx", &a.tx_max_value), ("daily cap", &a.tx_daily_limit)]
        .iter()
        .filter_map(|(l, v)| v.as_ref().filter(|v| !v.is_empty()).map(|v| format!("{l} {v}")))
        .collect();
    if !caps.is_empty() {
        out.push(Rule { what: "spend caps".into(), mode: "limit".into(), when: caps.join(", ") });
    }
    out
}

/// One line for the CLI and tooltips.
pub fn describe(r: &Rule) -> String {
    let verb = match r.mode.as_str() {
        "approve" => "asks you",
        "deny" => "blocked",
        "allow" => "allowed",
        "limit" => "limited",
        m => m,
    };
    if r.when.is_empty() { format!("{}: {verb}", r.what) } else { format!("{}: {verb} ({})", r.what, r.when) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_action_policy() {
        let p = json!({"default_mode": "deny", "rules": [
            {"action_type": "refund.create", "mode": "approve", "require_for_amount_above_usd": "50"},
            {"action_type": "social.post", "mode": "allow"},
            {"mode": "approve"}
        ]});
        let r = action_rules(Some(&p));
        assert_eq!(r.len(), 3);
        assert_eq!(r[0], Rule { what: "refund.create".into(), mode: "approve".into(), when: "above $50".into() });
        assert_eq!(describe(&r[0]), "refund.create: asks you (above $50)");
        assert_eq!(describe(&r[1]), "social.post: allowed");
        assert_eq!(describe(&r[2]), "any other business action: blocked");
        assert!(action_rules(Some(&json!({}))).is_empty());
        assert!(action_rules(None).is_empty());
    }

    #[test]
    fn reads_other_gates() {
        let a: Agent = serde_json::from_value(json!({
            "id": "x", "name": "pay-bot", "card_require_approval": true, "raw_signing_policy": "deny",
            "tx_approval_policy": {"require_above": "0.1", "chains": "base"}, "tx_daily_limit": "1.0"
        }))
        .unwrap();
        let g = other_gates(&a);
        let d: Vec<String> = g.iter().map(describe).collect();
        assert_eq!(d, [
            "card orders: asks you",
            "raw signing: blocked",
            "transactions: asks you (chains base, require above 0.1)",
            "spend caps: limited (daily cap 1.0)"
        ]);
        let plain: Agent = serde_json::from_value(json!({"id": "y", "name": "n"})).unwrap();
        assert!(other_gates(&plain).is_empty());
    }
}
