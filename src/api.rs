// Blocking client for the approval side of the 1Claw API: the human
// approval queue, consensus (multi-sig) approvals, the link-based reveal and
// delegation requests, agents and notification targets.
#![allow(dead_code)]

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub const DEFAULT_BASE_URL: &str = "https://api.1claw.co";
pub const DASHBOARD_URL: &str = "https://1claw.co/approvals";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum KeyKind {
    /// personal user key (1ck_...)
    User,
    /// agent key (ocv_...)
    Agent,
}

#[derive(Clone, Debug)]
pub struct Credentials {
    pub base_url: String,
    pub kind: KeyKind,
    pub api_key: String,
}

impl Credentials {
    pub fn new(base_url: &str, key: &str) -> Self {
        let key = key.trim();
        let kind = if key.starts_with("ocv_") { KeyKind::Agent } else { KeyKind::User };
        Self { base_url: base_url.trim().to_string(), kind, api_key: key.to_string() }
    }
}

/// null -> default, so a `"reason": null` doesn't fail the whole list
fn nn<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Deserialize, Debug, Clone)]
struct TokenResponse {
    access_token: String,
    expires_in: Option<u64>,
}

/// GET /v1/approvals, one row of the human approval queue
#[derive(Deserialize, Serialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Approval {
    #[serde(deserialize_with = "nn")]
    pub id: String,
    #[serde(deserialize_with = "nn")]
    pub user_id: String,
    pub agent_id: Option<String>,
    #[serde(deserialize_with = "nn")]
    pub action: String,
    #[serde(deserialize_with = "nn")]
    pub target_type: String,
    #[serde(deserialize_with = "nn")]
    pub target_id: String,
    pub risk_tier: Option<u8>,
    pub declared_risk_tier: Option<u8>,
    #[serde(deserialize_with = "nn")]
    pub declared_below_floor: bool,
    pub human_summary: Option<String>,
    #[serde(deserialize_with = "nn")]
    pub payload: Value,
    #[serde(deserialize_with = "nn")]
    pub status: String,
    #[serde(deserialize_with = "nn")]
    pub summary: Value,
    pub reason: Option<String>,
    pub decision_reason: Option<String>,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub expires_at: Option<String>,
    #[serde(deserialize_with = "nn")]
    pub created_at: String,
}

#[derive(Deserialize, Serialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Signature {
    #[serde(deserialize_with = "nn")]
    pub approver_id: String,
    #[serde(deserialize_with = "nn")]
    pub approver_type: String,
    #[serde(deserialize_with = "nn")]
    pub decision: String,
    #[serde(deserialize_with = "nn")]
    pub reason: String,
    #[serde(deserialize_with = "nn")]
    pub created_at: String,
}

/// GET /v1/pending-approvals: signing / transaction actions held by a
/// consensus policy. These move value, so the app only shows them.
#[derive(Deserialize, Serialize, Debug, Clone, Default)]
#[serde(default)]
pub struct PendingApproval {
    #[serde(deserialize_with = "nn")]
    pub id: String,
    #[serde(deserialize_with = "nn")]
    pub policy_id: String,
    #[serde(deserialize_with = "nn")]
    pub action: String,
    #[serde(deserialize_with = "nn")]
    pub action_payload: Value,
    #[serde(deserialize_with = "nn")]
    pub payload_hash: String,
    #[serde(deserialize_with = "nn")]
    pub submitted_by: String,
    #[serde(deserialize_with = "nn")]
    pub submitted_by_type: String,
    #[serde(deserialize_with = "nn")]
    pub status: String,
    #[serde(deserialize_with = "nn")]
    pub required_approvals: i64,
    #[serde(deserialize_with = "nn")]
    pub current_approvals: i64,
    pub expires_at: Option<String>,
    pub executed_at: Option<String>,
    #[serde(deserialize_with = "nn")]
    pub created_at: String,
    pub updated_at: Option<String>,
    #[serde(deserialize_with = "nn")]
    pub signatures: Vec<Signature>,
}

