use control_plane::ports::BillingRepository;
use storage_durable_postgres::MainDurableStore;
use time::OffsetDateTime;

async fn run(store: MainDurableStore) {
    let mut recovery_tick = tokio::time::interval(std::time::Duration::from_secs(30));
    loop {
        tokio::select! {
            _=recovery_tick.tick()=>{
                match store.recover_expired_credit_reservations(OffsetDateTime::now_utc(),50).await{
                    Ok(count) if count>0=>tracing::info!(recovered=count,"expired credit reservations recovered"),
                    Ok(_)=>{},
                    Err(error)=>tracing::warn!(error=%error,"expired credit reservation recovery failed"),
                }
            }
        }
    }
}

pub fn spawn_billing_worker(store: MainDurableStore) {
    tokio::spawn(run(store));
}
