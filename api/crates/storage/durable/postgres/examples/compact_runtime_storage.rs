//! Explicit operator command. Print receipts, never retained bodies or credentials.
use anyhow::{anyhow, ensure, Context, Result};
use storage_durable_postgres::{connect, run_migrations, PgControlPlaneStore};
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
    let mut application = None;
    let mut batch = 256;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--flow-run"=>runs.push(arguments.next().context("missing run ID")?.parse::<Uuid>()?),
            "--application-id"=>{ensure!(application.is_none(),"duplicate application selector");application=Some(arguments.next().context("missing application ID")?.parse::<Uuid>()?);},
            "--batch-size"=>batch=arguments.next().context("missing batch size")?.parse::<i64>()?,
            "--migrate"=>migrate=true,
            "--all-terminal"=>all=true,
            "--reclaim-unreferenced-contents"=>reclaim=true,
            _=>return Err(anyhow!("usage: compact_runtime_storage [--migrate] [--batch-size N] (--flow-run UUID ... | --all-terminal | --application-id UUID) [--reclaim-unreferenced-contents]")),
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
    let mut receipt = if runs.is_empty() {
        store
            .compact_terminal_runtime_storage(application, batch)
            .await
    } else {
        store.compact_retained_runtime_storage(&runs, batch).await
    }
    .map_err(|e| safe_failure("compaction", e))?;
    if reclaim {
        receipt.orphan_contents_removed = store
            .reclaim_unreferenced_runtime_contents(application, batch)
            .await
            .map_err(|e| safe_failure("orphan reclamation", e))?;
    }
    println!("{}", serde_json::to_string(&receipt)?);
    Ok(())
}