/// What GET /v1/reveal-approvals/{id} and /v1/delegation-approvals/{id}
/// return. Both are public and keyed by the token in the link.
#[derive(Deserialize, Serialize, Debug, Clone, Default)]
#[serde(default)]
pub struct LinkRequest {
    #[serde(deserialize_with = "nn")]
    pub status: String,
    #[serde(deserialize_with = "nn")]
    pub platform_name: String,
    #[serde(deserialize_with = "nn")]
    pub vault_name: String,
    #[serde(deserialize_with = "nn")]
    pub path: String,
    #[serde(deserialize_with = "nn")]
    pub scopes: Vec<String>,
    #[serde(deserialize_with = "nn")]
    pub current_scopes: Vec<String>,
    #[serde(deserialize_with = "nn")]
    pub reason: String,
    #[serde(deserialize_with = "nn")]
    pub user_code: String,
    #[serde(deserialize_with = "nn")]
    pub requester_ip: String,
    pub expires_at: Option<String>,
}

#[derive(Deserialize, Serialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Agent {
    #[serde(deserialize_with = "nn")]
    pub id: String,
    #[serde(deserialize_with = "nn")]
    pub name: String,
    #[serde(deserialize_with = "nn")]
    pub description: String,
    #[serde(deserialize_with = "nn")]
    pub agent_type: String,
    #[serde(deserialize_with = "nn")]
    pub is_active: bool,
    #[serde(deserialize_with = "nn")]
    pub scopes: Vec<String>,
    #[serde(deserialize_with = "nn")]
    pub intents_api_enabled: bool,
    #[serde(deserialize_with = "nn")]
    pub execution_intents_enabled: bool,
    #[serde(deserialize_with = "nn")]
    pub card_require_approval: bool,
    pub action_approval_policy: Option<Value>,
    pub tx_approval_policy: Option<Value>,
    pub raw_signing_policy: Option<String>,
    pub tx_max_value: Option<String>,
    pub tx_daily_limit: Option<String>,
    #[serde(deserialize_with = "nn")]
    pub created_at: String,
}

#[derive(Deserialize, Serialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Target {
    #[serde(deserialize_with = "nn")]
    pub id: String,
    #[serde(deserialize_with = "nn")]
    pub target_type: String,
    pub agent_id: Option<String>,
    #[serde(deserialize_with = "nn")]
    pub config: Value,
    #[serde(deserialize_with = "nn")]
    pub events: Vec<String>,
    #[serde(deserialize_with = "nn")]
    pub is_active: bool,
    #[serde(deserialize_with = "nn")]
    pub verified: bool,
    #[serde(deserialize_with = "nn")]
    pub created_at: String,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Me {
    #[serde(deserialize_with = "nn")]
    pub id: String,
    #[serde(deserialize_with = "nn")]
    pub email: String,
    #[serde(deserialize_with = "nn")]
    pub display_name: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkKind {
    Reveal,
    Delegation,
}

impl LinkKind {
    pub fn path(self) -> &'static str {
        match self {
            LinkKind::Reveal => "reveal-approvals",
            LinkKind::Delegation => "delegation-approvals",
        }
    }
}

pub struct Client {
    http: reqwest::blocking::Client,
    creds: Credentials,
    token: Option<(String, Instant)>,
}

