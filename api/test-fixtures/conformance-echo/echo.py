#!/usr/bin/env python3
"""Single multiplex call; report only names, even on isolation failure."""
import json
import os
import sys

call = json.loads(sys.stdin.readline())
request = call["request"]["input"]
assert request["handler"] == "echo"
canaries = ("FLOWBASE_CANARY_SECRET", "DATABASE_URL", "API_PROVIDER_SECRET_MASTER_KEY")
result = {
    "message": request["input_payload"]["message"],
    "present": [key for key in canaries if key in os.environ],
}


def send(kind, **fields):
    print(json.dumps({
        "protocol": "stdio_json_multiplex_v1", "kind": kind,
        "call_id": call["call_id"], **fields,
    }), flush=True)


if result["message"] == "hold-until-cancel":
    send("event", event=result, await_ack=True, event_id="1")
    for line in sys.stdin:
        frame = json.loads(line)
        if frame["kind"] == "cancel":
            assert frame["call_id"] == call["call_id"]
            send("cancelled")
            break
else:
    send("response", response={"ok": True, "result": result})
sys.stdin.read()
