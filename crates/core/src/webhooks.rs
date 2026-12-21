use crate::cms_models::{WebhookRecord, VALID_WEBHOOK_EVENTS};
use crate::error::CoreError;
use crate::security::decrypt_secret;
use crate::AppContext;
use chrono::Utc;
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use tokio::net::lookup_host;
use url::Url;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

pub fn validate_webhook_events(events: &[String]) -> Result<Vec<String>, CoreError> {
    if events.is_empty() {
        return Err(CoreError::Validation(
            "webhook must subscribe to at least one event".to_string(),
        ));
    }
    let mut clean = Vec::new();
    for ev in events {
        let low = ev.trim().to_ascii_lowercase();
        if !VALID_WEBHOOK_EVENTS.contains(&low.as_str()) {
            return Err(CoreError::Validation(format!(
                "unsupported webhook event '{low}'; allowed: {}",
                VALID_WEBHOOK_EVENTS.join(", ")
            )));
        }
        if !clean.contains(&low) {
            clean.push(low);
        }
    }
    Ok(clean)
}

/// Validates webhook URL syntax and blocks obvious local/metadata/private hostnames before saving.
pub fn validate_webhook_url_syntax(raw: &str) -> Result<Url, CoreError> {
    let parsed = Url::parse(raw.trim())
        .map_err(|_| CoreError::Validation("invalid webhook targetUrl".to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(CoreError::Validation(
            "webhook targetUrl must use http:// or https://".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(CoreError::Validation(
            "webhook targetUrl must not embed credentials".to_string(),
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| CoreError::Validation("webhook targetUrl missing host".to_string()))?
        .to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return Err(CoreError::Forbidden(
            "webhook targetUrl cannot target localhost or internal hostnames (SSRF guard)"
                .to_string(),
        ));
    }
    if let Ok(ip) = host
        .trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
    {
        if is_forbidden_ssrf_ip(ip) {
            return Err(CoreError::Forbidden(
                "webhook targetUrl cannot target private, loopback, CGNAT, or link-local IP addresses (SSRF guard)"
                    .to_string(),
            ));
        }
    }
    Ok(parsed)
}

pub fn is_forbidden_ssrf_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_v4(v4),
        IpAddr::V6(v6) => is_forbidden_v6(v6),
    }
}

fn is_forbidden_v4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (a == 100 && (64..=127).contains(&b)) // RFC 6598 CGNAT
        || a == 0
        || (a == 198 && (b == 18 || b == 19)) // Benchmarking
}

fn is_forbidden_v6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_forbidden_v4(mapped);
    }
    if let Some(compat) = ip.to_ipv4() {
        return is_forbidden_v4(compat);
    }
    let segs = ip.segments();
    let seg0 = segs.first().copied().unwrap_or(0);
    let seg1 = segs.get(1).copied().unwrap_or(0);
    let seg2 = segs.get(2).copied().unwrap_or(0);
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg0 & 0xfe00) == 0xfc00 // Unique local fc00::/7
        || (seg0 & 0xffc0) == 0xfe80 // Link-local fe80::/10
        || (seg0 == 0x0064 && seg1 == 0xff9b && (seg2 == 0x0000 || seg2 == 0x0001)) // NAT64 64:ff9b::/96 & 64:ff9b:1::/48
        || (seg0 == 0x0100 && seg1 == 0x0000) // Discard 100::/64
        || (seg0 == 0x2001 && seg1 == 0x0db8) // Documentation 2001:db8::/32
        || (seg0 == 0x2001 && seg1 == 0x0000) // Teredo 2001::/32
        || (seg0 == 0x2001 && seg1 == 0x0002) // Benchmarking 2001:2::/48
        || seg0 == 0x2002 // 6to4 2002::/16 (can tunnel private IPv4)
}

static WEBHOOK_CONCURRENCY: std::sync::OnceLock<tokio::sync::Semaphore> =
    std::sync::OnceLock::new();

