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
