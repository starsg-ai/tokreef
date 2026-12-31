use crate::{
    application::credentials::{Envelope, KeyProtector},
    error::AppError,
};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use std::{collections::HashMap, env, fs, io::Write, path::Path};

pub struct FileKeys {
    current: i64,
    keys: HashMap<i64, LessSafeKey>,
}

fn failure() -> AppError {
    AppError::Internal("Credential protection failed".into())
}
fn context(user: &str, id: &str, version: i64) -> Aad<Vec<u8>> {
    Aad::from(serde_json::to_vec(&("employee-api-key", 1, version, user, id)).expect("serializable tuple"))
}

impl FileKeys {
    pub fn generate(dir: &Path, version: i64) -> anyhow::Result<()> {
        anyhow::ensure!(version > 0, "invalid master key version");
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir)?;
        check_permissions(dir)?;
        let mut opts = fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(dir.join(format!("v{version}.key")))?;
        file.write_all(&rand::random::<[u8; 32]>())?;
        file.sync_all()?;
        Ok(())
    }
    pub fn load(dir: &Path, current: i64) -> anyhow::Result<Self> {
        check_permissions(dir)?;
        let mut keys = HashMap::new();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(v) = name
                .to_str()
                .and_then(|n| n.strip_prefix('v'))
                .and_then(|n| n.strip_suffix(".key"))
                .and_then(|n| n.parse::<i64>().ok())
            else {
                continue;
            };
            anyhow::ensure!(
                v > 0 && entry.file_type()?.is_file() && !keys.contains_key(&v),
                "invalid key file"
            );
            check_permissions(&entry.path())?;
            let bytes = fs::read(entry.path())?;
            let key = UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| failure())?;
            keys.insert(v, LessSafeKey::new(key));
        }
        anyhow::ensure!(
            keys.contains_key(&current),
            "Missing required master key v{current}. Restore the key directory before starting."
        );
        Ok(Self { current, keys })
    }
    pub fn configured(fresh: bool, init: bool) -> anyhow::Result<Self> {
        let dir = match env::var_os("TOKREEF_KEY_DIR") {
            Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
            _ => std::path::PathBuf::from(
                env::var_os("HOME").ok_or_else(|| anyhow::anyhow!("Set TOKREEF_KEY_DIR"))?,
            )
            .join(".config/tokreef/keys"),
        };
        let v = env::var("TOKREEF_KEY_VERSION")
            .unwrap_or_else(|_| "1".into())
            .parse()?;
        if !init && !fresh && !dir.try_exists()? {
            anyhow::bail!("Existing database requires its original master keys. See docs/employee-keys.md")
        }
        if init || (fresh && !dir.try_exists()? && v == 1) {
            Self::generate(&dir, v)?
        }
        Self::load(&dir, v)
    }
}
fn check_permissions(path: &Path) -> anyhow::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    anyhow::ensure!(!meta.is_symlink(), "Key files must not be symlinks");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        anyhow::ensure!(
            meta.permissions().mode() & 0o077 == 0,
            "Master key files and directory must be private (0600/0700)"
        );
    }
    Ok(())
}
impl KeyProtector for FileKeys {
    fn version(&self) -> i64 {
        self.current
    }
    fn seal(&self, user: &str, id: &str, plaintext: &str) -> Result<Envelope, AppError> {
        let nonce = rand::random::<[u8; 12]>();
        let mut bytes = plaintext.as_bytes().to_vec();
        self.keys[&self.current]
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                context(user, id, self.current),
                &mut bytes,
            )
            .map_err(|_| failure())?;
        let mut data = nonce.to_vec();
        data.extend(bytes);
        Ok(Envelope {
            ciphertext: hex::encode(data),
            version: self.current,
            format: 1,
        })
    }
    fn open(&self, user: &str, id: &str, envelope: &Envelope) -> Result<String, AppError> {
        if envelope.format != 1 {
            return Err(failure());
        }
        let key = self.keys.get(&envelope.version).ok_or_else(failure)?;
        let mut raw = hex::decode(&envelope.ciphertext).map_err(|_| failure())?;
        if raw.len() < 28 {
            return Err(failure());
        }
        let (iv, ciphertext) = raw.split_at_mut(12);
        let nonce = Nonce::try_assume_unique_for_key(iv).map_err(|_| failure())?;
        let clear = key
            .open_in_place(nonce, context(user, id, envelope.version), ciphertext)
            .map_err(|_| failure())?;
        String::from_utf8(clear.to_vec()).map_err(|_| failure())
    }
}
