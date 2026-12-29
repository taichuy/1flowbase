# Native recovery acceptance

Run in the centralized QA batch against the frozen candidate API and the installed OpenAI package.

```bash
NRA_API_BINARY=/absolute/candidate/api-server \
NRA_PLUGIN_PACKAGE=/absolute/openai@0.2.86.1flowbasepkg \
NRA_ARTIFACT_DIR=/absolute/tmp/test-governance/native-recovery-fix-20261002/mock \
node scripts/node/ai-gateway-concurrency/native-recovery-acceptance/run.cjs
```

Uses an isolated database and random loopback listener. It never executes generated tools. The actual gateway and plugin must process a healthy custom-tool seed, lifecycle-only disconnect and rebuild, then 58 partial tool deltas followed by premature close. That stream must fail without a completed/tool-commit event. Reusing the consumed cursor must fail before provider dispatch. A new cursor-free create with the original input, completed custom tool and matching result must succeed. Under the current client-owned NativeOpaque contract this must create zero AgentFlow callback resume attempts. Logs retain model gpt-6-luna/max and actual binary hashes. All owned sessions/processes/databases/sockets are disposed in finally.

The original pre-fix negative is retained in the gateway main worktree at tmp/test-governance/native-recovery-409-20261002/reproduction. Long-task acceptance reuses responses-long-session-acceptance with RLS_MIN_SPAN_MS=3600000, RLS_SUBAGENT_MODEL=gpt-6.1-sol and RLS_ORDERED_STEER=true; compaction is assessed by successful protocol completion and continuation, without grading exact remembered strings.

## Client HTTP recovery after a WebSocket close

```bash
NRA_API_BINARY=/absolute/candidate/api-server \
NRA_PLUGIN_PACKAGE=/absolute/openai@0.2.86.1flowbasepkg \
NRA_WEB_REPO=/absolute/repository-with-installed-web-dependencies \
NRA_ARTIFACT_DIR=/absolute/tmp/test-governance/responses-1008/http-recovery \
node scripts/node/ai-gateway-concurrency/native-recovery-acceptance/http-recovery.cjs
```

This task-owned gateway uses inherited node transport and a WebSocket-default provider. The mock closes WebSocket requests with code 1008 before output and completes HTTP Responses through SSE. The provider must report a retryable physical interruption with no semantic commit. For this host-authorized, cursor-free NativeOpaque request, AI Native may repeat exactly the frozen request once before semantic output. Both attempts must be charged and yield only one failed terminal. The client owns the subsequent HTTP fallback. The client's full-input HTTP retry must complete once, both with an absent cursor and with `previous_response_id: null`. Assertions inspect the actual durable recovery receipt and compare actual upstream model, reasoning, tools, input and other native fields. The fixture checks the original peer reason separately from the typed failure classification and cleans its own API, database, session and sockets. Existing `run.cjs` explicitly forces WebSocket so its HTTP-carried callback recovery remains a separate contract.

## Active callback lease after client disconnect

`active-lease.cjs` runs an isolated real gateway and PostgreSQL database with a controlled WebSocket upstream. It accepts one tool result, keeps that original inference active, ages only its admission receipt past five minutes, disconnects the client WebSocket, and resubmits the identical request over HTTP/SSE. The assertion requires HTTP 200 and one completion from the original execution, exactly two upstream calls (seed plus continuation), and one durable callback attempt/claim. It fails with the original `callback_resume_already_admitted` regression. Only the disposable fixture database is modified; the supplied application and 7600 are never used.

```bash
NRA_API_BINARY=/absolute/path/to/frozen/api-server \
NRA_PLUGIN_PACKAGE=/absolute/path/to/openai.1flowbasepkg \
NRA_WEB_REPO=/absolute/path/to/repository-with-installed-ws \
NRA_ARTIFACT_DIR=/absolute/path/to/evidence \
node scripts/node/ai-gateway-concurrency/native-recovery-acceptance/active-lease.cjs
```

Receipt age injection makes this a deterministic state regression, not elapsed-time evidence. Use the separate `responses-long-session-acceptance` runner with `RLS_MIN_SPAN_MS=3600000` and an explicitly selected gateway to verify a real hour of continuous tool-backed conversation.