fn webhook_semaphore() -> &'static tokio::sync::Semaphore {
    WEBHOOK_CONCURRENCY.get_or_init(|| tokio::sync::Semaphore::new(16))
}

const MAX_WEBHOOK_SNIPPET_BYTES: usize = 4096;

/// Computes `sha256=<hex>` HMAC-SHA256 signature for a webhook payload body.
pub fn sign_webhook_payload(secret: &[u8], payload: &[u8]) -> Result<String, CoreError> {
    let mut mac = HmacSha256::new_from_slice(secret)
        .map_err(|_| CoreError::Internal("failed to init HMAC-SHA256".into()))?;
    mac.update(payload);
    Ok(format!(
        "sha256={}",
        hex::encode(mac.finalize().into_bytes())
    ))
}

/// Resolves DNS and verifies EVERY returned IP is public before returning DNS-pinned SocketAddrs.
async fn resolve_public_addrs(url: &Url) -> Result<(String, Vec<SocketAddr>), CoreError> {
    let host = url
        .host_str()
        .ok_or_else(|| CoreError::Validation("missing host".to_string()))?
        .to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> = lookup_host((host.as_str(), port))
        .await
        .map_err(|_| CoreError::Validation(format!("failed to resolve webhook host '{host}'")))?
        .collect();
    if addrs.is_empty() {
        return Err(CoreError::Validation(format!(
            "DNS returned no addresses for webhook host '{host}'"
        )));
    }
    for addr in &addrs {
        if is_forbidden_ssrf_ip(addr.ip()) {
            return Err(CoreError::Forbidden(format!(
                "webhook host '{host}' resolved to blocked non-public IP (SSRF guard)"
            )));
        }
    }
    Ok((host, addrs))
}

/// Delivers a single webhook with HMAC-SHA256 signature, DNS-pinned SSRF protection, and retries,
/// recording each attempt in `webhook_deliveries`.
pub async fn deliver_webhook_now(
    ctx: &AppContext,
    webhook: &WebhookRecord,
    event_name: &str,
    data: Value,
) -> Result<(Option<i64>, String), CoreError> {
    let delivery_id = Uuid::now_v7().to_string();
    let envelope = json!({
        "id": delivery_id,
        "event": event_name,
        "timestamp": Utc::now().to_rfc3339(),
        "data": data,
    });
    let payload_bytes = serde_json::to_vec(&envelope)
        .map_err(|e| CoreError::Internal(format!("serialize webhook payload: {e}")))?;

    let secret_bytes = decrypt_secret(&ctx.config.secret_key, &webhook.secret_enc)?;
    let signature = sign_webhook_payload(&secret_bytes, &payload_bytes)?;

    let parsed_url = match validate_webhook_url_syntax(&webhook.target_url) {
        Ok(u) => u,
        Err(err) => {
            let msg = err.to_string();
            let _ = ctx
                .db
                .record_webhook_delivery(&webhook.id, event_name, &envelope, 1, None, &msg, false)
                .await;
            return Ok((None, msg));
        }
    };

    let (host, pinned_addrs) = match resolve_public_addrs(&parsed_url).await {
        Ok(res) => res,
        Err(err) => {
            let msg = err.to_string();
            let _ = ctx
                .db
                .record_webhook_delivery(&webhook.id, event_name, &envelope, 1, None, &msg, false)
                .await;
            return Ok((None, msg));
        }
    };

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(&host, &pinned_addrs)
        .build()
        .map_err(|e| CoreError::Internal(format!("build webhook http client: {e}")))?;

    let mut last_status: Option<i64> = None;
    let mut last_snippet = String::new();
    for attempt in 1_i64..=3_i64 {
        let send_res = client
            .post(parsed_url.as_str())
            .header("Content-Type", "application/json")
            .header("User-Agent", "FerrousCMS-Webhook/1.0")
            .header("X-FerrousCMS-Event", event_name)
            .header("X-FerrousCMS-Delivery", &delivery_id)
            .header("X-FerrousCMS-Signature", &signature)
            .body(payload_bytes.clone())
            .send()
            .await;

        match send_res {
            Ok(mut resp) => {
                let code = i64::from(resp.status().as_u16());
                let ok = resp.status().is_success();
                let mut raw_buf = Vec::new();
                while let Ok(Some(chunk)) = resp.chunk().await {
                    let remaining = MAX_WEBHOOK_SNIPPET_BYTES.saturating_sub(raw_buf.len());
                    if remaining == 0 {
                        break;
                    }
                    let take_len = chunk.len().min(remaining);
                    if let Some(slice) = chunk.get(..take_len) {
                        raw_buf.extend_from_slice(slice);
                    }
                    if raw_buf.len() >= MAX_WEBHOOK_SNIPPET_BYTES {
                        break;
                    }
                }
                let snippet: String = String::from_utf8_lossy(&raw_buf)
                    .chars()
                    .take(300)
                    .collect();
                last_status = Some(code);
                last_snippet = snippet.clone();
                let _ = ctx
                    .db
                    .record_webhook_delivery(
                        &webhook.id,
                        event_name,
                        &envelope,
                        attempt,
                        Some(code),
                        &snippet,
                        ok,
                    )
                    .await;
                if ok {
                    return Ok((Some(code), snippet));
                }
            }
            Err(err) => {
                let snippet: String = err.to_string().chars().take(300).collect();
                last_status = None;
                last_snippet = snippet.clone();
                let _ = ctx
                    .db
                    .record_webhook_delivery(
                        &webhook.id,
                        event_name,
                        &envelope,
                        attempt,
                        None,
                        &snippet,
                        false,
                    )
                    .await;
            }
        }
        if attempt < 3 {
            tokio::time::sleep(Duration::from_millis(
                250 * u64::try_from(attempt).unwrap_or(1),
            ))
            .await;
        }
    }
    Ok((last_status, last_snippet))
}

