# Semantic Responses recovery

The blocking workflow check uses its existing official OpenAI installation and
dedicated applications pointing to a loopback WebSocket upstream. Each case
selects an isolated provider instance through the fixture's main model routing
policy so retry token consumption cannot leak between cases.
The standalone command reuses the local native recovery fixture, including its
temporary owner session and isolated database in docker-db-1.

```sh
NRA_API_BINARY="$PWD/api/target/debug/api-server" \
NRA_PLUGIN_PACKAGE="$PWD/api/plugins/packages/openai/openai@0.2.86.1flowbasepkg" \
node scripts/node/ai-gateway-concurrency/semantic-recovery-acceptance/run.cjs
```

Standalone evidence goes to `tmp/test-governance/semantic-recovery/semantic-recovery.json`
by default. Set `NRA_ARTIFACT_DIR` to separate runs. Workflow evidence goes to
`tmp/test-governance/ai-gateway-concurrency/semantic-recovery.json`.

Each row starts with one successful WS tool call. The mock closes the second
physical request with 1011. WS and SSE continuations use both explicit cursor
and full history inputs. The provider must see a semantic tool delta with a
cursor, then an ordered cursorless rebuild. The developer case must instead
use complete history on both sends. A duplicate SSE delivery must reuse the
successful answer, and an altered result must conflict without another send.
The committed-output case releases the fault only on client observation of
the first delta and requires failure without a third send.

Three additional cases cover a second tool using the recovered provider cursor,
a full new user turn without the intervening answer, and a concurrent SSE
submission flushed while recovery is pending. The last case requires the
same successful response ID and answer without another provider send. This
barrier observes the client write and does not measure server admission time.

The double-close case interrupts both the cursor and the first complete retry.
Only this fixture opts into two node retries. The seed is separate; the
continuation has three sends: cursor, automatic rebuild and one idempotent
successor. Even an exhausted successor may not send a fourth time.
A changed tool result must fail before any new upstream send. The same receipt
can then recover once through SSE, and WS redelivery must return the same answer.
The standalone run restarts its own API process before recovery. The shared
workflow gate keeps its fixture running. The exhaustion case forces the same
failure until the total attempt budget is spent and checks that a duplicate
cannot open another successor. Physical counts include the initial tool seed.
