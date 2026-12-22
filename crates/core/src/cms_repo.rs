use crate::cms_models::{
    sanitize_blocks_and_extract_text, validate_entry_fields_against_schema, validate_field_schemas,
    validate_menu_items, validate_slug, ContentBlock, ContentType, EntryRecord, EntryRelationItem,
    EntryRevision, EntrySeo, EntryStatus, FieldSchema, LocalizedMap, MediaItem, MediaVariants,
    MenuItemNode, MenuRecord, PublicWebhook, TaxonomyRecord, TermRecord, WebhookDeliveryRecord,
    WebhookRecord,
};
use crate::db::DbPool;
use crate::error::CoreError;
use crate::models::validate_locale_code;
use crate::repo::new_id;
use crate::security::{generate_token_hex, sha256_hex};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::Row;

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
pub struct UpsertContentTypeParams {
    pub slug: String,
    pub name: LocalizedMap,
    pub description: String,
    pub module_owner: String,
    pub has_archive: bool,
    pub url_prefix: String,
    pub schema: Vec<FieldSchema>,
    pub icon: String,
}

#[derive(Debug, Clone)]
pub struct SaveEntryParams {
    pub content_type_id: String,
    pub translation_group_id: Option<String>,
    pub locale: String,
    pub slug: String,
    pub title: String,
    pub excerpt: String,
    pub status: EntryStatus,
    pub blocks: Vec<ContentBlock>,
    pub fields: Value,
    pub seo: EntrySeo,
    pub featured_media_id: Option<String>,
    pub is_featured: bool,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub term_ids: Vec<String>,
    pub relations: Vec<EntryRelationItem>,
    pub change_note: String,
}

#[derive(Debug, Clone)]
pub struct InsertMediaParams {
    pub id: String,
    pub filename: String,
    pub storage_path: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub width: i64,
    pub height: i64,
    pub sha256: String,
    pub alt: LocalizedMap,
    pub caption: LocalizedMap,
    pub variants: MediaVariants,
    pub uploaded_by: Option<String>,
}

impl DbPool {
    // ========================================================================
    // Dynamic Content Types
    // ========================================================================

