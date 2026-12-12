//! Explicit operator command. Print receipts, never retained bodies or credentials.
use anyhow::{anyhow, ensure, Context, Result};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    time::Duration,
};
use storage_durable_postgres::{
    connect, run_migrations, PgControlPlaneStore, RuntimeStorageCompactionReceipt,
};
use uuid::Uuid;

// Database details can contain constraint tuples with original customer data.
// Emit the phase and a diagnostic fingerprint without exporting those tuples.
fn safe_failure(phase: &str, error: anyhow::Error) -> anyhow::Error {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(format!("{error:#}").as_bytes());
    anyhow!(
        "{phase} failed (sha256:{:x}); rerun to resume from committed rows",
        base16ct::HexDisplay(&hash)
    )
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut mode = None;
    let mut pause_file = None;
    let mut runs = Vec::new();
    let (mut all, mut reclaim, mut migrate) = (false, false, false);
    let mut show_progress = false;
    let mut application = None;
    let mut batch = 256;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--flow-run" => runs.push(arguments.next().context("missing run ID")?.parse::<Uuid>()?),
            "--application-id" => {
                ensure!(application.is_none(), "duplicate application selector");
                application = Some(arguments.next().context("missing application ID")?.parse::<Uuid>()?);
            }
            "--batch-size" => batch = arguments.next().context("missing batch size")?.parse::<i64>()?,
            "--migrate" => migrate = true,
            "--progress" => show_progress = true,
            "--pause-file" => {
                ensure!(pause_file.is_none(), "duplicate pause file");
                pause_file = Some(PathBuf::from(arguments.next().context("missing pause file path")?));
            }
            "--drain-archives" | "--archive-backlog" | "--trace-pages" | "--merkle-metadata" | "--repack-blocks" => {
                ensure!(mode.replace(argument).is_none(), "choose one isolated maintenance mode");
            }
            "--all-terminal" => all = true,
            "--reclaim-unreferenced-contents" => reclaim = true,
            _ => return Err(anyhow!(concat!(
                "usage: compact_runtime_storage [--batch-size N] (--flow-run UUID ... | --all-terminal | --application-id UUID) ",
                "[--drain-archives [--pause-file PATH] | --archive-backlog | --trace-pages | --merkle-metadata | --repack-blocks | ",
                "[--migrate] [--progress] [--reclaim-unreferenced-contents]]"
            ))),
        }
    }
    ensure!(batch > 0, "batch size must be positive");
    ensure!(
        usize::from(all) + usize::from(application.is_some()) + usize::from(!runs.is_empty()) == 1,
        "choose exactly one run selector"
    );
    ensure!(
        !reclaim || runs.is_empty(),
        "orphan contents have no run owner: select an application or all terminal runs"
    );
    ensure!(
        pause_file.is_none() || mode.as_deref() == Some("--drain-archives"),
        "pause file requires --drain-archives"
    );
    if let Some(mode) = mode.as_deref() {
        ensure!(
            !migrate && !reclaim && !show_progress,
            "isolated modes cannot be combined with migration, reclaim or progress"
        );
        ensure!(matches!(mode,"--drain-archives"|"--archive-backlog")==runs.is_empty(),
            "drain/backlog require --all-terminal or --application-id; historical modes require --flow-run");
    }
    let url = std::env::var("API_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .context("database environment is required")?;
    let pool = connect(&url)
        .await
        .map_err(|_| anyhow!("database connection failed"))?;
    if migrate {
        run_migrations(&pool)
            .await
            .map_err(|e| safe_failure("migration", e))?;
    }
    let store = PgControlPlaneStore::new(pool);
    if let Some(mode) = mode.as_deref() {
        let receipt = isolated_mode(
            &store,
            mode,
            application,
            &runs,
            batch,
            pause_file.as_deref(),
        )
        .await
        .map_err(|e| safe_failure(mode, e))?;
        println!("{receipt}");
        return Ok(());
    }
    let counts = Cell::new((0, 0, 0, 0));
    let update = |receipt: &RuntimeStorageCompactionReceipt| {
        counts.set((
            receipt.requested_runs,
            receipt.merkle_fields,
            receipt.compact_directory_records,
            receipt.raw_archive_parts_sealed,
        ));
    };
    let report = || {
        let (runs, fields, directories, sealed) = counts.get();
        eprintln!(
            "[进度] 已检查运行 {runs} 条；转换 JSON 字段 {fields} 个；打包轨迹目录 {directories} 条；封存归档片段 {sealed} 个"
        );
    };
    let compact = async {
        if runs.is_empty() {
            store
                .compact_terminal_runtime_storage_with_progress(application, batch, update)
                .await
        } else {
            store
                .compact_retained_runtime_storage_with_progress(&runs, batch, update)
                .await
        }
    };
    let result = if show_progress {
        eprintln!("[进度] 开始扫描并压缩运行记录，每 5 秒更新一次。");
        let period = Duration::from_secs(5);
        let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        tokio::pin!(compact);
        loop {
            tokio::select! {
                biased;
                result = &mut compact => break result,
                _ = ticker.tick() => report(),
            }
        }
    } else {
        compact.await
    };
    let mut receipt = result.map_err(|e| safe_failure("compaction", e))?;
    if show_progress {
        report();
    }
    if reclaim {
        if show_progress {
            eprintln!("[进度] 开始回收无引用内容。");
        }
        receipt.orphan_contents_removed = store
            .reclaim_unreferenced_runtime_contents(application, batch)
            .await
            .map_err(|e| safe_failure("orphan reclamation", e))?;
    }
    println!("{}", serde_json::to_string(&receipt)?);
    Ok(())
}

