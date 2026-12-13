#!/usr/bin/env python3
"""Play the agent side of an approval: ask a human, then wait for the answer.

    ONECLAW_AGENT_KEY=ocv_... python3 examples/agent-request.py
    ONECLAW_AGENT_KEY=ocv_... python3 examples/agent-request.py social.post "Post release notes"

Run `approvals-inbox` (or `approvals-inbox watch`) as the human in another
window and approve or reject it. Only the standard library is used.

Endpoints: POST /v1/auth/agent-token, POST /v1/approvals/request,
GET /v1/approvals/{id}/status (agent-only, returns status + expires_at).
"""
import json
import os
import sys
import time
import urllib.error
import urllib.request

BASE = os.environ.get("ONECLAW_BASE_URL", "https://api.1claw.co").rstrip("/")
KEY = os.environ.get("ONECLAW_AGENT_KEY", "")


def call(method, path, body=None, token=None):
    req = urllib.request.Request(BASE + path, method=method)
    req.add_header("Content-Type", "application/json")
    if token:
        req.add_header("Authorization", "Bearer " + token)
    data = json.dumps(body).encode() if body is not None else None
    try:
        with urllib.request.urlopen(req, data, timeout=20) as r:
            return json.loads(r.read() or b"{}")
    except urllib.error.HTTPError as e:
        sys.exit(f"{method} {path}: {e.code} {e.read().decode(errors='replace')[:200]}")


def main():
    if not KEY.startswith("ocv_"):
        sys.exit("set ONECLAW_AGENT_KEY to an agent key (ocv_...)")
    action = sys.argv[1] if len(sys.argv) > 1 else "access_request"
    title = sys.argv[2] if len(sys.argv) > 2 else "Read staging/db/password"

    token = call("POST", "/v1/auth/agent-token", {"api_key": KEY})["access_token"]

    # Control-plane requests (access_request, policy_request, binding_request)
    # or a business action named namespace.verb. The summary is what the human
    # reads; the payload is what actually happens if they say yes.
    req = {
        "action": action,
        "target_type": "secret" if action == "access_request" else "action",
        "target_id": "staging/db/password" if action == "access_request" else action,
        "summary": {"title": title, "body": "Sent by examples/agent-request.py"},
        "payload": {"path": "staging/db/password", "reads": 1} if action == "access_request" else {},
        "reason": "Trying out the approval flow end to end",
        "declared_risk_tier": 1,
    }
    a = call("POST", "/v1/approvals/request", req, token)
    print(f"asked for approval {a['id']} (risk tier {a.get('risk_tier')}), waiting...")

    while True:
        s = call("GET", f"/v1/approvals/{a['id']}/status", token=token)
        if s["status"] != "pending":
            print("answer:", s["status"])
            return 0 if s["status"] == "approved" else 1
        left = ""
        if s.get("expires_at"):
            left = f" (expires {s['expires_at']})"
        print(f"  still pending{left}")
        time.sleep(3)


if __name__ == "__main__":
    sys.exit(main())
