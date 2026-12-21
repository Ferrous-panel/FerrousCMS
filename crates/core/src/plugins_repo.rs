use crate::cms_repo::UpsertContentTypeParams;
use crate::db::DbPool;
use crate::error::CoreError;
use crate::repo::new_id;
use crate::AppContext;
use chrono::{DateTime, Utc};
use ferrous_cms_plugin_host::{
    extract_and_validate_plugin_zip, load_bundled_plugin_package, ExtractedPluginPackage,
    PluginExecutionOutput,
};
use ferrous_cms_plugin_sdk::{
    PaymentChargeRequest, PaymentChargeResponse, PluginInvokeRequest, PluginManifest,
    PluginPermissions, PluginSiteContext, SeoMetaPayload,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::Row;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInstallMeta {
    pub source_type: String,
    pub source_ref: String,
    pub signature_status: String,
    pub signer_key_id: String,
    pub checksum_sha256: String,
}

impl Default for PluginInstallMeta {
    fn default() -> Self {
        Self {
            source_type: "upload".to_string(),
            source_ref: String::new(),
            signature_status: "unsigned".to_string(),
            signer_key_id: String::new(),
            checksum_sha256: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRecord {
    pub id: String,
    pub extension_id: String,
    pub slug: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub api_version: u32,
    pub wasm_path: String,
    pub wasm_sha256: String,
    pub manifest: PluginManifest,
    pub requested_permissions: PluginPermissions,
    pub approved_permissions: PluginPermissions,
    pub status: String,
    pub dev_only: bool,
    pub settings: Value,
    pub last_error: String,
    pub source_type: String,
    pub source_ref: String,
    pub signature_status: String,
    pub signer_key_id: String,
    pub checksum_sha256: String,
    pub consecutive_failures: i64,
    pub total_failures: i64,
    pub last_error_at: Option<DateTime<Utc>>,
    pub auto_disabled_at: Option<DateTime<Utc>>,
    pub previous_version: String,
    pub data_preserved: bool,
    pub installed_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn default_settings_from_manifest(manifest: &PluginManifest) -> Value {
    let mut map = Map::new();
    for f in &manifest.settings_schema {
        if f.kind == "boolean" {
            map.insert(f.key.clone(), Value::Bool(f.default_value == "true"));
        } else {
            map.insert(f.key.clone(), Value::String(f.default_value.clone()));
        }
    }
    Value::Object(map)
}

const SELECT_PLUGIN_COLS: &str = "id, extension_id, slug, name, version, description, author,
    api_version, wasm_path, wasm_sha256, manifest_json, requested_permissions_json,
    approved_permissions_json, status, dev_only, settings_json, last_error,
    source_type, source_ref, signature_status, signer_key_id, checksum_sha256,
    consecutive_failures, total_failures, last_error_at, auto_disabled_at,
    previous_version, data_preserved, installed_at, updated_at";

fn decode_sqlite_plugin(r: &sqlx::sqlite::SqliteRow) -> Result<PluginRecord, CoreError> {
    let manifest_raw: String = r.try_get("manifest_json").unwrap_or_default();
    let manifest: PluginManifest = serde_json::from_str(&manifest_raw)
        .map_err(|e| CoreError::Internal(format!("corrupt plugin manifest in DB: {e}")))?;
    let req_raw: String = r.try_get("requested_permissions_json").unwrap_or_default();
    let requested_permissions: PluginPermissions =
        serde_json::from_str(&req_raw).unwrap_or_else(|_| manifest.permissions.clone());
    let app_raw: String = r.try_get("approved_permissions_json").unwrap_or_default();
    let approved_permissions: PluginPermissions =
        serde_json::from_str(&app_raw).unwrap_or_default();
    let settings_raw: String = r.try_get("settings_json").unwrap_or_default();
    let settings: Value = serde_json::from_str(&settings_raw).unwrap_or_else(|_| json!({}));
    let slug: String = r.try_get("slug").unwrap_or_default();
    let ext_id_raw: String = r.try_get("extension_id").unwrap_or_default();
    let extension_id = if ext_id_raw.is_empty() {
        if manifest.id.is_empty() {
            format!("ferrous.{slug}")
        } else {
            manifest.id.clone()
        }
    } else {
        ext_id_raw
    };

    Ok(PluginRecord {
        id: r.try_get("id").unwrap_or_default(),
        extension_id,
        slug,
        name: r.try_get("name").unwrap_or_default(),
        version: r.try_get("version").unwrap_or_default(),
        description: r.try_get("description").unwrap_or_default(),
        author: r.try_get("author").unwrap_or_default(),
        api_version: u32::try_from(r.try_get::<i64, _>("api_version").unwrap_or(1)).unwrap_or(1),
        wasm_path: r.try_get("wasm_path").unwrap_or_default(),
        wasm_sha256: r.try_get("wasm_sha256").unwrap_or_default(),
        manifest,
        requested_permissions,
        approved_permissions,
        status: r
            .try_get("status")
            .unwrap_or_else(|_| "pending_approval".to_string()),
        dev_only: r.try_get::<i64, _>("dev_only").unwrap_or(0) != 0,
        settings,
        last_error: r.try_get("last_error").unwrap_or_default(),
        source_type: r
            .try_get("source_type")
            .unwrap_or_else(|_| "upload".to_string()),
        source_ref: r.try_get("source_ref").unwrap_or_default(),
        signature_status: r
            .try_get("signature_status")
            .unwrap_or_else(|_| "unsigned".to_string()),
        signer_key_id: r.try_get("signer_key_id").unwrap_or_default(),
        checksum_sha256: r.try_get("checksum_sha256").unwrap_or_default(),
        consecutive_failures: r.try_get("consecutive_failures").unwrap_or(0),
        total_failures: r.try_get("total_failures").unwrap_or(0),
        last_error_at: parse_opt_dt(r.try_get("last_error_at").ok().flatten()),
        auto_disabled_at: parse_opt_dt(r.try_get("auto_disabled_at").ok().flatten()),
        previous_version: r.try_get("previous_version").unwrap_or_default(),
        data_preserved: r.try_get::<i64, _>("data_preserved").unwrap_or(0) != 0,
        installed_at: parse_dt(&r.try_get::<String, _>("installed_at").unwrap_or_default()),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    })
}

fn decode_pg_plugin(r: &sqlx::postgres::PgRow) -> Result<PluginRecord, CoreError> {
    let manifest_val: Value = r.try_get("manifest_json").unwrap_or(Value::Null);
    let manifest: PluginManifest = serde_json::from_value(manifest_val)
        .map_err(|e| CoreError::Internal(format!("corrupt plugin manifest in DB: {e}")))?;
    let req_val: Value = r
        .try_get("requested_permissions_json")
        .unwrap_or(Value::Null);
    let requested_permissions: PluginPermissions =
        serde_json::from_value(req_val).unwrap_or_else(|_| manifest.permissions.clone());
    let app_val: Value = r
        .try_get("approved_permissions_json")
        .unwrap_or(Value::Null);
    let approved_permissions: PluginPermissions =
        serde_json::from_value(app_val).unwrap_or_default();
    let settings: Value = r.try_get("settings_json").unwrap_or_else(|_| json!({}));
    let slug: String = r.try_get("slug").unwrap_or_default();
    let ext_id_raw: String = r.try_get("extension_id").unwrap_or_default();
    let extension_id = if ext_id_raw.is_empty() {
        if manifest.id.is_empty() {
            format!("ferrous.{slug}")
        } else {
            manifest.id.clone()
        }
    } else {
        ext_id_raw
    };

    Ok(PluginRecord {
        id: r.try_get("id").unwrap_or_default(),
        extension_id,
        slug,
        name: r.try_get("name").unwrap_or_default(),
        version: r.try_get("version").unwrap_or_default(),
        description: r.try_get("description").unwrap_or_default(),
        author: r.try_get("author").unwrap_or_default(),
        api_version: u32::try_from(r.try_get::<i32, _>("api_version").unwrap_or(1)).unwrap_or(1),
        wasm_path: r.try_get("wasm_path").unwrap_or_default(),
        wasm_sha256: r.try_get("wasm_sha256").unwrap_or_default(),
        manifest,
        requested_permissions,
        approved_permissions,
        status: r
            .try_get("status")
            .unwrap_or_else(|_| "pending_approval".to_string()),
        dev_only: r.try_get::<bool, _>("dev_only").unwrap_or(false),
        settings,
        last_error: r.try_get("last_error").unwrap_or_default(),
        source_type: r
            .try_get("source_type")
            .unwrap_or_else(|_| "upload".to_string()),
        source_ref: r.try_get("source_ref").unwrap_or_default(),
        signature_status: r
            .try_get("signature_status")
            .unwrap_or_else(|_| "unsigned".to_string()),
        signer_key_id: r.try_get("signer_key_id").unwrap_or_default(),
        checksum_sha256: r.try_get("checksum_sha256").unwrap_or_default(),
        consecutive_failures: i64::from(r.try_get::<i32, _>("consecutive_failures").unwrap_or(0)),
        total_failures: i64::from(r.try_get::<i32, _>("total_failures").unwrap_or(0)),
        last_error_at: r.try_get("last_error_at").ok().flatten(),
        auto_disabled_at: r.try_get("auto_disabled_at").ok().flatten(),
        previous_version: r.try_get("previous_version").unwrap_or_default(),
        data_preserved: r.try_get::<bool, _>("data_preserved").unwrap_or(false),
        installed_at: r.try_get("installed_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    })
}

impl DbPool {
    pub async fn list_plugins(&self) -> Result<Vec<PluginRecord>, CoreError> {
        let sql = format!("SELECT {SELECT_PLUGIN_COLS} FROM plugins ORDER BY installed_at DESC");
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(&sql).fetch_all(pool).await?;
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    out.push(decode_sqlite_plugin(r)?);
                }
                Ok(out)
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(&sql).fetch_all(pool).await?;
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    out.push(decode_pg_plugin(r)?);
                }
                Ok(out)
            }
        }
    }

    pub async fn get_plugin_by_slug(&self, slug: &str) -> Result<Option<PluginRecord>, CoreError> {
        let clean = slug.trim().to_ascii_lowercase();
        match self {
            Self::Sqlite(pool) => {
                let sql =
                    format!("SELECT {SELECT_PLUGIN_COLS} FROM plugins WHERE slug = ?1 LIMIT 1");
                let row = sqlx::query(&sql).bind(&clean).fetch_optional(pool).await?;
                row.as_ref().map(decode_sqlite_plugin).transpose()
            }
            Self::Postgres(pool) => {
                let sql =
                    format!("SELECT {SELECT_PLUGIN_COLS} FROM plugins WHERE slug = $1 LIMIT 1");
                let row = sqlx::query(&sql).bind(&clean).fetch_optional(pool).await?;
                row.as_ref().map(decode_pg_plugin).transpose()
            }
        }
    }

    pub async fn upsert_installed_plugin(
        &self,
        manifest: &PluginManifest,
        wasm_rel_path: &str,
        wasm_sha256: &str,
    ) -> Result<PluginRecord, CoreError> {
        self.upsert_installed_plugin_with_meta(
            manifest,
            wasm_rel_path,
            wasm_sha256,
            &PluginInstallMeta::default(),
            None,
        )
        .await
    }

    pub async fn upsert_installed_plugin_with_meta(
        &self,
        manifest: &PluginManifest,
        wasm_rel_path: &str,
        wasm_sha256: &str,
        meta: &PluginInstallMeta,
        previous_version_override: Option<&str>,
    ) -> Result<PluginRecord, CoreError> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let existing = self.get_plugin_by_slug(&manifest.slug).await?;
        let id = existing
            .as_ref()
            .map(|p| p.id.clone())
            .unwrap_or_else(new_id);
        let prev_ver = previous_version_override
            .map(ToString::to_string)
            .or_else(|| {
                existing
                    .as_ref()
                    .filter(|p| {
                        p.status != "uninstalled_preserved" && p.version != manifest.version
                    })
                    .map(|p| p.version.clone())
            })
            .unwrap_or_default();
        let settings_val = existing
            .as_ref()
            .map(|p| p.settings.clone())
            .unwrap_or_else(|| default_settings_from_manifest(manifest));
        let manifest_val =
            serde_json::to_value(manifest).map_err(|e| CoreError::Internal(e.to_string()))?;
        let req_val = serde_json::to_value(&manifest.permissions)
            .map_err(|e| CoreError::Internal(e.to_string()))?;
        let empty_approved = serde_json::to_value(PluginPermissions::default())
            .map_err(|e| CoreError::Internal(e.to_string()))?;
        let ext_id = if manifest.id.is_empty() {
            format!("ferrous.{}", manifest.slug)
        } else {
            manifest.id.clone()
        };
        let eff_checksum = if meta.checksum_sha256.is_empty() {
            wasm_sha256
        } else {
            meta.checksum_sha256.as_str()
        };

        // Always reset newly installed/upgraded plugin to `pending_approval` until approved!
        match self {
            Self::Sqlite(pool) => {
                let manifest_str = serde_json::to_string(&manifest_val)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                let req_str = serde_json::to_string(&req_val)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                let app_str = serde_json::to_string(&empty_approved)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                let set_str = serde_json::to_string(&settings_val)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                sqlx::query(
                    "INSERT INTO plugins
                        (id, extension_id, slug, name, version, description, author, api_version,
                         wasm_path, wasm_sha256, manifest_json, requested_permissions_json,
                         approved_permissions_json, status, dev_only, settings_json, last_error,
                         source_type, source_ref, signature_status, signer_key_id, checksum_sha256,
                         consecutive_failures, total_failures, last_error_at, auto_disabled_at,
                         previous_version, data_preserved, installed_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'pending_approval',
                             ?14, ?15, '', ?16, ?17, ?18, ?19, ?20, 0, 0, NULL, NULL, ?21, 0, ?22, ?23)
                     ON CONFLICT(slug) DO UPDATE SET
                        extension_id = excluded.extension_id,
                        name = excluded.name,
                        version = excluded.version,
                        description = excluded.description,
                        author = excluded.author,
                        api_version = excluded.api_version,
                        wasm_path = excluded.wasm_path,
                        wasm_sha256 = excluded.wasm_sha256,
                        manifest_json = excluded.manifest_json,
                        requested_permissions_json = excluded.requested_permissions_json,
                        approved_permissions_json = excluded.approved_permissions_json,
                        status = 'pending_approval',
                        dev_only = excluded.dev_only,
                        settings_json = excluded.settings_json,
                        last_error = '',
                        source_type = excluded.source_type,
                        source_ref = excluded.source_ref,
                        signature_status = excluded.signature_status,
                        signer_key_id = excluded.signer_key_id,
                        checksum_sha256 = excluded.checksum_sha256,
                        consecutive_failures = 0,
                        auto_disabled_at = NULL,
                        previous_version = excluded.previous_version,
                        data_preserved = 0,
                        updated_at = excluded.updated_at",
                )
                .bind(&id)
                .bind(&ext_id)
                .bind(&manifest.slug)
                .bind(&manifest.name)
                .bind(&manifest.version)
                .bind(&manifest.description)
                .bind(&manifest.author)
                .bind(i64::from(manifest.api_version))
                .bind(wasm_rel_path)
                .bind(wasm_sha256)
                .bind(&manifest_str)
                .bind(&req_str)
                .bind(&app_str)
                .bind(if manifest.dev_only { 1_i64 } else { 0_i64 })
                .bind(&set_str)
                .bind(&meta.source_type)
                .bind(&meta.source_ref)
                .bind(&meta.signature_status)
                .bind(&meta.signer_key_id)
                .bind(eff_checksum)
                .bind(&prev_ver)
                .bind(&now_str)
                .bind(&now_str)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO plugins
                        (id, extension_id, slug, name, version, description, author, api_version,
                         wasm_path, wasm_sha256, manifest_json, requested_permissions_json,
                         approved_permissions_json, status, dev_only, settings_json, last_error,
                         source_type, source_ref, signature_status, signer_key_id, checksum_sha256,
                         consecutive_failures, total_failures, last_error_at, auto_disabled_at,
                         previous_version, data_preserved, installed_at, updated_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, 'pending_approval',
                             $14, $15, '', $16, $17, $18, $19, $20, 0, 0, NULL, NULL, $21, FALSE, $22, $23)
                     ON CONFLICT(slug) DO UPDATE SET
                        extension_id = EXCLUDED.extension_id,
                        name = EXCLUDED.name,
                        version = EXCLUDED.version,
                        description = EXCLUDED.description,
                        author = EXCLUDED.author,
                        api_version = EXCLUDED.api_version,
                        wasm_path = EXCLUDED.wasm_path,
                        wasm_sha256 = EXCLUDED.wasm_sha256,
                        manifest_json = EXCLUDED.manifest_json,
                        requested_permissions_json = EXCLUDED.requested_permissions_json,
                        approved_permissions_json = EXCLUDED.approved_permissions_json,
                        status = 'pending_approval',
                        dev_only = EXCLUDED.dev_only,
                        settings_json = EXCLUDED.settings_json,
                        last_error = '',
                        source_type = EXCLUDED.source_type,
                        source_ref = EXCLUDED.source_ref,
                        signature_status = EXCLUDED.signature_status,
                        signer_key_id = EXCLUDED.signer_key_id,
                        checksum_sha256 = EXCLUDED.checksum_sha256,
                        consecutive_failures = 0,
                        auto_disabled_at = NULL,
                        previous_version = EXCLUDED.previous_version,
                        data_preserved = FALSE,
                        updated_at = EXCLUDED.updated_at",
                )
                .bind(&id)
                .bind(&ext_id)
                .bind(&manifest.slug)
                .bind(&manifest.name)
                .bind(&manifest.version)
                .bind(&manifest.description)
                .bind(&manifest.author)
                .bind(i32::try_from(manifest.api_version).unwrap_or(1))
                .bind(wasm_rel_path)
                .bind(wasm_sha256)
                .bind(&manifest_val)
                .bind(&req_val)
                .bind(&empty_approved)
                .bind(manifest.dev_only)
                .bind(&settings_val)
                .bind(&meta.source_type)
                .bind(&meta.source_ref)
                .bind(&meta.signature_status)
                .bind(&meta.signer_key_id)
                .bind(eff_checksum)
                .bind(&prev_ver)
                .bind(now)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }

        self.get_plugin_by_slug(&manifest.slug)
            .await?
            .ok_or_else(|| CoreError::Internal("plugin record missing after insert".to_string()))
    }

    pub async fn set_plugin_approval_and_status(
        &self,
        slug: &str,
        approved: &PluginPermissions,
        status: &str,
    ) -> Result<PluginRecord, CoreError> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let app_val =
            serde_json::to_value(approved).map_err(|e| CoreError::Internal(e.to_string()))?;

        match self {
            Self::Sqlite(pool) => {
                let app_str = serde_json::to_string(&app_val)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                sqlx::query(
                    "UPDATE plugins
                     SET approved_permissions_json = ?1, status = ?2, last_error = '',
                         consecutive_failures = 0, auto_disabled_at = NULL, updated_at = ?3
                     WHERE slug = ?4",
                )
                .bind(&app_str)
                .bind(status)
                .bind(&now_str)
                .bind(slug)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE plugins
                     SET approved_permissions_json = $1, status = $2, last_error = '',
                         consecutive_failures = 0, auto_disabled_at = NULL, updated_at = $3
                     WHERE slug = $4",
                )
                .bind(&app_val)
                .bind(status)
                .bind(now)
                .bind(slug)
                .execute(pool)
                .await?;
            }
        }
        self.get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))
    }

    pub async fn set_plugin_status_and_error(
        &self,
        slug: &str,
        status: &str,
        last_error: &str,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let truncated: String = last_error.chars().take(500).collect();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE plugins SET status = ?1, last_error = ?2, updated_at = ?3 WHERE slug = ?4",
                )
                .bind(status)
                .bind(&truncated)
                .bind(&now_str)
                .bind(slug)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE plugins SET status = $1, last_error = $2, updated_at = $3 WHERE slug = $4",
                )
                .bind(status)
                .bind(&truncated)
                .bind(now)
                .bind(slug)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn mark_plugin_uninstalled_preserved(&self, slug: &str) -> Result<bool, CoreError> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let affected = match self {
            Self::Sqlite(pool) => sqlx::query(
                "UPDATE plugins SET status = 'uninstalled_preserved', data_preserved = 1, updated_at = ?1 WHERE slug = ?2",
            )
            .bind(&now_str)
            .bind(slug)
            .execute(pool)
            .await?
            .rows_affected(),
            Self::Postgres(pool) => sqlx::query(
                "UPDATE plugins SET status = 'uninstalled_preserved', data_preserved = TRUE, updated_at = $1 WHERE slug = $2",
            )
            .bind(now)
            .bind(slug)
            .execute(pool)
            .await?
            .rows_affected(),
        };
        Ok(affected > 0)
    }

    pub async fn reset_plugin_failures(&self, slug: &str) -> Result<(), CoreError> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE plugins SET consecutive_failures = 0, updated_at = ?1 WHERE slug = ?2 AND consecutive_failures > 0",
                )
                .bind(&now_str)
                .bind(slug)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE plugins SET consecutive_failures = 0, updated_at = $1 WHERE slug = $2 AND consecutive_failures > 0",
                )
                .bind(now)
                .bind(slug)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    /// Records a plugin fault, increments consecutive/total failure counters, and trips the
    /// circuit breaker (`status = 'auto_disabled'`) once `consecutive_failures >= threshold`.
    /// Returns `Ok(true)` if the circuit breaker tripped on this fault.
    pub async fn record_plugin_failure_with_breaker(
        &self,
        slug: &str,
        last_error: &str,
        threshold: i64,
    ) -> Result<(i64, bool), CoreError> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let truncated: String = last_error.chars().take(500).collect();
        let effective_threshold = threshold.clamp(1, 20);
        let cur = self.get_plugin_by_slug(slug).await?;
        let next_consecutive = cur
            .as_ref()
            .map(|p| p.consecutive_failures.saturating_add(1))
            .unwrap_or(1);
        let next_total = cur
            .as_ref()
            .map(|p| p.total_failures.saturating_add(1))
            .unwrap_or(1);
        let trip = next_consecutive >= effective_threshold;

        match self {
            Self::Sqlite(pool) => {
                if trip {
                    sqlx::query(
                        "UPDATE plugins
                         SET status = 'auto_disabled', last_error = ?1, last_error_at = ?2,
                             auto_disabled_at = ?2, consecutive_failures = ?3, total_failures = ?4,
                             updated_at = ?2
                         WHERE slug = ?5",
                    )
                    .bind(&truncated)
                    .bind(&now_str)
                    .bind(next_consecutive)
                    .bind(next_total)
                    .bind(slug)
                    .execute(pool)
                    .await?;
                } else {
                    sqlx::query(
                        "UPDATE plugins
                         SET last_error = ?1, last_error_at = ?2, consecutive_failures = ?3,
                             total_failures = ?4, updated_at = ?2
                         WHERE slug = ?5",
                    )
                    .bind(&truncated)
                    .bind(&now_str)
                    .bind(next_consecutive)
                    .bind(next_total)
                    .bind(slug)
                    .execute(pool)
                    .await?;
                }
            }
            Self::Postgres(pool) => {
                let c_i32 = i32::try_from(next_consecutive).unwrap_or(i32::MAX);
                let t_i32 = i32::try_from(next_total).unwrap_or(i32::MAX);
                if trip {
                    sqlx::query(
                        "UPDATE plugins
                         SET status = 'auto_disabled', last_error = $1, last_error_at = $2,
                             auto_disabled_at = $2, consecutive_failures = $3, total_failures = $4,
                             updated_at = $2
                         WHERE slug = $5",
                    )
                    .bind(&truncated)
                    .bind(now)
                    .bind(c_i32)
                    .bind(t_i32)
                    .bind(slug)
                    .execute(pool)
                    .await?;
                } else {
                    sqlx::query(
                        "UPDATE plugins
                         SET last_error = $1, last_error_at = $2, consecutive_failures = $3,
                             total_failures = $4, updated_at = $2
                         WHERE slug = $5",
                    )
                    .bind(&truncated)
                    .bind(now)
                    .bind(c_i32)
                    .bind(t_i32)
                    .bind(slug)
                    .execute(pool)
                    .await?;
                }
            }
        }

        Ok((next_consecutive, trip))
    }

    pub async fn update_plugin_settings(
        &self,
        slug: &str,
        settings: Value,
    ) -> Result<PluginRecord, CoreError> {
        if !settings.is_object() {
            return Err(CoreError::Validation(
                "plugin settings must be a JSON object".to_string(),
            ));
        }
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        match self {
            Self::Sqlite(pool) => {
                let s = serde_json::to_string(&settings)
                    .map_err(|e| CoreError::Internal(e.to_string()))?;
                sqlx::query(
                    "UPDATE plugins SET settings_json = ?1, updated_at = ?2 WHERE slug = ?3",
                )
                .bind(&s)
                .bind(&now_str)
                .bind(slug)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE plugins SET settings_json = $1, updated_at = $2 WHERE slug = $3",
                )
                .bind(&settings)
                .bind(now)
                .bind(slug)
                .execute(pool)
                .await?;
            }
        }
        self.get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))
    }

    pub async fn delete_plugin(&self, slug: &str) -> Result<bool, CoreError> {
        let affected = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM plugins WHERE slug = ?1")
                .bind(slug)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM plugins WHERE slug = $1")
                .bind(slug)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(affected > 0)
    }

    pub async fn load_plugin_kv(
        &self,
        plugin_id: &str,
    ) -> Result<BTreeMap<String, Value>, CoreError> {
        let mut map = BTreeMap::new();
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT kv_key, value_json FROM plugin_kv WHERE plugin_id = ?1 LIMIT 500",
                )
                .bind(plugin_id)
                .fetch_all(pool)
                .await?;
                for r in rows {
                    let k: String = r.try_get("kv_key").unwrap_or_default();
                    let raw: String = r.try_get("value_json").unwrap_or_default();
                    if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                        map.insert(k, v);
                    }
                }
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT kv_key, value_json FROM plugin_kv WHERE plugin_id = $1 LIMIT 500",
                )
                .bind(plugin_id)
                .fetch_all(pool)
                .await?;
                for r in rows {
                    let k: String = r.try_get("kv_key").unwrap_or_default();
                    let v: Value = r.try_get("value_json").unwrap_or(Value::Null);
                    map.insert(k, v);
                }
            }
        }
        Ok(map)
    }

    pub async fn write_plugin_kv_batch(
        &self,
        plugin_id: &str,
        writes: &[ferrous_cms_plugin_sdk::PluginKvWrite],
    ) -> Result<(), CoreError> {
        if writes.is_empty() {
            return Ok(());
        }
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        match self {
            Self::Sqlite(pool) => {
                for w in writes {
                    let raw = serde_json::to_string(&w.value)
                        .map_err(|e| CoreError::Internal(e.to_string()))?;
                    sqlx::query(
                        "INSERT INTO plugin_kv (plugin_id, kv_key, value_json, updated_at)
                         VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(plugin_id, kv_key) DO UPDATE SET
                            value_json = excluded.value_json,
                            updated_at = excluded.updated_at",
                    )
                    .bind(plugin_id)
                    .bind(&w.key)
                    .bind(&raw)
                    .bind(&now_str)
                    .execute(pool)
                    .await?;
                }
            }
            Self::Postgres(pool) => {
                for w in writes {
                    sqlx::query(
                        "INSERT INTO plugin_kv (plugin_id, kv_key, value_json, updated_at)
                         VALUES ($1, $2, $3, $4)
                         ON CONFLICT(plugin_id, kv_key) DO UPDATE SET
                            value_json = EXCLUDED.value_json,
                            updated_at = EXCLUDED.updated_at",
                    )
                    .bind(plugin_id)
                    .bind(&w.key)
                    .bind(&w.value)
                    .bind(now)
                    .execute(pool)
                    .await?;
                }
            }
        }
        Ok(())
    }
}