    pub async fn list_content_types(&self) -> Result<Vec<ContentType>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name_json, description, module_owner, has_archive, url_prefix,
                            schema_json, icon, is_system, created_at, updated_at
                     FROM content_types ORDER BY is_system DESC, slug ASC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_ct).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name_json, description, module_owner, has_archive, url_prefix,
                            schema_json, icon, is_system, created_at, updated_at
                     FROM content_types ORDER BY is_system DESC, slug ASC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_ct).collect())
            }
        }
    }

    pub async fn get_content_type(
        &self,
        id_or_slug: &str,
    ) -> Result<Option<ContentType>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, slug, name_json, description, module_owner, has_archive, url_prefix,
                            schema_json, icon, is_system, created_at, updated_at
                     FROM content_types WHERE id = ?1 OR slug = ?1 LIMIT 1",
                )
                .bind(id_or_slug)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_sqlite_ct(&r)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, slug, name_json, description, module_owner, has_archive, url_prefix,
                            schema_json, icon, is_system, created_at, updated_at
                     FROM content_types WHERE id = $1 OR slug = $1 LIMIT 1",
                )
                .bind(id_or_slug)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_pg_ct(&r)))
            }
        }
    }

    pub async fn create_content_type(
        &self,
        params: UpsertContentTypeParams,
    ) -> Result<ContentType, CoreError> {
        let slug = validate_slug(&params.slug, "contentType")?;
        let prefix = if params.url_prefix.trim().is_empty() {
            slug.clone()
        } else {
            validate_slug(&params.url_prefix, "urlPrefix")?
        };
        let schema = validate_field_schemas(&params.schema)?;
        if params.name.is_empty() {
            return Err(CoreError::Validation(
                "contentType name map must contain at least one localized label".to_string(),
            ));
        }

        let id = new_id();
        let now = Utc::now();
        let name_val = serde_json::to_value(&params.name)
            .map_err(|e| CoreError::Internal(format!("serialize name: {e}")))?;
        let schema_val = serde_json::to_value(&schema)
            .map_err(|e| CoreError::Internal(format!("serialize schema: {e}")))?;
        let icon = if params.icon.trim().is_empty() {
            "file-text".to_string()
        } else {
            params.icon.trim().chars().take(32).collect()
        };
        let desc: String = params.description.trim().chars().take(300).collect();
        let owner = if params.module_owner.trim().is_empty() {
            "core".to_string()
        } else {
            params.module_owner.trim().to_ascii_lowercase()
        };

        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                sqlx::query(
                    "INSERT INTO content_types (
                        id, slug, name_json, description, module_owner, has_archive, url_prefix,
                        schema_json, icon, is_system, created_at, updated_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?10)",
                )
                .bind(&id)
                .bind(&slug)
                .bind(name_val.to_string())
                .bind(&desc)
                .bind(&owner)
                .bind(if params.has_archive { 1_i64 } else { 0_i64 })
                .bind(&prefix)
                .bind(schema_val.to_string())
                .bind(&icon)
                .bind(&now_str)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO content_types (
                        id, slug, name_json, description, module_owner, has_archive, url_prefix,
                        schema_json, icon, is_system, created_at, updated_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, FALSE, $10, $10)",
                )
                .bind(&id)
                .bind(&slug)
                .bind(&name_val)
                .bind(&desc)
                .bind(&owner)
                .bind(params.has_archive)
                .bind(&prefix)
                .bind(&schema_val)
                .bind(&icon)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }

        self.get_content_type(&id)
            .await?
            .ok_or_else(|| CoreError::Internal("created content type missing".into()))
    }

    pub async fn update_content_type(
        &self,
        id: &str,
        params: UpsertContentTypeParams,
    ) -> Result<ContentType, CoreError> {
        let existing = self
            .get_content_type(id)
            .await?
            .ok_or_else(|| CoreError::NotFound("content type not found".to_string()))?;
        let schema = validate_field_schemas(&params.schema)?;
        let prefix = if params.url_prefix.trim().is_empty() {
            existing.url_prefix.clone()
        } else {
            validate_slug(&params.url_prefix, "urlPrefix")?
        };
        let name_val = serde_json::to_value(&params.name)
            .map_err(|e| CoreError::Internal(format!("serialize name: {e}")))?;
        let schema_val = serde_json::to_value(&schema)
            .map_err(|e| CoreError::Internal(format!("serialize schema: {e}")))?;
        let desc: String = params.description.trim().chars().take(300).collect();
        let icon = if params.icon.trim().is_empty() {
            existing.icon.clone()
        } else {
            params.icon.trim().chars().take(32).collect()
        };
        let now = Utc::now();

        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE content_types
                     SET name_json = ?1, description = ?2, has_archive = ?3, url_prefix = ?4,
                         schema_json = ?5, icon = ?6, updated_at = ?7
                     WHERE id = ?8",
                )
                .bind(name_val.to_string())
                .bind(&desc)
                .bind(if params.has_archive { 1_i64 } else { 0_i64 })
                .bind(&prefix)
                .bind(schema_val.to_string())
                .bind(&icon)
                .bind(now.to_rfc3339())
                .bind(&existing.id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE content_types
                     SET name_json = $1, description = $2, has_archive = $3, url_prefix = $4,
                         schema_json = $5, icon = $6, updated_at = $7
                     WHERE id = $8",
                )
                .bind(&name_val)
                .bind(&desc)
                .bind(params.has_archive)
                .bind(&prefix)
                .bind(&schema_val)
                .bind(&icon)
                .bind(now)
                .bind(&existing.id)
                .execute(pool)
                .await?;
            }
        }

        self.get_content_type(&existing.id)
            .await?
            .ok_or_else(|| CoreError::NotFound("content type not found".to_string()))
    }

    pub async fn delete_content_type(&self, id: &str) -> Result<(), CoreError> {
        let existing = self
            .get_content_type(id)
            .await?
            .ok_or_else(|| CoreError::NotFound("content type not found".to_string()))?;
        if existing.is_system {
            return Err(CoreError::Conflict(
                "system content types cannot be deleted".to_string(),
            ));
        }
        let count: i64 = match self {
            Self::Sqlite(pool) => {
                let r: (i64,) =
                    sqlx::query_as("SELECT COUNT(*) FROM entries WHERE content_type_id = ?1")
                        .bind(&existing.id)
                        .fetch_one(pool)
                        .await?;
                r.0
            }
            Self::Postgres(pool) => {
                let r: (i64,) =
                    sqlx::query_as("SELECT COUNT(*) FROM entries WHERE content_type_id = $1")
                        .bind(&existing.id)
                        .fetch_one(pool)
                        .await?;
                r.0
            }
        };
        if count > 0 {
            return Err(CoreError::Conflict(format!(
                "cannot delete content type '{}' while {count} entries still reference it",
                existing.slug
            )));
        }
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM content_types WHERE id = ?1")
                    .bind(&existing.id)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM content_types WHERE id = $1")
                    .bind(&existing.id)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }

    // ========================================================================
    // Taxonomies & Terms
    // ========================================================================

    pub async fn list_taxonomies(&self) -> Result<Vec<TaxonomyRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name_json, hierarchical, content_type_slugs_json, created_at
                     FROM taxonomies ORDER BY slug ASC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_taxonomy).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name_json, hierarchical, content_type_slugs_json, created_at
                     FROM taxonomies ORDER BY slug ASC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_taxonomy).collect())
            }
        }
    }

    pub async fn create_taxonomy(
        &self,
        slug: &str,
        name: LocalizedMap,
        hierarchical: bool,
        content_type_slugs: Vec<String>,
    ) -> Result<TaxonomyRecord, CoreError> {
        let clean_slug = validate_slug(slug, "taxonomy")?;
        if name.is_empty() {
            return Err(CoreError::Validation(
                "taxonomy name must not be empty".to_string(),
            ));
        }
        let mut clean_types = Vec::new();
        for s in content_type_slugs {
            clean_types.push(validate_slug(&s, "contentTypeSlug")?);
        }
        let id = new_id();
        let now = Utc::now();
        let name_val = serde_json::to_value(&name)
            .map_err(|e| CoreError::Internal(format!("serialize taxonomy name: {e}")))?;
        let types_val = serde_json::to_value(&clean_types)
            .map_err(|e| CoreError::Internal(format!("serialize taxonomy types: {e}")))?;

        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO taxonomies (id, slug, name_json, hierarchical, content_type_slugs_json, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .bind(&id)
                .bind(&clean_slug)
                .bind(name_val.to_string())
                .bind(if hierarchical { 1_i64 } else { 0_i64 })
                .bind(types_val.to_string())
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO taxonomies (id, slug, name_json, hierarchical, content_type_slugs_json, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind(&id)
                .bind(&clean_slug)
                .bind(&name_val)
                .bind(hierarchical)
                .bind(&types_val)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }

        Ok(TaxonomyRecord {
            id,
            slug: clean_slug,
            name,
            hierarchical,
            content_type_slugs: clean_types,
            created_at: now,
        })
    }

    pub async fn list_terms(
        &self,
        taxonomy_id: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Vec<TermRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = match (taxonomy_id, locale) {
                    (Some(tid), Some(loc)) => {
                        sqlx::query(
                            "SELECT id, taxonomy_id, locale, slug, name, description, parent_id, sort_order, created_at
                             FROM terms WHERE taxonomy_id = ?1 AND locale = ?2 ORDER BY sort_order ASC, name ASC",
                        )
                        .bind(tid)
                        .bind(loc)
                        .fetch_all(pool)
                        .await?
                    }
                    (Some(tid), None) => {
                        sqlx::query(
                            "SELECT id, taxonomy_id, locale, slug, name, description, parent_id, sort_order, created_at
                             FROM terms WHERE taxonomy_id = ?1 ORDER BY sort_order ASC, name ASC",
                        )
                        .bind(tid)
                        .fetch_all(pool)
                        .await?
                    }
                    _ => {
                        sqlx::query(
                            "SELECT id, taxonomy_id, locale, slug, name, description, parent_id, sort_order, created_at
                             FROM terms ORDER BY sort_order ASC, name ASC",
                        )
                        .fetch_all(pool)
                        .await?
                    }
                };
                Ok(rows.iter().map(decode_sqlite_term).collect())
            }
            Self::Postgres(pool) => {
                let rows = match (taxonomy_id, locale) {
                    (Some(tid), Some(loc)) => {
                        sqlx::query(
                            "SELECT id, taxonomy_id, locale, slug, name, description, parent_id, sort_order, created_at
                             FROM terms WHERE taxonomy_id = $1 AND locale = $2 ORDER BY sort_order ASC, name ASC",
                        )
                        .bind(tid)
                        .bind(loc)
                        .fetch_all(pool)
                        .await?
                    }
                    (Some(tid), None) => {
                        sqlx::query(
                            "SELECT id, taxonomy_id, locale, slug, name, description, parent_id, sort_order, created_at
                             FROM terms WHERE taxonomy_id = $1 ORDER BY sort_order ASC, name ASC",
                        )
                        .bind(tid)
                        .fetch_all(pool)
                        .await?
                    }
                    _ => {
                        sqlx::query(
                            "SELECT id, taxonomy_id, locale, slug, name, description, parent_id, sort_order, created_at
                             FROM terms ORDER BY sort_order ASC, name ASC",
                        )
                        .fetch_all(pool)
                        .await?
                    }
                };
                Ok(rows.iter().map(decode_pg_term).collect())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_term(
        &self,
        taxonomy_id: &str,
        locale: &str,
        slug: &str,
        name: &str,
        description: &str,
        parent_id: Option<String>,
        sort_order: i64,
    ) -> Result<TermRecord, CoreError> {
        let clean_locale = validate_locale_code(locale)?;
        let clean_slug = validate_slug(slug, "term")?;
        let clean_name = name.trim();
        if clean_name.is_empty()
            || clean_name.len() > 100
            || clean_name.chars().any(char::is_control)
        {
            return Err(CoreError::Validation(
                "term name must be 1..=100 printable characters".to_string(),
            ));
        }
        let clean_desc: String = description.trim().chars().take(300).collect();
        let id = new_id();
        let now = Utc::now();

        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO terms (id, taxonomy_id, locale, slug, name, description, parent_id, sort_order, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )
                .bind(&id)
                .bind(taxonomy_id)
                .bind(&clean_locale)
                .bind(&clean_slug)
                .bind(clean_name)
                .bind(&clean_desc)
                .bind(&parent_id)
                .bind(sort_order)
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO terms (id, taxonomy_id, locale, slug, name, description, parent_id, sort_order, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
                )
                .bind(&id)
                .bind(taxonomy_id)
                .bind(&clean_locale)
                .bind(&clean_slug)
                .bind(clean_name)
                .bind(&clean_desc)
                .bind(&parent_id)
                .bind(sort_order)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }

        Ok(TermRecord {
            id,
            taxonomy_id: taxonomy_id.to_string(),
            locale: clean_locale,
            slug: clean_slug,
            name: clean_name.to_string(),
            description: clean_desc,
            parent_id,
            sort_order,
            created_at: now,
        })
    }

    pub async fn delete_term(&self, term_id: &str) -> Result<bool, CoreError> {
        let affected = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM terms WHERE id = ?1")
                .bind(term_id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM terms WHERE id = $1")
                .bind(term_id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(affected > 0)
    }

    // ========================================================================
    // Entries, Blocks, Revisions, Relations, FTS & Scheduled Publishing
    // ========================================================================

    pub async fn create_entry(
        &self,
        params: SaveEntryParams,
        author_id: &str,
    ) -> Result<EntryRecord, CoreError> {
        let ct = self
            .get_content_type(&params.content_type_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("content type not found".to_string()))?;
        let locale = validate_locale_code(&params.locale)?;
        let slug = validate_slug(&params.slug, "entry")?;
        let title = params.title.trim();
        if title.is_empty() || title.len() > 240 || title.chars().any(char::is_control) {
            return Err(CoreError::Validation(
                "entry title must be 1..=240 printable characters".to_string(),
            ));
        }
        let excerpt: String = params.excerpt.trim().chars().take(600).collect();
        let (clean_blocks, plain_text) = sanitize_blocks_and_extract_text(&params.blocks)?;
        let clean_fields = validate_entry_fields_against_schema(&ct.schema, &params.fields)?;

        let now = Utc::now();
        let published_at = if params.status == EntryStatus::Published {
            Some(now)
        } else {
            None
        };
        if params.status == EntryStatus::Scheduled && params.scheduled_at.is_none() {
            return Err(CoreError::Validation(
                "scheduled entries must include scheduledAt timestamp".to_string(),
            ));
        }

        let id = new_id();
        let group_id = params
            .translation_group_id
            .filter(|g| !g.trim().is_empty())
            .unwrap_or_else(new_id);
        let rev_id = new_id();
        let blocks_val = serde_json::to_value(&clean_blocks)
            .map_err(|e| CoreError::Internal(format!("serialize blocks: {e}")))?;
        let seo_val = serde_json::to_value(&params.seo)
            .map_err(|e| CoreError::Internal(format!("serialize seo: {e}")))?;
        let change_note: String = if params.change_note.trim().is_empty() {
            "Initial version".to_string()
        } else {
            params.change_note.trim().chars().take(200).collect()
        };

        match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                let now_str = now.to_rfc3339();
                sqlx::query(
                    "INSERT INTO entries (
                        id, content_type_id, translation_group_id, locale, slug, title, excerpt,
                        status, blocks_json, fields_json, seo_json, plain_text, featured_media_id,
                        author_id, is_featured, published_at, scheduled_at, created_at, updated_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18)",
                )
                .bind(&id)
                .bind(&ct.id)
                .bind(&group_id)
                .bind(&locale)
                .bind(&slug)
                .bind(title)
                .bind(&excerpt)
                .bind(params.status.as_str())
                .bind(blocks_val.to_string())
                .bind(clean_fields.to_string())
                .bind(seo_val.to_string())
                .bind(&plain_text)
                .bind(&params.featured_media_id)
                .bind(author_id)
                .bind(if params.is_featured { 1_i64 } else { 0_i64 })
                .bind(published_at.map(|t| t.to_rfc3339()))
                .bind(params.scheduled_at.map(|t| t.to_rfc3339()))
                .bind(&now_str)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO entries_fts (entry_id, locale, title, excerpt, plain_text)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .bind(&id)
                .bind(&locale)
                .bind(title)
                .bind(&excerpt)
                .bind(&plain_text)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO entry_revisions (
                        id, entry_id, version_num, title, excerpt, blocks_json, fields_json,
                        seo_json, change_note, created_by, created_at
                    ) VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )
                .bind(&rev_id)
                .bind(&id)
                .bind(title)
                .bind(&excerpt)
                .bind(blocks_val.to_string())
                .bind(clean_fields.to_string())
                .bind(seo_val.to_string())
                .bind(&change_note)
                .bind(author_id)
                .bind(&now_str)
                .execute(&mut *tx)
                .await?;

                for tid in &params.term_ids {
                    sqlx::query(
                        "INSERT OR IGNORE INTO entry_terms (entry_id, term_id) VALUES (?1, ?2)",
                    )
                    .bind(&id)
                    .bind(tid)
                    .execute(&mut *tx)
                    .await?;
                }
                for rel in &params.relations {
                    sqlx::query(
                        "INSERT INTO entry_relations (id, source_entry_id, target_entry_id, field_key, sort_order)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                    )
                    .bind(new_id())
                    .bind(&id)
                    .bind(&rel.target_entry_id)
                    .bind(&rel.field_key)
                    .bind(rel.sort_order)
                    .execute(&mut *tx)
                    .await?;
                }
                tx.commit().await?;
            }
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                sqlx::query(
                    "INSERT INTO entries (
                        id, content_type_id, translation_group_id, locale, slug, title, excerpt,
                        status, blocks_json, fields_json, seo_json, plain_text, featured_media_id,
                        author_id, is_featured, published_at, scheduled_at, created_at, updated_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $18)",
                )
                .bind(&id)
                .bind(&ct.id)
                .bind(&group_id)
                .bind(&locale)
                .bind(&slug)
                .bind(title)
                .bind(&excerpt)
                .bind(params.status.as_str())
                .bind(&blocks_val)
                .bind(&clean_fields)
                .bind(&seo_val)
                .bind(&plain_text)
                .bind(&params.featured_media_id)
                .bind(author_id)
                .bind(params.is_featured)
                .bind(published_at)
                .bind(params.scheduled_at)
                .bind(now)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO entry_revisions (
                        id, entry_id, version_num, title, excerpt, blocks_json, fields_json,
                        seo_json, change_note, created_by, created_at
                    ) VALUES ($1, $2, 1, $3, $4, $5, $6, $7, $8, $9, $10)",
                )
                .bind(&rev_id)
                .bind(&id)
                .bind(title)
                .bind(&excerpt)
                .bind(&blocks_val)
                .bind(&clean_fields)
                .bind(&seo_val)
                .bind(&change_note)
                .bind(author_id)
                .bind(now)
                .execute(&mut *tx)
                .await?;

                for tid in &params.term_ids {
                    sqlx::query(
                        "INSERT INTO entry_terms (entry_id, term_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
                    )
                    .bind(&id)
                    .bind(tid)
                    .execute(&mut *tx)
                    .await?;
                }
                for rel in &params.relations {
                    sqlx::query(
                        "INSERT INTO entry_relations (id, source_entry_id, target_entry_id, field_key, sort_order)
                         VALUES ($1, $2, $3, $4, $5)",
                    )
                    .bind(new_id())
                    .bind(&id)
                    .bind(&rel.target_entry_id)
                    .bind(&rel.field_key)
                    .bind(rel.sort_order)
                    .execute(&mut *tx)
                    .await?;
                }
                tx.commit().await?;
            }
        }

        self.get_entry_by_id(&id)
            .await?
            .ok_or_else(|| CoreError::Internal("created entry missing".into()))
    }

    pub async fn update_entry(
        &self,
        entry_id: &str,
        params: SaveEntryParams,
        editor_id: &str,
    ) -> Result<EntryRecord, CoreError> {
        let existing = self
            .get_entry_by_id(entry_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("entry not found".to_string()))?;
        let ct = self
            .get_content_type(&existing.content_type_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("content type not found".to_string()))?;

        let locale = validate_locale_code(&params.locale)?;
        let slug = validate_slug(&params.slug, "entry")?;
        let title = params.title.trim();
        if title.is_empty() || title.len() > 240 || title.chars().any(char::is_control) {
            return Err(CoreError::Validation(
                "entry title must be 1..=240 printable characters".to_string(),
            ));
        }
        let excerpt: String = params.excerpt.trim().chars().take(600).collect();
        let (clean_blocks, plain_text) = sanitize_blocks_and_extract_text(&params.blocks)?;
        let clean_fields = validate_entry_fields_against_schema(&ct.schema, &params.fields)?;

        let now = Utc::now();
        let published_at = match params.status {
            EntryStatus::Published => existing.published_at.or(Some(now)),
            _ => existing.published_at,
        };
        if params.status == EntryStatus::Scheduled && params.scheduled_at.is_none() {
            return Err(CoreError::Validation(
                "scheduled entries must include scheduledAt timestamp".to_string(),
            ));
        }

        let blocks_val = serde_json::to_value(&clean_blocks)
            .map_err(|e| CoreError::Internal(format!("serialize blocks: {e}")))?;
        let seo_val = serde_json::to_value(&params.seo)
            .map_err(|e| CoreError::Internal(format!("serialize seo: {e}")))?;
        let change_note: String = if params.change_note.trim().is_empty() {
            "Updated entry".to_string()
        } else {
            params.change_note.trim().chars().take(200).collect()
        };
        let rev_id = new_id();

        match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                let max_ver: (i64,) = sqlx::query_as(
                    "SELECT COALESCE(MAX(version_num), 0) FROM entry_revisions WHERE entry_id = ?1",
                )
                .bind(entry_id)
                .fetch_one(&mut *tx)
                .await?;
                let next_ver = max_ver.0.saturating_add(1);
                let now_str = now.to_rfc3339();

                sqlx::query(
                    "UPDATE entries
                     SET locale = ?1, slug = ?2, title = ?3, excerpt = ?4, status = ?5,
                         blocks_json = ?6, fields_json = ?7, seo_json = ?8, plain_text = ?9,
                         featured_media_id = ?10, is_featured = ?11, published_at = ?12,
                         scheduled_at = ?13, updated_at = ?14
                     WHERE id = ?15",
                )
                .bind(&locale)
                .bind(&slug)
                .bind(title)
                .bind(&excerpt)
                .bind(params.status.as_str())
                .bind(blocks_val.to_string())
                .bind(clean_fields.to_string())
                .bind(seo_val.to_string())
                .bind(&plain_text)
                .bind(&params.featured_media_id)
                .bind(if params.is_featured { 1_i64 } else { 0_i64 })
                .bind(published_at.map(|t| t.to_rfc3339()))
                .bind(params.scheduled_at.map(|t| t.to_rfc3339()))
                .bind(&now_str)
                .bind(entry_id)
                .execute(&mut *tx)
                .await?;

                sqlx::query("DELETE FROM entries_fts WHERE entry_id = ?1")
                    .bind(entry_id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(
                    "INSERT INTO entries_fts (entry_id, locale, title, excerpt, plain_text)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .bind(entry_id)
                .bind(&locale)
                .bind(title)
                .bind(&excerpt)
                .bind(&plain_text)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO entry_revisions (
                        id, entry_id, version_num, title, excerpt, blocks_json, fields_json,
                        seo_json, change_note, created_by, created_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .bind(&rev_id)
                .bind(entry_id)
                .bind(next_ver)
                .bind(title)
                .bind(&excerpt)
                .bind(blocks_val.to_string())
                .bind(clean_fields.to_string())
                .bind(seo_val.to_string())
                .bind(&change_note)
                .bind(editor_id)
                .bind(&now_str)
                .execute(&mut *tx)
                .await?;

                sqlx::query("DELETE FROM entry_terms WHERE entry_id = ?1")
                    .bind(entry_id)
                    .execute(&mut *tx)
                    .await?;
                for tid in &params.term_ids {
                    sqlx::query(
                        "INSERT OR IGNORE INTO entry_terms (entry_id, term_id) VALUES (?1, ?2)",
                    )
                    .bind(entry_id)
                    .bind(tid)
                    .execute(&mut *tx)
                    .await?;
                }
                sqlx::query("DELETE FROM entry_relations WHERE source_entry_id = ?1")
                    .bind(entry_id)
                    .execute(&mut *tx)
                    .await?;
                for rel in &params.relations {
                    sqlx::query(
                        "INSERT INTO entry_relations (id, source_entry_id, target_entry_id, field_key, sort_order)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                    )
                    .bind(new_id())
                    .bind(entry_id)
                    .bind(&rel.target_entry_id)
                    .bind(&rel.field_key)
                    .bind(rel.sort_order)
                    .execute(&mut *tx)
                    .await?;
                }
                tx.commit().await?;
            }
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                let max_ver: (i64,) = sqlx::query_as(
                    "SELECT COALESCE(MAX(version_num), 0) FROM entry_revisions WHERE entry_id = $1",
                )
                .bind(entry_id)
                .fetch_one(&mut *tx)
                .await?;
                let next_ver = max_ver.0.saturating_add(1);

                sqlx::query(
                    "UPDATE entries
                     SET locale = $1, slug = $2, title = $3, excerpt = $4, status = $5,
                         blocks_json = $6, fields_json = $7, seo_json = $8, plain_text = $9,
                         featured_media_id = $10, is_featured = $11, published_at = $12,
                         scheduled_at = $13, updated_at = $14
                     WHERE id = $15",
                )
                .bind(&locale)
                .bind(&slug)
                .bind(title)
                .bind(&excerpt)
                .bind(params.status.as_str())
                .bind(&blocks_val)
                .bind(&clean_fields)
                .bind(&seo_val)
                .bind(&plain_text)
                .bind(&params.featured_media_id)
                .bind(params.is_featured)
                .bind(published_at)
                .bind(params.scheduled_at)
                .bind(now)
                .bind(entry_id)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO entry_revisions (
                        id, entry_id, version_num, title, excerpt, blocks_json, fields_json,
                        seo_json, change_note, created_by, created_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
                )
                .bind(&rev_id)
                .bind(entry_id)
                .bind(next_ver)
                .bind(title)
                .bind(&excerpt)
                .bind(&blocks_val)
                .bind(&clean_fields)
                .bind(&seo_val)
                .bind(&change_note)
                .bind(editor_id)
                .bind(now)
                .execute(&mut *tx)
                .await?;

                sqlx::query("DELETE FROM entry_terms WHERE entry_id = $1")
                    .bind(entry_id)
                    .execute(&mut *tx)
                    .await?;
                for tid in &params.term_ids {
                    sqlx::query(
                        "INSERT INTO entry_terms (entry_id, term_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
                    )
                    .bind(entry_id)
                    .bind(tid)
                    .execute(&mut *tx)
                    .await?;
                }
                sqlx::query("DELETE FROM entry_relations WHERE source_entry_id = $1")
                    .bind(entry_id)
                    .execute(&mut *tx)
                    .await?;
                for rel in &params.relations {
                    sqlx::query(
                        "INSERT INTO entry_relations (id, source_entry_id, target_entry_id, field_key, sort_order)
                         VALUES ($1, $2, $3, $4, $5)",
                    )
                    .bind(new_id())
                    .bind(entry_id)
                    .bind(&rel.target_entry_id)
                    .bind(&rel.field_key)
                    .bind(rel.sort_order)
                    .execute(&mut *tx)
                    .await?;
                }
                tx.commit().await?;
            }
        }

        self.get_entry_by_id(entry_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("entry not found".to_string()))
    }

    pub async fn get_entry_by_id(&self, entry_id: &str) -> Result<Option<EntryRecord>, CoreError> {
        let base = match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT e.id, e.content_type_id, ct.slug AS content_type_slug, e.translation_group_id,
                            e.locale, e.slug, e.title, e.excerpt, e.status, e.blocks_json, e.fields_json,
                            e.seo_json, e.featured_media_id, e.author_id, e.is_featured,
                            e.published_at, e.scheduled_at, e.created_at, e.updated_at
                     FROM entries e
                     INNER JOIN content_types ct ON ct.id = e.content_type_id
                     WHERE e.id = ?1 LIMIT 1",
                )
                .bind(entry_id)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_sqlite_entry(&r))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT e.id, e.content_type_id, ct.slug AS content_type_slug, e.translation_group_id,
                            e.locale, e.slug, e.title, e.excerpt, e.status, e.blocks_json, e.fields_json,
                            e.seo_json, e.featured_media_id, e.author_id, e.is_featured,
                            e.published_at, e.scheduled_at, e.created_at, e.updated_at
                     FROM entries e
                     INNER JOIN content_types ct ON ct.id = e.content_type_id
                     WHERE e.id = $1 LIMIT 1",
                )
                .bind(entry_id)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_pg_entry(&r))
            }
        };

        let Some(mut entry) = base else {
            return Ok(None);
        };
        entry.term_ids = self.get_entry_term_ids(&entry.id).await?;
        entry.relations = self.get_entry_relations(&entry.id).await?;
        Ok(Some(entry))
    }

    pub async fn get_published_entry_by_slug(
        &self,
        type_slug: &str,
        locale: &str,
        slug: &str,
    ) -> Result<Option<EntryRecord>, CoreError> {
        let base = match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT e.id, e.content_type_id, ct.slug AS content_type_slug, e.translation_group_id,
                            e.locale, e.slug, e.title, e.excerpt, e.status, e.blocks_json, e.fields_json,
                            e.seo_json, e.featured_media_id, e.author_id, e.is_featured,
                            e.published_at, e.scheduled_at, e.created_at, e.updated_at
                     FROM entries e
                     INNER JOIN content_types ct ON ct.id = e.content_type_id
                     WHERE (ct.slug = ?1 OR ct.url_prefix = ?1)
                       AND e.locale = ?2 AND e.slug = ?3 AND e.status = 'published'
                     LIMIT 1",
                )
                .bind(type_slug)
                .bind(locale)
                .bind(slug)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_sqlite_entry(&r))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT e.id, e.content_type_id, ct.slug AS content_type_slug, e.translation_group_id,
                            e.locale, e.slug, e.title, e.excerpt, e.status, e.blocks_json, e.fields_json,
                            e.seo_json, e.featured_media_id, e.author_id, e.is_featured,
                            e.published_at, e.scheduled_at, e.created_at, e.updated_at
                     FROM entries e
                     INNER JOIN content_types ct ON ct.id = e.content_type_id
                     WHERE (ct.slug = $1 OR ct.url_prefix = $1)
                       AND e.locale = $2 AND e.slug = $3 AND e.status = 'published'
                     LIMIT 1",
                )
                .bind(type_slug)
                .bind(locale)
                .bind(slug)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_pg_entry(&r))
            }
        };
        let Some(mut entry) = base else {
            return Ok(None);
        };
        entry.term_ids = self.get_entry_term_ids(&entry.id).await?;
        entry.relations = self.get_entry_relations(&entry.id).await?;
        Ok(Some(entry))
    }

    pub async fn list_entries(
        &self,
        content_type_slug: Option<&str>,
        locale: Option<&str>,
        status: Option<&str>,
        search_q: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<EntryRecord>, i64), CoreError> {
        let lim = limit.clamp(1, 200);
        let off = offset.max(0);
        let ct_f = content_type_slug.map(str::trim).filter(|s| !s.is_empty());
        let loc_f = locale.map(str::trim).filter(|s| !s.is_empty());
        let st_f = status.map(str::trim).filter(|s| !s.is_empty());
        let q_f = search_q.map(str::trim).filter(|s| !s.is_empty());
        let q_like = q_f.map(|q| format!("%{}%", q.to_ascii_lowercase()));

        let mut records = match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT e.id, e.content_type_id, ct.slug AS content_type_slug, e.translation_group_id,
                            e.locale, e.slug, e.title, e.excerpt, e.status, e.blocks_json, e.fields_json,
                            e.seo_json, e.featured_media_id, e.author_id, e.is_featured,
                            e.published_at, e.scheduled_at, e.created_at, e.updated_at
                     FROM entries e
                     INNER JOIN content_types ct ON ct.id = e.content_type_id
                     WHERE (?1 IS NULL OR ct.slug = ?1 OR ct.id = ?1)
                       AND (?2 IS NULL OR e.locale = ?2)
                       AND (?3 IS NULL OR e.status = ?3)
                       AND (?4 IS NULL OR lower(e.title) LIKE ?4 OR lower(e.excerpt) LIKE ?4 OR lower(e.plain_text) LIKE ?4)
                     ORDER BY e.updated_at DESC
                     LIMIT ?5 OFFSET ?6",
                )
                .bind(ct_f)
                .bind(loc_f)
                .bind(st_f)
                .bind(&q_like)
                .bind(lim)
                .bind(off)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_sqlite_entry).collect::<Vec<_>>()
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT e.id, e.content_type_id, ct.slug AS content_type_slug, e.translation_group_id,
                            e.locale, e.slug, e.title, e.excerpt, e.status, e.blocks_json, e.fields_json,
                            e.seo_json, e.featured_media_id, e.author_id, e.is_featured,
                            e.published_at, e.scheduled_at, e.created_at, e.updated_at
                     FROM entries e
                     INNER JOIN content_types ct ON ct.id = e.content_type_id
                     WHERE ($1::TEXT IS NULL OR ct.slug = $1 OR ct.id = $1)
                       AND ($2::TEXT IS NULL OR e.locale = $2)
                       AND ($3::TEXT IS NULL OR e.status = $3)
                       AND ($4::TEXT IS NULL OR lower(e.title) LIKE $4 OR lower(e.excerpt) LIKE $4 OR lower(e.plain_text) LIKE $4)
                     ORDER BY e.updated_at DESC
                     LIMIT $5 OFFSET $6",
                )
                .bind(ct_f)
                .bind(loc_f)
                .bind(st_f)
                .bind(&q_like)
                .bind(lim)
                .bind(off)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_pg_entry).collect::<Vec<_>>()
            }
        };

        let total: i64 = match self {
            Self::Sqlite(pool) => {
                let r: (i64,) = sqlx::query_as(
                    "SELECT COUNT(*) FROM entries e
                     INNER JOIN content_types ct ON ct.id = e.content_type_id
                     WHERE (?1 IS NULL OR ct.slug = ?1 OR ct.id = ?1)
                       AND (?2 IS NULL OR e.locale = ?2)
                       AND (?3 IS NULL OR e.status = ?3)
                       AND (?4 IS NULL OR lower(e.title) LIKE ?4 OR lower(e.excerpt) LIKE ?4 OR lower(e.plain_text) LIKE ?4)",
                )
                .bind(ct_f)
                .bind(loc_f)
                .bind(st_f)
                .bind(&q_like)
                .fetch_one(pool)
                .await?;
                r.0
            }
            Self::Postgres(pool) => {
                let r: (i64,) = sqlx::query_as(
                    "SELECT COUNT(*) FROM entries e
                     INNER JOIN content_types ct ON ct.id = e.content_type_id
                     WHERE ($1::TEXT IS NULL OR ct.slug = $1 OR ct.id = $1)
                       AND ($2::TEXT IS NULL OR e.locale = $2)
                       AND ($3::TEXT IS NULL OR e.status = $3)
                       AND ($4::TEXT IS NULL OR lower(e.title) LIKE $4 OR lower(e.excerpt) LIKE $4 OR lower(e.plain_text) LIKE $4)",
                )
                .bind(ct_f)
                .bind(loc_f)
                .bind(st_f)
                .bind(&q_like)
                .fetch_one(pool)
                .await?;
                r.0
            }
        };

        for rec in &mut records {
            rec.term_ids = self.get_entry_term_ids(&rec.id).await?;
            rec.relations = self.get_entry_relations(&rec.id).await?;
        }
        Ok((records, total))
    }

    pub async fn delete_entry(&self, entry_id: &str) -> Result<bool, CoreError> {
        let affected = match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                sqlx::query("DELETE FROM entries_fts WHERE entry_id = ?1")
                    .bind(entry_id)
                    .execute(&mut *tx)
                    .await?;
                let res = sqlx::query("DELETE FROM entries WHERE id = ?1")
                    .bind(entry_id)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
                res.rows_affected()
            }
            Self::Postgres(pool) => sqlx::query("DELETE FROM entries WHERE id = $1")
                .bind(entry_id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(affected > 0)
    }

    pub async fn list_entry_revisions(
        &self,
        entry_id: &str,
    ) -> Result<Vec<EntryRevision>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, entry_id, version_num, title, excerpt, blocks_json, fields_json,
                            seo_json, change_note, created_by, created_at
                     FROM entry_revisions WHERE entry_id = ?1 ORDER BY version_num DESC",
                )
                .bind(entry_id)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_revision).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, entry_id, version_num, title, excerpt, blocks_json, fields_json,
                            seo_json, change_note, created_by, created_at
                     FROM entry_revisions WHERE entry_id = $1 ORDER BY version_num DESC",
                )
                .bind(entry_id)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_revision).collect())
            }
        }
    }

    pub async fn restore_entry_revision(
        &self,
        entry_id: &str,
        revision_id: &str,
        editor_id: &str,
    ) -> Result<EntryRecord, CoreError> {
        let entry = self
            .get_entry_by_id(entry_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("entry not found".to_string()))?;
        let revisions = self.list_entry_revisions(entry_id).await?;
        let target = revisions
            .into_iter()
            .find(|r| r.id == revision_id)
            .ok_or_else(|| CoreError::NotFound("revision not found".to_string()))?;

        self.update_entry(
            entry_id,
            SaveEntryParams {
                content_type_id: entry.content_type_id,
                translation_group_id: Some(entry.translation_group_id),
                locale: entry.locale,
                slug: entry.slug,
                title: target.title,
                excerpt: target.excerpt,
                status: entry.status,
                blocks: target.blocks,
                fields: target.fields,
                seo: target.seo,
                featured_media_id: entry.featured_media_id,
                is_featured: entry.is_featured,
                scheduled_at: entry.scheduled_at,
                term_ids: entry.term_ids,
                relations: entry.relations,
                change_note: format!("Restored from version v{}", target.version_num),
            },
            editor_id,
        )
        .await
    }

    /// Publishes all scheduled entries whose `scheduled_at <= now`, returning their IDs.
    pub async fn publish_due_scheduled_entries(&self) -> Result<Vec<String>, CoreError> {
        let now = Utc::now();
        let due_ids: Vec<(String,)> = match self {
            Self::Sqlite(pool) => {
                sqlx::query_as(
                    "SELECT id FROM entries
                     WHERE status = 'scheduled' AND scheduled_at IS NOT NULL AND scheduled_at <= ?1",
                )
                .bind(now.to_rfc3339())
                .fetch_all(pool)
                .await?
            }
            Self::Postgres(pool) => {
                sqlx::query_as(
                    "SELECT id FROM entries
                     WHERE status = 'scheduled' AND scheduled_at IS NOT NULL AND scheduled_at <= $1",
                )
                .bind(now)
                .fetch_all(pool)
                .await?
            }
        };

        let mut published = Vec::with_capacity(due_ids.len());
        for (id,) in due_ids {
            match self {
                Self::Sqlite(pool) => {
                    sqlx::query(
                        "UPDATE entries SET status = 'published', published_at = ?1, updated_at = ?1
                         WHERE id = ?2 AND status = 'scheduled'",
                    )
                    .bind(now.to_rfc3339())
                    .bind(&id)
                    .execute(pool)
                    .await?;
                }
                Self::Postgres(pool) => {
                    sqlx::query(
                        "UPDATE entries SET status = 'published', published_at = $1, updated_at = $1
                         WHERE id = $2 AND status = 'scheduled'",
                    )
                    .bind(now)
                    .bind(&id)
                    .execute(pool)
                    .await?;
                }
            }
            published.push(id);
        }
        Ok(published)
    }

    pub async fn create_preview_token(
        &self,
        entry_id: &str,
        created_by: &str,
        ttl_minutes: i64,
    ) -> Result<(String, DateTime<Utc>), CoreError> {
        if self.get_entry_by_id(entry_id).await?.is_none() {
            return Err(CoreError::NotFound("entry not found".to_string()));
        }
        let raw_token = generate_token_hex(24)?;
        let hash = sha256_hex(raw_token.as_bytes());
        let id = new_id();
        let now = Utc::now();
        let expires_at = now + Duration::minutes(ttl_minutes.clamp(5, 24 * 60));

        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO entry_preview_tokens (id, entry_id, token_hash, expires_at, created_by, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .bind(&id)
                .bind(entry_id)
                .bind(&hash)
                .bind(expires_at.to_rfc3339())
                .bind(created_by)
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO entry_preview_tokens (id, entry_id, token_hash, expires_at, created_by, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind(&id)
                .bind(entry_id)
                .bind(&hash)
                .bind(expires_at)
                .bind(created_by)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }
        Ok((raw_token, expires_at))
    }

    pub async fn resolve_preview_token(
        &self,
        raw_token: &str,
    ) -> Result<Option<EntryRecord>, CoreError> {
        let hash = sha256_hex(raw_token.trim().as_bytes());
        let now = Utc::now();
        let found: Option<(String,)> = match self {
            Self::Sqlite(pool) => {
                sqlx::query_as(
                    "SELECT entry_id FROM entry_preview_tokens WHERE token_hash = ?1 AND expires_at > ?2 LIMIT 1",
                )
                .bind(&hash)
                .bind(now.to_rfc3339())
                .fetch_optional(pool)
                .await?
            }
            Self::Postgres(pool) => {
                sqlx::query_as(
                    "SELECT entry_id FROM entry_preview_tokens WHERE token_hash = $1 AND expires_at > $2 LIMIT 1",
                )
                .bind(&hash)
                .bind(now)
                .fetch_optional(pool)
                .await?
            }
        };
        let Some((entry_id,)) = found else {
            return Ok(None);
        };
        self.get_entry_by_id(&entry_id).await
    }

    // ========================================================================
    // Media Library
    // ========================================================================

    pub async fn insert_media_item(
        &self,
        params: InsertMediaParams,
    ) -> Result<MediaItem, CoreError> {
        let now = Utc::now();
        let alt_val = serde_json::to_value(&params.alt)
            .map_err(|e| CoreError::Internal(format!("serialize alt: {e}")))?;
        let cap_val = serde_json::to_value(&params.caption)
            .map_err(|e| CoreError::Internal(format!("serialize caption: {e}")))?;
        let var_val = serde_json::to_value(&params.variants)
            .map_err(|e| CoreError::Internal(format!("serialize variants: {e}")))?;

        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO media_items (
                        id, filename, storage_path, mime_type, size_bytes, width, height, sha256,
                        alt_json, caption_json, variants_json, uploaded_by, created_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                )
                .bind(&params.id)
                .bind(&params.filename)
                .bind(&params.storage_path)
                .bind(&params.mime_type)
                .bind(params.size_bytes)
                .bind(params.width)
                .bind(params.height)
                .bind(&params.sha256)
                .bind(alt_val.to_string())
                .bind(cap_val.to_string())
                .bind(var_val.to_string())
                .bind(&params.uploaded_by)
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO media_items (
                        id, filename, storage_path, mime_type, size_bytes, width, height, sha256,
                        alt_json, caption_json, variants_json, uploaded_by, created_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
                )
                .bind(&params.id)
                .bind(&params.filename)
                .bind(&params.storage_path)
                .bind(&params.mime_type)
                .bind(params.size_bytes)
                .bind(params.width)
                .bind(params.height)
                .bind(&params.sha256)
                .bind(&alt_val)
                .bind(&cap_val)
                .bind(&var_val)
                .bind(&params.uploaded_by)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }

        self.get_media_item(&params.id)
            .await?
            .ok_or_else(|| CoreError::Internal("inserted media item missing".into()))
    }

    pub async fn get_media_item(&self, id: &str) -> Result<Option<MediaItem>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, filename, storage_path, mime_type, size_bytes, width, height, sha256,
                            alt_json, caption_json, variants_json, uploaded_by, created_at
                     FROM media_items WHERE id = ?1 LIMIT 1",
                )
                .bind(id)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_sqlite_media(&r)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, filename, storage_path, mime_type, size_bytes, width, height, sha256,
                            alt_json, caption_json, variants_json, uploaded_by, created_at
                     FROM media_items WHERE id = $1 LIMIT 1",
                )
                .bind(id)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_pg_media(&r)))
            }
        }
    }

    pub async fn list_media_items(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MediaItem>, CoreError> {
        let lim = limit.clamp(1, 200);
        let off = offset.max(0);
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, filename, storage_path, mime_type, size_bytes, width, height, sha256,
                            alt_json, caption_json, variants_json, uploaded_by, created_at
                     FROM media_items ORDER BY created_at DESC LIMIT ?1 OFFSET ?2",
                )
                .bind(lim)
                .bind(off)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_media).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, filename, storage_path, mime_type, size_bytes, width, height, sha256,
                            alt_json, caption_json, variants_json, uploaded_by, created_at
                     FROM media_items ORDER BY created_at DESC LIMIT $1 OFFSET $2",
                )
                .bind(lim)
                .bind(off)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_media).collect())
            }
        }
    }

    pub async fn update_media_meta(
        &self,
        id: &str,
        alt: LocalizedMap,
        caption: LocalizedMap,
    ) -> Result<MediaItem, CoreError> {
        let alt_val = serde_json::to_value(&alt)
            .map_err(|e| CoreError::Internal(format!("serialize alt: {e}")))?;
        let cap_val = serde_json::to_value(&caption)
            .map_err(|e| CoreError::Internal(format!("serialize caption: {e}")))?;
        let affected = match self {
            Self::Sqlite(pool) => {
                sqlx::query("UPDATE media_items SET alt_json = ?1, caption_json = ?2 WHERE id = ?3")
                    .bind(alt_val.to_string())
                    .bind(cap_val.to_string())
                    .bind(id)
                    .execute(pool)
                    .await?
                    .rows_affected()
            }
            Self::Postgres(pool) => {
                sqlx::query("UPDATE media_items SET alt_json = $1, caption_json = $2 WHERE id = $3")
                    .bind(&alt_val)
                    .bind(&cap_val)
                    .bind(id)
                    .execute(pool)
                    .await?
                    .rows_affected()
            }
        };
        if affected == 0 {
            return Err(CoreError::NotFound("media item not found".to_string()));
        }
        self.get_media_item(id)
            .await?
            .ok_or_else(|| CoreError::NotFound("media item not found".to_string()))
    }

    pub async fn delete_media_item(&self, id: &str) -> Result<Option<MediaItem>, CoreError> {
        let existing = self.get_media_item(id).await?;
        let Some(item) = existing else {
            return Ok(None);
        };
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM media_items WHERE id = ?1")
                    .bind(id)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM media_items WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(Some(item))
    }

    // ========================================================================
    // Menus
    // ========================================================================

    pub async fn list_menus(&self) -> Result<Vec<MenuRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name, location, locale, items_json, updated_at
                     FROM menus ORDER BY location ASC, locale ASC, name ASC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_menu).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, name, location, locale, items_json, updated_at
                     FROM menus ORDER BY location ASC, locale ASC, name ASC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_menu).collect())
            }
        }
    }

    pub async fn get_menu_for_location(
        &self,
        location: &str,
        locale: &str,
    ) -> Result<Option<MenuRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, slug, name, location, locale, items_json, updated_at
                     FROM menus WHERE location = ?1 AND locale = ?2 LIMIT 1",
                )
                .bind(location)
                .bind(locale)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_sqlite_menu(&r)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, slug, name, location, locale, items_json, updated_at
                     FROM menus WHERE location = $1 AND locale = $2 LIMIT 1",
                )
                .bind(location)
                .bind(locale)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_pg_menu(&r)))
            }
        }
    }

    pub async fn save_menu(
        &self,
        existing_id: Option<&str>,
        slug: &str,
        name: &str,
        location: &str,
        locale: &str,
        items: Vec<MenuItemNode>,
    ) -> Result<MenuRecord, CoreError> {
        let clean_slug = validate_slug(slug, "menu")?;
        let clean_name = name.trim();
        if clean_name.is_empty() || clean_name.len() > 80 {
            return Err(CoreError::Validation(
                "menu name must be 1..=80 characters".to_string(),
            ));
        }
        let clean_loc = location.trim().to_ascii_lowercase();
        if !matches!(
            clean_loc.as_str(),
            "header" | "footer" | "mobile" | "sidebar"
        ) {
            return Err(CoreError::Validation(
                "menu location must be header, footer, mobile, or sidebar".to_string(),
            ));
        }
        let clean_locale = validate_locale_code(locale)?;
        validate_menu_items(&items, 0)?;

        let items_val = serde_json::to_value(&items)
            .map_err(|e| CoreError::Internal(format!("serialize menu items: {e}")))?;
        let now = Utc::now();
        let id = existing_id.map(ToString::to_string).unwrap_or_else(new_id);

        match self {
            Self::Sqlite(pool) => {
                if existing_id.is_some() {
                    let aff = sqlx::query(
                        "UPDATE menus SET slug = ?1, name = ?2, location = ?3, locale = ?4, items_json = ?5, updated_at = ?6
                         WHERE id = ?7",
                    )
                    .bind(&clean_slug)
                    .bind(clean_name)
                    .bind(&clean_loc)
                    .bind(&clean_locale)
                    .bind(items_val.to_string())
                    .bind(now.to_rfc3339())
                    .bind(&id)
                    .execute(pool)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::NotFound("menu not found".to_string()));
                    }
                } else {
                    sqlx::query(
                        "INSERT INTO menus (id, slug, name, location, locale, items_json, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    )
                    .bind(&id)
                    .bind(&clean_slug)
                    .bind(clean_name)
                    .bind(&clean_loc)
                    .bind(&clean_locale)
                    .bind(items_val.to_string())
                    .bind(now.to_rfc3339())
                    .execute(pool)
                    .await?;
                }
            }
            Self::Postgres(pool) => {
                if existing_id.is_some() {
                    let aff = sqlx::query(
                        "UPDATE menus SET slug = $1, name = $2, location = $3, locale = $4, items_json = $5, updated_at = $6
                         WHERE id = $7",
                    )
                    .bind(&clean_slug)
                    .bind(clean_name)
                    .bind(&clean_loc)
                    .bind(&clean_locale)
                    .bind(&items_val)
                    .bind(now)
                    .bind(&id)
                    .execute(pool)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::NotFound("menu not found".to_string()));
                    }
                } else {
                    sqlx::query(
                        "INSERT INTO menus (id, slug, name, location, locale, items_json, updated_at)
                         VALUES ($1, $2, $3, $4, $5, $6, $7)",
                    )
                    .bind(&id)
                    .bind(&clean_slug)
                    .bind(clean_name)
                    .bind(&clean_loc)
                    .bind(&clean_locale)
                    .bind(&items_val)
                    .bind(now)
                    .execute(pool)
                    .await?;
                }
            }
        }

        Ok(MenuRecord {
            id,
            slug: clean_slug,
            name: clean_name.to_string(),
            location: clean_loc,
            locale: clean_locale,
            items,
            updated_at: now,
        })
    }

    pub async fn delete_menu(&self, id: &str) -> Result<bool, CoreError> {
        let aff = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM menus WHERE id = ?1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM menus WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(aff > 0)
    }

    // ========================================================================
    // Webhooks & Deliveries
    // ========================================================================

    pub async fn list_webhooks(&self) -> Result<Vec<PublicWebhook>, CoreError> {
        let recs = self.list_webhook_records().await?;
        Ok(recs
            .into_iter()
            .map(|w| PublicWebhook {
                id: w.id,
                name: w.name,
                target_url: w.target_url,
                events: w.events,
                is_active: w.is_active,
                created_at: w.created_at,
                updated_at: w.updated_at,
            })
            .collect())
    }

    pub async fn list_webhook_records(&self) -> Result<Vec<WebhookRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, name, target_url, secret_enc, events_json, is_active, created_at, updated_at
                     FROM webhooks ORDER BY created_at DESC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_webhook).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, name, target_url, secret_enc, events_json, is_active, created_at, updated_at
                     FROM webhooks ORDER BY created_at DESC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_webhook).collect())
            }
        }
    }

    pub async fn get_webhook_record(&self, id: &str) -> Result<Option<WebhookRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, name, target_url, secret_enc, events_json, is_active, created_at, updated_at
                     FROM webhooks WHERE id = ?1 LIMIT 1",
                )
                .bind(id)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_sqlite_webhook(&r)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, name, target_url, secret_enc, events_json, is_active, created_at, updated_at
                     FROM webhooks WHERE id = $1 LIMIT 1",
                )
                .bind(id)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_pg_webhook(&r)))
            }
        }
    }

    pub async fn list_active_webhooks_for_event(
        &self,
        event_name: &str,
    ) -> Result<Vec<WebhookRecord>, CoreError> {
        let all = self.list_webhook_records().await?;
        Ok(all
            .into_iter()
            .filter(|w| w.is_active && w.events.iter().any(|e| e == event_name))
            .collect())
    }

    pub async fn create_webhook(
        &self,
        name: &str,
        target_url: &str,
        secret_enc: &str,
        events: Vec<String>,
        is_active: bool,
    ) -> Result<PublicWebhook, CoreError> {
        let clean_name = name.trim();
        if clean_name.is_empty() || clean_name.len() > 100 {
            return Err(CoreError::Validation(
                "webhook name must be 1..=100 characters".to_string(),
            ));
        }
        let id = new_id();
        let now = Utc::now();
        let events_val = serde_json::to_value(&events)
            .map_err(|e| CoreError::Internal(format!("serialize events: {e}")))?;

        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                sqlx::query(
                    "INSERT INTO webhooks (id, name, target_url, secret_enc, events_json, is_active, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                )
                .bind(&id)
                .bind(clean_name)
                .bind(target_url)
                .bind(secret_enc)
                .bind(events_val.to_string())
                .bind(if is_active { 1_i64 } else { 0_i64 })
                .bind(&now_str)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO webhooks (id, name, target_url, secret_enc, events_json, is_active, created_at, updated_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
                )
                .bind(&id)
                .bind(clean_name)
                .bind(target_url)
                .bind(secret_enc)
                .bind(&events_val)
                .bind(is_active)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }

        Ok(PublicWebhook {
            id,
            name: clean_name.to_string(),
            target_url: target_url.to_string(),
            events,
            is_active,
            created_at: now,
            updated_at: now,
        })
    }

    pub async fn update_webhook(
        &self,
        id: &str,
        name: &str,
        target_url: &str,
        events: Vec<String>,
        is_active: bool,
    ) -> Result<PublicWebhook, CoreError> {
        let existing = self
            .get_webhook_record(id)
            .await?
            .ok_or_else(|| CoreError::NotFound("webhook not found".to_string()))?;
        let clean_name = name.trim();
        if clean_name.is_empty() || clean_name.len() > 100 {
            return Err(CoreError::Validation(
                "webhook name must be 1..=100 characters".to_string(),
            ));
        }
        let now = Utc::now();
        let events_val = serde_json::to_value(&events)
            .map_err(|e| CoreError::Internal(format!("serialize events: {e}")))?;

        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE webhooks SET name = ?1, target_url = ?2, events_json = ?3, is_active = ?4, updated_at = ?5
                     WHERE id = ?6",
                )
                .bind(clean_name)
                .bind(target_url)
                .bind(events_val.to_string())
                .bind(if is_active { 1_i64 } else { 0_i64 })
                .bind(now.to_rfc3339())
                .bind(id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE webhooks SET name = $1, target_url = $2, events_json = $3, is_active = $4, updated_at = $5
                     WHERE id = $6",
                )
                .bind(clean_name)
                .bind(target_url)
                .bind(&events_val)
                .bind(is_active)
                .bind(now)
                .bind(id)
                .execute(pool)
                .await?;
            }
        }
        Ok(PublicWebhook {
            id: existing.id,
            name: clean_name.to_string(),
            target_url: target_url.to_string(),
            events,
            is_active,
            created_at: existing.created_at,
            updated_at: now,
        })
    }

    pub async fn delete_webhook(&self, id: &str) -> Result<bool, CoreError> {
        let aff = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM webhooks WHERE id = ?1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM webhooks WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(aff > 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn record_webhook_delivery(
        &self,
        webhook_id: &str,
        event_name: &str,
        payload: &Value,
        attempt: i64,
        status_code: Option<i64>,
        response_snippet: &str,
        succeeded: bool,
    ) -> Result<(), CoreError> {
        let id = new_id();
        let now = Utc::now();
        let delivered_at = if succeeded { Some(now) } else { None };
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO webhook_deliveries (
                        id, webhook_id, event_name, payload_json, attempt, status_code,
                        response_snippet, delivered_at, created_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )
                .bind(&id)
                .bind(webhook_id)
                .bind(event_name)
                .bind(payload.to_string())
                .bind(attempt)
                .bind(status_code)
                .bind(response_snippet)
                .bind(delivered_at.map(|t| t.to_rfc3339()))
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO webhook_deliveries (
                        id, webhook_id, event_name, payload_json, attempt, status_code,
                        response_snippet, delivered_at, created_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
                )
                .bind(&id)
                .bind(webhook_id)
                .bind(event_name)
                .bind(payload)
                .bind(attempt)
                .bind(status_code)
                .bind(response_snippet)
                .bind(delivered_at)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn list_webhook_deliveries(
        &self,
        webhook_id: &str,
        limit: i64,
    ) -> Result<Vec<WebhookDeliveryRecord>, CoreError> {
        let lim = limit.clamp(1, 100);
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, webhook_id, event_name, payload_json, attempt, status_code,
                            response_snippet, delivered_at, created_at
                     FROM webhook_deliveries WHERE webhook_id = ?1
                     ORDER BY created_at DESC LIMIT ?2",
                )
                .bind(webhook_id)
                .bind(lim)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_delivery).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, webhook_id, event_name, payload_json, attempt, status_code,
                            response_snippet, delivered_at, created_at
                     FROM webhook_deliveries WHERE webhook_id = $1
                     ORDER BY created_at DESC LIMIT $2",
                )
                .bind(webhook_id)
                .bind(lim)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_delivery).collect())
            }
        }
    }

    // ========================================================================
    // Internal relation helpers
    // ========================================================================

    async fn get_entry_term_ids(&self, entry_id: &str) -> Result<Vec<String>, CoreError> {
        let rows: Vec<(String,)> = match self {
            Self::Sqlite(pool) => {
                sqlx::query_as("SELECT term_id FROM entry_terms WHERE entry_id = ?1")
                    .bind(entry_id)
                    .fetch_all(pool)
                    .await?
            }
            Self::Postgres(pool) => {
                sqlx::query_as("SELECT term_id FROM entry_terms WHERE entry_id = $1")
                    .bind(entry_id)
                    .fetch_all(pool)
                    .await?
            }
        };
        Ok(rows.into_iter().map(|(s,)| s).collect())
    }

    async fn get_entry_relations(
        &self,
        entry_id: &str,
    ) -> Result<Vec<EntryRelationItem>, CoreError> {
        let rows: Vec<(String, String, i64)> = match self {
            Self::Sqlite(pool) => {
                sqlx::query_as(
                    "SELECT field_key, target_entry_id, sort_order FROM entry_relations
                     WHERE source_entry_id = ?1 ORDER BY sort_order ASC",
                )
                .bind(entry_id)
                .fetch_all(pool)
                .await?
            }
            Self::Postgres(pool) => {
                sqlx::query_as(
                    "SELECT field_key, target_entry_id, sort_order FROM entry_relations
                     WHERE source_entry_id = $1 ORDER BY sort_order ASC",
                )
                .bind(entry_id)
                .fetch_all(pool)
                .await?
            }
        };
        Ok(rows
            .into_iter()
            .map(
                |(field_key, target_entry_id, sort_order)| EntryRelationItem {
                    field_key,
                    target_entry_id,
                    sort_order,
                },
            )
            .collect())
    }

    // ========================================================================
    // Phase 3: Theme Customizer Settings & Theme Activation
    // ========================================================================

    pub async fn get_theme_customizer_values(
        &self,
        theme_slug: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let row: Option<(String,)> =
                    sqlx::query_as("SELECT values_json FROM theme_settings WHERE theme_slug = ?1")
                        .bind(theme_slug)
                        .fetch_optional(pool)
                        .await?;
                match row {
                    Some((raw,)) => Ok(serde_json::from_str(&raw).unwrap_or_default()),
                    None => Ok(std::collections::BTreeMap::new()),
                }
            }
            Self::Postgres(pool) => {
                let row: Option<(Value,)> =
                    sqlx::query_as("SELECT values_json FROM theme_settings WHERE theme_slug = $1")
                        .bind(theme_slug)
                        .fetch_optional(pool)
                        .await?;
                match row {
                    Some((val,)) => Ok(serde_json::from_value(val).unwrap_or_default()),
                    None => Ok(std::collections::BTreeMap::new()),
                }
            }
        }
    }

    pub async fn save_theme_customizer_values(
        &self,
        theme_slug: &str,
        values: &std::collections::BTreeMap<String, String>,
        updated_by: Option<&str>,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let val = serde_json::to_value(values)
            .map_err(|e| CoreError::Internal(format!("serialize theme settings: {e}")))?;
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO theme_settings (theme_slug, values_json, updated_at, updated_by)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(theme_slug) DO UPDATE SET
                        values_json = excluded.values_json,
                        updated_at = excluded.updated_at,
                        updated_by = excluded.updated_by",
                )
                .bind(theme_slug)
                .bind(val.to_string())
                .bind(now.to_rfc3339())
                .bind(updated_by)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO theme_settings (theme_slug, values_json, updated_at, updated_by)
                     VALUES ($1, $2, $3, $4)
                     ON CONFLICT (theme_slug) DO UPDATE SET
                        values_json = EXCLUDED.values_json,
                        updated_at = EXCLUDED.updated_at,
                        updated_by = EXCLUDED.updated_by",
                )
                .bind(theme_slug)
                .bind(&val)
                .bind(now)
                .bind(updated_by)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn reset_theme_customizer_values(&self, theme_slug: &str) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM theme_settings WHERE theme_slug = ?1")
                    .bind(theme_slug)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM theme_settings WHERE theme_slug = $1")
                    .bind(theme_slug)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn set_active_theme(
        &self,
        theme_slug: &str,
        fallback_public_url: &str,
        actor_id: Option<&str>,
    ) -> Result<crate::models::SiteSettings, CoreError> {
        let mut settings = self.get_site_settings(fallback_public_url).await?;
        settings.active_theme = theme_slug.to_string();
        self.save_site_settings(settings, actor_id).await
    }

    // ========================================================================
    // Visual Drag-and-Drop Layout Builder & Reusable Patterns
    // ========================================================================

    pub async fn get_theme_layout(
        &self,
        theme_slug: &str,
        target: &str,
    ) -> Result<Option<crate::layout_builder::ThemeLayoutRecord>, CoreError> {
        let clean_target = crate::layout_builder::validate_layout_target(target)?;
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT theme_slug, target, enabled, layout_json, custom_css, updated_at, updated_by
                     FROM theme_layouts WHERE theme_slug = ?1 AND target = ?2",
                )
                .bind(theme_slug)
                .bind(&clean_target)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_sqlite_theme_layout(&r)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT theme_slug, target, enabled, layout_json, custom_css, updated_at, updated_by
                     FROM theme_layouts WHERE theme_slug = $1 AND target = $2",
                )
                .bind(theme_slug)
                .bind(&clean_target)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_pg_theme_layout(&r)))
            }
        }
    }

    pub async fn list_theme_layouts(
        &self,
        theme_slug: &str,
    ) -> Result<Vec<crate::layout_builder::ThemeLayoutRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT theme_slug, target, enabled, layout_json, custom_css, updated_at, updated_by
                     FROM theme_layouts WHERE theme_slug = ?1 ORDER BY target ASC",
                )
                .bind(theme_slug)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_theme_layout).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT theme_slug, target, enabled, layout_json, custom_css, updated_at, updated_by
                     FROM theme_layouts WHERE theme_slug = $1 ORDER BY target ASC",
                )
                .bind(theme_slug)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_theme_layout).collect())
            }
        }
    }

    pub async fn save_theme_layout(
        &self,
        theme_slug: &str,
        target: &str,
        doc: &crate::layout_builder::VisualLayoutDoc,
        updated_by: Option<&str>,
    ) -> Result<crate::layout_builder::ThemeLayoutRecord, CoreError> {
        let clean_target = crate::layout_builder::validate_layout_target(target)?;
        let validated = crate::layout_builder::validate_visual_layout(doc)?;
        let now = Utc::now();
        let layout_val = serde_json::to_value(&validated)
            .map_err(|e| CoreError::Internal(format!("serialize visual layout: {e}")))?;

        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO theme_layouts (theme_slug, target, enabled, layout_json, custom_css, updated_at, updated_by)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(theme_slug, target) DO UPDATE SET
                        enabled = excluded.enabled,
                        layout_json = excluded.layout_json,
                        custom_css = excluded.custom_css,
                        updated_at = excluded.updated_at,
                        updated_by = excluded.updated_by",
                )
                .bind(theme_slug)
                .bind(&clean_target)
                .bind(if validated.enabled { 1_i64 } else { 0_i64 })
                .bind(layout_val.to_string())
                .bind(&validated.custom_css)
                .bind(now.to_rfc3339())
                .bind(updated_by)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO theme_layouts (theme_slug, target, enabled, layout_json, custom_css, updated_at, updated_by)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)
                     ON CONFLICT (theme_slug, target) DO UPDATE SET
                        enabled = EXCLUDED.enabled,
                        layout_json = EXCLUDED.layout_json,
                        custom_css = EXCLUDED.custom_css,
                        updated_at = EXCLUDED.updated_at,
                        updated_by = EXCLUDED.updated_by",
                )
                .bind(theme_slug)
                .bind(&clean_target)
                .bind(validated.enabled)
                .bind(&layout_val)
                .bind(&validated.custom_css)
                .bind(now)
                .bind(updated_by)
                .execute(pool)
                .await?;
            }
        }

        Ok(crate::layout_builder::ThemeLayoutRecord {
            theme_slug: theme_slug.to_string(),
            target: clean_target,
            enabled: validated.enabled,
            custom_css: validated.custom_css.clone(),
            layout: validated,
            updated_at: now,
            updated_by: updated_by.map(str::to_string),
        })
    }

    pub async fn delete_theme_layout(
        &self,
        theme_slug: &str,
        target: &str,
    ) -> Result<(), CoreError> {
        let clean_target = crate::layout_builder::validate_layout_target(target)?;
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM theme_layouts WHERE theme_slug = ?1 AND target = ?2")
                    .bind(theme_slug)
                    .bind(&clean_target)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM theme_layouts WHERE theme_slug = $1 AND target = $2")
                    .bind(theme_slug)
                    .bind(&clean_target)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn list_layout_patterns(
        &self,
    ) -> Result<Vec<crate::layout_builder::LayoutPatternRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, name, category, description, row_json, created_by, created_at, updated_at
                     FROM layout_patterns ORDER BY updated_at DESC LIMIT 100",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_layout_pattern).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, name, category, description, row_json, created_by, created_at, updated_at
                     FROM layout_patterns ORDER BY updated_at DESC LIMIT 100",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_layout_pattern).collect())
            }
        }
    }

    pub async fn create_layout_pattern(
        &self,
        name: &str,
        category: &str,
        description: &str,
        row: &crate::layout_builder::LayoutRow,
        created_by: Option<&str>,
    ) -> Result<crate::layout_builder::LayoutPatternRecord, CoreError> {
        let clean_name: String = name.trim().chars().take(80).collect();
        if clean_name.is_empty() {
            return Err(CoreError::Validation(
                "pattern name cannot be empty".to_string(),
            ));
        }
        let clean_cat: String = category
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '-' | '_'))
            .take(32)
            .collect();
        let clean_cat = if clean_cat.is_empty() {
            "general".to_string()
        } else {
            clean_cat
        };
        let clean_desc: String = description.trim().chars().take(240).collect();
        let validated_row = crate::layout_builder::validate_layout_row(row, 0)?;
        let id = new_id();
        let now = Utc::now();
        let row_val = serde_json::to_value(&validated_row)
            .map_err(|e| CoreError::Internal(format!("serialize pattern row: {e}")))?;

        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO layout_patterns (id, name, category, description, row_json, created_by, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )
                .bind(&id)
                .bind(&clean_name)
                .bind(&clean_cat)
                .bind(&clean_desc)
                .bind(row_val.to_string())
                .bind(created_by)
                .bind(now.to_rfc3339())
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO layout_patterns (id, name, category, description, row_json, created_by, created_at, updated_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                )
                .bind(&id)
                .bind(&clean_name)
                .bind(&clean_cat)
                .bind(&clean_desc)
                .bind(&row_val)
                .bind(created_by)
                .bind(now)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }

        Ok(crate::layout_builder::LayoutPatternRecord {
            id,
            name: clean_name,
            category: clean_cat,
            description: clean_desc,
            row: validated_row,
            created_by: created_by.map(str::to_string),
            created_at: now,
            updated_at: now,
        })
    }

    pub async fn delete_layout_pattern(&self, id: &str) -> Result<bool, CoreError> {
        let affected = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM layout_patterns WHERE id = ?1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM layout_patterns WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(affected > 0)
    }
}

