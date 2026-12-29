# Seven-provider conversion gate

Run `node scripts/node/ai-gateway-concurrency/provider-matrix/run.cjs` with a built
`api/target/debug/api-server` (or `NRA_API_BINARY`), the seven Linux packages in
`api/plugins/packages/<code>/<code>@<version>.1flowbasepkg` (versions in
`matrix.cjs`) and the existing local PostgreSQL fixture (`docker-db-1`, 35432).
`MATRIX_<CODE>` overrides an archive path (uppercase, `-` becomes `_`). The
expected plugin IDs are checked against actual provider logs, not the filenames.
No upstream credentials are used. Only trusted packages may be executed.

The gateway, DB role, database, application keys and loopback upstream belong to
the run. A synthetic OAuth exchange exercises the Codex package. Every cycle
runs the following serially, with one active inference at a time:

* Messages, Chat Completions, Responses SSE and Responses WebSocket for each
  provider; Bailian uses Chat, Gemini uses streamGenerateContent.
* A seed, a continuation and a fresh full-context tool replay per cell. The
  continuation uses the **public** response ID. The wire oracle requires a
  provider cursor and delta on native Responses, but a complete ordered
  transcript on mapped providers. OpenAI and ChatGPT Codex must negotiate
  WebSocket upstream for the WS cells. Tool calls are fixtures, never executed.
  Responses replay to Responses and Chat providers also checks that a mid-turn
  instruction occurs once at its original position after the tool receipt, with
  the target protocol's instruction role.
* Verify exactly one request, stream content and terminal, then reconcile the
  actual app, provider instance, version, model, counts and retry status in PG.

`GATE_DURATION_SECONDS=1` runs a smoke cycle. The default 1800 seconds excludes
startup and cleanup and finishes the current cycle. The only passing outcome is
exit 0 and `pass: true` in `summary.json` under `NRA_ARTIFACT_DIR` (default
`tmp/test-governance/provider-matrix`). Interrupts and cleanup failures fail the
gate. This gate checks conversion, not real accounts or full-window throughput.
Use `../native-recovery-acceptance/` separately for transport faults and
`../client-conversion-acceptance/` for Claude deferred tools and blocking retries.
