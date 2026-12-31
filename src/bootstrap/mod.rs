use crate::state::AppState;
use crate::{config, interfaces, observability, tz};
use std::net::SocketAddr;
use std::sync::Arc;
mod cli;
mod jobs;
use crate::infrastructure::moka::local_caches;
use crate::infrastructure::storage;
use cli::Command;
use interfaces::{build_admin_router, build_proxy_router};
use jobs::spawn_background_tasks;
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

pub async fn run() -> anyhow::Result<()> {
    let cli::Invocation { command, config } = cli::parse(std::env::args().skip(1))?;
    let cfg = match command {
        Command::Help => {
            println!("{}", cli::USAGE);
            return Ok(());
        }
        Command::Version => {
            println!("tokreef {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Command::InitMasterKey => {
            crate::infrastructure::keyfile::FileKeys::configured(false, true)?;
            return Ok(());
        }
        Command::Serve => config::AppConfig::load(config.as_deref())?,
        Command::Migrate | Command::Doctor | Command::RewrapEmployeeKeys => {
            anyhow::ensure!(
                command != Command::RewrapEmployeeKeys || config.is_some(),
                "Supply --config for an offline copy"
            );
            config::AppConfig::load_existing(config.as_deref())?
        }
    };
    match command {
        Command::Migrate => return migrate(&cfg).await,
        Command::Doctor => return doctor(&cfg).await,
        _ => {}
    }
    // Initialize timezone (must be before tracing and any timestamp generation)
    tz::init(&cfg.server.timezone);

    // Initialize tracing (guard must stay alive for the non-blocking file writer)
    let _log_guard = init_tracing(&cfg.observability.logging);

    tracing::info!("Starting TokReef...");

    if command == Command::RewrapEmployeeKeys {
        storage::rewrap(&cfg).await?;
        tracing::info!("Employee credential maintenance verified");
        return Ok(());
    }
    observability::metrics::init_metrics();

    // The lock is released when this function returns, after the servers drain.
    let storage::Storage {
        stores,
        usd_to_cny_rate,
        display_currency,
        lock: _instance,
    } = storage::open(&cfg).await?;
    // Build shared application state
    let state = Arc::new(AppState::new(
        Box::new(crate::infrastructure::settings::TomlFile),
        cfg.clone(),
        stores,
        local_caches(),
        usd_to_cny_rate,
        display_currency,
    ));
    // Spawn background tasks
    spawn_background_tasks(state.clone());

    let flusher = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            if flusher
                .runtime
                .review
                .stats
                .flush(flusher.stores.review.as_ref())
                .await
                .is_err()
            {
                tracing::warn!("Daily review counters retained for retry");
            }
        }
    });

    // Build routers
    let proxy_app = build_proxy_router(state.clone());
    let admin_app = build_admin_router(state.clone());

    // Start servers
    let proxy_addr = cfg.server.proxy_addr.clone();
    let admin_addr = cfg.server.admin_addr.clone();

    tracing::info!("Proxy server listening on {}", proxy_addr);
    tracing::info!("Admin server listening on {}", admin_addr);

    let proxy_listener = tokio::net::TcpListener::bind(&proxy_addr).await?;
    let admin_listener = tokio::net::TcpListener::bind(&admin_addr).await?;

    let slots = state.runtime.settlement_capacity.clone();
    let capacity = slots.available_permits();
    let (stop, mut signal) = tokio::sync::watch::channel(false);
    let mut admin_signal = signal.clone();
    let proxy = axum::serve(
        proxy_listener,
        proxy_app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = signal.changed().await;
    });
    let admin = axum::serve(
        admin_listener,
        admin_app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = admin_signal.changed().await;
    });
    let servers = async { tokio::try_join!(async { proxy.await }, async { admin.await }) };
    tokio::pin!(servers);
    tokio::select! {
        result=&mut servers=>{result?;return Ok(());}
        result=shutdown_signal()=>result?,
    }
    stop.send_replace(true);
    // Draining HTTP responses alone does not wait for detached billing jobs.
    let drain = async {
        servers.await?;
        let _all = slots.acquire_many(capacity as u32).await?;
        Ok::<_, anyhow::Error>(())
    };
    match tokio::time::timeout(std::time::Duration::from_secs(30), drain).await {
        Ok(result) => {
            result?;
            // Review deadlines include all queueing, retries and fallback. Do
            // not use up the business drain budget on background observers.
            state.runtime.review.wait_for_observations().await;
            state.runtime.review.stats.flush(state.stores.review.as_ref()).await?;
            Ok(())
        }
        Err(_) => anyhow::bail!(
            "Shutdown timed out with {} outstanding settlement slots",
            capacity.saturating_sub(slots.available_permits())
        ),
    }
}

async fn migrate(cfg: &config::AppConfig) -> anyhow::Result<()> {
    let done = storage::upgrade(cfg).await?;
    if done.from == done.to {
        println!("Database schema is already at version {}", done.to);
    } else {
        println!(
            "Database schema upgraded from version {} to {}",
            done.from, done.to
        );
    }
    Ok(())
}

async fn doctor(cfg: &config::AppConfig) -> anyhow::Result<()> {
    let report = storage::doctor(cfg).await?;
    for note in &report.notes {
        println!("note     {note}");
    }
    for problem in &report.problems {
        println!("PROBLEM  {problem}");
    }
    anyhow::ensure!(
        report.problems.is_empty(),
        "{} problems found. Nothing was changed.",
        report.problems.len()
    );
    println!("No problems found");
    Ok(())
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate())?;
        tokio::select! {
            result=tokio::signal::ctrl_c()=>result,
            _=term.recv()=>Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}

// ─────────────────────────────────────────────
// Tracing initialization
// ─────────────────────────────────────────────

/// json + non-empty dir (production): write daily-rotated files under `dir`
/// (app.log.YYYY-MM-DD), nothing on stdout so nohup's console.log stays small.
/// Otherwise (local dev / no dir): log to stdout as before.
/// Returns the non-blocking writer guard — must be held for the process lifetime.
fn init_tracing(log_cfg: &config::LoggingConfig) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(&log_cfg.level));

    struct LocalTimer;
    impl tracing_subscriber::fmt::time::FormatTime for LocalTimer {
        fn format_time(&self, w: &mut tracing_subscriber::fmt::format::Writer<'_>) -> std::fmt::Result {
            write!(w, "{}", tz::now())
        }
    }

    if log_cfg.format == "json" {
        if !log_cfg.dir.trim().is_empty() {
            std::fs::create_dir_all(&log_cfg.dir)
                .unwrap_or_else(|e| panic!("Failed to create log dir {}: {}", log_cfg.dir, e));
            let appender = tracing_appender::rolling::daily(&log_cfg.dir, "app.log");
            let (writer, guard) = tracing_appender::non_blocking(appender);
            tracing_subscriber::registry()
                .with(env_filter)
                .with(
                    fmt::layer()
                        .json()
                        .with_timer(LocalTimer)
                        .with_ansi(false)
                        .with_writer(writer),
                )
                .init();
            eprintln!(
                "Logging to {}/app.log.YYYY-MM-DD (daily rotation, retention {} days)",
                log_cfg.dir, log_cfg.retention_days
            );
            return Some(guard);
        }
        tracing_subscriber::registry()
            .with(env_filter)
            .with(fmt::layer().json().with_timer(LocalTimer))
            .init();
    } else {
        tracing_subscriber::registry()
            .with(env_filter)
            .with(fmt::layer().pretty().with_timer(LocalTimer))
            .init();
    }
    None
}
