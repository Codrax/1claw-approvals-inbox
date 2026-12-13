// Same binary, no window: list / show / approve / reject / watch / history.
// No args opens the app.

use crate::api::{Agent, Client, Credentials, DASHBOARD_URL};
use crate::config::Settings;
use crate::fetch;
use crate::filter::{self, Filter, Outcome};
use crate::inbox::{Item, Mode, short};
use crate::rules;
use crate::timing::{self, countdown, remaining};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, IsTerminal, Write};
use std::time::Duration;

// like println!, but a closed pipe (| head) isn't a panic
macro_rules! out {
    ($($t:tt)*) => {{
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}

const HELP: &str = "approvals-inbox: answer 1Claw approval requests from your agents

usage:
  approvals-inbox                       open the app
  approvals-inbox list [--json]         pending requests, newest first
  approvals-inbox show ID [--json]      one request in full (ID can be a prefix)
  approvals-inbox approve ID [--note TEXT] [--confirm-env VAR] [-y]
  approvals-inbox reject ID [--note TEXT] [--confirm-env VAR]
  approvals-inbox watch [--interval SECS] [--exec CMD] [--no-bell] [--json]
                                        print new requests as they come in
  approvals-inbox history [--agent NAME] [--outcome approved|rejected|expired]
                          [--limit N] [--json]
  approvals-inbox agents                which agents have to ask for what

risk tier 2 and 3 approvals need a step-up: put your account password or a
rat_ re-auth token in an env var and name it with --confirm-env (default
APPROVALS_AUTH_CONFIRM). Tier 3 only takes a passkey/TOTP rat_ token.
High-risk approvals ask before sending; -y skips that.

--exec runs CMD through the shell for each new request, with APPROVAL_ID,
APPROVAL_KIND, APPROVAL_AGENT, APPROVAL_TITLE, APPROVAL_RISK and
APPROVAL_EXPIRES_IN set, e.g.
  approvals-inbox watch --exec 'notify-send \"$APPROVAL_AGENT\" \"$APPROVAL_TITLE\"'

payments, card orders and signing requests are listed but never decided
here: open 1claw.co for those.

1Claw: ONECLAW_API_KEY (1ck_...), ONECLAW_BASE_URL, or the key saved with
'remember me' in the app.";

fn flag(args: &[String], names: &[&str]) -> Option<String> {
    args.iter().position(|a| names.contains(&a.as_str())).and_then(|i| args.get(i + 1).cloned())
}

fn has(args: &[String], names: &[&str]) -> bool {
    args.iter().any(|a| names.contains(&a.as_str()))
}

const WITH_VALUE: &[&str] = &["--note", "--confirm-env", "--interval", "--exec", "--agent", "--outcome", "--limit"];

/// first argument after the command that isn't a flag or a flag's value
fn positional(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if WITH_VALUE.contains(&a.as_str()) {
            i += 2;
            continue;
        }
        if !a.starts_with('-') {
            return Some(a.clone());
        }
        i += 1;
    }
    None
}

fn fail(e: &str) -> i32 {
    eprintln!("approvals-inbox: {e}");
    1
}

fn client(s: &Settings) -> Result<Client, String> {
    let key = s.key().ok_or("no api key: set ONECLAW_API_KEY or use 'remember me' in the app")?;
    let mut c = Client::new(Credentials::new(&s.base(), &key));
    c.login()?;
    Ok(c)
}

fn agent_names(c: &mut Client) -> HashMap<String, String> {
    c.agents().unwrap_or_default().into_iter().map(|a| (a.id, a.name)).collect()
}

/// Some(exit code) when the args were a CLI command, None = open the app
pub fn run(argv: &[String]) -> Option<i32> {
    let cmd = argv.get(1)?.as_str();
    let rest = &argv[2..];
    let s = Settings::load();
    let code = match cmd {
        "-h" | "--help" | "help" => {
            out!("{HELP}");
            0
        }
        "-V" | "--version" => {
            out!("approvals-inbox {}", env!("CARGO_PKG_VERSION"));
            0
        }
        "list" | "ls" => list(&s, rest),
        "show" => show(&s, rest),
        "approve" => decide(&s, rest, "approve"),
        "reject" | "deny" => decide(&s, rest, "reject"),
        "watch" => watch(&s, rest),
        "history" => history(&s, rest),
        "agents" | "rules" => agents(&s),
        other => {
            eprintln!("approvals-inbox: unknown command {other}\n\n{HELP}");
            2
        }
    };
    Some(code)
}

fn item_json(i: &Item, names: &HashMap<String, String>, now: chrono::DateTime<chrono::Utc>) -> Value {
    let mut v = serde_json::to_value(i).unwrap_or(Value::Null);
    v["agent_name"] = json!(i.who(|id| names.get(id).cloned()));
    v["expires_in_secs"] = json!(remaining(i.expires_at, now));
    v["decidable_here"] = json!(i.mode() == Mode::Decide);
    v
}

fn risk_col(i: &Item) -> &'static str {
    match i.risk {
        Some(1) => "low",
        Some(2) => "med",
        Some(3) => "HIGH",
        _ => "-",
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

fn print_row(i: &Item, names: &HashMap<String, String>, now: chrono::DateTime<chrono::Utc>) {
    let who = i.who(|id| names.get(id).cloned());
    let mut title = i.title.clone();
    if i.kind.moves_money() {
        title.push_str("  [decide on 1claw.co]");
    }
    out!(
        "{:<9} {:<15} {:<16} {:<5} {:>9}  {}",
        short(&i.id),
        clip(i.kind.label(), 15),
        clip(&who, 16),
        risk_col(i),
        countdown(remaining(i.expires_at, now)),
        title
    );
}

fn list(s: &Settings, args: &[String]) -> i32 {
    let mut c = match client(s) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let items = match fetch::pending(&mut c) {
        Ok(i) => i,
        Err(e) => return fail(&e),
    };
    let names = agent_names(&mut c);
    let now = chrono::Utc::now();
    if has(args, &["--json"]) {
        let v: Vec<Value> = items.iter().map(|i| item_json(i, &names, now)).collect();
        out!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return 0;
    }
    if items.is_empty() {
        out!("nothing waiting");
        return 0;
    }
    out!("{:<9} {:<15} {:<16} {:<5} {:>9}  {}", "ID", "KIND", "AGENT", "RISK", "EXPIRES", "WHAT");
    for i in &items {
        print_row(i, &names, now);
    }
    0
}

/// pending list first (covers consensus items and id prefixes), then a direct get
fn lookup(c: &mut Client, id: &str) -> Result<Item, String> {
    let pending = fetch::pending(c)?;
    match filter::find(&pending, id) {
        Ok(i) => Ok(i.clone()),
        Err(e) if e.contains("matches") => Err(e),
        Err(_) if crate::api::looks_like_uuid(id) => match c.approval(id) {
            Ok(a) => Ok(Item::from_approval(&a)),
            Err(_) => c.pending_approval(id).map(|p| Item::from_consensus(&p)).map_err(|_| format!("no approval with id {id}")),
        },
        // a prefix of something already decided
        Err(_) => filter::find(&fetch::history(c, 200)?, id).cloned(),
    }
}

fn show(s: &Settings, args: &[String]) -> i32 {
    let Some(id) = positional(args) else { return fail("usage: approvals-inbox show ID") };
    let mut c = match client(s) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let i = match lookup(&mut c, &id) {
        Ok(i) => i,
        Err(e) => return fail(&e),
    };
    let names = agent_names(&mut c);
    let now = chrono::Utc::now();
    if has(args, &["--json"]) {
        out!("{}", serde_json::to_string_pretty(&item_json(&i, &names, now)).unwrap_or_default());
        return 0;
    }
    let who = i.who(|id| names.get(id).cloned());
    out!("{}", i.title);
    out!("  id        {}", i.id);
    out!("  kind      {} ({})", i.kind.label(), i.action);
    out!("  from      {who}");
    if !i.target.is_empty() {
        out!("  target    {}", i.target);
    }
    if !i.risk_label().is_empty() {
        let mut r = i.risk_label().to_string();
        if i.below_floor {
            r.push_str(&format!(" (agent declared tier {}, policy raised it)", i.declared_risk.unwrap_or(1)));
        }
        out!("  risk      {r}");
    }
    out!("  status    {}", i.status.label());
    out!("  created   {} ({})", timing::local(i.created_at), timing::ago(i.created_at, now));
    if i.status.is_pending() {
        out!("  expires   {} ({})", timing::local(i.expires_at), countdown(remaining(i.expires_at, now)));
    } else {
        out!("  decided   {}", timing::local(i.decided_at));
        if !i.decision_reason.is_empty() {
            out!("  note      {}", i.decision_reason);
        }
    }
    if let Some((cur, req)) = i.signatures {
        out!("  signed    {cur} of {req}");
    }
    if !i.body.is_empty() {
        out!("\n  {}", i.body);
    }
    if !i.reason.is_empty() {
        out!("\n  agent's reason: \"{}\"", i.reason);
    }
    for (k, v) in &i.fields {
        out!("  {k}: {v}");
    }
    if !i.payload.is_null() && i.payload.as_object().is_none_or(|o| !o.is_empty()) {
        out!("\n  payload (what actually happens if approved):");
        for l in serde_json::to_string_pretty(&i.payload).unwrap_or_default().lines() {
            out!("    {l}");
        }
    }
    match i.mode() {
        Mode::ReadOnly => out!("\n  moves money or signs: decide on {DASHBOARD_URL}"),
        Mode::Decide => out!("\n  approvals-inbox approve {0}   |   approvals-inbox reject {0}", short(&i.id)),
        _ => {}
    }
    0
}

fn ask(q: &str) -> bool {
    eprint!("{q} [y/N] ");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn decide(s: &Settings, args: &[String], decision: &str) -> i32 {
    let Some(id) = positional(args) else { return fail(&format!("usage: approvals-inbox {decision} ID [--note TEXT]")) };
    let note = flag(args, &["--note", "-m"]).unwrap_or_default();
    let mut c = match client(s) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let i = match lookup(&mut c, &id) {
        Ok(i) => i,
        Err(e) => return fail(&e),
    };
    match i.mode() {
        Mode::Closed => return fail(&format!("{} is already {}", short(&i.id), i.status.label())),
        Mode::ReadOnly => return fail(&format!("\"{}\" moves money or signs: decide it on {DASHBOARD_URL}", i.title)),
        Mode::RejectOnly => return fail("link requests are handled in the app"),
        Mode::Decide => {}
    }
    let approve = decision == "approve";
    if approve && i.high_risk() && !has(args, &["-y", "--yes"]) {
        if !std::io::stdin().is_terminal() {
            return fail("high-risk request: pass -y to approve without a prompt");
        }
        let names = agent_names(&mut c);
        if !ask(&format!("approve HIGH RISK \"{}\" for {}?", i.title, i.who(|id| names.get(id).cloned()))) {
            return fail("not approved");
        }
    }
    let var = flag(args, &["--confirm-env"]).unwrap_or_else(|| "APPROVALS_AUTH_CONFIRM".into());
    let confirm = std::env::var(&var).ok().filter(|v| !v.is_empty());
    if approve && i.needs_step_up() && confirm.is_none() {
        return fail(&format!("risk tier {} needs a step-up: set ${var} to your password or a rat_ re-auth token", i.risk.unwrap_or(2)));
    }
    match c.decide(&i.id, decision, &note, confirm.as_deref()) {
        Ok(a) => {
            out!("{} {}: {}", if approve { "✔ approved" } else { "✖ rejected" }, short(&a.id), i.title);
            0
        }
        Err(e) => fail(&e),
    }
}

fn hook(cmd: &str, i: &Item, who: &str, now: chrono::DateTime<chrono::Utc>) {
    #[cfg(windows)]
    let mut p = {
        let mut p = std::process::Command::new("cmd");
        p.args(["/C", cmd]);
        p
    };
    #[cfg(not(windows))]
    let mut p = {
        let mut p = std::process::Command::new("sh");
        p.args(["-c", cmd]);
        p
    };
    p.env("APPROVAL_ID", &i.id)
        .env("APPROVAL_KIND", i.kind.label())
        .env("APPROVAL_AGENT", who)
        .env("APPROVAL_TITLE", &i.title)
        .env("APPROVAL_RISK", i.risk.map(|r| r.to_string()).unwrap_or_default())
        .env("APPROVAL_EXPIRES_IN", remaining(i.expires_at, now).map(|r| r.to_string()).unwrap_or_default());
    match p.spawn() {
        // reap it in the background so a slow hook doesn't hold up polling
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => eprintln!("approvals-inbox: --exec failed: {e}"),
    }
}

fn watch(s: &Settings, args: &[String]) -> i32 {
    let every = flag(args, &["--interval", "-n"]).and_then(|v| v.parse::<u64>().ok()).unwrap_or(s.poll()).clamp(2, 3600);
    let exec = flag(args, &["--exec"]);
    let (bell, as_json) = (!has(args, &["--no-bell"]), has(args, &["--json"]));
    let mut c = match client(s) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let mut names = agent_names(&mut c);
    let mut seen = HashSet::new();
    let mut last: Vec<Item> = vec![];
    let mut first = true;
    let mut failures = 0u32;
    loop {
        match fetch::pending(&mut c) {
            Ok(items) => {
                failures = 0;
                let now = chrono::Utc::now();
                if first {
                    eprintln!("watching 1Claw approvals every {every}s · {} waiting · ctrl-c to stop", items.len());
                }
                if first && !as_json {
                    // show what's already waiting, but don't ring or run the hook for it
                    for i in &items {
                        print_row(i, &names, now);
                    }
                }
                let new: Vec<Item> = filter::arrivals(&mut seen, &items, first).into_iter().cloned().collect();
                if new.iter().any(|i| i.agent_id.as_ref().is_some_and(|a| !names.contains_key(a))) {
                    names = agent_names(&mut c);
                }
                for i in &new {
                    let who = i.who(|id| names.get(id).cloned());
                    if as_json {
                        out!("{}", item_json(i, &names, now));
                    } else {
                        print_row(i, &names, now);
                    }
                    if let Some(cmd) = &exec {
                        hook(cmd, i, &who, now);
                    }
                }
                if !new.is_empty() && bell && !as_json {
                    eprint!("\x07");
                }
                if !first && !as_json {
                    for id in filter::departed(&last, &items) {
                        eprintln!("          {} left the queue (decided, expired or cancelled)", short(&id));
                    }
                }
                last = items;
                first = false;
            }
            Err(e) => {
                failures += 1;
                eprintln!("approvals-inbox: {e}");
                if failures >= 20 {
                    return 1;
                }
            }
        }
        let _ = std::io::stdout().flush();
        std::thread::sleep(Duration::from_secs(every * (1 + failures.min(5) as u64)));
    }
}

fn history(s: &Settings, args: &[String]) -> i32 {
    let mut c = match client(s) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let limit = flag(args, &["--limit"]).and_then(|v| v.parse().ok()).unwrap_or(100);
    let items = match fetch::history(&mut c, limit) {
        Ok(i) => i,
        Err(e) => return fail(&e),
    };
    let names = agent_names(&mut c);
    let mut f = Filter::default();
    if let Some(o) = flag(args, &["--outcome"]) {
        match Outcome::parse(&o) {
            Some(o) => f.outcome = o,
            None => return fail("--outcome is approved, rejected or expired"),
        }
    }
    if let Some(a) = flag(args, &["--agent"]) {
        match names.iter().find(|(id, n)| n.eq_ignore_ascii_case(&a) || id.starts_with(&a)) {
            Some((id, _)) => f.agent = Some(id.clone()),
            None => return fail(&format!("no agent called {a}")),
        }
    }
    let lookup = |id: &str| names.get(id).cloned();
    let rows: Vec<&Item> = items.iter().filter(|i| f.matches(i, &lookup)).collect();
    let now = chrono::Utc::now();
    if has(args, &["--json"]) {
        let v: Vec<Value> = rows.iter().map(|i| item_json(i, &names, now)).collect();
        out!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return 0;
    }
    if rows.is_empty() {
        out!("nothing matches");
        return 0;
    }
    out!("{:<12} {:<9} {:<16} {:<10} {}", "DECIDED", "ID", "AGENT", "OUTCOME", "WHAT");
    for i in rows {
        let mut what = i.title.clone();
        if !i.decision_reason.is_empty() {
            what.push_str(&format!("  ({})", i.decision_reason));
        }
        out!(
            "{:<12} {:<9} {:<16} {:<10} {}",
            timing::local(i.decided_at.or(i.created_at)),
            short(&i.id),
            clip(&i.who(lookup), 16),
            i.status.label(),
            what
        );
    }
    0
}

fn agents(s: &Settings) -> i32 {
    let mut c = match client(s) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let list: Vec<Agent> = match c.agents() {
        Ok(a) => a,
        Err(e) => return fail(&e),
    };
    for a in &list {
        out!("{}{}  {}", a.name, if a.is_active { "" } else { " (inactive)" }, short(&a.id));
        if !a.scopes.is_empty() {
            out!("  scopes: {}", a.scopes.join(", "));
        }
        let mut r = rules::action_rules(a.action_approval_policy.as_ref());
        r.extend(rules::other_gates(a));
        if r.is_empty() {
            out!("  no approval rules");
        }
        for rule in r {
            out!("  {}", rules::describe(&rule));
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positional_skips_flag_values() {
        let a: Vec<String> = ["--note", "looks fine", "abc123", "-y"].iter().map(|s| s.to_string()).collect();
        assert_eq!(positional(&a).as_deref(), Some("abc123"));
        assert_eq!(flag(&a, &["--note"]).as_deref(), Some("looks fine"));
        assert!(has(&a, &["-y"]));
    }

    #[test]
    fn clipping() {
        assert_eq!(clip("support-bot", 16), "support-bot");
        assert_eq!(clip("a-very-long-agent-name", 8), "a-very-…");
    }
}
