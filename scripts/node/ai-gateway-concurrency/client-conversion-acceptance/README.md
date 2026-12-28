# Owned DeepSeek conversion gate

Root/QA only, from the assembled checkout with the existing owned-gateway DB fixture
(`docker-db-1`, loopback 35432), a built API binary and a trusted local package:

```sh
NRA_API_BINARY="$PWD/api/target/debug/api-server" \
NRA_PLUGIN_PACKAGE=/home/taichuy/git/1flowbase/api/plugins/packages/deepseek/deepseek@0.1.39.1flowbasepkg \
  node scripts/node/ai-gateway-concurrency/client-conversion-acceptance/run.cjs
```

`GATE_DURATION_SECONDS` defaults to 1800 after startup; use `1` for a short smoke
(at least one full cycle). `DEEPSEEK_MODEL` defaults to `deepseek-v4.1-flash-1214`;
select a compatible installed model if needed. The public alias stays `deepseek-4.1f`.
No external credentials or upstream URL are needed.

Six serial requests per cycle go through the published gateway and installed plugin.
The fixture checks the actual Chat wire payload at a private loopback listener and a
unique streamed reply on Messages, Chat and Responses (SSE and WS). Tool continuity
uses complete inline call/result history, not a stored response ID. SIGINT/SIGTERM
stop between turns. Any failed turn, unmatched request, interruption or cleanup
failure exits nonzero. Each run prints its `summary.json` path under `NRA_ARTIFACT_DIR`
(default `tmp/test-governance/client-conversion`); inspect per-case counts, first
failure stage and owned service logs there. Unit tests use no sockets or database.
