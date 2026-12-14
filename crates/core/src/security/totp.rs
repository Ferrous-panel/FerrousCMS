use crate::error::CoreError;
use crate::security::{ct_eq_str, sha256_hex};
use base32::Alphabet;
use chrono::Utc;
use hmac::{Hmac, Mac};
use qrcode::render::svg;
use qrcode::QrCode;
use rand::rngs::OsRng;
use rand::RngCore;
use sha1::Sha1;

type HmacSha1 = Hmac<Sha1>;

pub const TOTP_STEP_SECS: u64 = 30;
pub const TOTP_DIGITS: u32 = 6;
pub const RECOVERY_CODE_COUNT: usize = 8;

/// Generates a random 20-byte TOTP secret encoded as Base32 (RFC 4648 without padding).
pub fn generate_totp_secret() -> Result<String, CoreError> {
    let mut raw = [0u8; 20];
    OsRng
        .try_fill_bytes(&mut raw)
        .map_err(|_| CoreError::Internal("OS CSPRNG unavailable".into()))?;
    Ok(base32::encode(Alphabet::Rfc4648 { padding: false }, &raw))
}

/// Builds a standard `otpauth://totp/...` URI compatible with Google Authenticator, Authy, 1Password, and Bitwarden.
pub fn build_otpauth_uri(issuer: &str, account_label: &str, base32_secret: &str) -> String {
    let clean_issuer = percent_encode_basic(issuer);
    let clean_account = percent_encode_basic(account_label);
    format!(
        "otpauth://totp/{clean_issuer}:{clean_account}?secret={base32_secret}&issuer={clean_issuer}&algorithm=SHA1&digits={TOTP_DIGITS}&period={TOTP_STEP_SECS}"
    )
}

/// Renders an inline-safe SVG QR code for the given `otpauth://` URI on the server.
pub fn render_qr_svg(data: &str) -> Result<String, CoreError> {
    let code = QrCode::new(data.as_bytes())
        .map_err(|_| CoreError::Internal("failed to generate TOTP QR code".into()))?;
    let image = code
        .render::<svg::Color<'_>>()
        .min_dimensions(200, 200)
        .quiet_zone(true)
        .dark_color(svg::Color("#0F172A"))
        .light_color(svg::Color("#FFFFFF"))
        .build();
    Ok(image)
}

/// Computes the 6-digit RFC 6238 TOTP code for a given Base32 secret and UNIX timestamp.
pub fn compute_totp_at(base32_secret: &str, unix_secs: u64) -> Result<String, CoreError> {
    let secret = base32::decode(Alphabet::Rfc4648 { padding: false }, base32_secret.trim())
        .ok_or_else(|| CoreError::Internal("invalid base32 TOTP secret".into()))?;
    let counter = unix_secs / TOTP_STEP_SECS;
    let mut mac = HmacSha1::new_from_slice(&secret)
        .map_err(|_| CoreError::Internal("failed to initialize HMAC-SHA1".into()))?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();

    let offset = usize::from(digest.last().copied().unwrap_or(0) & 0x0f);
    let Some(slice) = digest.get(offset..offset + 4) else {
        return Err(CoreError::Internal(
            "TOTP digest slice out of bounds".into(),
        ));
    };
    let b0 = u32::from(slice.first().copied().unwrap_or(0) & 0x7f);
    let b1 = u32::from(slice.get(1).copied().unwrap_or(0));
    let b2 = u32::from(slice.get(2).copied().unwrap_or(0));
    let b3 = u32::from(slice.get(3).copied().unwrap_or(0));
    let binary = (b0 << 24) | (b1 << 16) | (b2 << 8) | b3;
    let modulo = 10u32.pow(TOTP_DIGITS);
    Ok(format!("{:06}", binary % modulo))
}