fn decode_sqlite_theme_layout(
    r: &sqlx::sqlite::SqliteRow,
) -> crate::layout_builder::ThemeLayoutRecord {
    let raw_json: String = r.try_get("layout_json").unwrap_or_else(|_| "{}".into());
    let enabled_i: i64 = r.try_get("enabled").unwrap_or(0);
    let custom_css: String = r.try_get("custom_css").unwrap_or_default();
    let mut doc: crate::layout_builder::VisualLayoutDoc =
        serde_json::from_str(&raw_json).unwrap_or_default();
    doc.enabled = enabled_i != 0;
    if doc.custom_css.is_empty() && !custom_css.is_empty() {
        doc.custom_css = custom_css.clone();
    }
    crate::layout_builder::ThemeLayoutRecord {
        theme_slug: r.try_get("theme_slug").unwrap_or_default(),
        target: r.try_get("target").unwrap_or_else(|_| "home".into()),
        enabled: enabled_i != 0,
        layout: doc,
        custom_css,
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
        updated_by: r.try_get("updated_by").unwrap_or(None),
    }
}

fn decode_pg_theme_layout(r: &sqlx::postgres::PgRow) -> crate::layout_builder::ThemeLayoutRecord {
    let val: Value = r.try_get("layout_json").unwrap_or_else(|_| json!({}));
    let enabled: bool = r.try_get("enabled").unwrap_or(false);
    let custom_css: String = r.try_get("custom_css").unwrap_or_default();
    let mut doc: crate::layout_builder::VisualLayoutDoc =
        serde_json::from_value(val).unwrap_or_default();
    doc.enabled = enabled;
    if doc.custom_css.is_empty() && !custom_css.is_empty() {
        doc.custom_css = custom_css.clone();
    }
    crate::layout_builder::ThemeLayoutRecord {
        theme_slug: r.try_get("theme_slug").unwrap_or_default(),
        target: r.try_get("target").unwrap_or_else(|_| "home".into()),
        enabled,
        layout: doc,
        custom_css,
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
        updated_by: r.try_get("updated_by").unwrap_or(None),
    }
}

