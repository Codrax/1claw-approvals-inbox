# 1claw-approvals-inbox

A human-in-the-loop inbox for AI agents on [1Claw](https://1claw.co). When an agent asks 1Claw for permission (read a secret, widen a policy, add a binding, run a gated step), the request shows up here within a few seconds and you approve or reject it with the context next to it. A desktop app and a CLI in the same binary.

![Inbox](docs/screenshots/inbox.png)

## What it does

- **One inbox for every kind of ask.** The human approval queue (`/v1/approvals`), consensus approvals for signing and transactions (`/v1/pending-approvals`) and pasted reveal / delegation links all become the same kind of row: who is asking, what they want, their stated reason, the risk tier and a countdown to expiry. Newest first.
- **Live.** It polls every 5 seconds (configurable). New requests get a toast, a desktop notification and a short highlight, and the window title shows the count, `(3) Approvals Inbox`.
- **Context before you click.** The detail pane shows the summary the agent wrote and, separately, the payload that will actually run. It flags when the agent declared a lower risk tier than the policy enforced. You also see the agent's track record (approved / rejected / lapsed) and a link to its rules.
- **Approve or reject with a note.** Keyboard: `A` approve, `R` reject, `J`/`K` move. High-risk (tier 3) requests get a confirm step. Tier 2 and up ask for the step-up 1Claw requires (account password or a `rat_` re-auth token), which is sent once as `X-Auth-Confirm` and never stored.
- **Money stays on 1claw.co.** Card orders, agent transactions, signing intents, consensus transactions and business actions that move money (`refund.*`, `payment.*`, anything with an amount in its payload) are listed so you know they're waiting, but the app never decides them. There's a button that opens them on 1claw.co instead.
- **History.** Decided, expired and cancelled requests with who decided, when, the outcome and the note. Filter by agent, outcome or text.
- **Agents & rules.** Read-only view of each agent's `action_approval_policy`, card / transaction / raw-signing gates, spend caps and scopes, next to what it has actually asked for.
- **Notification targets.** Where else approvals go (email, SMS, webhook, push), whether each is verified, and a remove button for stale ones.
- **Approval links.** Secret reveals and delegations for connected platforms (Claude, ChatGPT...) arrive as a link with a token. Paste one to see the request and deny it from here; approving needs your passkey, so that opens in the browser.

| | |
|---|---|
| ![Confirm](docs/screenshots/confirm.png) | ![Payment](docs/screenshots/payment.png) |
| High risk: confirm + step-up before the approve is sent | A refund is shown, but decided on 1claw.co |
| ![New request](docs/screenshots/arrival.png) | ![History](docs/screenshots/history.png) |
| A new request arrives while the app is open | History, filtered to rejections |
| ![Agents](docs/screenshots/agents.png) | ![Targets](docs/screenshots/targets.png) |
| Per-agent rules and track record (read-only) | Notification targets |
| ![Link](docs/screenshots/link.png) | ![Light](docs/screenshots/light.png) |
| A reveal request opened from its link | Light theme |

*(screenshots use a fake local 1Claw server)*

## CLI

```sh
approvals-inbox list [--json]                 # what's waiting, newest first
approvals-inbox show ID [--json]              # one request in full; ID can be a prefix
approvals-inbox approve ID [--note TEXT] [--confirm-env VAR] [-y]
approvals-inbox reject ID [--note TEXT]
approvals-inbox watch [--interval 5] [--exec CMD] [--no-bell] [--json]
approvals-inbox history [--agent NAME] [--outcome approved|rejected|expired] [--json]
approvals-inbox agents                        # which agents have to ask for what
```

```
$ approvals-inbox list
ID        KIND            AGENT            RISK    EXPIRES  WHAT
79f8644c  Secret access   deploy-agent     HIGH     8m 58s  Read production/stripe/secret_key
b0cd5e1e  Payment         support-bot      med     51m 58s  Refund $49.99  [decide on 1claw.co]
0620ddaf  Binding         research-assist… low     35m 58s  Connect GitHub (read-only)
db5228fe  Gated step      data-pipeline    med     10m 58s  Run step export-warehouse

$ APPROVALS_AUTH_CONFIRM=rat_... approvals-inbox approve 79f8 --note "one read only" -y
✔ approved 79f8644c: Read production/stripe/secret_key
```

`watch` prints what's already waiting, then every new request as it arrives, rings the terminal bell and runs `--exec` for each one with `APPROVAL_ID`, `APPROVAL_KIND`, `APPROVAL_AGENT`, `APPROVAL_TITLE`, `APPROVAL_RISK` and `APPROVAL_EXPIRES_IN` in the environment:

```sh
approvals-inbox watch --exec 'notify-send "$APPROVAL_AGENT is asking" "$APPROVAL_TITLE"'
```

Approving a tier 2+ request needs the step-up in an env var (`APPROVALS_AUTH_CONFIRM` by default, or name one with `--confirm-env`); it is never taken as an argument so it doesn't land in shell history. A high-risk approve asks for confirmation on a terminal and refuses without `-y` when there isn't one. Payments and signing requests are refused with a pointer to 1claw.co.

1Claw access comes from `ONECLAW_API_KEY` (your personal `1ck_` key: approvals are answered by a human, so agent keys are refused in the app), `ONECLAW_BASE_URL`, or the key saved with "remember me" in the app.

## Try the whole flow

[`examples/agent-request.py`](examples/agent-request.py) plays the agent: it exchanges an `ocv_` key for a token, asks for approval with `POST /v1/approvals/request` and polls `GET /v1/approvals/{id}/status` until a human answers. Standard library only.

```sh
# terminal 1, the agent
ONECLAW_AGENT_KEY=ocv_... python3 examples/agent-request.py
asked for approval aa3e6e0e-... (risk tier 1), waiting...
  still pending (expires 2026-12-13T18:07:00Z)
answer: approved

# terminal 2 (or the app), you
approvals-inbox watch
approvals-inbox approve aa3e
```

## 1Claw endpoints it uses

| What | Endpoint |
|---|---|
| sign in | `POST /v1/auth/api-key-token`, `GET /v1/auth/me` (to show "decided by you") |
| the queue | `GET /v1/approvals?status=pending`, `GET /v1/approvals/{id}` |
| decide | `POST /v1/approvals/{id}/decide` with `{decision, reason}`, `X-Auth-Confirm` from tier 2 |
| history | `GET /v1/approvals` (all statuses) |
| consensus (read-only) | `GET /v1/pending-approvals`, `GET /v1/pending-approvals/{id}` |
| approval links | `GET /v1/reveal-approvals/{id}?t=`, `POST /v1/reveal-approvals/{id}/deny`, same for `/v1/delegation-approvals` |
| agents + rules | `GET /v1/agents` |
| notification targets | `GET /v1/notification-targets`, `DELETE /v1/notification-targets/{id}` |
| the example agent | `POST /v1/auth/agent-token`, `POST /v1/approvals/request`, `GET /v1/approvals/{id}/status` |

Where the spec left room and I guessed:

- The format of reveal / delegation approval links isn't documented, so the app accepts any URL with `reveal` or `delegation` in the path, a uuid after it and a `t` (or `token`) query parameter.
- The spec says tier 2+ *approvals* need the step-up. The app sends it on approve only; a reject goes without it. If the server wants a step-up the app didn't expect, it opens the step-up dialog instead of failing.
- Business actions are classified by namespace (`refund.create` counts as money) and by money-looking payload keys (`amount`, `amount_usd`, `to_address`...). That's a heuristic, on the cautious side.
- `/v1/pending-approvals` returning 403/404 (plans without consensus policies) is treated as "nothing there", not an error.

## Building

```sh
cargo build --release                        # CLI + app
cargo build --release --no-default-features  # CLI only (no GUI libs, no desktop notifications)
```

The app needs `libxkbcommon-dev libgl1-mesa-dev libwayland-dev` on Linux; desktop notifications go over D-Bus there (via [notify-rust](https://crates.io/crates/notify-rust)) and through the native APIs on Windows and macOS. Settings live in the config dir (`settings.json`, 0600). The API key is only saved with "remember me"; step-up passwords and tokens never are.

```
src/
  inbox.rs     approval kinds -> one Item, what can be decided where (unit tested)
  timing.rs    countdown, urgency, "3m ago" (tested)
  filter.rs    sorting, history filters, per-agent stats, new arrivals (tested)
  rules.rs     reading an agent's approval rules (tested)
  fetch.rs     loading the queue and history
  api.rs       1Claw client
  cli.rs       list / show / approve / reject / watch / history / agents
  app.rs ui.rs the desktop app (feature "gui")
examples/
  agent-request.py  the agent side, for trying it end to end
```

MIT licensed.
