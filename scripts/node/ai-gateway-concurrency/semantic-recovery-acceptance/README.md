# Semantic Responses recovery

The blocking workflow check uses its existing official OpenAI installation and
dedicated applications pointing to a loopback WebSocket upstream. Each case
selects an isolated provider instance through the fixture's main model routing
policy so retry token consumption cannot leak between cases.
The standalone command reuses the local native recovery fixture, including its
temporary owner session and isolated database in docker-db-1.

```sh
NRA_API_BINARY="$PWD/api/target/debug/api-server" \
NRA_PLUGIN_PACKAGE="$PWD/api/plugins/packages/openai/openai@0.7.1.1flowbasepkg" \
node scripts/node/ai-gateway-concurrency/semantic-recovery-acceptance/run.cjs
```

Standalone evidence goes to `tmp/test-governance/semantic-recovery/semantic-recovery.json`
by default. Set `NRA_ARTIFACT_DIR` to separate runs. Workflow evidence goes to
`tmp/test-governance/ai-gateway-concurrency/semantic-recovery.json`.

Each row starts with one successful WS tool call. The mock closes the second
physical request with 1011 (proxy failure) or 1008 (lost continuation).
`stale_ws` and `stale_sse` require a new client create with automatic retries
disabled; `stale_auto` allows a node retry. `stale_committed` must preserve
visible output and never issue another send. These cases require a provider
with semantic cursor-loss recovery (OpenAI 0.7.1 or later).

WS and SSE continuations use both explicit cursor
and full history inputs. The provider must see a semantic tool delta with a
cursor, then an ordered cursorless rebuild. The developer case must instead
use complete history on both sends. A duplicate SSE delivery must reuse the
successful answer, and an altered result must conflict without another send.
The committed-output case releases the fault only on client observation of
the first delta and requires failure without a third send, even on redelivery.

`client_ws` and `client_sse` explicitly disable automatic retries (with a
nonzero configured count); `client_full` enables retries with a count of zero.
All three require a failed client terminal and exactly one upstream continuation
before the next client create. Only that create may send the cursorless history
with the accepted tool result. A duplicate must reuse its answer across WS/SSE.
`client_parallel` flushes a concurrent duplicate during that send, while
`client_committed` disconnects the reissue after a visible delta and requires
that another client create retain the failure instead of sending again.

Three additional cases cover a second tool using the recovered provider cursor,
a full new user turn without the intervening answer, and a concurrent SSE
submission flushed while recovery is pending. The last case requires the
same successful response ID and answer without another provider send. This
barrier observes the client write and does not measure server admission time.

`client_twice` also disables automatic retries. A second client create fails
before commit; only a third client create may send the same cursorless history
again. `double_close` interrupts both the cursor and the automatic rebuild.
An altered tool result must conflict; a new SSE create can recover and a WS
duplicate reuses its answer. Standalone validation restarts its owned API
before this step. The shared workflow gate keeps its fixture running.

`exhausted` additionally fails the SSE reissue and verifies that only another
client create can proceed. Both repeated-failure cases require one send per
client create after the failure, with no extra send after success. All physical
counts include the initial tool seed.