// ============================================================================
// High-Level Plugin Lifecycle & Sandboxed Execution on AppContext
// ============================================================================

pub fn write_plugin_files_atomically(
    plugins_root: &Path,
    slug: &str,
    files: &BTreeMap<String, Vec<u8>>,
    snapshot_prev_to: Option<&Path>,
) -> Result<(), CoreError> {
    std::fs::create_dir_all(plugins_root)?;
    let target_dir = plugins_root.join(slug);
    let stage_dir = plugins_root.join(format!(".staging-{slug}"));
    if stage_dir.exists() {
        let _ = std::fs::remove_dir_all(&stage_dir);
    }
    std::fs::create_dir_all(&stage_dir)?;

    for (rel, bytes) in files {
        let dst = stage_dir.join(rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&dst, bytes)?;
    }

    if target_dir.exists() {
        if let Some(snap) = snapshot_prev_to {
            if let Some(parent) = snap.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if snap.exists() {
                let _ = std::fs::remove_dir_all(snap);
            }
            std::fs::rename(&target_dir, snap)?;
        } else {
            std::fs::remove_dir_all(&target_dir)?;
        }
    }
    std::fs::rename(&stage_dir, &target_dir)?;
    Ok(())
}

impl AppContext {
    pub fn plugins_store_dir(&self) -> PathBuf {
        self.config.data_dir.join("plugins")
    }