impl Client {
    pub fn new(creds: Credentials) -> Self {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent(concat!("approvals-inbox/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("http client");
        Self { http, creds, token: None }
    }

    pub fn kind(&self) -> KeyKind {
        self.creds.kind
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.creds.base_url.trim_end_matches('/'), path)
    }

    pub fn login(&mut self) -> Result<(), String> {
        let endpoint = match self.creds.kind {
            KeyKind::User => "/v1/auth/api-key-token",
            KeyKind::Agent => "/v1/auth/agent-token",
        };
        let resp = self
            .http
            .post(self.url(endpoint))
            .json(&json!({ "api_key": self.creds.api_key }))
            .send()
            .map_err(|e| format!("network error: {e}"))?;
        let tok: TokenResponse = read_json(resp)?;
        let ttl = tok.expires_in.unwrap_or(900).saturating_sub(30).max(30);
        self.token = Some((tok.access_token, Instant::now() + Duration::from_secs(ttl)));
        Ok(())
    }

    fn bearer(&mut self) -> Result<String, String> {
        match &self.token {
            Some((t, exp)) if Instant::now() < *exp => Ok(t.clone()),
            _ => {
                self.login()?;
                Ok(self.token.as_ref().unwrap().0.clone())
            }
        }
    }

    fn send(&mut self, method: reqwest::Method, path: &str, body: Option<&Value>, confirm: Option<&str>) -> Result<reqwest::blocking::Response, String> {
        for attempt in 0..2 {
            let token = self.bearer()?;
            let mut req = self.http.request(method.clone(), self.url(path)).bearer_auth(token);
            if let Some(b) = body {
                req = req.json(b);
            }
            if let Some(c) = confirm.filter(|c| !c.is_empty()) {
                req = req.header("X-Auth-Confirm", c);
            }
            let resp = req.send().map_err(|e| format!("network error: {e}"))?;
            if resp.status() == reqwest::StatusCode::UNAUTHORIZED && attempt == 0 && confirm.is_none() {
                self.token = None;
                continue;
            }
            return Ok(resp);
        }
        unreachable!()
    }

    fn get<T: for<'de> Deserialize<'de>>(&mut self, path: &str) -> Result<T, String> {
        let r = self.send(reqwest::Method::GET, path, None, None)?;
        read_json(r)
    }

    pub fn me(&mut self) -> Result<Me, String> {
        self.get("/v1/auth/me")
    }

    /// status: None = every status
    pub fn approvals(&mut self, status: Option<&str>, limit: usize) -> Result<Vec<Approval>, String> {
        #[derive(Deserialize)]
        struct R {
            #[serde(default)]
            approvals: Vec<Approval>,
        }
        let mut q = format!("/v1/approvals?limit={limit}");
        if let Some(s) = status {
            q.push_str(&format!("&status={}", enc(s)));
        }
        Ok(self.get::<R>(&q)?.approvals)
    }

    pub fn approval(&mut self, id: &str) -> Result<Approval, String> {
        self.get(&format!("/v1/approvals/{}", enc(id)))
    }

    /// decision is "approve" or "reject". `confirm` goes out as X-Auth-Confirm
    /// (account password or a rat_ re-auth token), needed from risk tier 2 up.
    pub fn decide(&mut self, id: &str, decision: &str, note: &str, confirm: Option<&str>) -> Result<Approval, String> {
        let mut body = json!({ "decision": decision });
        if !note.trim().is_empty() {
            body["reason"] = json!(note.trim());
        }
        let r = self.send(reqwest::Method::POST, &format!("/v1/approvals/{}/decide", enc(id)), Some(&body), confirm)?;
        read_json(r)
    }

    pub fn cancel(&mut self, id: &str, reason: &str) -> Result<Approval, String> {
        let body = json!({ "reason": reason });
        let r = self.send(reqwest::Method::POST, &format!("/v1/approvals/{}/cancel", enc(id)), Some(&body), None)?;
        read_json(r)
    }

    pub fn pending_approvals(&mut self, status: Option<&str>, limit: usize) -> Result<Vec<PendingApproval>, String> {
        #[derive(Deserialize)]
        struct R {
            #[serde(default)]
            pending_approvals: Vec<PendingApproval>,
        }
        let mut q = format!("/v1/pending-approvals?limit={}", limit.min(100));
        if let Some(s) = status {
            q.push_str(&format!("&status={}", enc(s)));
        }
        Ok(self.get::<R>(&q)?.pending_approvals)
    }

    pub fn pending_approval(&mut self, id: &str) -> Result<PendingApproval, String> {
        self.get(&format!("/v1/pending-approvals/{}", enc(id)))
    }

    pub fn agents(&mut self) -> Result<Vec<Agent>, String> {
        #[derive(Deserialize)]
        struct R {
            #[serde(default)]
            agents: Vec<Agent>,
        }
        Ok(self.get::<R>("/v1/agents")?.agents)
    }

    pub fn targets(&mut self) -> Result<Vec<Target>, String> {
        #[derive(Deserialize)]
        struct R {
            #[serde(default)]
            targets: Vec<Target>,
        }
        Ok(self.get::<R>("/v1/notification-targets")?.targets)
    }

    pub fn delete_target(&mut self, id: &str) -> Result<(), String> {
        let r = self.send(reqwest::Method::DELETE, &format!("/v1/notification-targets/{}", enc(id)), None, None)?;
        check(r).map(|_| ())
    }

    // --- public, link-token endpoints (no bearer) ---

    pub fn link_request(&self, kind: LinkKind, id: &str, token: &str) -> Result<LinkRequest, String> {
        let url = self.url(&format!("/v1/{}/{}?t={}", kind.path(), enc(id), enc(token)));
        let r = self.http.get(url).send().map_err(|e| format!("network error: {e}"))?;
        read_json(r)
    }

    /// Denying only needs the link token. Approving needs the user's passkey,
    /// which this app can't do, so that happens in the browser.
    pub fn deny_link(&self, kind: LinkKind, id: &str, token: &str) -> Result<(), String> {
        let url = self.url(&format!("/v1/{}/{}/deny", kind.path(), enc(id)));
        let r = self.http.post(url).json(&json!({ "t": token })).send().map_err(|e| format!("network error: {e}"))?;
        check(r).map(|_| ())
    }
}

fn enc(s: &str) -> String {
    urlencoding::encode(s).into_owned()
}

/// Pulls (kind, id, token) out of a reveal or delegation approval link. The
/// link format isn't in the spec, so this is lenient: any URL with
/// "reveal" or "delegation" in the path, a uuid-looking segment after it and
/// a `t` (or `token`) query parameter.
pub fn parse_link(url: &str) -> Option<(LinkKind, String, String)> {
    let url = url.trim();
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let query = query.split('#').next().unwrap_or("");
    let token = query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == "t" || *k == "token")
        .map(|(_, v)| urlencoding::decode(v).map(|s| s.into_owned()).unwrap_or_else(|_| v.to_string()))?;
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let pos = segs.iter().position(|s| {
        let s = s.to_ascii_lowercase();
        s.contains("reveal") || s.contains("delegation")
    })?;
    let kind = if segs[pos].to_ascii_lowercase().contains("reveal") { LinkKind::Reveal } else { LinkKind::Delegation };
    let id = segs[pos + 1..].iter().find(|s| looks_like_uuid(s))?;
    (!token.is_empty()).then(|| (kind, id.to_string(), token))
}

