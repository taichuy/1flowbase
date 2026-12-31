# Owned DeepSeek conversion gate

Root/QA only, from the assembled checkout with the existing owned-gateway DB fixture
(`docker-db-1`, loopback 35432), a built API binary and a trusted local package:

```sh
NRA_API_BINARY="$PWD/api/target/debug/api-server" \
NRA_PLUGIN_PACKAGE="$PWD/api/plugins/packages/deepseek/deepseek@0.1.40.1flowbasepkg" \
  node scripts/node/ai-gateway-concurrency/client-conversion-acceptance/run.cjs
```

`GATE_DURATION_SECONDS` defaults to 1800 after startup; use `1` for a short smoke
(at least one full cycle). `DEEPSEEK_MODEL` defaults to `deepseek-v4.1-flash-1214`;
select a compatible installed model if needed. The public alias stays `deepseek-4.1f`.
No external credentials or upstream URL are needed.

Thirteen serial requests per cycle go through the published gateway and installed plugin.
The fixture checks the actual Chat wire payload at a private loopback listener and a
unique reply on Messages (SSE and blocking JSON retry), Chat and Responses (SSE and WS). Tool continuity
uses complete inline call/result history with separate delivery IDs. A second pair
uses the actual previous response ID and a shared session, verifying the exact ordered
transcript on the provider wire without injecting the missing history from the client. SIGINT/SIGTERM
stop between turns. Two further pairs start a real tool round against the fixture and
return its call ID with a developer update. SSE uses a public predecessor and delta.
WebSocket replays the actual returned output. Both require the instruction directly
after the correlated tool result on the Chat wire, exactly once. Two more pairs
end in a tool result whose opaque upstream ID resembles a legacy `calltask_`
marker. Both cursor and full-history replay must retain the entire ID on the
assistant call and its single result. Any failed turn, unmatched request, interruption or cleanup
failure exits nonzero. Each run prints its `summary.json` path under `NRA_ARTIFACT_DIR`
(default `tmp/test-governance/client-conversion`); inspect per-case counts, first
failure stage and owned service logs there. Unit tests use no sockets or database.