    pub fn plugin_fs_sandbox_dir(&self, slug: &str) -> PathBuf {
        self.config.data_dir.join("plugin_data").join(slug)
    }

    /// Persists an extracted, validated plugin package to disk (preserving README/locales/admin_ui)
    /// and DB in `pending_approval` state, optionally snapshotting an existing version for rollback.
    pub async fn install_extracted_plugin_with_meta(
        &self,
        pkg: ExtractedPluginPackage,
        meta: PluginInstallMeta,
        snapshot_prev_to: Option<PathBuf>,
        previous_version_override: Option<String>,
    ) -> Result<PluginRecord, CoreError> {
        let slug = pkg.manifest.slug.clone();
        let wasm_filename = pkg.manifest.wasm_file.clone();
        let root = self.plugins_store_dir();

        let mut files = pkg.files.clone();
        if !files.contains_key(&wasm_filename) {
            files.insert(wasm_filename.clone(), pkg.wasm_bytes.clone());
        }
        if !files.contains_key("plugin.toml") {
            files.insert(
                "plugin.toml".to_string(),
                pkg.raw_manifest_toml.as_bytes().to_vec(),
            );
        }

        let slug_c = slug.clone();
        tokio::task::spawn_blocking(move || -> Result<(), CoreError> {
            write_plugin_files_atomically(&root, &slug_c, &files, snapshot_prev_to.as_deref())
        })
        .await
        .map_err(|e| CoreError::Internal(format!("plugin install worker failed: {e}")))??;

        let rel_path = format!("{slug}/{wasm_filename}");
        self.db
            .upsert_installed_plugin_with_meta(
                &pkg.manifest,
                &rel_path,
                &pkg.wasm_sha256,
                &meta,
                previous_version_override.as_deref(),
            )
            .await
    }