/// Fires an event asynchronously to all active webhooks subscribed to `event_name`
/// under a bounded concurrency semaphore to prevent outbound connection storms.
pub fn dispatch_webhook_event(ctx: AppContext, event_name: &'static str, data: Value) {
    tokio::spawn(async move {
        let Ok(_permit) = webhook_semaphore().acquire().await else {
            return;
        };
        let Ok(hooks) = ctx.db.list_active_webhooks_for_event(event_name).await else {
            return;
        };
        for hook in hooks {
            let _ = deliver_webhook_now(&ctx, &hook, event_name, data.clone()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssrf_guard_blocks_loopback_private_cgnat_metadata_and_ipv6_mapped() {
        for bad in [
            "http://127.0.0.1:8080/hook",
            "http://localhost/hook",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.5/internal",
            "http://192.168.1.10/hook",
            "http://172.16.0.2/hook",
            "http://100.64.0.1/cgnat",
            "http://[::1]/hook",
            "http://[::ffff:127.0.0.1]/hook",
            "file:///etc/passwd",
        ] {
            assert!(
                validate_webhook_url_syntax(bad).is_err(),
                "expected SSRF guard to block {bad}"
            );
        }
        assert!(validate_webhook_url_syntax("https://hooks.example.com/cms").is_ok());
    }

    #[test]
    fn hmac_sha256_signature_is_deterministic_and_hex_prefixed() -> Result<(), CoreError> {
        let sig1 = sign_webhook_payload(b"top-secret", br#"{"event":"entry.published"}"#)?;
        let sig2 = sign_webhook_payload(b"top-secret", br#"{"event":"entry.published"}"#)?;
        assert_eq!(sig1, sig2);
        assert!(sig1.starts_with("sha256="));
        assert_eq!(sig1.len(), 7 + 64);
        Ok(())
    }
}