/// Verifies a user-supplied 6-digit TOTP code allowing ±1 time step (30s) clock skew in constant time.
pub fn verify_totp_code(base32_secret: &str, candidate: &str) -> Result<bool, CoreError> {
    let cleaned: String = candidate
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if cleaned.len() != 6 || !cleaned.chars().all(|c| c.is_ascii_digit()) {
        return Ok(false);
    }
    let now_i64 = Utc::now().timestamp();
    let now_secs = u64::try_from(now_i64).unwrap_or(0);
    let windows = [
        now_secs.saturating_sub(TOTP_STEP_SECS),
        now_secs,
        now_secs.saturating_add(TOTP_STEP_SECS),
    ];
    let mut matched = false;
    for ts in windows {
        let expected = compute_totp_at(base32_secret, ts)?;
        if ct_eq_str(&expected, &cleaned) {
            matched = true;
        }
    }
    Ok(matched)
}

/// Generates 8 human-readable one-time recovery codes (`XXXX-XXXX-XXXX`) and their SHA-256 hashes.
pub fn generate_recovery_codes() -> Result<(Vec<String>, Vec<String>), CoreError> {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut plain = Vec::with_capacity(RECOVERY_CODE_COUNT);
    let mut hashes = Vec::with_capacity(RECOVERY_CODE_COUNT);
    for _ in 0..RECOVERY_CODE_COUNT {
        let mut raw = [0u8; 12];
        OsRng
            .try_fill_bytes(&mut raw)
            .map_err(|_| CoreError::Internal("OS CSPRNG unavailable".into()))?;
        let mut code = String::with_capacity(14);
        for (i, byte) in raw.iter().enumerate() {
            if i == 4 || i == 8 {
                code.push('-');
            }
            let idx = usize::from(*byte) % ALPHABET.len();
            if let Some(&ch) = ALPHABET.get(idx) {
                code.push(char::from(ch));
            }
        }
        let hash = sha256_hex(normalize_recovery_code(&code).as_bytes());
        plain.push(code);
        hashes.push(hash);
    }
    Ok((plain, hashes))
}

/// Checks if a recovery code matches any stored hash in constant time, returning the remaining hashes if matched.
pub fn consume_recovery_code(stored_hashes: &[String], candidate: &str) -> Option<Vec<String>> {
    let norm = normalize_recovery_code(candidate);
    if norm.len() < 8 {
        return None;
    }
    let candidate_hash = sha256_hex(norm.as_bytes());
    let mut matched_idx = None;
    for (idx, h) in stored_hashes.iter().enumerate() {
        if ct_eq_str(h, &candidate_hash) {
            matched_idx = Some(idx);
        }
    }
    let remove_at = matched_idx?;
    let remaining = stored_hashes
        .iter()
        .enumerate()
        .filter_map(|(i, h)| {
            if i == remove_at {
                None
            } else {
                Some(h.clone())
            }
        })
        .collect();
    Some(remaining)
}

fn normalize_recovery_code(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn percent_encode_basic(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_generates_verifies_and_consumes_recovery_codes() -> Result<(), CoreError> {
        let secret = generate_totp_secret()?;
        let now = u64::try_from(Utc::now().timestamp()).unwrap_or(0);
        let code = compute_totp_at(&secret, now)?;
        assert_eq!(code.len(), 6);
        assert!(verify_totp_code(&secret, &code)?);
        assert!(!verify_totp_code(&secret, "000000")? || code == "000000");

        let uri = build_otpauth_uri("FerrousCMS", "admin@example.com", &secret);
        assert!(uri.starts_with("otpauth://totp/FerrousCMS:"));
        let svg = render_qr_svg(&uri)?;
        assert!(svg.contains("<svg"));

        let (plain, hashes) = generate_recovery_codes()?;
        assert_eq!(plain.len(), RECOVERY_CODE_COUNT);
        let first = plain.first().cloned().unwrap_or_default();
        let after = consume_recovery_code(&hashes, &first);
        assert!(after.is_some());
        let remaining = after.unwrap_or_default();
        assert_eq!(remaining.len(), RECOVERY_CODE_COUNT - 1);
        assert!(consume_recovery_code(&remaining, &first).is_none());
        Ok(())
    }
}
