use crate::db::DbPool;
use crate::error::CoreError;
use crate::models::{
    catalog_modules, validate_display_name, validate_email, validate_locale_code,
    validate_modules_list, validate_public_url, validate_site_title, validate_username,
    AuditLogItem, PublicSession, PublicUser, RoleWithPermissions, SessionRecord, SiteProfile,
    SiteSettings, SystemOverview, UserRecord, CMS_VERSION,
};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

pub fn new_id() -> String {
    Uuid::now_v7().to_string()
}

fn parse_dt(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn parse_opt_dt(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.and_then(|s| {
        DateTime::parse_from_rfc3339(&s)
            .ok()
            .map(|d| d.with_timezone(&Utc))
    })
}

#[derive(Debug, Clone)]
pub struct InitialInstallParams {
    pub site_title: String,
    pub site_tagline: String,
    pub public_url: String,
    pub default_locale: String,
    pub profile: SiteProfile,
    pub admin_username: String,
    pub admin_email: String,
    pub admin_display_name: String,
    pub admin_password_hash: String,
    pub ip_addr: String,
}

#[derive(Debug, Clone)]
pub struct CreateUserParams {
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub password_hash: String,
    pub bio: String,
    pub locale: String,
    pub is_active: bool,
    pub role_slugs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct UpdateUserParams {
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub bio: Option<String>,
    pub locale: Option<String>,
    pub is_active: Option<bool>,
    pub role_slugs: Option<Vec<String>>,
}

impl DbPool {
    // ========================================================================
    // Site Settings & Initial Installation
    // ========================================================================

    pub async fn get_setting_raw(&self, key: &str) -> Result<Option<Value>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let row: Option<(String,)> =
                    sqlx::query_as("SELECT value_json FROM site_settings WHERE key = ?1")
                        .bind(key)
                        .fetch_optional(pool)
                        .await?;
                match row {
                    Some((raw,)) => {
                        let v: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
                        Ok(Some(v))
                    }
                    None => Ok(None),
                }
            }
            Self::Postgres(pool) => {
                let row: Option<(Value,)> =
                    sqlx::query_as("SELECT value_json FROM site_settings WHERE key = $1")
                        .bind(key)
                        .fetch_optional(pool)
                        .await?;
                Ok(row.map(|(v,)| v))
            }
        }
    }

    pub async fn upsert_setting(
        &self,
        key: &str,
        value: &Value,
        updated_by: Option<&str>,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let raw = serde_json::to_string(value)
                    .map_err(|e| CoreError::Internal(format!("serialize setting: {e}")))?;
                sqlx::query(
                    "INSERT INTO site_settings (key, value_json, updated_at, updated_by)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(key) DO UPDATE SET
                        value_json = excluded.value_json,
                        updated_at = excluded.updated_at,
                        updated_by = excluded.updated_by",
                )
                .bind(key)
                .bind(raw)
                .bind(now.to_rfc3339())
                .bind(updated_by)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO site_settings (key, value_json, updated_at, updated_by)
                     VALUES ($1, $2, $3, $4)
                     ON CONFLICT (key) DO UPDATE SET
                        value_json = EXCLUDED.value_json,
                        updated_at = EXCLUDED.updated_at,
                        updated_by = EXCLUDED.updated_by",
                )
                .bind(key)
                .bind(value)
                .bind(now)
                .bind(updated_by)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn get_site_settings(
        &self,
        fallback_public_url: &str,
    ) -> Result<SiteSettings, CoreError> {
        let mut settings = SiteSettings {
            public_url: fallback_public_url.to_string(),
            ..SiteSettings::default()
        };
        if let Some(val) = self.get_setting_raw("site.core").await? {
            if let Ok(parsed) = serde_json::from_value::<SiteSettings>(val) {
                settings = parsed;
            }
        }
        Ok(settings)
    }

    pub async fn is_installed(&self) -> Result<bool, CoreError> {
        let settings = self.get_site_settings("http://127.0.0.1:8080").await?;
        Ok(settings.installed_at.is_some())
    }

    pub async fn save_site_settings(
        &self,
        incoming: SiteSettings,
        actor_id: Option<&str>,
    ) -> Result<SiteSettings, CoreError> {
        let site_title = validate_site_title(&incoming.site_title)?;
        let public_url = validate_public_url(&incoming.public_url)?;
        let default_locale = validate_locale_code(&incoming.default_locale)?;
        let mut enabled_locales = Vec::new();
        for loc in &incoming.enabled_locales {
            let norm = validate_locale_code(loc)?;
            if !enabled_locales.contains(&norm) {
                enabled_locales.push(norm);
            }
        }
        if !enabled_locales.contains(&default_locale) {
            enabled_locales.push(default_locale.clone());
        }
        let active_modules = validate_modules_list(&incoming.active_modules)?;
        let tagline = incoming.site_tagline.trim();
        if tagline.len() > 240 || tagline.chars().any(char::is_control) {
            return Err(CoreError::Validation(
                "site tagline must be at most 240 printable characters".to_string(),
            ));
        }

        let current = self.get_site_settings(&public_url).await?;
        let clean = SiteSettings {
            site_title,
            site_tagline: tagline.to_string(),
            public_url,
            default_locale,
            enabled_locales,
            active_modules,
            active_theme: if incoming.active_theme.trim().is_empty() {
                current.active_theme
            } else {
                incoming.active_theme.trim().to_string()
            },
            installed_at: current.installed_at,
        };
        let val = serde_json::to_value(&clean)
            .map_err(|e| CoreError::Internal(format!("serialize site settings: {e}")))?;
        self.upsert_setting("site.core", &val, actor_id).await?;
        Ok(clean)
    }

    /// Atomically completes initial setup (fails with `Conflict` if already installed).
    pub async fn complete_initial_setup(
        &self,
        params: InitialInstallParams,
    ) -> Result<(PublicUser, SiteSettings), CoreError> {
        let site_title = validate_site_title(&params.site_title)?;
        let public_url = validate_public_url(&params.public_url)?;
        let default_locale = validate_locale_code(&params.default_locale)?;
        let username = validate_username(&params.admin_username)?;
        let email = validate_email(&params.admin_email)?;
        let display_name = validate_display_name(&params.admin_display_name)?;
        let tagline = params.site_tagline.trim().to_string();
        if tagline.len() > 240 || tagline.chars().any(char::is_control) {
            return Err(CoreError::Validation(
                "site tagline must be at most 240 printable characters".to_string(),
            ));
        }

        let now = Utc::now();
        let user_id = new_id();
        let audit_id = new_id();
        let settings = SiteSettings {
            site_title,
            site_tagline: if tagline.is_empty() {
                "Pure-Rust Open-Source CMS".to_string()
            } else {
                tagline
            },
            public_url,
            default_locale: default_locale.clone(),
            enabled_locales: vec!["vi".to_string(), "en".to_string()],
            active_modules: vec![params.profile.module_id().to_string()],
            active_theme: params.profile.default_theme().to_string(),
            installed_at: Some(now),
        };
        let settings_val = serde_json::to_value(&settings)
            .map_err(|e| CoreError::Internal(format!("serialize initial settings: {e}")))?;
        let audit_details = json!({
            "profile": params.profile.module_id(),
            "defaultLocale": default_locale,
            "theme": settings.active_theme,
        });

        match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                let existing: Option<(String,)> =
                    sqlx::query_as("SELECT key FROM site_settings WHERE key = 'site.core'")
                        .fetch_optional(&mut *tx)
                        .await?;
                if existing.is_some() {
                    return Err(CoreError::Conflict(
                        "FerrousCMS is already installed".to_string(),
                    ));
                }
                let settings_raw = serde_json::to_string(&settings_val)
                    .map_err(|e| CoreError::Internal(format!("serialize settings: {e}")))?;
                let now_str = now.to_rfc3339();

                sqlx::query(
                    "INSERT INTO users (
                        id, email, username, display_name, password_hash, bio, locale,
                        is_active, totp_enabled, totp_recovery_hashes_json, failed_login_count,
                        created_at, updated_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, '', ?6, 1, 0, '[]', 0, ?7, ?7)",
                )
                .bind(&user_id)
                .bind(&email)
                .bind(&username)
                .bind(&display_name)
                .bind(&params.admin_password_hash)
                .bind(&default_locale)
                .bind(&now_str)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO user_roles (user_id, role_id) VALUES (?1, 'role_super_admin')",
                )
                .bind(&user_id)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO site_settings (key, value_json, updated_at, updated_by)
                     VALUES ('site.core', ?1, ?2, ?3)",
                )
                .bind(&settings_raw)
                .bind(&now_str)
                .bind(&user_id)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO audit_logs (
                        id, actor_user_id, actor_label, ip_addr, action,
                        resource_type, resource_id, details_json, created_at
                    ) VALUES (?1, ?2, ?3, ?4, 'setup.completed', 'site', 'site.core', ?5, ?6)",
                )
                .bind(&audit_id)
                .bind(&user_id)
                .bind(&username)
                .bind(&params.ip_addr)
                .bind(audit_details.to_string())
                .bind(&now_str)
                .execute(&mut *tx)
                .await?;

                tx.commit().await?;
            }
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                let existing: Option<(String,)> = sqlx::query_as(
                    "SELECT key FROM site_settings WHERE key = 'site.core' FOR UPDATE",
                )
                .fetch_optional(&mut *tx)
                .await?;
                if existing.is_some() {
                    return Err(CoreError::Conflict(
                        "FerrousCMS is already installed".to_string(),
                    ));
                }

                sqlx::query(
                    "INSERT INTO users (
                        id, email, username, display_name, password_hash, bio, locale,
                        is_active, totp_enabled, totp_recovery_hashes_json, failed_login_count,
                        created_at, updated_at
                    ) VALUES ($1, $2, $3, $4, $5, '', $6, TRUE, FALSE, '[]'::jsonb, 0, $7, $7)",
                )
                .bind(&user_id)
                .bind(&email)
                .bind(&username)
                .bind(&display_name)
                .bind(&params.admin_password_hash)
                .bind(&default_locale)
                .bind(now)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO user_roles (user_id, role_id) VALUES ($1, 'role_super_admin')",
                )
                .bind(&user_id)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO site_settings (key, value_json, updated_at, updated_by)
                     VALUES ('site.core', $1, $2, $3)",
                )
                .bind(&settings_val)
                .bind(now)
                .bind(&user_id)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO audit_logs (
                        id, actor_user_id, actor_label, ip_addr, action,
                        resource_type, resource_id, details_json, created_at
                    ) VALUES ($1, $2, $3, $4, 'setup.completed', 'site', 'site.core', $5, $6)",
                )
                .bind(&audit_id)
                .bind(&user_id)
                .bind(&username)
                .bind(&params.ip_addr)
                .bind(&audit_details)
                .bind(now)
                .execute(&mut *tx)
                .await?;

                tx.commit().await?;
            }
        }

        let public_user = self
            .get_public_user(&user_id)
            .await?
            .ok_or_else(|| CoreError::Internal("created admin user missing".into()))?;
        Ok((public_user, settings))
    }

    // ========================================================================
    // Users & RBAC
    // ========================================================================

    pub async fn find_user_by_identifier(
        &self,
        identifier: &str,
    ) -> Result<Option<UserRecord>, CoreError> {
        let clean = identifier.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return Ok(None);
        }
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, email, username, display_name, password_hash, bio, locale,
                            is_active, totp_secret_enc, totp_enabled, totp_recovery_hashes_json,
                            failed_login_count, locked_until, last_login_at, created_at, updated_at
                     FROM users WHERE username = ?1 OR email = ?1 LIMIT 1",
                )
                .bind(&clean)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_sqlite_user(&r)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, email, username, display_name, password_hash, bio, locale,
                            is_active, totp_secret_enc, totp_enabled, totp_recovery_hashes_json,
                            failed_login_count, locked_until, last_login_at, created_at, updated_at
                     FROM users WHERE username = $1 OR email = $1 LIMIT 1",
                )
                .bind(&clean)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_pg_user(&r)))
            }
        }
    }

    pub async fn get_user_by_id(&self, user_id: &str) -> Result<Option<UserRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, email, username, display_name, password_hash, bio, locale,
                            is_active, totp_secret_enc, totp_enabled, totp_recovery_hashes_json,
                            failed_login_count, locked_until, last_login_at, created_at, updated_at
                     FROM users WHERE id = ?1 LIMIT 1",
                )
                .bind(user_id)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_sqlite_user(&r)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, email, username, display_name, password_hash, bio, locale,
                            is_active, totp_secret_enc, totp_enabled, totp_recovery_hashes_json,
                            failed_login_count, locked_until, last_login_at, created_at, updated_at
                     FROM users WHERE id = $1 LIMIT 1",
                )
                .bind(user_id)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_pg_user(&r)))
            }
        }
    }

    pub async fn get_user_roles_and_permissions(
        &self,
        user_id: &str,
    ) -> Result<(Vec<String>, Vec<String>), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let roles: Vec<(String,)> = sqlx::query_as(
                    "SELECT r.slug FROM roles r
                     INNER JOIN user_roles ur ON ur.role_id = r.id
                     WHERE ur.user_id = ?1 ORDER BY r.slug ASC",
                )
                .bind(user_id)
                .fetch_all(pool)
                .await?;
                let perms: Vec<(String,)> = sqlx::query_as(
                    "SELECT DISTINCT rp.permission FROM role_permissions rp
                     INNER JOIN user_roles ur ON ur.role_id = rp.role_id
                     WHERE ur.user_id = ?1 ORDER BY rp.permission ASC",
                )
                .bind(user_id)
                .fetch_all(pool)
                .await?;
                Ok((
                    roles.into_iter().map(|(s,)| s).collect(),
                    perms.into_iter().map(|(s,)| s).collect(),
                ))
            }
            Self::Postgres(pool) => {
                let roles: Vec<(String,)> = sqlx::query_as(
                    "SELECT r.slug FROM roles r
                     INNER JOIN user_roles ur ON ur.role_id = r.id
                     WHERE ur.user_id = $1 ORDER BY r.slug ASC",
                )
                .bind(user_id)
                .fetch_all(pool)
                .await?;
                let perms: Vec<(String,)> = sqlx::query_as(
                    "SELECT DISTINCT rp.permission FROM role_permissions rp
                     INNER JOIN user_roles ur ON ur.role_id = rp.role_id
                     WHERE ur.user_id = $1 ORDER BY rp.permission ASC",
                )
                .bind(user_id)
                .fetch_all(pool)
                .await?;
                Ok((
                    roles.into_iter().map(|(s,)| s).collect(),
                    perms.into_iter().map(|(s,)| s).collect(),
                ))
            }
        }
    }

    pub async fn to_public_user(&self, rec: UserRecord) -> Result<PublicUser, CoreError> {
        let (roles, permissions) = self.get_user_roles_and_permissions(&rec.id).await?;
        Ok(PublicUser {
            id: rec.id,
            email: rec.email,
            username: rec.username,
            display_name: rec.display_name,
            bio: rec.bio,
            locale: rec.locale,
            is_active: rec.is_active,
            totp_enabled: rec.totp_enabled,
            roles,
            permissions,
            last_login_at: rec.last_login_at,
            created_at: rec.created_at,
        })
    }

    pub async fn get_public_user(&self, user_id: &str) -> Result<Option<PublicUser>, CoreError> {
        let Some(rec) = self.get_user_by_id(user_id).await? else {
            return Ok(None);
        };
        Ok(Some(self.to_public_user(rec).await?))
    }

    pub async fn list_users(&self) -> Result<Vec<PublicUser>, CoreError> {
        let records = match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, email, username, display_name, password_hash, bio, locale,
                            is_active, totp_secret_enc, totp_enabled, totp_recovery_hashes_json,
                            failed_login_count, locked_until, last_login_at, created_at, updated_at
                     FROM users ORDER BY created_at ASC",
                )
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_sqlite_user).collect::<Vec<_>>()
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, email, username, display_name, password_hash, bio, locale,
                            is_active, totp_secret_enc, totp_enabled, totp_recovery_hashes_json,
                            failed_login_count, locked_until, last_login_at, created_at, updated_at
                     FROM users ORDER BY created_at ASC",
                )
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_pg_user).collect::<Vec<_>>()
            }
        };

        let mut out = Vec::with_capacity(records.len());
        for rec in records {
            out.push(self.to_public_user(rec).await?);
        }
        Ok(out)
    }

    pub async fn list_roles_with_permissions(&self) -> Result<Vec<RoleWithPermissions>, CoreError> {
        let roles: Vec<(String, String, String, String, bool)> = match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name, description, is_system FROM roles ORDER BY id ASC",
                )
                .fetch_all(pool)
                .await?;
                rows.iter()
                    .map(|r| {
                        let sys: i64 = r.try_get("is_system").unwrap_or(0);
                        (
                            r.try_get("id").unwrap_or_default(),
                            r.try_get("slug").unwrap_or_default(),
                            r.try_get("name").unwrap_or_default(),
                            r.try_get("description").unwrap_or_default(),
                            sys != 0,
                        )
                    })
                    .collect()
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name, description, is_system FROM roles ORDER BY id ASC",
                )
                .fetch_all(pool)
                .await?;
                rows.iter()
                    .map(|r| {
                        (
                            r.try_get("id").unwrap_or_default(),
                            r.try_get("slug").unwrap_or_default(),
                            r.try_get("name").unwrap_or_default(),
                            r.try_get("description").unwrap_or_default(),
                            r.try_get("is_system").unwrap_or(false),
                        )
                    })
                    .collect()
            }
        };

        let mut out = Vec::with_capacity(roles.len());
        for (id, slug, name, description, is_system) in roles {
            let perms: Vec<(String,)> = match self {
                Self::Sqlite(pool) => {
                    sqlx::query_as(
                        "SELECT permission FROM role_permissions WHERE role_id = ?1 ORDER BY permission ASC",
                    )
                    .bind(&id)
                    .fetch_all(pool)
                    .await?
                }
                Self::Postgres(pool) => {
                    sqlx::query_as(
                        "SELECT permission FROM role_permissions WHERE role_id = $1 ORDER BY permission ASC",
                    )
                    .bind(&id)
                    .fetch_all(pool)
                    .await?
                }
            };
            out.push(RoleWithPermissions {
                id,
                slug,
                name,
                description,
                is_system,
                permissions: perms.into_iter().map(|(p,)| p).collect(),
            });
        }
        Ok(out)
    }

    pub async fn create_user(&self, params: CreateUserParams) -> Result<PublicUser, CoreError> {
        let username = validate_username(&params.username)?;
        let email = validate_email(&params.email)?;
        let display_name = validate_display_name(&params.display_name)?;
        let locale = validate_locale_code(&params.locale)?;
        let bio = params.bio.trim();
        if bio.len() > 500 || bio.chars().any(char::is_control) {
            return Err(CoreError::Validation(
                "bio must be at most 500 printable characters".to_string(),
            ));
        }

        let role_ids = self.resolve_role_ids(&params.role_slugs).await?;
        if role_ids.is_empty() {
            return Err(CoreError::Validation(
                "at least one valid role must be assigned".to_string(),
            ));
        }

        let user_id = new_id();
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                let now_str = now.to_rfc3339();
                sqlx::query(
                    "INSERT INTO users (
                        id, email, username, display_name, password_hash, bio, locale,
                        is_active, totp_enabled, totp_recovery_hashes_json, failed_login_count,
                        created_at, updated_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, '[]', 0, ?9, ?9)",
                )
                .bind(&user_id)
                .bind(&email)
                .bind(&username)
                .bind(&display_name)
                .bind(&params.password_hash)
                .bind(bio)
                .bind(&locale)
                .bind(if params.is_active { 1_i64 } else { 0_i64 })
                .bind(&now_str)
                .execute(&mut *tx)
                .await?;

                for role_id in &role_ids {
                    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?1, ?2)")
                        .bind(&user_id)
                        .bind(role_id)
                        .execute(&mut *tx)
                        .await?;
                }
                tx.commit().await?;
            }
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                sqlx::query(
                    "INSERT INTO users (
                        id, email, username, display_name, password_hash, bio, locale,
                        is_active, totp_enabled, totp_recovery_hashes_json, failed_login_count,
                        created_at, updated_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, FALSE, '[]'::jsonb, 0, $9, $9)",
                )
                .bind(&user_id)
                .bind(&email)
                .bind(&username)
                .bind(&display_name)
                .bind(&params.password_hash)
                .bind(bio)
                .bind(&locale)
                .bind(params.is_active)
                .bind(now)
                .execute(&mut *tx)
                .await?;

                for role_id in &role_ids {
                    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2)")
                        .bind(&user_id)
                        .bind(role_id)
                        .execute(&mut *tx)
                        .await?;
                }
                tx.commit().await?;
            }
        }

        self.get_public_user(&user_id)
            .await?
            .ok_or_else(|| CoreError::Internal("created user not found".into()))
    }

    pub async fn update_user(
        &self,
        target_user_id: &str,
        actor_user_id: &str,
        params: UpdateUserParams,
    ) -> Result<PublicUser, CoreError> {
        let existing = self
            .get_user_by_id(target_user_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("user not found".to_string()))?;

        let display_name = match params.display_name {
            Some(v) => validate_display_name(&v)?,
            None => existing.display_name.clone(),
        };
        let email = match params.email {
            Some(v) => validate_email(&v)?,
            None => existing.email.clone(),
        };
        let bio = match params.bio {
            Some(v) => {
                let t = v.trim();
                if t.len() > 500 || t.chars().any(char::is_control) {
                    return Err(CoreError::Validation(
                        "bio must be at most 500 printable characters".to_string(),
                    ));
                }
                t.to_string()
            }
            None => existing.bio.clone(),
        };
        let locale = match params.locale {
            Some(v) => validate_locale_code(&v)?,
            None => existing.locale.clone(),
        };
        let is_active = params.is_active.unwrap_or(existing.is_active);

        if target_user_id == actor_user_id && !is_active {
            return Err(CoreError::Validation(
                "cannot deactivate your own account".to_string(),
            ));
        }

        let resolved_roles = match params.role_slugs {
            Some(ref slugs) => {
                let ids = self.resolve_role_ids(slugs).await?;
                if ids.is_empty() {
                    return Err(CoreError::Validation(
                        "at least one valid role is required".to_string(),
                    ));
                }
                Some(ids)
            }
            None => None,
        };

        // Guard against removing or deactivating the last active super_admin.
        let removes_super = resolved_roles
            .as_ref()
            .map(|ids| !ids.iter().any(|r| r == "role_super_admin"))
            .unwrap_or(false);
        if (!is_active || removes_super) && self.is_last_active_super_admin(target_user_id).await? {
            return Err(CoreError::Conflict(
                "cannot demote or deactivate the last active super_admin".to_string(),
            ));
        }

        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                sqlx::query(
                    "UPDATE users SET email = ?1, display_name = ?2, bio = ?3, locale = ?4,
                                      is_active = ?5, updated_at = ?6
                     WHERE id = ?7",
                )
                .bind(&email)
                .bind(&display_name)
                .bind(&bio)
                .bind(&locale)
                .bind(if is_active { 1_i64 } else { 0_i64 })
                .bind(now.to_rfc3339())
                .bind(target_user_id)
                .execute(&mut *tx)
                .await?;

                if let Some(role_ids) = resolved_roles {
                    sqlx::query("DELETE FROM user_roles WHERE user_id = ?1")
                        .bind(target_user_id)
                        .execute(&mut *tx)
                        .await?;
                    for rid in role_ids {
                        sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?1, ?2)")
                            .bind(target_user_id)
                            .bind(rid)
                            .execute(&mut *tx)
                            .await?;
                    }
                }
                if !is_active {
                    sqlx::query("DELETE FROM sessions WHERE user_id = ?1")
                        .bind(target_user_id)
                        .execute(&mut *tx)
                        .await?;
                }
                tx.commit().await?;
            }
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                sqlx::query(
                    "UPDATE users SET email = $1, display_name = $2, bio = $3, locale = $4,
                                      is_active = $5, updated_at = $6
                     WHERE id = $7",
                )
                .bind(&email)
                .bind(&display_name)
                .bind(&bio)
                .bind(&locale)
                .bind(is_active)
                .bind(now)
                .bind(target_user_id)
                .execute(&mut *tx)
                .await?;

                if let Some(role_ids) = resolved_roles {
                    sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
                        .bind(target_user_id)
                        .execute(&mut *tx)
                        .await?;
                    for rid in role_ids {
                        sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2)")
                            .bind(target_user_id)
                            .bind(rid)
                            .execute(&mut *tx)
                            .await?;
                    }
                }
                if !is_active {
                    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
                        .bind(target_user_id)
                        .execute(&mut *tx)
                        .await?;
                }
                tx.commit().await?;
            }
        }

        self.get_public_user(target_user_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("user not found".to_string()))
    }

    pub async fn delete_user(
        &self,
        target_user_id: &str,
        actor_user_id: &str,
    ) -> Result<(), CoreError> {
        if target_user_id == actor_user_id {
            return Err(CoreError::Validation(
                "cannot delete your own active account".to_string(),
            ));
        }
        if self.get_user_by_id(target_user_id).await?.is_none() {
            return Err(CoreError::NotFound("user not found".to_string()));
        }
        if self.is_last_active_super_admin(target_user_id).await? {
            return Err(CoreError::Conflict(
                "cannot delete the last active super_admin".to_string(),
            ));
        }
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM users WHERE id = ?1")
                    .bind(target_user_id)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM users WHERE id = $1")
                    .bind(target_user_id)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn update_user_password(
        &self,
        user_id: &str,
        new_password_hash: &str,
        revoke_sessions: bool,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                sqlx::query("UPDATE users SET password_hash = ?1, updated_at = ?2 WHERE id = ?3")
                    .bind(new_password_hash)
                    .bind(now.to_rfc3339())
                    .bind(user_id)
                    .execute(&mut *tx)
                    .await?;
                if revoke_sessions {
                    sqlx::query("DELETE FROM sessions WHERE user_id = ?1")
                        .bind(user_id)
                        .execute(&mut *tx)
                        .await?;
                }
                tx.commit().await?;
            }
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                sqlx::query("UPDATE users SET password_hash = $1, updated_at = $2 WHERE id = $3")
                    .bind(new_password_hash)
                    .bind(now)
                    .bind(user_id)
                    .execute(&mut *tx)
                    .await?;
                if revoke_sessions {
                    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
                        .bind(user_id)
                        .execute(&mut *tx)
                        .await?;
                }
                tx.commit().await?;
            }
        }
        Ok(())
    }

    pub async fn record_failed_login(
        &self,
        user_id: &str,
        max_attempts: i64,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let Some(u) = self.get_user_by_id(user_id).await? else {
            return Ok(());
        };
        let next_count = u.failed_login_count.saturating_add(1);
        let lock_until = if next_count >= max_attempts {
            Some(now + Duration::minutes(15))
        } else {
            None
        };
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE users SET failed_login_count = ?1, locked_until = ?2, updated_at = ?3 WHERE id = ?4",
                )
                .bind(next_count)
                .bind(lock_until.map(|t| t.to_rfc3339()))
                .bind(now.to_rfc3339())
                .bind(user_id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE users SET failed_login_count = $1, locked_until = $2, updated_at = $3 WHERE id = $4",
                )
                .bind(next_count)
                .bind(lock_until)
                .bind(now)
                .bind(user_id)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn record_successful_login(&self, user_id: &str) -> Result<(), CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE users SET failed_login_count = 0, locked_until = NULL, last_login_at = ?1, updated_at = ?1 WHERE id = ?2",
                )
                .bind(now.to_rfc3339())
                .bind(user_id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE users SET failed_login_count = 0, locked_until = NULL, last_login_at = $1, updated_at = $1 WHERE id = $2",
                )
                .bind(now)
                .bind(user_id)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    // ========================================================================
    // TOTP 2FA Persistence
    // ========================================================================

    pub async fn store_pending_totp_secret(
        &self,
        user_id: &str,
        encrypted_secret: &str,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("UPDATE users SET totp_secret_enc = ?1, updated_at = ?2 WHERE id = ?3")
                    .bind(encrypted_secret)
                    .bind(now.to_rfc3339())
                    .bind(user_id)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("UPDATE users SET totp_secret_enc = $1, updated_at = $2 WHERE id = $3")
                    .bind(encrypted_secret)
                    .bind(now)
                    .bind(user_id)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn enable_user_totp(
        &self,
        user_id: &str,
        recovery_hashes: &[String],
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let val = serde_json::to_value(recovery_hashes)
            .map_err(|e| CoreError::Internal(format!("serialize recovery hashes: {e}")))?;
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE users SET totp_enabled = 1, totp_recovery_hashes_json = ?1, updated_at = ?2 WHERE id = ?3",
                )
                .bind(val.to_string())
                .bind(now.to_rfc3339())
                .bind(user_id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE users SET totp_enabled = TRUE, totp_recovery_hashes_json = $1, updated_at = $2 WHERE id = $3",
                )
                .bind(&val)
                .bind(now)
                .bind(user_id)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn update_user_recovery_hashes(
        &self,
        user_id: &str,
        recovery_hashes: &[String],
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let val = serde_json::to_value(recovery_hashes)
            .map_err(|e| CoreError::Internal(format!("serialize recovery hashes: {e}")))?;
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE users SET totp_recovery_hashes_json = ?1, updated_at = ?2 WHERE id = ?3",
                )
                .bind(val.to_string())
                .bind(now.to_rfc3339())
                .bind(user_id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE users SET totp_recovery_hashes_json = $1, updated_at = $2 WHERE id = $3",
                )
                .bind(&val)
                .bind(now)
                .bind(user_id)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn disable_user_totp(&self, user_id: &str) -> Result<(), CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE users SET totp_enabled = 0, totp_secret_enc = NULL,
                                      totp_recovery_hashes_json = '[]', updated_at = ?1
                     WHERE id = ?2",
                )
                .bind(now.to_rfc3339())
                .bind(user_id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE users SET totp_enabled = FALSE, totp_secret_enc = NULL,
                                      totp_recovery_hashes_json = '[]'::jsonb, updated_at = $1
                     WHERE id = $2",
                )
                .bind(now)
                .bind(user_id)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    // ========================================================================
    // Sessions
    // ========================================================================

    #[allow(clippy::too_many_arguments)]
    pub async fn create_session(
        &self,
        user_id: &str,
        token_hash: &str,
        csrf_token: &str,
        totp_verified: bool,
        ip_addr: &str,
        user_agent: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<SessionRecord, CoreError> {
        let id = new_id();
        let now = Utc::now();
        let ua: String = user_agent.chars().take(240).collect();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO sessions (id, user_id, token_hash, csrf_token, totp_verified, ip_addr, user_agent, expires_at, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )
                .bind(&id)
                .bind(user_id)
                .bind(token_hash)
                .bind(csrf_token)
                .bind(if totp_verified { 1_i64 } else { 0_i64 })
                .bind(ip_addr)
                .bind(&ua)
                .bind(expires_at.to_rfc3339())
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO sessions (id, user_id, token_hash, csrf_token, totp_verified, ip_addr, user_agent, expires_at, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
                )
                .bind(&id)
                .bind(user_id)
                .bind(token_hash)
                .bind(csrf_token)
                .bind(totp_verified)
                .bind(ip_addr)
                .bind(&ua)
                .bind(expires_at)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }
        Ok(SessionRecord {
            id,
            user_id: user_id.to_string(),
            token_hash: token_hash.to_string(),
            csrf_token: csrf_token.to_string(),
            totp_verified,
            ip_addr: ip_addr.to_string(),
            user_agent: ua,
            expires_at,
            created_at: now,
        })
    }

    pub async fn get_session_by_token_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<SessionRecord>, CoreError> {
        let now = Utc::now();
        let rec = match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, user_id, token_hash, csrf_token, totp_verified, ip_addr, user_agent, expires_at, created_at
                     FROM sessions WHERE token_hash = ?1 LIMIT 1",
                )
                .bind(token_hash)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_sqlite_session(&r))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, user_id, token_hash, csrf_token, totp_verified, ip_addr, user_agent, expires_at, created_at
                     FROM sessions WHERE token_hash = $1 LIMIT 1",
                )
                .bind(token_hash)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_pg_session(&r))
            }
        };

        if let Some(sess) = rec {
            if sess.expires_at <= now {
                let _ = self.revoke_session_by_id(&sess.id, &sess.user_id).await;
                return Ok(None);
            }
            return Ok(Some(sess));
        }
        Ok(None)
    }

    pub async fn upgrade_session_totp_and_rotate(
        &self,
        session_id: &str,
        new_token_hash: &str,
        new_csrf_token: &str,
        new_expires_at: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE sessions SET token_hash = ?1, csrf_token = ?2, totp_verified = 1, expires_at = ?3
                     WHERE id = ?4",
                )
                .bind(new_token_hash)
                .bind(new_csrf_token)
                .bind(new_expires_at.to_rfc3339())
                .bind(session_id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE sessions SET token_hash = $1, csrf_token = $2, totp_verified = TRUE, expires_at = $3
                     WHERE id = $4",
                )
                .bind(new_token_hash)
                .bind(new_csrf_token)
                .bind(new_expires_at)
                .bind(session_id)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn list_user_sessions(
        &self,
        user_id: &str,
        current_session_id: &str,
    ) -> Result<Vec<PublicSession>, CoreError> {
        let now = Utc::now();
        let sessions = match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, user_id, token_hash, csrf_token, totp_verified, ip_addr, user_agent, expires_at, created_at
                     FROM sessions WHERE user_id = ?1 ORDER BY created_at DESC",
                )
                .bind(user_id)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_sqlite_session).collect::<Vec<_>>()
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, user_id, token_hash, csrf_token, totp_verified, ip_addr, user_agent, expires_at, created_at
                     FROM sessions WHERE user_id = $1 ORDER BY created_at DESC",
                )
                .bind(user_id)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_pg_session).collect::<Vec<_>>()
            }
        };

        Ok(sessions
            .into_iter()
            .filter(|s| s.expires_at > now)
            .map(|s| PublicSession {
                is_current: s.id == current_session_id,
                id: s.id,
                ip_addr: s.ip_addr,
                user_agent: s.user_agent,
                totp_verified: s.totp_verified,
                created_at: s.created_at,
                expires_at: s.expires_at,
            })
            .collect())
    }

    pub async fn revoke_session_by_id(
        &self,
        session_id: &str,
        user_id: &str,
    ) -> Result<bool, CoreError> {
        let affected = match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM sessions WHERE id = ?1 AND user_id = ?2")
                    .bind(session_id)
                    .bind(user_id)
                    .execute(pool)
                    .await?
                    .rows_affected()
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM sessions WHERE id = $1 AND user_id = $2")
                    .bind(session_id)
                    .bind(user_id)
                    .execute(pool)
                    .await?
                    .rows_affected()
            }
        };
        Ok(affected > 0)
    }

    pub async fn revoke_session_by_token_hash(&self, token_hash: &str) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM sessions WHERE token_hash = ?1")
                    .bind(token_hash)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
                    .bind(token_hash)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }

    // ========================================================================
    // Audit Logs & System Overview
    // ========================================================================

    #[allow(clippy::too_many_arguments)]
    pub async fn append_audit_log(
        &self,
        actor_user_id: Option<&str>,
        actor_label: &str,
        ip_addr: &str,
        action: &str,
        resource_type: &str,
        resource_id: &str,
        details: Value,
    ) -> Result<(), CoreError> {
        let id = new_id();
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO audit_logs (
                        id, actor_user_id, actor_label, ip_addr, action,
                        resource_type, resource_id, details_json, created_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )
                .bind(&id)
                .bind(actor_user_id)
                .bind(actor_label)
                .bind(ip_addr)
                .bind(action)
                .bind(resource_type)
                .bind(resource_id)
                .bind(details.to_string())
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO audit_logs (
                        id, actor_user_id, actor_label, ip_addr, action,
                        resource_type, resource_id, details_json, created_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
                )
                .bind(&id)
                .bind(actor_user_id)
                .bind(actor_label)
                .bind(ip_addr)
                .bind(action)
                .bind(resource_type)
                .bind(resource_id)
                .bind(&details)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn list_audit_logs(
        &self,
        action_filter: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<AuditLogItem>, i64), CoreError> {
        let lim = limit.clamp(1, 200);
        let off = offset.max(0);
        let clean_filter = action_filter.map(str::trim).filter(|s| !s.is_empty());

        match self {
            Self::Sqlite(pool) => {
                let total: (i64,) = if let Some(act) = clean_filter {
                    sqlx::query_as("SELECT COUNT(*) FROM audit_logs WHERE action = ?1")
                        .bind(act)
                        .fetch_one(pool)
                        .await?
                } else {
                    sqlx::query_as("SELECT COUNT(*) FROM audit_logs")
                        .fetch_one(pool)
                        .await?
                };
                let rows = if let Some(act) = clean_filter {
                    sqlx::query(
                        "SELECT id, actor_user_id, actor_label, ip_addr, action,
                                resource_type, resource_id, details_json, created_at
                         FROM audit_logs WHERE action = ?1
                         ORDER BY created_at DESC LIMIT ?2 OFFSET ?3",
                    )
                    .bind(act)
                    .bind(lim)
                    .bind(off)
                    .fetch_all(pool)
                    .await?
                } else {
                    sqlx::query(
                        "SELECT id, actor_user_id, actor_label, ip_addr, action,
                                resource_type, resource_id, details_json, created_at
                         FROM audit_logs
                         ORDER BY created_at DESC LIMIT ?1 OFFSET ?2",
                    )
                    .bind(lim)
                    .bind(off)
                    .fetch_all(pool)
                    .await?
                };
                Ok((rows.iter().map(decode_sqlite_audit).collect(), total.0))
            }
            Self::Postgres(pool) => {
                let total: (i64,) = if let Some(act) = clean_filter {
                    sqlx::query_as("SELECT COUNT(*) FROM audit_logs WHERE action = $1")
                        .bind(act)
                        .fetch_one(pool)
                        .await?
                } else {
                    sqlx::query_as("SELECT COUNT(*) FROM audit_logs")
                        .fetch_one(pool)
                        .await?
                };
                let rows = if let Some(act) = clean_filter {
                    sqlx::query(
                        "SELECT id, actor_user_id, actor_label, ip_addr, action,
                                resource_type, resource_id, details_json, created_at
                         FROM audit_logs WHERE action = $1
                         ORDER BY created_at DESC LIMIT $2 OFFSET $3",
                    )
                    .bind(act)
                    .bind(lim)
                    .bind(off)
                    .fetch_all(pool)
                    .await?
                } else {
                    sqlx::query(
                        "SELECT id, actor_user_id, actor_label, ip_addr, action,
                                resource_type, resource_id, details_json, created_at
                         FROM audit_logs
                         ORDER BY created_at DESC LIMIT $1 OFFSET $2",
                    )
                    .bind(lim)
                    .bind(off)
                    .fetch_all(pool)
                    .await?
                };
                Ok((rows.iter().map(decode_pg_audit).collect(), total.0))
            }
        }
    }

    pub async fn get_system_overview(
        &self,
        fallback_public_url: &str,
        uptime_seconds: u64,
    ) -> Result<SystemOverview, CoreError> {
        let now = Utc::now();
        let (total_users, active_users, total_roles, active_sessions, audit_events_count) =
            match self {
                Self::Sqlite(pool) => {
                    let tu: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
                        .fetch_one(pool)
                        .await?;
                    let au: (i64,) =
                        sqlx::query_as("SELECT COUNT(*) FROM users WHERE is_active = 1")
                            .fetch_one(pool)
                            .await?;
                    let tr: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM roles")
                        .fetch_one(pool)
                        .await?;
                    let asess: (i64,) =
                        sqlx::query_as("SELECT COUNT(*) FROM sessions WHERE expires_at > ?1")
                            .bind(now.to_rfc3339())
                            .fetch_one(pool)
                            .await?;
                    let aec: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_logs")
                        .fetch_one(pool)
                        .await?;
                    (tu.0, au.0, tr.0, asess.0, aec.0)
                }
                Self::Postgres(pool) => {
                    let tu: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
                        .fetch_one(pool)
                        .await?;
                    let au: (i64,) =
                        sqlx::query_as("SELECT COUNT(*) FROM users WHERE is_active = TRUE")
                            .fetch_one(pool)
                            .await?;
                    let tr: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM roles")
                        .fetch_one(pool)
                        .await?;
                    let asess: (i64,) =
                        sqlx::query_as("SELECT COUNT(*) FROM sessions WHERE expires_at > $1")
                            .bind(now)
                            .fetch_one(pool)
                            .await?;
                    let aec: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_logs")
                        .fetch_one(pool)
                        .await?;
                    (tu.0, au.0, tr.0, asess.0, aec.0)
                }
            };

        let settings = self.get_site_settings(fallback_public_url).await?;
        let modules = catalog_modules(&settings.active_modules);
        let (recent_audit, _) = self.list_audit_logs(None, 8, 0).await?;

        Ok(SystemOverview {
            version: CMS_VERSION.to_string(),
            db_driver: self.driver_name().to_string(),
            uptime_seconds,
            total_users,
            active_users,
            total_roles,
            active_sessions,
            audit_events_count,
            settings,
            modules,
            recent_audit,
        })
    }

    // ========================================================================
    // Internal Helpers
    // ========================================================================

    async fn resolve_role_ids(&self, slugs: &[String]) -> Result<Vec<String>, CoreError> {
        let mut ids = Vec::new();
        for slug in slugs {
            let clean = slug.trim().to_ascii_lowercase();
            if clean.is_empty() {
                continue;
            }
            let found: Option<(String,)> = match self {
                Self::Sqlite(pool) => {
                    sqlx::query_as("SELECT id FROM roles WHERE slug = ?1")
                        .bind(&clean)
                        .fetch_optional(pool)
                        .await?
                }
                Self::Postgres(pool) => {
                    sqlx::query_as("SELECT id FROM roles WHERE slug = $1")
                        .bind(&clean)
                        .fetch_optional(pool)
                        .await?
                }
            };
            let (id,) = found
                .ok_or_else(|| CoreError::Validation(format!("unknown role slug '{clean}'")))?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    async fn is_last_active_super_admin(&self, target_user_id: &str) -> Result<bool, CoreError> {
        let rows: Vec<(String,)> = match self {
            Self::Sqlite(pool) => {
                sqlx::query_as(
                    "SELECT u.id FROM users u
                     INNER JOIN user_roles ur ON ur.user_id = u.id
                     WHERE ur.role_id = 'role_super_admin' AND u.is_active = 1",
                )
                .fetch_all(pool)
                .await?
            }
            Self::Postgres(pool) => {
                sqlx::query_as(
                    "SELECT u.id FROM users u
                     INNER JOIN user_roles ur ON ur.user_id = u.id
                     WHERE ur.role_id = 'role_super_admin' AND u.is_active = TRUE",
                )
                .fetch_all(pool)
                .await?
            }
        };
        Ok(rows.len() == 1 && rows.first().map(|(id,)| id.as_str()) == Some(target_user_id))
    }
}

fn decode_sqlite_user(r: &sqlx::sqlite::SqliteRow) -> UserRecord {
    let is_active: i64 = r.try_get("is_active").unwrap_or(0);
    let totp_enabled: i64 = r.try_get("totp_enabled").unwrap_or(0);
    let recovery_raw: String = r
        .try_get("totp_recovery_hashes_json")
        .unwrap_or_else(|_| "[]".to_string());
    let recovery_hashes: Vec<String> = serde_json::from_str(&recovery_raw).unwrap_or_default();
    let created_raw: String = r.try_get("created_at").unwrap_or_default();
    let updated_raw: String = r.try_get("updated_at").unwrap_or_default();

    UserRecord {
        id: r.try_get("id").unwrap_or_default(),
        email: r.try_get("email").unwrap_or_default(),
        username: r.try_get("username").unwrap_or_default(),
        display_name: r.try_get("display_name").unwrap_or_default(),
        password_hash: r.try_get("password_hash").unwrap_or_default(),
        bio: r.try_get("bio").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".to_string()),
        is_active: is_active != 0,
        totp_secret_enc: r.try_get("totp_secret_enc").unwrap_or(None),
        totp_enabled: totp_enabled != 0,
        totp_recovery_hashes: recovery_hashes,
        failed_login_count: r.try_get("failed_login_count").unwrap_or(0),
        locked_until: parse_opt_dt(r.try_get("locked_until").unwrap_or(None)),
        last_login_at: parse_opt_dt(r.try_get("last_login_at").unwrap_or(None)),
        created_at: parse_dt(&created_raw),
        updated_at: parse_dt(&updated_raw),
    }
}

fn decode_pg_user(r: &sqlx::postgres::PgRow) -> UserRecord {
    let recovery_val: Value = r
        .try_get("totp_recovery_hashes_json")
        .unwrap_or_else(|_| json!([]));
    let recovery_hashes: Vec<String> = serde_json::from_value(recovery_val).unwrap_or_default();

    UserRecord {
        id: r.try_get("id").unwrap_or_default(),
        email: r.try_get("email").unwrap_or_default(),
        username: r.try_get("username").unwrap_or_default(),
        display_name: r.try_get("display_name").unwrap_or_default(),
        password_hash: r.try_get("password_hash").unwrap_or_default(),
        bio: r.try_get("bio").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".to_string()),
        is_active: r.try_get("is_active").unwrap_or(false),
        totp_secret_enc: r.try_get("totp_secret_enc").unwrap_or(None),
        totp_enabled: r.try_get("totp_enabled").unwrap_or(false),
        totp_recovery_hashes: recovery_hashes,
        failed_login_count: r.try_get("failed_login_count").unwrap_or(0),
        locked_until: r.try_get("locked_until").unwrap_or(None),
        last_login_at: r.try_get("last_login_at").unwrap_or(None),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_session(r: &sqlx::sqlite::SqliteRow) -> SessionRecord {
    let totp_verified: i64 = r.try_get("totp_verified").unwrap_or(0);
    let exp_raw: String = r.try_get("expires_at").unwrap_or_default();
    let created_raw: String = r.try_get("created_at").unwrap_or_default();
    SessionRecord {
        id: r.try_get("id").unwrap_or_default(),
        user_id: r.try_get("user_id").unwrap_or_default(),
        token_hash: r.try_get("token_hash").unwrap_or_default(),
        csrf_token: r.try_get("csrf_token").unwrap_or_default(),
        totp_verified: totp_verified != 0,
        ip_addr: r.try_get("ip_addr").unwrap_or_default(),
        user_agent: r.try_get("user_agent").unwrap_or_default(),
        expires_at: parse_dt(&exp_raw),
        created_at: parse_dt(&created_raw),
    }
}

fn decode_pg_session(r: &sqlx::postgres::PgRow) -> SessionRecord {
    SessionRecord {
        id: r.try_get("id").unwrap_or_default(),
        user_id: r.try_get("user_id").unwrap_or_default(),
        token_hash: r.try_get("token_hash").unwrap_or_default(),
        csrf_token: r.try_get("csrf_token").unwrap_or_default(),
        totp_verified: r.try_get("totp_verified").unwrap_or(false),
        ip_addr: r.try_get("ip_addr").unwrap_or_default(),
        user_agent: r.try_get("user_agent").unwrap_or_default(),
        expires_at: r.try_get("expires_at").unwrap_or_else(|_| Utc::now()),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_audit(r: &sqlx::sqlite::SqliteRow) -> AuditLogItem {
    let raw_details: String = r
        .try_get("details_json")
        .unwrap_or_else(|_| "{}".to_string());
    let details: Value = serde_json::from_str(&raw_details).unwrap_or_else(|_| json!({}));
    let created_raw: String = r.try_get("created_at").unwrap_or_default();
    AuditLogItem {
        id: r.try_get("id").unwrap_or_default(),
        actor_user_id: r.try_get("actor_user_id").unwrap_or(None),
        actor_label: r.try_get("actor_label").unwrap_or_default(),
        ip_addr: r.try_get("ip_addr").unwrap_or_default(),
        action: r.try_get("action").unwrap_or_default(),
        resource_type: r.try_get("resource_type").unwrap_or_default(),
        resource_id: r.try_get("resource_id").unwrap_or_default(),
        details,
        created_at: parse_dt(&created_raw),
    }
}

fn decode_pg_audit(r: &sqlx::postgres::PgRow) -> AuditLogItem {
    AuditLogItem {
        id: r.try_get("id").unwrap_or_default(),
        actor_user_id: r.try_get("actor_user_id").unwrap_or(None),
        actor_label: r.try_get("actor_label").unwrap_or_default(),
        ip_addr: r.try_get("ip_addr").unwrap_or_default(),
        action: r.try_get("action").unwrap_or_default(),
        resource_type: r.try_get("resource_type").unwrap_or_default(),
        resource_id: r.try_get("resource_id").unwrap_or_default(),
        details: r.try_get("details_json").unwrap_or_else(|_| json!({})),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}