pub fn looks_like_uuid(s: &str) -> bool {
    s.len() == 36 && s.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

fn check(resp: reqwest::blocking::Response) -> Result<reqwest::blocking::Response, String> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let text = resp.text().unwrap_or_default();
    let msg = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| {
            ["detail", "title", "error", "message"]
                .iter()
                .find_map(|k| v.get(*k).and_then(|m| m.as_str().map(str::to_string)))
        })
        .unwrap_or_else(|| text.chars().take(200).collect());
    Err(format!("{} {}", status.as_u16(), msg).trim().to_string())
}

fn read_json<T: for<'de> Deserialize<'de>>(resp: reqwest::blocking::Response) -> Result<T, String> {
    check(resp)?.json::<T>().map_err(|e| format!("bad response: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nulls_dont_break_parsing() {
        let a: Approval = serde_json::from_str(
            r#"{"id":"a1","action":"access_request","status":"pending","summary":null,"reason":null,
                "risk_tier":2,"declared_below_floor":null,"payload":{"path":"db/pw"},"created_at":"2026-12-01T10:00:00Z"}"#,
        )
        .unwrap();
        assert_eq!(a.risk_tier, Some(2));
        assert!(a.summary.is_null());
        assert!(!a.declared_below_floor);
        let p: PendingApproval = serde_json::from_str(r#"{"id":"p","signatures":null,"required_approvals":2}"#).unwrap();
        assert!(p.signatures.is_empty());
        assert_eq!(p.required_approvals, 2);
    }

    #[test]
    fn parses_approval_links() {
        let id = "5b0c9a6e-1f2d-4c3b-9a8e-7d6c5b4a3f21";
        let (k, i, t) = parse_link(&format!("https://1claw.co/reveal-approvals/{id}?t=abc%2Bdef")).unwrap();
        assert_eq!(k, LinkKind::Reveal);
        assert_eq!(i, id);
        assert_eq!(t, "abc+def");
        let (k, _, t) = parse_link(&format!("https://1claw.co/connect/delegation/{id}/review?x=1&token=zz#top")).unwrap();
        assert_eq!(k, LinkKind::Delegation);
        assert_eq!(t, "zz");
        assert!(parse_link(&format!("https://1claw.co/reveal/{id}")).is_none(), "no token");
        assert!(parse_link("https://1claw.co/reveal/not-a-uuid?t=x").is_none());
    }
}
