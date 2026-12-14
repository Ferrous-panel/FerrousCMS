use crate::error::CoreError;
use crate::i18n::SUPPORTED_LOCALES;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const CMS_VERSION: &str = env!("CARGO_PKG_VERSION");

/// All valid toggleable site module identifiers.
pub const VALID_MODULES: &[&str] = &["news", "shop", "company", "portfolio"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SiteProfile {
    News,
    Shop,
    Company,
    Portfolio,
}

impl SiteProfile {
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "news" | "blog" => Ok(Self::News),
            "shop" | "store" | "ecommerce" => Ok(Self::Shop),
            "company" | "landing" | "corporate" => Ok(Self::Company),
            "portfolio" | "agency" => Ok(Self::Portfolio),
            other => Err(CoreError::Validation(format!(
                "invalid site profile '{other}'; expected news, shop, company, or portfolio"
            ))),
        }
    }

    pub const fn module_id(self) -> &'static str {
        match self {
            Self::News => "news",
            Self::Shop => "shop",
            Self::Company => "company",
            Self::Portfolio => "portfolio",
        }
    }

    pub const fn default_theme(self) -> &'static str {
        match self {
            Self::News => "ferrous-press",
            Self::Shop => "ferrous-atelier",
            Self::Company => "ferrous-foundry",
            Self::Portfolio => "ferrous-folio",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteSettings {
    pub site_title: String,
    pub site_tagline: String,
    pub public_url: String,
    pub default_locale: String,
    pub enabled_locales: Vec<String>,
    pub active_modules: Vec<String>,
    pub active_theme: String,
    pub installed_at: Option<DateTime<Utc>>,
}

impl Default for SiteSettings {
    fn default() -> Self {
        Self {
            site_title: "FerrousCMS".to_string(),
            site_tagline: "Pure-Rust Open-Source CMS".to_string(),
            public_url: "http://127.0.0.1:8080".to_string(),
            default_locale: "vi".to_string(),
            enabled_locales: vec!["vi".to_string(), "en".to_string()],
            active_modules: vec!["news".to_string()],
            active_theme: "ferrous-press".to_string(),
            installed_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleDescriptor {
    pub id: String,
    pub name_vi: String,
    pub name_en: String,
    pub description_vi: String,
    pub description_en: String,
    pub default_theme: String,
    pub enabled: bool,
}

pub fn catalog_modules(active_modules: &[String]) -> Vec<ModuleDescriptor> {
    let entries = [
        (
            ferrous_cms_mod_news::MODULE_META.id,
            ferrous_cms_mod_news::MODULE_META.name_vi,
            ferrous_cms_mod_news::MODULE_META.name_en,
            ferrous_cms_mod_news::MODULE_META.description_vi,
            ferrous_cms_mod_news::MODULE_META.description_en,
            ferrous_cms_mod_news::MODULE_META.default_theme,
        ),
        (
            ferrous_cms_mod_shop::MODULE_META.id,
            ferrous_cms_mod_shop::MODULE_META.name_vi,
            ferrous_cms_mod_shop::MODULE_META.name_en,
            ferrous_cms_mod_shop::MODULE_META.description_vi,
            ferrous_cms_mod_shop::MODULE_META.description_en,
            ferrous_cms_mod_shop::MODULE_META.default_theme,
        ),
        (
            ferrous_cms_mod_company::MODULE_META.id,
            ferrous_cms_mod_company::MODULE_META.name_vi,
            ferrous_cms_mod_company::MODULE_META.name_en,
            ferrous_cms_mod_company::MODULE_META.description_vi,
            ferrous_cms_mod_company::MODULE_META.description_en,
            ferrous_cms_mod_company::MODULE_META.default_theme,
        ),
        (
            ferrous_cms_mod_portfolio::MODULE_META.id,
            ferrous_cms_mod_portfolio::MODULE_META.name_vi,
            ferrous_cms_mod_portfolio::MODULE_META.name_en,
            ferrous_cms_mod_portfolio::MODULE_META.description_vi,
            ferrous_cms_mod_portfolio::MODULE_META.description_en,
            ferrous_cms_mod_portfolio::MODULE_META.default_theme,
        ),
    ];

    entries
        .into_iter()
        .map(
            |(id, name_vi, name_en, description_vi, description_en, default_theme)| {
                ModuleDescriptor {
                    id: id.to_string(),
                    name_vi: name_vi.to_string(),
                    name_en: name_en.to_string(),
                    description_vi: description_vi.to_string(),
                    description_en: description_en.to_string(),
                    default_theme: default_theme.to_string(),
                    enabled: active_modules.iter().any(|m| m == id),
                }
            },
        )
        .collect()
}

#[derive(Clone)]
pub struct UserRecord {
    pub id: String,
    pub email: String,
    pub username: String,
    pub display_name: String,
    pub password_hash: String,
    pub bio: String,
    pub locale: String,
    pub is_active: bool,
    pub totp_secret_enc: Option<String>,
    pub totp_enabled: bool,
    pub totp_recovery_hashes: Vec<String>,
    pub failed_login_count: i64,
    pub locked_until: Option<DateTime<Utc>>,
    pub last_login_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl std::fmt::Debug for UserRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserRecord")
            .field("id", &self.id)
            .field("username", &self.username)
            .field("email", &self.email)
            .field("is_active", &self.is_active)
            .field("totp_enabled", &self.totp_enabled)
            .field("password_hash", &"[REDACTED]")
            .field(
                "totp_secret_enc",
                &self.totp_secret_enc.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicUser {
    pub id: String,
    pub email: String,
    pub username: String,
    pub display_name: String,
    pub bio: String,
    pub locale: String,
    pub is_active: bool,
    pub totp_enabled: bool,
    pub roles: Vec<String>,
    pub permissions: Vec<String>,
    pub last_login_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl PublicUser {
    pub fn has_permission(&self, required: &str) -> bool {
        self.permissions.iter().any(|p| p == "*" || p == required)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleWithPermissions {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub is_system: bool,
    pub permissions: Vec<String>,
}

#[derive(Clone)]
pub struct SessionRecord {
    pub id: String,
    pub user_id: String,
    pub token_hash: String,
    pub csrf_token: String,
    pub totp_verified: bool,
    pub ip_addr: String,
    pub user_agent: String,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

impl std::fmt::Debug for SessionRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionRecord")
            .field("id", &self.id)
            .field("user_id", &self.user_id)
            .field("totp_verified", &self.totp_verified)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSession {
    pub id: String,
    pub ip_addr: String,
    pub user_agent: String,
    pub totp_verified: bool,
    pub is_current: bool,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditLogItem {
    pub id: String,
    pub actor_user_id: Option<String>,
    pub actor_label: String,
    pub ip_addr: String,
    pub action: String,
    pub resource_type: String,
    pub resource_id: String,
    pub details: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthStatus {
    pub status: String,
    pub service: String,
    pub version: String,
    pub db: String,
    pub db_driver: String,
    pub installed: bool,
    pub uptime_seconds: u64,
    pub active_modules: Vec<String>,
    pub active_theme: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemOverview {
    pub version: String,
    pub db_driver: String,
    pub uptime_seconds: u64,
    pub total_users: i64,
    pub active_users: i64,
    pub total_roles: i64,
    pub active_sessions: i64,
    pub audit_events_count: i64,
    pub settings: SiteSettings,
    pub modules: Vec<ModuleDescriptor>,
    pub recent_audit: Vec<AuditLogItem>,
}

// ============================================================================
// Strict Input Validators (no panics, no regex backtracking)
// ============================================================================

pub fn validate_username(raw: &str) -> Result<String, CoreError> {
    let s = raw.trim().to_ascii_lowercase();
    if s.len() < 3 || s.len() > 32 {
        return Err(CoreError::Validation(
            "username must be 3..=32 characters".to_string(),
        ));
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        return Err(CoreError::Validation(
            "username may only contain lowercase letters, digits, '_' and '-'".to_string(),
        ));
    }
    if !s
        .chars()
        .next()
        .map(|c| c.is_ascii_lowercase())
        .unwrap_or(false)
    {
        return Err(CoreError::Validation(
            "username must start with a lowercase ASCII letter".to_string(),
        ));
    }
    Ok(s)
}

pub fn validate_email(raw: &str) -> Result<String, CoreError> {
    let s = raw.trim().to_ascii_lowercase();
    if s.len() < 5 || s.len() > 254 || s.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::Validation("invalid email address".to_string()));
    }
    let Some((local, domain)) = s.split_once('@') else {
        return Err(CoreError::Validation("email must contain '@'".to_string()));
    };
    if local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err(CoreError::Validation("invalid email address".to_string()));
    }
    Ok(s)
}

pub fn validate_password(raw: &str) -> Result<(), CoreError> {
    if raw.len() < 10 {
        return Err(CoreError::Validation(
            "password must be at least 10 characters long".to_string(),
        ));
    }
    if raw.len() > 128 {
        return Err(CoreError::Validation(
            "password must be at most 128 characters long".to_string(),
        ));
    }
    if raw.chars().any(char::is_control) {
        return Err(CoreError::Validation(
            "password must not contain control characters".to_string(),
        ));
    }
    Ok(())
}

pub fn validate_display_name(raw: &str) -> Result<String, CoreError> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 100 || s.chars().any(char::is_control) {
        return Err(CoreError::Validation(
            "display name must be 1..=100 printable characters".to_string(),
        ));
    }
    Ok(s.to_string())
}

pub fn validate_site_title(raw: &str) -> Result<String, CoreError> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 120 || s.chars().any(char::is_control) {
        return Err(CoreError::Validation(
            "site title must be 1..=120 printable characters".to_string(),
        ));
    }
    Ok(s.to_string())
}

pub fn validate_public_url(raw: &str) -> Result<String, CoreError> {
    let s = raw.trim().trim_end_matches('/');
    if s.is_empty()
        || s.len() > 255
        || (!s.starts_with("http://") && !s.starts_with("https://"))
        || s.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(CoreError::Validation(
            "public URL must start with http:// or https://".to_string(),
        ));
    }
    Ok(s.to_string())
}

pub fn validate_locale_code(raw: &str) -> Result<String, CoreError> {
    let s = raw.trim().to_ascii_lowercase();
    if !SUPPORTED_LOCALES.contains(&s.as_str()) {
        return Err(CoreError::Validation(format!(
            "unsupported locale '{s}'; supported: {}",
            SUPPORTED_LOCALES.join(", ")
        )));
    }
    Ok(s)
}

pub fn validate_modules_list(modules: &[String]) -> Result<Vec<String>, CoreError> {
    let mut clean = Vec::new();
    for m in modules {
        let low = m.trim().to_ascii_lowercase();
        if !VALID_MODULES.contains(&low.as_str()) {
            return Err(CoreError::Validation(format!(
                "unknown module '{low}'; allowed: {}",
                VALID_MODULES.join(", ")
            )));
        }
        if !clean.contains(&low) {
            clean.push(low);
        }
    }
    Ok(clean)
}