    pub async fn install_extracted_plugin(
        &self,
        pkg: ExtractedPluginPackage,
    ) -> Result<PluginRecord, CoreError> {
        let meta = PluginInstallMeta {
            source_type: "upload".to_string(),
            source_ref: String::new(),
            signature_status: pkg.signature.status.as_str().to_string(),
            signer_key_id: pkg.signature.key_id.clone(),
            checksum_sha256: pkg.signature.checksums_sha256.clone(),
        };
        self.install_extracted_plugin_with_meta(pkg, meta, None, None)
            .await
    }

    /// Installs one of the bundled sample plugins (`ferrous-seo`, `ferrous-contact-autoresponder`,
    /// `ferrous-dev-payment`) into `pending_approval` state for Administrator review.
    pub async fn install_bundled_plugin(&self, slug: &str) -> Result<PluginRecord, CoreError> {
        let pkg =
            load_bundled_plugin_package(slug).map_err(|e| CoreError::Validation(e.to_string()))?;
        self.plugin_runtime
            .validate_wasm(&pkg.wasm_bytes)
            .map_err(|e| CoreError::Validation(e.to_string()))?;
        let meta = PluginInstallMeta {
            source_type: "bundled".to_string(),
            source_ref: slug.to_string(),
            signature_status: "bundled".to_string(),
            signer_key_id: "bundled:ferrous-cms".to_string(),
            checksum_sha256: pkg.wasm_sha256.clone(),
        };
        self.install_extracted_plugin_with_meta(pkg, meta, None, None)
            .await
    }

