use crate::error::AppError;
use std::path::Path;
pub struct TomlFile;
impl crate::application::settings::ConfigFile for TomlFile {
    fn read(&self, path: &Path) -> Result<toml::Table, AppError> {
        if path.is_symlink() {
            return Err(AppError::Internal("Invalid config path".into()));
        }
        let table = if path.exists() {
            private_file(path)?;
            let content = std::fs::read_to_string(&path)
                .map_err(|e| AppError::Internal(format!("Failed to read config file: {}", e)))?;
            toml::from_str::<toml::Value>(&content)
                .map_err(|_| AppError::Internal("Failed to parse config file".into()))?
                .as_table()
                .cloned()
                .unwrap_or_default()
        } else {
            // Ensure parent directory exists
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| AppError::Internal(format!("Failed to create config dir: {}", e)))?;
            }
            toml::map::Map::new()
        };

        Ok(table)
    }
    fn save(&self, path: &Path, table: &toml::Table) -> Result<(), AppError> {
        let toml_str = toml::to_string_pretty(&table)
            .map_err(|e| AppError::Internal(format!("Failed to serialize config: {}", e)))?;
        if path.exists() {
            private_file(path)?;
        }
        atomic_write(path, toml_str.as_bytes())
    }

    fn snapshot(&self, path: &Path) -> Option<toml::Value> {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
    }
}

pub fn private_file(path: &Path) -> Result<(), AppError> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|_| AppError::Internal("Cannot inspect protected file".into()))?;
    if !metadata.is_file() {
        return Err(AppError::Internal("Expected a regular protected file".into()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(AppError::Internal(
                "Protected file requires permissions 0600 or 0400".into(),
            ));
        }
    }
    Ok(())
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), AppError> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if parent.is_symlink() || path.is_symlink() {
        return Err(AppError::Internal("Symbolic link not permitted".into()));
    }
    let tmp = parent.join(format!(".tokreef-{}.tmp", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&tmp)
        .map_err(|_| AppError::Internal("Cannot create temporary file".into()))?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)?;
        #[cfg(unix)]
        std::fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
        return Err(AppError::Internal("Protected file save failed".into()));
    }
    Ok(())
}

pub fn secret_file(name: &str) -> anyhow::Result<Option<String>> {
    let Some(raw) = std::env::var_os(name) else {
        return Ok(None);
    };
    let path = Path::new(&raw);
    anyhow::ensure!(path.is_absolute(), "Secret file path must be absolute");
    private_file(path)?;
    let key = std::fs::read_to_string(path)?
        .trim_end_matches(['\r', '\n'])
        .to_owned();
    anyhow::ensure!(!key.trim().is_empty(), "Empty secret file");
    Ok(Some(key))
}