// Separate one-shot operator modes. Admission and resource isolation belong
// to the operator, not an unbounded task per live request on the API server.
async fn isolated_mode(
    store: &PgControlPlaneStore,
    mode: &str,
    application: Option<Uuid>,
    runs: &[Uuid],
    batch: i64,
    pause_file: Option<&Path>,
) -> Result<serde_json::Value> {
    if matches!(mode, "--drain-archives" | "--archive-backlog") {
        let (mut visited, mut retired, mut after) = (0u64, 0u64, None);
        let paused = || pause_file.map_or(Ok(false), Path::try_exists);
        let mut first_failure = None;
        if mode == "--drain-archives" {
            'scan: while !paused()? {
                let work = store
                    .pending_client_archives(application, after, batch)
                    .await?;
                if work.is_empty() {
                    break;
                }
                for (run, request) in work {
                    if paused()? {
                        break 'scan;
                    }
                    // A damaged capture must remain visible for retry, but not
                    // starve every later request on each scheduled pass.
                    match store.drain_client_archive(run, request).await {
                        Ok(count) => retired += count,
                        Err(error) => {
                            first_failure.get_or_insert(error);
                        }
                    }
                    visited += 1;
                    after = Some((run, request));
                }
            }
        }
        if let Some(error) = first_failure {
            return Err(error);
        }
        let (pending, bytes, age) = store.client_archive_backlog(application).await?;
        return Ok(
            serde_json::json!({"visited_captures":visited,"retired_parts":retired,"paused":paused()?,
            "pending_captures":pending,"staged_wire_bytes":bytes,"oldest_finished_seconds":age}),
        );
    }
    let mut changed = 0;
    for &run in runs {
        changed += match mode {
            "--repack-blocks" => store.repack_idle_archive_blocks(run).await?,
            "--trace-pages" => store.compact_idle_trace_pages(run).await?,
            "--merkle-metadata" => store.compact_idle_merkle_metadata(run, batch).await?,
            _ => return Err(anyhow!("unsupported maintenance mode")),
        };
    }
    Ok(serde_json::json!({"mode":mode,"requested_runs":runs.len(),"changed_rows":changed}))
}
