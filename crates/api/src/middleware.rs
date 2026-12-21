use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use ferrous_cms_core::config::Config;
use ferrous_cms_core::AppContext;
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use uuid::Uuid;

pub const CSP_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'";

/// Axum extractor resolving the client IP safely from `ConnectInfo` + trusted proxy headers.
#[derive(Debug, Clone)]
pub struct ClientIp(pub String);

impl FromRequestParts<AppContext> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppContext,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().copied();
        Ok(Self(extract_client_ip(peer, &parts.headers, &state.config)))
    }
}

/// Axum extractor resolving whether the current request arrived over HTTPS (either configured
/// statically via `config.secure_cookie` or declared via `X-Forwarded-Proto` from a trusted proxy).
#[derive(Debug, Clone, Copy)]
pub struct RequestSecure(pub bool);

impl FromRequestParts<AppContext> for RequestSecure {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppContext,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().copied();
        Ok(Self(is_request_https(peer, &parts.headers, &state.config)))
    }
}

/// Axum extractor exposing `Option<ConnectInfo<SocketAddr>>` safely in Axum 0.8 (where
/// `ConnectInfo` does not implement `OptionalFromRequestParts`).
#[derive(Debug, Clone, Copy)]
pub struct OptionalPeer(pub Option<ConnectInfo<SocketAddr>>);

impl<S> FromRequestParts<S> for OptionalPeer
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(
            parts.extensions.get::<ConnectInfo<SocketAddr>>().copied(),
        ))
    }
}

/// Determines whether the request should use `Secure` cookies and HSTS.
/// Only trusts `X-Forwarded-Proto` when the direct TCP peer is in `config.trusted_proxies`.
pub fn is_request_https(
    peer: Option<ConnectInfo<SocketAddr>>,
    headers: &HeaderMap,
    config: &Config,
) -> bool {
    let peer_trusted = peer
        .map(|c| config.trusted_proxies.contains(&c.0.ip()))
        .unwrap_or(false);
    if peer_trusted {
        if let Some(proto) = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(',').next())
            .map(|s| s.trim().to_ascii_lowercase())
        {
            if proto == "https" {
                return true;
            }
            if proto == "http" {
                return false;
            }
        }
    }
    config.secure_cookie
}

/// Applies strict security headers (CSP, nosniff, DENY framing, Referrer-Policy, Permissions-Policy, HSTS)
/// and attaches a unique `X-Request-Id` to every response.
pub async fn security_headers_middleware(
    State(ctx): State<AppContext>,
    req: Request,
    next: Next,
) -> Response {
    let request_id = Uuid::now_v7().to_string();
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().copied();
    let is_https = is_request_https(peer, req.headers(), &ctx.config);
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();

    if !headers.contains_key("x-request-id") {
        if let Ok(val) = HeaderValue::from_str(&request_id) {
            headers.insert("x-request-id", val);
        }
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if !headers.contains_key(header::X_FRAME_OPTIONS) {
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    }
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    if !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP_POLICY),
        );
    }
    if is_https {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    resp
}

/// Extracts the client IP safely: `X-Forwarded-For` / `X-Real-IP` are ONLY trusted when the direct
/// TCP peer is listed in `config.trusted_proxies`. Walks `X-Forwarded-For` from RIGHT to LEFT
/// skipping trusted proxies so clients cannot spoof a leftmost IP to bypass rate limits.
pub fn extract_client_ip(
    peer: Option<ConnectInfo<SocketAddr>>,
    headers: &HeaderMap,
    config: &Config,
) -> String {
    let peer_ip = peer.map(|c| c.0.ip());
    if let Some(ip) = peer_ip {
        if config.trusted_proxies.contains(&ip) {
            if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
                let mut rightmost_valid: Option<IpAddr> = None;
                for raw in xff.rsplit(',').map(str::trim).filter(|s| !s.is_empty()) {
                    if let Ok(parsed) = raw.parse::<IpAddr>() {
                        if rightmost_valid.is_none() {
                            rightmost_valid = Some(parsed);
                        }
                        if !config.trusted_proxies.contains(&parsed) {
                            return parsed.to_string();
                        }
                    }
                }
                if let Some(xri) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
                    if let Ok(parsed) = xri.trim().parse::<IpAddr>() {
                        return parsed.to_string();
                    }
                }
                if let Some(fallback) = rightmost_valid {
                    return fallback.to_string();
                }
            }
            if let Some(xri) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
                if let Ok(parsed) = xri.trim().parse::<IpAddr>() {
                    return parsed.to_string();
                }
            }
        }
        return ip.to_string();
    }
    "127.0.0.1".to_string()
}

/// Verifies same-origin `Origin` header (supports both HTTP/1.1 `Host` and HTTP/2 `:authority`).
pub fn verify_same_origin(headers: &HeaderMap, uri_authority: Option<&str>) -> bool {
    verify_same_origin_with_scheme(headers, uri_authority, None)
}

/// Verifies same-origin `Origin` header AND enforces matching scheme (`https://` vs `http://`)
/// when the request is known to have arrived over HTTPS (blocks cross-scheme downgrade).
pub fn verify_same_origin_strict(
    peer: Option<ConnectInfo<SocketAddr>>,
    headers: &HeaderMap,
    uri_authority: Option<&str>,
    config: &Config,
) -> bool {
    let expected_https = if is_request_https(peer, headers, config) {
        Some(true)
    } else {
        None
    };
    verify_same_origin_with_scheme(headers, uri_authority, expected_https)
}

fn verify_same_origin_with_scheme(
    headers: &HeaderMap,
    uri_authority: Option<&str>,
    require_https_scheme: Option<bool>,
) -> bool {
    let Some(origin_raw) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let (origin_is_https, rest) = if let Some(r) = origin_raw.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = origin_raw.strip_prefix("http://") {
        (false, r)
    } else {
        return false;
    };
    if require_https_scheme == Some(true) && !origin_is_https {
        return false;
    }
    let origin_host = rest
        .split('/')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if origin_host.is_empty() {
        return false;
    }
    let expected_host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .or(uri_authority)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if expected_host.is_empty() {
        return false;
    }
    origin_host == expected_host
}
