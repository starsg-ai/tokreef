use crate::{observability, state::AppState, tz};
use std::{sync::Arc, time::Duration};
pub(super) fn spawn_background_tasks(state: Arc<AppState>) {
    // Only renew live requests, never all records belonging to this process.
    let receipts = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut renew = true;
        loop {
            tick.tick().await;
            let runtime = &receipts.runtime;
            let live = {
                let mut slots = runtime.inflight.lock().unwrap();
                slots.retain(|_, slot| slot.strong_count() > 0);
                if renew {
                    slots.keys().cloned().collect::<Vec<_>>()
                } else {
                    vec![]
                }
            };
            renew = !renew;
            match receipts
                .stores
                .gateway
                .maintain(&runtime.owner_id, &live, crate::application::intents::now())
                .await
            {
                Ok(n) if n > 0 => {
                    metrics::counter!("tokreef_dispatch_recovered_total").increment(n);
                    tracing::warn!(n, "Expired dispatches require review");
                }
                Err(_) => tracing::error!("Dispatch recovery failed"),
                _ => {}
            }
        }
    });
    // Daily data cleanup task
    let cleanup_state = state.clone();
    tokio::spawn(async move {
        let target_hour = cleanup_state.runtime.retention_live.read().unwrap().cleanup_hour;
        loop {
            tokio::time::sleep(tz::until_daily(target_hour)).await;

            tracing::info!("Running scheduled data cleanup...");
            cleanup_expired_data(&cleanup_state).await;
        }
    });

    // Periodic DB size metric
    let metric_state = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(300)).await;
            if let Ok(metadata) = std::fs::metadata(&metric_state.runtime.config.database.path) {
                observability::metrics::set_db_size_bytes(metadata.len());
            }
        }
    });
}

async fn cleanup_expired_data(state: &Arc<AppState>) {
    let retention = state.runtime.retention_live.read().unwrap().clone();

    // Clean request_logs
    if let Err(e) = state.stores.audit.purge_records(&retention).await {
        tracing::error!("Cleanup failed: {}", e);
    }
    let log_cfg = &state.runtime.config.observability.logging;
    if !log_cfg.dir.trim().is_empty() && log_cfg.retention_days > 0 {
        let cutoff = std::time::SystemTime::now()
            - std::time::Duration::from_secs(log_cfg.retention_days as u64 * 86400);
        if let Ok(entries) = std::fs::read_dir(&log_cfg.dir) {
            for entry in entries.flatten() {
                let name_matches = entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with("app.log"));
                let expired = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t < cutoff);
                if name_matches && expired {
                    if let Err(e) = std::fs::remove_file(entry.path()) {
                        tracing::warn!("Failed to remove expired log file {:?}: {}", entry.path(), e);
                    }
                }
            }
        }
    }

    tracing::info!("Data cleanup completed");
}
