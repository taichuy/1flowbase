# Retained runtime maintenance

From `api/`, run `cargo run -p storage-durable-postgres --features storage-maintenance --example compact_runtime_storage -- <selector>`
with an explicit `API_DATABASE_URL`. Select exactly
one of repeated `--flow-run UUID`, `--application-id UUID`, or `--all-terminal`.
`--migrate` applies formal migrations first; `--batch-size N` must be positive.

The scanning selectors page by run UUID. Each modifying transaction rechecks the
terminal status and unexpired processing leases under the run lock. An explicit
allowlist can still migrate legacy immutable events and wire parts on a live run;
it cannot reclaim that run's recovery state. Original values and wire anchors
survive successful repacks. On PostgreSQL deadlock (`40P01`), maintenance
retries the same run up to five times with backoff; a persistent deadlock or
any other failure stops the command. A failed batch rolls back; rerun the same selector.
No durable cursor or run list is needed: previously converted rows are skipped.
`requested_runs` measures inventory, **not work**. All other receipt fields count
changes. New work arriving during a scan may require another invocation.
`--progress` prints cumulative counts to stderr every five seconds and at the end
of the scan, without a separate total-count query. Counts update after a run
finishes, so they can stay unchanged during a large run. The final JSON receipt
remains on stdout.

`--reclaim-unreferenced-contents` is a separate, optional application/global
pass. It checks observation ownership and every durable reference owner, then
locks the same canonical hashes as writers and checks again before deletion.
It does not treat a standalone generic canonical object as disposable.

The mover uses normal archive sealing (which can choose a one-hop dictionary).
It does not forcibly re-encode already sealed standalone v2 blocks. No VACUUM
runs from the CLI. `VACUUM FULL` is a separate, blocking operator decision.

## Interpreting the 20-turn benchmark

The isolated fixture checks flow, node, callback, trace, conversation, trajectory
section and wire reads. It measures heap, index and TOAST bytes with
`pg_total_relation_size`, subtracting each arm's own initialized footprint.
All visible rows are copied to matching rollback-only relations to exclude old
MVCC versions. The test reports two controls: unshared raw JSONB (external TOAST,
no attribute compression) plus standalone zstd wire blocks, and the same workload
with ordinary PostgreSQL TOAST compression. The 80% gate is against the former.
The turn-2/turn-20 marginal check is a measured finite workload, not a proof of
asymptotic growth or a database-wide space-saving guarantee.

## Online writes and independent sealing

Do **not** roll out the writer without scheduling the independent drain. The
API no longer spawns a sealing task for each completed capture. Hot and sealed
parts are both readable and retain their original ACK, frame and retry IDs,
but staging rows can grow if the drain is absent or underprovisioned. The
regular drain does not rewrite v0 historical SQL sources or run retention.

The v5 streaming encoder's 32 KiB history governs only the distance for
matching repeated bytes. It does not constrain frame, batch, or conversation
size. The encoder consumes every frame in full and drains output until done;
original lengths, directory boundaries and CAD1 checksums are verified on read.

1. Build the worker from `api/` with `cargo build --locked --release -p
   storage-durable-postgres --features storage-maintenance --example
   compact_runtime_storage`. Install the produced example separately from the
   API. Apply the formal migrations in a change window (DDL/index locks still
   apply). Retain the new SQL readers for both canonical sidecar formats.
2. Upgrade every API, archive reader, backup user and maintenance worker before
   compacting trace payloads. In a mixed deployment set
   `FLOWBASE_CLIENT_ARCHIVE_INLINE_VERSION=1` on new writers **before startup**.
   The setting is read once. After all readers support v5, unset it for new
   processes (or use `5`). A rollback to `1` changes only future writes. Never
   remove v5 readers while such parts remain, or revert the SQL readers after
   compact metadata has been written. Validate `client_archive_codec_columns`
   and `trace_page_shape` separately after migration commit.
3. Supply a protected `API_DATABASE_URL` to the separate process. Test the
   selector with `compact_runtime_storage --archive-backlog --application-id
   UUID`, then schedule `--drain-archives` with the same selector. Use
   `--all-terminal` only for a database-wide worker. Each pass processes one
   capture at a time; `--batch-size` controls discovery, not client intake.
   Partial work is resumed from committed rows. Late/lower-key appends and
   leases expiring during a scan are rediscovered next pass.
4. For a systemd user timer, review the adjacent `.service` and `.timer`
   examples. They assume the binary under `~/.local/bin`, a private mode-0600
   `~/.config/1flowbase/archive-drain.env` and an **explicitly approved** global
   selector. Install the reviewed units in `~/.config/systemd/user` and enable
   the timer only on the maintenance host. Tune scheduling and cgroup budget
   to local headroom. CPU/IO weights do not throttle the database server.
   Stop admission on API/DB latency, WAL, replication lag or free-space
   pressure: create `~/.config/1flowbase/archive-drain.pause` to pause between
   captures, remove it to resume. Monitor exit status, `pending_captures`,
   `staged_wire_bytes` (inline bodies only), and `oldest_finished_seconds`
   (from run completion, not queue arrival). Pending does not include live or
   leased work. Persistent backlog growth means the worker is not keeping up.

## Optional historical passes

Use exactly one of the following with explicit `--flow-run UUID` selectors,
after backup and verification on an isolated copy. Do not combine isolated
modes with `--migrate`, `--progress` or reclamation. A run without an eligible
terminal owner, or with an active resume lease, is skipped. A zero change
receipt is not proof of a complete historical rollout.

- `--repack-blocks` tries v2 → v3 one-hop reuse in the same scope, application
  and conversation. Seeds are independent, not a reference chain. The pass
  validates originals before replacing bytes and skips poor candidates.
- `--merkle-metadata` recodes eligible canonical interiors reachable from the
  run. Shared rows keep their IDs, hashes, edges and ordered JSON semantics;
  this one-way representation change can also benefit their other owners.
- `--trace-pages` groups only small inline trace payloads from the same run.
  Canonical/exceptional sidecars and source references stay in place. A read
  decodes at most one page. Privacy and projection writes first restore pages
  transactionally. This mode is not a generic event or recovery-log mover.

Selective restore keeps the stored representation if an immutable canonical
row is exactly equivalent across v1 and compact encodings. Back up entire
trace pages with their nodes and run: incomplete or cross-owner replacements
are rejected. Pre-page backups remain readable without the three page fields.

Allow for temporary old/new tuple versions and WAL. A smaller live dataset
need not shrink allocated files immediately. No scheduled pass runs VACUUM,
changes retention, migrates the schema, or stores history in a hot cache.