fn decode_sqlite_layout_pattern(
    r: &sqlx::sqlite::SqliteRow,
) -> crate::layout_builder::LayoutPatternRecord {
    let raw_row: String = r.try_get("row_json").unwrap_or_else(|_| "{}".into());
    let row: crate::layout_builder::LayoutRow =
        serde_json::from_str(&raw_row).unwrap_or(crate::layout_builder::LayoutRow {
            id: "pat_row".to_string(),
            label: String::new(),
            columns: 1,
            gap: "md".to_string(),
            padding_y: "md".to_string(),
            background: "transparent".to_string(),
            custom_bg: String::new(),
            custom_text: String::new(),
            radius: "md".to_string(),
            max_width: "container".to_string(),
            hide_on_desktop: false,
            hide_on_tablet: false,
            hide_on_mobile: false,
            items: Vec::new(),
        });
    crate::layout_builder::LayoutPatternRecord {
        id: r.try_get("id").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        category: r.try_get("category").unwrap_or_else(|_| "general".into()),
        description: r.try_get("description").unwrap_or_default(),
        row,
        created_by: r.try_get("created_by").unwrap_or(None),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    }
}

fn decode_pg_layout_pattern(
    r: &sqlx::postgres::PgRow,
) -> crate::layout_builder::LayoutPatternRecord {
    let val: Value = r.try_get("row_json").unwrap_or_else(|_| json!({}));
    let row: crate::layout_builder::LayoutRow =
        serde_json::from_value(val).unwrap_or(crate::layout_builder::LayoutRow {
            id: "pat_row".to_string(),
            label: String::new(),
            columns: 1,
            gap: "md".to_string(),
            padding_y: "md".to_string(),
            background: "transparent".to_string(),
            custom_bg: String::new(),
            custom_text: String::new(),
            radius: "md".to_string(),
            max_width: "container".to_string(),
            hide_on_desktop: false,
            hide_on_tablet: false,
            hide_on_mobile: false,
            items: Vec::new(),
        });
    crate::layout_builder::LayoutPatternRecord {
        id: r.try_get("id").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        category: r.try_get("category").unwrap_or_else(|_| "general".into()),
        description: r.try_get("description").unwrap_or_default(),
        row,
        created_by: r.try_get("created_by").unwrap_or(None),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

// ============================================================================
// Row Decoders
// ============================================================================

fn decode_sqlite_ct(r: &sqlx::sqlite::SqliteRow) -> ContentType {
    let name_raw: String = r.try_get("name_json").unwrap_or_else(|_| "{}".into());
    let schema_raw: String = r.try_get("schema_json").unwrap_or_else(|_| "[]".into());
    let has_arc: i64 = r.try_get("has_archive").unwrap_or(1);
    let is_sys: i64 = r.try_get("is_system").unwrap_or(0);
    ContentType {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        name: serde_json::from_str(&name_raw).unwrap_or_default(),
        description: r.try_get("description").unwrap_or_default(),
        module_owner: r.try_get("module_owner").unwrap_or_else(|_| "core".into()),
        has_archive: has_arc != 0,
        url_prefix: r.try_get("url_prefix").unwrap_or_else(|_| "p".into()),
        schema: serde_json::from_str(&schema_raw).unwrap_or_default(),
        icon: r.try_get("icon").unwrap_or_else(|_| "file-text".into()),
        is_system: is_sys != 0,
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    }
}

fn decode_pg_ct(r: &sqlx::postgres::PgRow) -> ContentType {
    let name_v: Value = r.try_get("name_json").unwrap_or_else(|_| json!({}));
    let schema_v: Value = r.try_get("schema_json").unwrap_or_else(|_| json!([]));
    ContentType {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        name: serde_json::from_value(name_v).unwrap_or_default(),
        description: r.try_get("description").unwrap_or_default(),
        module_owner: r.try_get("module_owner").unwrap_or_else(|_| "core".into()),
        has_archive: r.try_get("has_archive").unwrap_or(true),
        url_prefix: r.try_get("url_prefix").unwrap_or_else(|_| "p".into()),
        schema: serde_json::from_value(schema_v).unwrap_or_default(),
        icon: r.try_get("icon").unwrap_or_else(|_| "file-text".into()),
        is_system: r.try_get("is_system").unwrap_or(false),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_taxonomy(r: &sqlx::sqlite::SqliteRow) -> TaxonomyRecord {
    let name_raw: String = r.try_get("name_json").unwrap_or_else(|_| "{}".into());
    let types_raw: String = r
        .try_get("content_type_slugs_json")
        .unwrap_or_else(|_| "[]".into());
    let hier: i64 = r.try_get("hierarchical").unwrap_or(0);
    TaxonomyRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        name: serde_json::from_str(&name_raw).unwrap_or_default(),
        hierarchical: hier != 0,
        content_type_slugs: serde_json::from_str(&types_raw).unwrap_or_default(),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
    }
}

fn decode_pg_taxonomy(r: &sqlx::postgres::PgRow) -> TaxonomyRecord {
    let name_v: Value = r.try_get("name_json").unwrap_or_else(|_| json!({}));
    let types_v: Value = r
        .try_get("content_type_slugs_json")
        .unwrap_or_else(|_| json!([]));
    TaxonomyRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        name: serde_json::from_value(name_v).unwrap_or_default(),
        hierarchical: r.try_get("hierarchical").unwrap_or(false),
        content_type_slugs: serde_json::from_value(types_v).unwrap_or_default(),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_term(r: &sqlx::sqlite::SqliteRow) -> TermRecord {
    TermRecord {
        id: r.try_get("id").unwrap_or_default(),
        taxonomy_id: r.try_get("taxonomy_id").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        slug: r.try_get("slug").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        description: r.try_get("description").unwrap_or_default(),
        parent_id: r.try_get("parent_id").unwrap_or(None),
        sort_order: r.try_get("sort_order").unwrap_or(0),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
    }
}

fn decode_pg_term(r: &sqlx::postgres::PgRow) -> TermRecord {
    TermRecord {
        id: r.try_get("id").unwrap_or_default(),
        taxonomy_id: r.try_get("taxonomy_id").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        slug: r.try_get("slug").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        description: r.try_get("description").unwrap_or_default(),
        parent_id: r.try_get("parent_id").unwrap_or(None),
        sort_order: r.try_get("sort_order").unwrap_or(0),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_entry(r: &sqlx::sqlite::SqliteRow) -> EntryRecord {
    let status_raw: String = r.try_get("status").unwrap_or_else(|_| "draft".into());
    let blocks_raw: String = r.try_get("blocks_json").unwrap_or_else(|_| "[]".into());
    let fields_raw: String = r.try_get("fields_json").unwrap_or_else(|_| "{}".into());
    let seo_raw: String = r.try_get("seo_json").unwrap_or_else(|_| "{}".into());
    let featured: i64 = r.try_get("is_featured").unwrap_or(0);
    EntryRecord {
        id: r.try_get("id").unwrap_or_default(),
        content_type_id: r.try_get("content_type_id").unwrap_or_default(),
        content_type_slug: r.try_get("content_type_slug").unwrap_or_default(),
        translation_group_id: r.try_get("translation_group_id").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        slug: r.try_get("slug").unwrap_or_default(),
        title: r.try_get("title").unwrap_or_default(),
        excerpt: r.try_get("excerpt").unwrap_or_default(),
        status: EntryStatus::parse(&status_raw).unwrap_or(EntryStatus::Draft),
        blocks: serde_json::from_str(&blocks_raw).unwrap_or_default(),
        fields: serde_json::from_str(&fields_raw).unwrap_or_else(|_| json!({})),
        seo: serde_json::from_str(&seo_raw).unwrap_or_default(),
        featured_media_id: r.try_get("featured_media_id").unwrap_or(None),
        author_id: r.try_get("author_id").unwrap_or(None),
        is_featured: featured != 0,
        term_ids: Vec::new(),
        relations: Vec::new(),
        published_at: parse_opt_dt(r.try_get("published_at").unwrap_or(None)),
        scheduled_at: parse_opt_dt(r.try_get("scheduled_at").unwrap_or(None)),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    }
}

fn decode_pg_entry(r: &sqlx::postgres::PgRow) -> EntryRecord {
    let status_raw: String = r.try_get("status").unwrap_or_else(|_| "draft".into());
    let blocks_v: Value = r.try_get("blocks_json").unwrap_or_else(|_| json!([]));
    let fields_v: Value = r.try_get("fields_json").unwrap_or_else(|_| json!({}));
    let seo_v: Value = r.try_get("seo_json").unwrap_or_else(|_| json!({}));
    EntryRecord {
        id: r.try_get("id").unwrap_or_default(),
        content_type_id: r.try_get("content_type_id").unwrap_or_default(),
        content_type_slug: r.try_get("content_type_slug").unwrap_or_default(),
        translation_group_id: r.try_get("translation_group_id").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        slug: r.try_get("slug").unwrap_or_default(),
        title: r.try_get("title").unwrap_or_default(),
        excerpt: r.try_get("excerpt").unwrap_or_default(),
        status: EntryStatus::parse(&status_raw).unwrap_or(EntryStatus::Draft),
        blocks: serde_json::from_value(blocks_v).unwrap_or_default(),
        fields: fields_v,
        seo: serde_json::from_value(seo_v).unwrap_or_default(),
        featured_media_id: r.try_get("featured_media_id").unwrap_or(None),
        author_id: r.try_get("author_id").unwrap_or(None),
        is_featured: r.try_get("is_featured").unwrap_or(false),
        term_ids: Vec::new(),
        relations: Vec::new(),
        published_at: r.try_get("published_at").unwrap_or(None),
        scheduled_at: r.try_get("scheduled_at").unwrap_or(None),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_revision(r: &sqlx::sqlite::SqliteRow) -> EntryRevision {
    let blocks_raw: String = r.try_get("blocks_json").unwrap_or_else(|_| "[]".into());
    let fields_raw: String = r.try_get("fields_json").unwrap_or_else(|_| "{}".into());
    let seo_raw: String = r.try_get("seo_json").unwrap_or_else(|_| "{}".into());
    EntryRevision {
        id: r.try_get("id").unwrap_or_default(),
        entry_id: r.try_get("entry_id").unwrap_or_default(),
        version_num: r.try_get("version_num").unwrap_or(1),
        title: r.try_get("title").unwrap_or_default(),
        excerpt: r.try_get("excerpt").unwrap_or_default(),
        blocks: serde_json::from_str(&blocks_raw).unwrap_or_default(),
        fields: serde_json::from_str(&fields_raw).unwrap_or_else(|_| json!({})),
        seo: serde_json::from_str(&seo_raw).unwrap_or_default(),
        change_note: r.try_get("change_note").unwrap_or_default(),
        created_by: r.try_get("created_by").unwrap_or(None),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
    }
}

fn decode_pg_revision(r: &sqlx::postgres::PgRow) -> EntryRevision {
    let blocks_v: Value = r.try_get("blocks_json").unwrap_or_else(|_| json!([]));
    let fields_v: Value = r.try_get("fields_json").unwrap_or_else(|_| json!({}));
    let seo_v: Value = r.try_get("seo_json").unwrap_or_else(|_| json!({}));
    EntryRevision {
        id: r.try_get("id").unwrap_or_default(),
        entry_id: r.try_get("entry_id").unwrap_or_default(),
        version_num: r.try_get("version_num").unwrap_or(1),
        title: r.try_get("title").unwrap_or_default(),
        excerpt: r.try_get("excerpt").unwrap_or_default(),
        blocks: serde_json::from_value(blocks_v).unwrap_or_default(),
        fields: fields_v,
        seo: serde_json::from_value(seo_v).unwrap_or_default(),
        change_note: r.try_get("change_note").unwrap_or_default(),
        created_by: r.try_get("created_by").unwrap_or(None),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_media(r: &sqlx::sqlite::SqliteRow) -> MediaItem {
    let storage_path: String = r.try_get("storage_path").unwrap_or_default();
    let alt_raw: String = r.try_get("alt_json").unwrap_or_else(|_| "{}".into());
    let cap_raw: String = r.try_get("caption_json").unwrap_or_else(|_| "{}".into());
    let var_raw: String = r.try_get("variants_json").unwrap_or_else(|_| "{}".into());
    MediaItem {
        id: r.try_get("id").unwrap_or_default(),
        filename: r.try_get("filename").unwrap_or_default(),
        url: format!("/media/{storage_path}"),
        storage_path,
        mime_type: r.try_get("mime_type").unwrap_or_default(),
        size_bytes: r.try_get("size_bytes").unwrap_or(0),
        width: r.try_get("width").unwrap_or(0),
        height: r.try_get("height").unwrap_or(0),
        sha256: r.try_get("sha256").unwrap_or_default(),
        alt: serde_json::from_str(&alt_raw).unwrap_or_default(),
        caption: serde_json::from_str(&cap_raw).unwrap_or_default(),
        variants: serde_json::from_str(&var_raw).unwrap_or_default(),
        uploaded_by: r.try_get("uploaded_by").unwrap_or(None),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
    }
}

fn decode_pg_media(r: &sqlx::postgres::PgRow) -> MediaItem {
    let storage_path: String = r.try_get("storage_path").unwrap_or_default();
    let alt_v: Value = r.try_get("alt_json").unwrap_or_else(|_| json!({}));
    let cap_v: Value = r.try_get("caption_json").unwrap_or_else(|_| json!({}));
    let var_v: Value = r.try_get("variants_json").unwrap_or_else(|_| json!({}));
    MediaItem {
        id: r.try_get("id").unwrap_or_default(),
        filename: r.try_get("filename").unwrap_or_default(),
        url: format!("/media/{storage_path}"),
        storage_path,
        mime_type: r.try_get("mime_type").unwrap_or_default(),
        size_bytes: r.try_get("size_bytes").unwrap_or(0),
        width: r.try_get("width").unwrap_or(0),
        height: r.try_get("height").unwrap_or(0),
        sha256: r.try_get("sha256").unwrap_or_default(),
        alt: serde_json::from_value(alt_v).unwrap_or_default(),
        caption: serde_json::from_value(cap_v).unwrap_or_default(),
        variants: serde_json::from_value(var_v).unwrap_or_default(),
        uploaded_by: r.try_get("uploaded_by").unwrap_or(None),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_menu(r: &sqlx::sqlite::SqliteRow) -> MenuRecord {
    let items_raw: String = r.try_get("items_json").unwrap_or_else(|_| "[]".into());
    MenuRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        location: r.try_get("location").unwrap_or_else(|_| "header".into()),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        items: serde_json::from_str(&items_raw).unwrap_or_default(),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    }
}

fn decode_pg_menu(r: &sqlx::postgres::PgRow) -> MenuRecord {
    let items_v: Value = r.try_get("items_json").unwrap_or_else(|_| json!([]));
    MenuRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        location: r.try_get("location").unwrap_or_else(|_| "header".into()),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        items: serde_json::from_value(items_v).unwrap_or_default(),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_webhook(r: &sqlx::sqlite::SqliteRow) -> WebhookRecord {
    let events_raw: String = r.try_get("events_json").unwrap_or_else(|_| "[]".into());
    let active: i64 = r.try_get("is_active").unwrap_or(0);
    WebhookRecord {
        id: r.try_get("id").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        target_url: r.try_get("target_url").unwrap_or_default(),
        secret_enc: r.try_get("secret_enc").unwrap_or_default(),
        events: serde_json::from_str(&events_raw).unwrap_or_default(),
        is_active: active != 0,
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    }
}

fn decode_pg_webhook(r: &sqlx::postgres::PgRow) -> WebhookRecord {
    let events_v: Value = r.try_get("events_json").unwrap_or_else(|_| json!([]));
    WebhookRecord {
        id: r.try_get("id").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        target_url: r.try_get("target_url").unwrap_or_default(),
        secret_enc: r.try_get("secret_enc").unwrap_or_default(),
        events: serde_json::from_value(events_v).unwrap_or_default(),
        is_active: r.try_get("is_active").unwrap_or(false),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_delivery(r: &sqlx::sqlite::SqliteRow) -> WebhookDeliveryRecord {
    let raw_p: String = r.try_get("payload_json").unwrap_or_else(|_| "{}".into());
    WebhookDeliveryRecord {
        id: r.try_get("id").unwrap_or_default(),
        webhook_id: r.try_get("webhook_id").unwrap_or_default(),
        event_name: r.try_get("event_name").unwrap_or_default(),
        payload: serde_json::from_str(&raw_p).unwrap_or_else(|_| json!({})),
        attempt: r.try_get("attempt").unwrap_or(1),
        status_code: r.try_get("status_code").unwrap_or(None),
        response_snippet: r.try_get("response_snippet").unwrap_or_default(),
        delivered_at: parse_opt_dt(r.try_get("delivered_at").unwrap_or(None)),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
    }
}

fn decode_pg_delivery(r: &sqlx::postgres::PgRow) -> WebhookDeliveryRecord {
    WebhookDeliveryRecord {
        id: r.try_get("id").unwrap_or_default(),
        webhook_id: r.try_get("webhook_id").unwrap_or_default(),
        event_name: r.try_get("event_name").unwrap_or_default(),
        payload: r.try_get("payload_json").unwrap_or_else(|_| json!({})),
        attempt: r.try_get("attempt").unwrap_or(1),
        status_code: r.try_get("status_code").unwrap_or(None),
        response_snippet: r.try_get("response_snippet").unwrap_or_default(),
        delivered_at: r.try_get("delivered_at").unwrap_or(None),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}