    /// Safely unpacks, validates, and installs a user-uploaded plugin `.zip` into `pending_approval`.
    pub async fn install_plugin_zip(&self, zip_bytes: Vec<u8>) -> Result<PluginRecord, CoreError> {
        let runtime = self.plugin_runtime.clone();
        let pkg = tokio::task::spawn_blocking(move || {
            extract_and_validate_plugin_zip(&runtime, &zip_bytes)
        })
        .await
        .map_err(|e| CoreError::Internal(format!("zip unpack worker failed: {e}")))?
        .map_err(|e| CoreError::Validation(e.to_string()))?;

        self.install_extracted_plugin(pkg).await
    }

    /// Approves requested permissions (or an administrator-restricted subset), registers any
    /// approved plugin content types idempotently, and activates the plugin.
    pub async fn approve_and_activate_plugin(
        &self,
        slug: &str,
        approved_override: Option<PluginPermissions>,
    ) -> Result<PluginRecord, CoreError> {
        let rec = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))?;

        let approved = approved_override.unwrap_or_else(|| rec.requested_permissions.clone());

        // Register plugin-declared content types idempotently if approved
        let existing_cts = self.db.list_content_types().await?;
        for ct in &approved.content_types {
            if existing_cts.iter().any(|e| e.slug == ct.slug) {
                continue;
            }
            let mut names = BTreeMap::new();
            names.insert("vi".to_string(), ct.name_vi.clone());
            names.insert("en".to_string(), ct.name_en.clone());
            let schema = ct
                .fields
                .iter()
                .map(|f| {
                    let ft = match f.field_type.as_str() {
                        "textarea" => crate::cms_models::FieldType::Textarea,
                        "number" => crate::cms_models::FieldType::Number,
                        "boolean" => crate::cms_models::FieldType::Boolean,
                        "select" => crate::cms_models::FieldType::Select,
                        "date" => crate::cms_models::FieldType::Date,
                        "media" => crate::cms_models::FieldType::Media,
                        "relation" => crate::cms_models::FieldType::Relation,
                        other if other.starts_with("custom:") => {
                            crate::cms_models::FieldType::Custom(other.to_string())
                        }
                        _ => crate::cms_models::FieldType::Text,
                    };
                    crate::cms_models::FieldSchema {
                        key: f.key.clone(),
                        label_vi: f.label_vi.clone(),
                        label_en: f.label_en.clone(),
                        field_type: ft,
                        required: f.required,
                        options: f.options.clone(),
                        target_content_type: f.target_content_type.clone(),
                    }
                })
                .collect();
            self.db
                .create_content_type(UpsertContentTypeParams {
                    slug: ct.slug.clone(),
                    name: names,
                    description: ct.description.clone(),
                    module_owner: format!("plugin:{slug}"),
                    has_archive: true,
                    url_prefix: ct.slug.clone(),
                    schema,
                    icon: "puzzle".to_string(),
                })
                .await?;
        }

        let updated = self
            .db
            .set_plugin_approval_and_status(slug, &approved, "active")
            .await?;
        self.db
            .sync_plugin_cron_jobs(&updated.id, &approved.cron_jobs)
            .await?;
        Ok(updated)
    }

    /// Re-enables a `disabled` or `auto_disabled` plugin using its previously approved permissions,
    /// resetting circuit-breaker failure counters cleanly.
    pub async fn enable_plugin(&self, slug: &str) -> Result<PluginRecord, CoreError> {
        let rec = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))?;
        if rec.status == "pending_approval" {
            return Err(CoreError::Forbidden(
                "plugin must undergo permission approval before activation".to_string(),
            ));
        }
        if rec.status == "uninstalled_preserved" {
            return Err(CoreError::Validation(
                "plugin executable was uninstalled (data preserved); reinstall the package to activate"
                    .to_string(),
            ));
        }
        let approved = rec.approved_permissions.clone();
        let updated = self
            .db
            .set_plugin_approval_and_status(&rec.slug, &approved, "active")
            .await?;
        self.db
            .sync_plugin_cron_jobs(&updated.id, &approved.cron_jobs)
            .await?;
        Ok(updated)
    }

    /// Uninstalls a plugin safely:
    /// - `purge_data = false` (default): removes executable `.wasm` / templates from disk and marks
    ///   `uninstalled_preserved`, keeping `plugin_kv`, `settings_json`, and `plugin_data/<slug>/` intact.
    /// - `purge_data = true`: permanently deletes DB record (cascading `plugin_kv`), sandbox files,
    ///   and rollback snapshots.
    pub async fn uninstall_plugin_with_options(
        &self,
        slug: &str,
        purge_data: bool,
    ) -> Result<bool, CoreError> {
        let Some(existing) = self.db.get_plugin_by_slug(slug).await? else {
            return Ok(false);
        };
        let p_dir = self.plugins_store_dir().join(&existing.slug);
        if purge_data {
            let deleted = self.db.delete_plugin(&existing.slug).await?;
            let d_dir = self.plugin_fs_sandbox_dir(&existing.slug);
            let hist_dir = self
                .plugins_store_dir()
                .join(".history")
                .join(&existing.slug);
            let _ = tokio::task::spawn_blocking(move || {
                let _ = std::fs::remove_dir_all(p_dir);
                let _ = std::fs::remove_dir_all(d_dir);
                let _ = std::fs::remove_dir_all(hist_dir);
            })
            .await;
            let _ = self
                .db
                .delete_extension_versions("plugin", &existing.slug)
                .await;
            Ok(deleted)
        } else {
            let marked = self
                .db
                .mark_plugin_uninstalled_preserved(&existing.slug)
                .await?;
            let _ = tokio::task::spawn_blocking(move || {
                let _ = std::fs::remove_dir_all(p_dir);
            })
            .await;
            Ok(marked)
        }
    }

    /// Backward-compatible uninstall helper (defaults to safe non-destructive preserve).
    pub async fn uninstall_plugin(&self, slug: &str) -> Result<bool, CoreError> {
        self.uninstall_plugin_with_options(slug, false).await
    }

    async fn build_site_context(&self, locale: &str) -> PluginSiteContext {
        let settings = self
            .db
            .get_site_settings(&self.config.public_url)
            .await
            .ok();
        PluginSiteContext {
            site_title: settings
                .as_ref()
                .map(|s| s.site_title.clone())
                .unwrap_or_else(|| "FerrousCMS".to_string()),
            public_url: settings
                .as_ref()
                .map(|s| s.public_url.clone())
                .unwrap_or_else(|| self.config.public_url.clone()),
            locale: locale.to_string(),
        }
    }

    /// Executes a single active plugin inside the Wasmtime sandbox on Tokio's blocking pool,
    /// persisting approved KV writes on success and applying the fault circuit breaker on
    /// trap/timeout/OOM so malfunctioning plugins auto-disable cleanly without crashing the CMS.
    pub async fn execute_plugin(
        &self,
        plugin: &PluginRecord,
        kind: &str,
        name: &str,
        payload: Value,
        locale: &str,
    ) -> Result<PluginExecutionOutput, CoreError> {
        if plugin.status != "active" {
            return Err(CoreError::Forbidden(format!(
                "plugin '{}' is not active (status: {})",
                plugin.slug, plugin.status
            )));
        }

        let wasm_disk_path = self.plugins_store_dir().join(&plugin.wasm_path);
        let kv_snapshot = if plugin.approved_permissions.kv_storage {
            self.db.load_plugin_kv(&plugin.id).await?
        } else {
            BTreeMap::new()
        };
        let fs_root = if plugin.approved_permissions.fs_data {
            Some(self.plugin_fs_sandbox_dir(&plugin.slug))
        } else {
            None
        };
        let site_ctx = self.build_site_context(locale).await;

        let req = PluginInvokeRequest {
            kind: kind.to_string(),
            name: name.to_string(),
            payload,
            settings: plugin.settings.clone(),
            context: site_ctx,
        };

        let runtime = self.plugin_runtime.clone();
        let slug = plugin.slug.clone();
        let limits = plugin.manifest.limits.clone();
        let approved = plugin.approved_permissions.clone();
        let http_executor: Option<std::sync::Arc<dyn ferrous_cms_plugin_host::PluginHttpExecutor>> =
            if approved.http_outbound.is_empty() {
                None
            } else {
                Some(std::sync::Arc::new(
                    crate::plugin_extensions::SsrfGuardedPluginHttpExecutor::new(
                        tokio::runtime::Handle::current(),
                    ),
                ))
            };

        let join_res =
            tokio::task::spawn_blocking(move || -> Result<PluginExecutionOutput, String> {
                let wasm_bytes = std::fs::read(&wasm_disk_path)
                    .map_err(|e| format!("failed to read wasm: {e}"))?;
                runtime
                    .execute_blocking_with_http(
                        &slug,
                        &wasm_bytes,
                        &limits,
                        &approved,
                        kv_snapshot,
                        fs_root,
                        http_executor,
                        &req,
                    )
                    .map_err(|e| e.to_string())
            })
            .await;

        match join_res {
            Ok(Ok(output)) => {
                if !output.kv_writes.is_empty() && plugin.approved_permissions.kv_storage {
                    self.db
                        .write_plugin_kv_batch(&plugin.id, &output.kv_writes)
                        .await?;
                }
                if plugin.consecutive_failures > 0 {
                    let _ = self.db.reset_plugin_failures(&plugin.slug).await;
                }
                Ok(output)
            }
            Ok(Err(err_msg)) => {
                tracing::warn!(plugin = %plugin.slug, kind, name, error = %err_msg, "sandboxed plugin failed cleanly");
                self.handle_plugin_fault(&plugin.slug, kind, name, &err_msg)
                    .await;
                Err(CoreError::Validation(format!(
                    "plugin '{}' execution failed: {err_msg}",
                    plugin.slug
                )))
            }
            Err(join_err) => {
                let msg = format!("plugin worker join error: {join_err}");
                self.handle_plugin_fault(&plugin.slug, kind, name, &msg)
                    .await;
                Err(CoreError::Internal(msg))
            }
        }
    }

    async fn handle_plugin_fault(&self, slug: &str, kind: &str, name: &str, err_msg: &str) {
        let policy = self.db.get_extension_policy().await;
        if let Ok((failures, tripped)) = self
            .db
            .record_plugin_failure_with_breaker(slug, err_msg, policy.circuit_breaker_threshold)
            .await
        {
            if tripped {
                tracing::error!(
                    plugin = %slug,
                    consecutive_failures = failures,
                    threshold = policy.circuit_breaker_threshold,
                    "circuit breaker tripped — plugin auto-disabled"
                );
                let _ = self
                    .db
                    .append_audit_log(
                        None,
                        "circuit-breaker",
                        "127.0.0.1",
                        "plugin.auto_disabled",
                        "plugin",
                        slug,
                        json!({
                            "kind": kind,
                            "name": name,
                            "consecutiveFailures": failures,
                            "threshold": policy.circuit_breaker_threshold,
                            "lastError": err_msg.chars().take(300).collect::<String>(),
                        }),
                    )
                    .await;
            }
        }
    }

    /// Runs `filter:seo.meta` across all active plugins declaring & approved for that hook.
    pub async fn run_seo_meta_filters(
        &self,
        mut meta: SeoMetaPayload,
        locale: &str,
    ) -> SeoMetaPayload {
        let Ok(plugins) = self.db.list_plugins().await else {
            return meta;
        };
        for p in plugins {
            if p.status != "active"
                || !p
                    .approved_permissions
                    .hooks
                    .iter()
                    .any(|h| h == "filter:seo.meta")
            {
                continue;
            }
            let Ok(payload) = serde_json::to_value(&meta) else {
                continue;
            };
            if let Ok(out) = self
                .execute_plugin(&p, "hook", "filter:seo.meta", payload, locale)
                .await
            {
                if out.response.ok {
                    if let Ok(next_meta) =
                        serde_json::from_value::<SeoMetaPayload>(out.response.payload)
                    {
                        meta = next_meta;
                    }
                }
            }
        }
        meta
    }

    /// Dispatches a non-blocking action hook across all active plugins approved for that hook.
    pub async fn run_plugin_action_hooks(&self, hook_name: &str, payload: Value, locale: &str) {
        let Ok(plugins) = self.db.list_plugins().await else {
            return;
        };
        for p in plugins {
            if p.status != "active" || !p.approved_permissions.hooks.iter().any(|h| h == hook_name)
            {
                continue;
            }
            let _ = self
                .execute_plugin(&p, "hook", hook_name, payload.clone(), locale)
                .await;
        }
    }

    /// Dispatches a public extension route `/ext/{slug}/{subpath}` to an active plugin
    /// ONLY if that exact path (or wildcard prefix ending in `/*`) was approved.
    pub async fn invoke_plugin_route(
        &self,
        slug: &str,
        full_path: &str,
        method: &str,
        query: BTreeMap<String, String>,
        body: Value,
        locale: &str,
    ) -> Result<PluginExecutionOutput, CoreError> {
        let plugin = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("plugin '{slug}' not found")))?;
        if plugin.status != "active" {
            return Err(CoreError::NotFound(format!(
                "plugin '{slug}' is not active"
            )));
        }

        let route_allowed = plugin.approved_permissions.routes.iter().any(|r| {
            if let Some(prefix) = r.strip_suffix("/*") {
                full_path == prefix || full_path.starts_with(&format!("{prefix}/"))
            } else {
                r == full_path
            }
        });
        if !route_allowed {
            return Err(CoreError::NotFound(format!(
                "plugin route '{full_path}' is not registered or approved"
            )));
        }

        let payload = json!({
            "method": method,
            "path": full_path,
            "query": query,
            "body": body,
        });
        self.execute_plugin(&plugin, "route", full_path, payload, locale)
            .await
    }

    /// Renders a custom plugin block (`pluginSlug`, `blockKind`) returning ammonia-sanitized HTML.
    pub async fn render_plugin_block(
        &self,
        slug: &str,
        block_kind: &str,
        data: Value,
        locale: &str,
    ) -> Option<String> {
        let plugin = self.db.get_plugin_by_slug(slug).await.ok().flatten()?;
        let block_allowed = plugin
            .approved_permissions
            .blocks
            .iter()
            .any(|b| b == block_kind)
            || plugin
                .approved_permissions
                .block_defs
                .iter()
                .any(|d| d.key == block_kind);
        if plugin.status != "active" || !block_allowed {
            return None;
        }
        let out = self
            .execute_plugin(&plugin, "block", block_kind, data, locale)
            .await
            .ok()?;
        if !out.response.ok {
            return None;
        }
        out.response
            .payload
            .get("html")
            .and_then(Value::as_str)
            .map(String::from)
    }

    /// Executes an active Shop payment gateway plugin (`payment:charge`).
    pub async fn execute_payment_plugin(
        &self,
        slug: &str,
        charge_req: PaymentChargeRequest,
        locale: &str,
    ) -> Result<PaymentChargeResponse, CoreError> {
        let plugin = self
            .db
            .get_plugin_by_slug(slug)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("payment plugin '{slug}' not found")))?;
        if plugin.status != "active"
            || !plugin
                .approved_permissions
                .hooks
                .iter()
                .any(|h| h == "payment:charge")
        {
            return Err(CoreError::Forbidden(format!(
                "payment plugin '{slug}' is not active or lacks approved payment:charge permission"
            )));
        }
        let payload =
            serde_json::to_value(charge_req).map_err(|e| CoreError::Internal(e.to_string()))?;
        let out = self
            .execute_plugin(&plugin, "payment", "payment:charge", payload, locale)
            .await?;
        if !out.response.ok {
            return Err(CoreError::Validation(
                out.response
                    .error
                    .unwrap_or_else(|| "payment plugin returned failure".to_string()),
            ));
        }
        serde_json::from_value(out.response.payload)
            .map_err(|e| CoreError::Validation(format!("invalid payment plugin response: {e}")))
    }

    /// Lists all active plugin custom blocks and active payment plugins for Admin UI / Storefront discovery.
    pub async fn list_active_plugin_capabilities(
        &self,
    ) -> Result<(Vec<(String, String, String)>, Vec<(String, String, bool)>), CoreError> {
        let plugins = self.db.list_plugins().await?;
        let mut blocks = Vec::new();
        let mut payment_gateways = Vec::new();
        for p in plugins {
            if p.status != "active" {
                continue;
            }
            for blk in &p.approved_permissions.blocks {
                blocks.push((p.slug.clone(), blk.clone(), p.name.clone()));
            }
            if p.approved_permissions
                .hooks
                .iter()
                .any(|h| h == "payment:charge")
            {
                payment_gateways.push((p.slug.clone(), p.name.clone(), p.dev_only));
            }
        }
        Ok((blocks, payment_gateways))
    }
}
