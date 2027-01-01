#!/usr/bin/env python3
"""Controlled verifier transport; no live GitHub/network dependency.

The response barrier sits after the provider result has been computed, before it
is delivered to Host. It models the last egress response having completed while
an admitted worker still holds an old result, which a final Host grant check must reject.
"""
import json
import pathlib
import secrets
import re
import tempfile
import sys
import time
import urllib.parse

# Leave the existing bound identity and barrier cases unchanged. Each sign-up
# code represents a distinct, previously unbound provider identity.
SIGNUP_IDENTITIES = {
    "invitation_signup": ("46", "invited-oauth@example.com"),
    "new_external_identity": ("43", "new-external@example.com"),
    "personal_workspace_signup": ("44", "personal-oauth@example.com"),
    "default_workspace_signup": ("45", "default-oauth@example.com"),
}

for line in sys.stdin:
    envelope = json.loads(line)
    if envelope.get("kind") != "call":
        continue
    call_id = envelope["call_id"]
    assert call_id.isdecimal() and str(int(call_id)) == call_id and int(call_id) > 0
    payload = envelope["request"]["input"]["input_payload"]
    action = payload["action"]
    query = payload["query"]
    cookie_name = "flowbase_ext_auth_fixture_" + payload["login_entry_id"]
    assert all(name.startswith("flowbase_ext_auth_") for name in payload["cookies"])
    if action == "start":
        state = secrets.token_urlsafe(32)
        cookie = {"name": cookie_name, "value": state + "." + query.get("intent_ticket", "") + "." + urllib.parse.quote(query.get("invitation_token", ""), safe="")}
        result = {"type": "redirect", "location": "https://provider.example/authorize?state=" + state,
                  "set_cookies": [cookie]}
    elif action == "callback":
        state, ticket, invite = payload["cookies"][cookie_name].split(".", 2)
        assert state == query["state"]
        code = query["code"]
        subject, email = SIGNUP_IDENTITIES.get(code, ("42", "external-fixture@example.com"))
        claim = {"subject_type": "provider-user-id", "subject_value": subject,
                 "issuer": "https://provider.example", "profile": {"email": email, "email_verified": True},
                 "registration_eligible": code in SIGNUP_IDENTITIES}
        if invite:
            claim["invitation_token"] = urllib.parse.unquote(invite)
        if ticket:
            claim["intent_ticket"] = ticket
        if code.startswith("pause_after_response:"):
            path = pathlib.Path(code.split(":", 1)[1])
            # WorkerTemp lives one level below the host fixture's temporary root.
            worker_temp = pathlib.Path(tempfile.gettempdir())
            assert path.parent == worker_temp.parent and re.fullmatch(r"external-auth-response-[a-f0-9-]{36}", path.name)
            path.with_suffix(".started").write_text("response-computed")
            deadline = time.monotonic() + 20
            while not path.with_suffix(".release").exists():
                if time.monotonic() >= deadline:
                    raise RuntimeError("fixture response barrier timed out")
                time.sleep(0.005)
        print(json.dumps({"protocol": envelope["protocol"], "kind": "callback", "service": "authentication_exchange_v1",
                          "call_id": call_id, "callback_id": "1", "request": claim}), flush=True)
        reply = json.loads(next(sys.stdin))
        assert reply["kind"] == "callback_result" and reply["callback_id"] == "1"
        exchange = reply["response"]
        decision = exchange.get("result") or exchange["error"]
        assert "session_id" not in decision
        if code == "accepted" and "result" in exchange:
            print(json.dumps({"protocol": envelope["protocol"], "kind": "callback", "service": "authentication_exchange_v1",
                              "call_id": call_id, "callback_id": "2", "request": claim}), flush=True)
            assert "error" in json.loads(next(sys.stdin))["response"]
        result = {"type": "redirect", "location": decision["redirect_path"],
                  "set_cookies": [{"name": cookie_name, "value": "", "max_age_seconds": 0}]}
    else:
        result = {"type": "json", "status": 200, "body": payload}
    print(json.dumps({"protocol": "stdio_json_multiplex_v1", "kind": "response", "call_id": call_id,
                      "response": {"ok": True, "result": result}}), flush=True)
