pub mod totp;

use crate::config::SecretKey;
use crate::error::CoreError;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

const ARGON2_M_COST_KIB: u32 = 19_456; // 19 MiB (OWASP Argon2id recommendation)
const ARGON2_T_COST: u32 = 2;
const ARGON2_P_COST: u32 = 1;

/// Hashes a password with Argon2id on Tokio's blocking pool so async workers are never blocked.
pub async fn hash_password(password: String) -> Result<String, CoreError> {
    tokio::task::spawn_blocking(move || hash_password_blocking(&password))
        .await
        .map_err(|_| CoreError::Internal("password hashing task failed".into()))?
}

/// Verifies a password against an Argon2id PHC string on Tokio's blocking pool.
pub async fn verify_password(password: String, expected_hash: String) -> Result<bool, CoreError> {
    tokio::task::spawn_blocking(move || verify_password_blocking(&password, &expected_hash))
        .await
        .map_err(|_| CoreError::Internal("password verification task failed".into()))?
}

pub fn hash_password_blocking(password: &str) -> Result<String, CoreError> {
    let params = Params::new(ARGON2_M_COST_KIB, ARGON2_T_COST, ARGON2_P_COST, None)
        .map_err(|_| CoreError::Internal("invalid Argon2id params".into()))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let salt = SaltString::generate(&mut OsRng);
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|_| CoreError::Internal("Argon2id hash failed".into()))?;
    Ok(hash.to_string())
}

pub fn verify_password_blocking(password: &str, expected_hash: &str) -> Result<bool, CoreError> {
    let parsed = PasswordHash::new(expected_hash)
        .map_err(|_| CoreError::Internal("stored password hash is malformed".into()))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok())
}

/// Generates a URL-safe cryptographically random hex token (32 bytes = 64 hex chars).
pub fn generate_token_hex(num_bytes: usize) -> Result<String, CoreError> {
    let mut buf = vec![0u8; num_bytes];
    OsRng
        .try_fill_bytes(&mut buf)
        .map_err(|_| CoreError::Internal("OS CSPRNG unavailable".into()))?;
    Ok(hex::encode(buf))
}

pub fn sha256_hex(input: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hex::encode(hasher.finalize())
}

pub fn ct_eq_str(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// Encrypts a secret value (e.g. TOTP seed or webhook secret) using ChaCha20-Poly1305 AEAD.
/// Output format: `v1:<hex(12-byte-nonce || ciphertext-with-tag)>`.
pub fn encrypt_secret(key: &SecretKey, plaintext: &[u8]) -> Result<String, CoreError> {
    let cipher = ChaCha20Poly1305::new(key.as_bytes().into());
    let mut nonce_bytes = [0u8; 12];
    OsRng
        .try_fill_bytes(&mut nonce_bytes)
        .map_err(|_| CoreError::Internal("OS CSPRNG unavailable".into()))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| CoreError::Internal("AEAD encryption failed".into()))?;
    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(format!("v1:{}", hex::encode(combined)))
}

/// Decrypts a `v1:<hex>` AEAD secret back to plaintext bytes.
pub fn decrypt_secret(key: &SecretKey, encoded: &str) -> Result<Vec<u8>, CoreError> {
    let hex_payload = encoded
        .strip_prefix("v1:")
        .ok_or_else(|| CoreError::Internal("unsupported encrypted secret format".into()))?;
    let raw = hex::decode(hex_payload)
        .map_err(|_| CoreError::Internal("corrupted encrypted secret hex".into()))?;
    let Some(nonce_slice) = raw.get(..12) else {
        return Err(CoreError::Internal("encrypted secret too short".into()));
    };
    let Some(ciphertext) = raw.get(12..) else {
        return Err(CoreError::Internal("encrypted secret missing body".into()));
    };
    let cipher = ChaCha20Poly1305::new(key.as_bytes().into());
    let nonce = Nonce::from_slice(nonce_slice);
    cipher.decrypt(nonce, ciphertext).map_err(|_| {
        CoreError::Internal("AEAD decryption failed (wrong secret key or tampered data)".into())
    })
}

#[derive(Debug)]
struct BucketEntry {
    timestamps: Vec<Instant>,
}

/// Bounded in-memory sliding-window rate limiter preventing brute force and memory exhaustion.
#[derive(Debug)]
pub struct RateLimiter {
    max_attempts: usize,
    window: Duration,
    max_keys: usize,
    buckets: Mutex<HashMap<String, BucketEntry>>,
}

impl RateLimiter {
    pub fn new(max_attempts: usize, window: Duration, max_keys: usize) -> Self {
        Self {
            max_attempts: max_attempts.max(1),
            window,
            max_keys: max_keys.max(128),
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Checks whether the key is currently rate-limited without adding a failure attempt.
    pub fn check(&self, key: &str) -> Result<(), CoreError> {
        let now = Instant::now();
        let mut map = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = map.get_mut(key) {
            entry
                .timestamps
                .retain(|t| now.saturating_duration_since(*t) < self.window);
            if entry.timestamps.len() >= self.max_attempts {
                let oldest = entry.timestamps.first().copied().unwrap_or(now);
                let elapsed = now.saturating_duration_since(oldest);
                let retry_after_secs = self.window.saturating_sub(elapsed).as_secs().max(1);
                return Err(CoreError::RateLimited { retry_after_secs });
            }
        }
        Ok(())
    }

    /// Records a failed attempt or rate-counted action for `key`.
    pub fn record(&self, key: &str) {
        let now = Instant::now();
        let mut map = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if map.len() >= self.max_keys {
            map.retain(|_, v| {
                v.timestamps
                    .retain(|t| now.saturating_duration_since(*t) < self.window);
                !v.timestamps.is_empty()
            });
            if map.len() >= self.max_keys {
                if let Some(first_key) = map.keys().next().cloned() {
                    map.remove(&first_key);
                }
            }
        }
        let entry = map.entry(key.to_string()).or_insert_with(|| BucketEntry {
            timestamps: Vec::new(),
        });
        entry
            .timestamps
            .retain(|t| now.saturating_duration_since(*t) < self.window);
        entry.timestamps.push(now);
    }

    pub fn clear(&self, key: &str) {
        let mut map = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.remove(key);
    }
}
