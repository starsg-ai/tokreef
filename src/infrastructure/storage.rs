//! The only place that selects a storage engine. SQLite is the one supported
//! today. Another engine adds an adapter and is chosen here.
use super::{
    keyfile::FileKeys,
    sqlite::{self, doctor::Report, migrate, startup},
};
use crate::{application::ports::Stores, config::AppConfig};
use anyhow::Context;
use std::{
    fs::{File, OpenOptions, TryLockError},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Storage {
    pub stores: Stores,
    pub usd_to_cny_rate: f64,
    pub display_currency: String,
    /// Hold this for as long as the stores are in use.
    pub lock: InstanceLock,
}

/// Limits, sessions and live settings are kept in process memory, so two
/// gateways on one database would silently enforce the wrong limits.
#[derive(Debug)]
pub struct InstanceLock(#[allow(dead_code)] File);

impl InstanceLock {
    pub fn acquire(database: &Path) -> anyhow::Result<Self> {
        let path = lock_path(database)?;
        // Never lock the database file itself. That can disturb SQLite's own locks.
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .with_context(|| format!("Cannot open the lock file {}", path.display()))?;
        // A restart can briefly overlap with the process it replaces.
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self(file)),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(TryLockError::WouldBlock) => anyhow::bail!(
                    "Another TokReef process is using {}. Only one instance per database is supported.",
                    database.display()
                ),
                Err(TryLockError::Error(error)) => {
                    return Err(error).with_context(|| format!("Cannot lock {}", path.display()))
                }
            }
        }
    }
}

/// Resolve links first so that two names for one database share a lock.
fn lock_path(database: &Path) -> anyhow::Result<PathBuf> {
    let resolved = if database.try_exists()? {
        database.canonicalize()?
    } else {
        let parent = database
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::create_dir_all(parent)?;
        let name = database.file_name().context("database.path must name a file")?;
        parent.canonicalize()?.join(name)
    };
    let mut name = resolved.into_os_string();
    name.push(".lock");
    Ok(name.into())
}

fn existing(cfg: &AppConfig) -> anyhow::Result<&Path> {
    let path = Path::new(&cfg.database.path);
    anyhow::ensure!(path.try_exists()?, "No database at {}", path.display());
    Ok(path)
}

pub async fn open(cfg: &AppConfig) -> anyhow::Result<Storage> {
    let path = Path::new(&cfg.database.path);
    let lock = InstanceLock::acquire(path)?;
    let fresh = !path.try_exists()?;
    let keys = Arc::new(FileKeys::configured(fresh, false)?);
    let (db, usd_to_cny_rate, display_currency) = startup::initialize(cfg, keys.as_ref(), false).await?;
    Ok(Storage {
        stores: sqlite::stores(db, keys),
        usd_to_cny_rate,
        display_currency,
        lock,
    })
}

pub async fn upgrade(cfg: &AppConfig) -> anyhow::Result<migrate::Upgrade> {
    let _lock = InstanceLock::acquire(existing(cfg)?)?;
    migrate::upgrade(&cfg.database.path).await
}

pub async fn rewrap(cfg: &AppConfig) -> anyhow::Result<()> {
    let _lock = InstanceLock::acquire(existing(cfg)?)?;
    let keys = FileKeys::configured(false, false)?;
    let (db, _, _) = startup::initialize(cfg, &keys, true).await?;
    db.close().await;
    Ok(())
}

pub async fn doctor(cfg: &AppConfig) -> anyhow::Result<Report> {
    existing(cfg)?;
    let keys = FileKeys::configured(false, false);
    let keys = match &keys {
        Ok(keys) => Ok(keys as _),
        Err(error) => Err(anyhow::anyhow!("{error}")),
    };
    sqlite::doctor::examine(&cfg.database.path, keys).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_instance_per_database_and_release_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data/test.db");
        let first = InstanceLock::acquire(&path).unwrap();
        let error = InstanceLock::acquire(&path).unwrap_err().to_string();
        assert!(error.contains("Only one instance"), "{error}");
        assert!(InstanceLock::acquire(&dir.path().join("other.db")).is_ok());
        drop(first);
        InstanceLock::acquire(&path).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn linked_database_names_share_one_lock() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.db");
        std::fs::write(&real, "").unwrap();
        let link = dir.path().join("link.db");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(lock_path(&real).unwrap(), lock_path(&link).unwrap());
    }
}
