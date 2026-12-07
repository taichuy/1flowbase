//! Explicit operator command. Print receipts, never retained bodies or credentials.
use anyhow::{anyhow, ensure, Context, Result};
use std::{cell::Cell, time::Duration};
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
    let mut runs = Vec::new();
    let (mut all, mut reclaim, mut migrate) = (false, false, false);
    let mut show_progress = false;
    let mut application = None;
    let mut batch = 256;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--flow-run"=>runs.push(arguments.next().context("missing run ID")?.parse::<Uuid>()?),
            "--application-id"=>{ensure!(application.is_none(),"duplicate application selector");application=Some(arguments.next().context("missing application ID")?.parse::<Uuid>()?);},
            "--batch-size"=>batch=arguments.next().context("missing batch size")?.parse::<i64>()?,
            "--migrate"=>migrate=true,
            "--progress"=>show_progress=true,
            "--all-terminal"=>all=true,
            "--reclaim-unreferenced-contents"=>reclaim=true,
            _=>return Err(anyhow!("usage: compact_runtime_storage [--migrate] [--progress] [--batch-size N] (--flow-run UUID ... | --all-terminal | --application-id UUID) [--reclaim-unreferenced-contents]")),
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
