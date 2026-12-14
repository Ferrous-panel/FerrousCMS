use crate::error::CoreError;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Zeroized 32-byte symmetric key used to encrypt TOTP secrets and webhook secrets at rest.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SecretKey([u8; 32]);

impl SecretKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn from_hex(raw: &str) -> Result<Self, CoreError> {
        let trimmed = raw.trim();
        let decoded = hex::decode(trimmed)
            .map_err(|_| CoreError::Config("secret key must be 64 valid hex characters".into()))?;
        let arr: [u8; 32] = decoded
            .try_into()
            .map_err(|_| CoreError::Config("secret key must decode to exactly 32 bytes".into()))?;
        Ok(Self(arr))
    }

    pub fn generate() -> Result<Self, CoreError> {
        let mut raw = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut raw)
            .map_err(|_| CoreError::Internal("OS CSPRNG unavailable".into()))?;
        Ok(Self(raw))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey([REDACTED])")
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct FileConfig {
    pub bind_addr: String,
    pub database_url: String,
    pub data_dir: String,
    pub public_url: String,
    pub secure_cookie: bool,
    pub trusted_proxies: Vec<String>,
    pub max_db_connections: u32,
}

impl Default for FileConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:8080".to_string(),
            database_url: "sqlite://./data/ferrous-cms.sqlite3?mode=rwc".to_string(),
            data_dir: "./data".to_string(),
            public_url: "http://127.0.0.1:8080".to_string(),
            secure_cookie: false,
            trusted_proxies: vec!["127.0.0.1".to_string(), "::1".to_string()],
            max_db_connections: 10,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub database_url: String,
    pub data_dir: PathBuf,
    pub public_url: String,
    pub secure_cookie: bool,
    pub trusted_proxies: Vec<IpAddr>,
    pub max_db_connections: u32,
    pub secret_key: SecretKey,
    pub session_ttl_hours: i64,
}

impl Config {
    pub fn load(config_file: Option<&Path>) -> Result<Self, CoreError> {
        let mut fc = if let Some(path) = config_file {
            if path.is_file() {
                let raw = std::fs::read_to_string(path).map_err(|e| {
                    CoreError::Config(format!("failed to read config '{}': {e}", path.display()))
                })?;
                toml::from_str::<FileConfig>(&raw)
                    .map_err(|e| CoreError::Config(format!("invalid TOML config: {e}")))?
            } else {
                return Err(CoreError::Config(format!(
                    "config file '{}' does not exist",
                    path.display()
                )));
            }
        } else {
            FileConfig::default()
        };

        if let Ok(v) = std::env::var("FERROUS_CMS_BIND") {
            if !v.trim().is_empty() {
                fc.bind_addr = v;
            }
        }
        if let Ok(v) = std::env::var("DATABASE_URL") {
            if !v.trim().is_empty() {
                fc.database_url = v;
            }
        }
        if let Ok(v) = std::env::var("FERROUS_CMS_DATABASE_URL") {
            if !v.trim().is_empty() {
                fc.database_url = v;
            }
        }
        if let Ok(v) = std::env::var("FERROUS_CMS_DATA_DIR") {
            if !v.trim().is_empty() {
                fc.data_dir = v;
            }
        }
        if let Ok(v) = std::env::var("FERROUS_CMS_PUBLIC_URL") {
            if !v.trim().is_empty() {
                fc.public_url = v;
            }
        }
        if let Ok(v) = std::env::var("FERROUS_CMS_SECURE_COOKIE") {
            let low = v.trim().to_ascii_lowercase();
            fc.secure_cookie = matches!(low.as_str(), "1" | "true" | "yes" | "on");
        }
        if let Ok(v) = std::env::var("FERROUS_CMS_TRUSTED_PROXIES") {
            fc.trusted_proxies = v
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
        }

        let bind_addr: SocketAddr = fc
            .bind_addr
            .parse()
            .map_err(|e| CoreError::Config(format!("invalid bind_addr '{}': {e}", fc.bind_addr)))?;
        let data_dir = PathBuf::from(&fc.data_dir);
        std::fs::create_dir_all(&data_dir)?;

        let mut trusted_proxies = Vec::with_capacity(fc.trusted_proxies.len());
        for raw_ip in &fc.trusted_proxies {
            let ip: IpAddr = raw_ip
                .parse()
                .map_err(|e| CoreError::Config(format!("invalid trusted proxy '{raw_ip}': {e}")))?;
            trusted_proxies.push(ip);
        }

        let secret_key = load_or_create_secret_key(&data_dir)?;

        Ok(Self {
            bind_addr,
            database_url: fc.database_url,
            data_dir,
            public_url: fc.public_url.trim_end_matches('/').to_string(),
            secure_cookie: fc.secure_cookie,
            trusted_proxies,
            max_db_connections: fc.max_db_connections.clamp(1, 64),
            secret_key,
            session_ttl_hours: 24 * 7,
        })
    }

    pub fn for_test(data_dir: PathBuf, database_url: String) -> Result<Self, CoreError> {
        std::fs::create_dir_all(&data_dir)?;
        Ok(Self {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            database_url,
            data_dir,
            public_url: "http://127.0.0.1:8080".to_string(),
            secure_cookie: false,
            trusted_proxies: vec![IpAddr::from([127, 0, 0, 1])],
            max_db_connections: 4,
            secret_key: SecretKey::generate()?,
            session_ttl_hours: 24,
        })
    }
}

fn load_or_create_secret_key(data_dir: &Path) -> Result<SecretKey, CoreError> {
    if let Ok(env_hex) = std::env::var("FERROUS_CMS_SECRET_KEY") {
        if !env_hex.trim().is_empty() {
            return SecretKey::from_hex(&env_hex);
        }
    }
    let key_path = data_dir.join("secret.key");
    if key_path.is_file() {
        let raw = std::fs::read_to_string(&key_path)?;
        return SecretKey::from_hex(&raw);
    }

    let key = SecretKey::generate()?;
    let encoded = hex::encode(key.as_bytes());
    write_secret_file(&key_path, encoded.as_bytes())?;
    Ok(key)
}

#[cfg(unix)]
fn write_secret_file(path: &Path, content: &[u8]) -> Result<(), CoreError> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(content)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn write_secret_file(path: &Path, content: &[u8]) -> Result<(), CoreError> {
    std::fs::write(path, content)?;
    Ok(())
}
