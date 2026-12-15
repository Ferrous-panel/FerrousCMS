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
use std::path::PathBuf;

fn parse_dt(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRecord {
    pub id: String,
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

    Ok(PluginRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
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

    Ok(PluginRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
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
        installed_at: r.try_get("installed_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    })
}

impl DbPool {
    pub async fn list_plugins(&self) -> Result<Vec<PluginRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name, version, description, author, api_version, wasm_path,
                            wasm_sha256, manifest_json, requested_permissions_json,
                            approved_permissions_json, status, dev_only, settings_json,
                            last_error, installed_at, updated_at
                     FROM plugins ORDER BY installed_at DESC",
                )
                .fetch_all(pool)
                .await?;
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    out.push(decode_sqlite_plugin(r)?);
                }
                Ok(out)
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name, version, description, author, api_version, wasm_path,
                            wasm_sha256, manifest_json, requested_permissions_json,
                            approved_permissions_json, status, dev_only, settings_json,
                            last_error, installed_at, updated_at
                     FROM plugins ORDER BY installed_at DESC",
                )
                .fetch_all(pool)
                .await?;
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
                let row = sqlx::query(
                    "SELECT id, slug, name, version, description, author, api_version, wasm_path,
                            wasm_sha256, manifest_json, requested_permissions_json,
                            approved_permissions_json, status, dev_only, settings_json,
                            last_error, installed_at, updated_at
                     FROM plugins WHERE slug = ?1 LIMIT 1",
                )
                .bind(&clean)
                .fetch_optional(pool)
                .await?;
                row.as_ref().map(decode_sqlite_plugin).transpose()
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, slug, name, version, description, author, api_version, wasm_path,
                            wasm_sha256, manifest_json, requested_permissions_json,
                            approved_permissions_json, status, dev_only, settings_json,
                            last_error, installed_at, updated_at
                     FROM plugins WHERE slug = $1 LIMIT 1",
                )
                .bind(&clean)
                .fetch_optional(pool)
                .await?;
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
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let existing = self.get_plugin_by_slug(&manifest.slug).await?;
        let id = existing
            .as_ref()
            .map(|p| p.id.clone())
            .unwrap_or_else(new_id);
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

        // Always reset newly installed/upgraded plugin to `pending_approval` so an administrator
        // MUST review permissions and checksum before any code runs!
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
                        (id, slug, name, version, description, author, api_version, wasm_path,
                         wasm_sha256, manifest_json, requested_permissions_json,
                         approved_permissions_json, status, dev_only, settings_json,
                         last_error, installed_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'pending_approval', ?13, ?14, '', ?15, ?16)
                     ON CONFLICT(slug) DO UPDATE SET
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
                        updated_at = excluded.updated_at",
                )
                .bind(&id)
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
                .bind(&now_str)
                .bind(&now_str)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO plugins
                        (id, slug, name, version, description, author, api_version, wasm_path,
                         wasm_sha256, manifest_json, requested_permissions_json,
                         approved_permissions_json, status, dev_only, settings_json,
                         last_error, installed_at, updated_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 'pending_approval', $13, $14, '', $15, $16)
                     ON CONFLICT(slug) DO UPDATE SET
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
                        updated_at = EXCLUDED.updated_at",
                )
                .bind(&id)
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
                     SET approved_permissions_json = ?1, status = ?2, last_error = '', updated_at = ?3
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
                     SET approved_permissions_json = $1, status = $2, last_error = '', updated_at = $3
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

    pub async fn record_plugin_last_error(
        &self,
        slug: &str,
        last_error: &str,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let truncated: String = last_error.chars().take(500).collect();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("UPDATE plugins SET last_error = ?1, updated_at = ?2 WHERE slug = ?3")
                    .bind(&truncated)
                    .bind(&now_str)
                    .bind(slug)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("UPDATE plugins SET last_error = $1, updated_at = $2 WHERE slug = $3")
                    .bind(&truncated)
                    .bind(now)
                    .bind(slug)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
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

impl AppContext {
    fn plugins_store_dir(&self) -> PathBuf {
        self.config.data_dir.join("plugins")
    }

    fn plugin_fs_sandbox_dir(&self, slug: &str) -> PathBuf {
        self.config.data_dir.join("plugin_data").join(slug)
    }

    /// Persists an extracted, validated plugin package to disk and DB in `pending_approval` state.
    pub async fn install_extracted_plugin(
        &self,
        pkg: ExtractedPluginPackage,
    ) -> Result<PluginRecord, CoreError> {
        let slug = pkg.manifest.slug.clone();
        let wasm_filename = pkg.manifest.wasm_file.clone();
        let dest_dir = self.plugins_store_dir().join(&slug);
        let dest_wasm = dest_dir.join(&wasm_filename);
        let dest_toml = dest_dir.join("plugin.toml");

        let wasm_bytes = pkg.wasm_bytes.clone();
        let raw_toml = pkg.raw_manifest_toml.clone();

        tokio::task::spawn_blocking(move || -> Result<(), CoreError> {
            std::fs::create_dir_all(&dest_dir)?;
            std::fs::write(&dest_wasm, &wasm_bytes)?;
            std::fs::write(&dest_toml, raw_toml.as_bytes())?;
            Ok(())
        })
        .await
        .map_err(|e| CoreError::Internal(format!("plugin install worker failed: {e}")))??;

        let rel_path = format!("{slug}/{wasm_filename}");
        self.db
            .upsert_installed_plugin(&pkg.manifest, &rel_path, &pkg.wasm_sha256)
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
        self.install_extracted_plugin(pkg).await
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
            self.db
                .create_content_type(UpsertContentTypeParams {
                    slug: ct.slug.clone(),
                    name: names,
                    description: ct.description.clone(),
                    module_owner: format!("plugin:{slug}"),
                    has_archive: true,
                    url_prefix: ct.slug.clone(),
                    schema: Vec::new(),
                    icon: "puzzle".to_string(),
                })
                .await?;
        }

        self.db
            .set_plugin_approval_and_status(slug, &approved, "active")
            .await
    }

    /// Uninstalls a plugin from DB (`plugin_kv` cascades) and removes its files from disk.
    pub async fn uninstall_plugin(&self, slug: &str) -> Result<bool, CoreError> {
        let deleted = self.db.delete_plugin(slug).await?;
        if deleted {
            let p_dir = self.plugins_store_dir().join(slug);
            let d_dir = self.plugin_fs_sandbox_dir(slug);
            let _ = tokio::task::spawn_blocking(move || {
                let _ = std::fs::remove_dir_all(p_dir);
                let _ = std::fs::remove_dir_all(d_dir);
            })
            .await;
        }
        Ok(deleted)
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
    /// persisting approved KV writes on success and recording `last_error` cleanly on trap/timeout
    /// without ever crashing the CMS.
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

        let join_res =
            tokio::task::spawn_blocking(move || -> Result<PluginExecutionOutput, String> {
                let wasm_bytes = std::fs::read(&wasm_disk_path)
                    .map_err(|e| format!("failed to read wasm: {e}"))?;
                runtime
                    .execute_blocking(
                        &slug,
                        &wasm_bytes,
                        &limits,
                        &approved,
                        kv_snapshot,
                        fs_root,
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
                Ok(output)
            }
            Ok(Err(err_msg)) => {
                tracing::warn!(plugin = %plugin.slug, kind, name, error = %err_msg, "sandboxed plugin failed cleanly");
                let _ = self
                    .db
                    .record_plugin_last_error(&plugin.slug, &err_msg)
                    .await;
                Err(CoreError::Validation(format!(
                    "plugin '{}' execution failed: {err_msg}",
                    plugin.slug
                )))
            }
            Err(join_err) => {
                let msg = format!("plugin worker join error: {join_err}");
                let _ = self.db.record_plugin_last_error(&plugin.slug, &msg).await;
                Err(CoreError::Internal(msg))
            }
        }
    }

    /// Runs `filter:seo.meta` across all active plugins declaring & approved for that hook.
    /// Fault-isolated: if any plugin traps/fails, the previous SEO metadata is preserved intact.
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

    /// Dispatches a non-blocking action hook (e.g. `action:entry.published`, `action:contact.submitted`,
    /// `action:order.created`) across all active plugins approved for that hook.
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
        if plugin.status != "active"
            || !plugin
                .approved_permissions
                .blocks
                .iter()
                .any(|b| b == block_kind)
        {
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
