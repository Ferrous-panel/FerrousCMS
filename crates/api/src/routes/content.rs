use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::ClientIp;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use ferrous_cms_core::cms_models::{
    ContentBlock, ContentType, EntryRecord, EntryRelationItem, EntryRevision, EntrySeo,
    EntryStatus, FieldSchema, LocalizedMap, PreviewTokenResponse, TaxonomyRecord, TermRecord,
};
use ferrous_cms_core::cms_repo::{SaveEntryParams, UpsertContentTypeParams};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::webhooks::dispatch_webhook_event;
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertContentTypeRequest {
    pub slug: String,
    pub name: LocalizedMap,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_owner")]
    pub module_owner: String,
    #[serde(default = "default_true")]
    pub has_archive: bool,
    #[serde(default)]
    pub url_prefix: String,
    #[serde(default)]
    pub schema: Vec<FieldSchema>,
    #[serde(default = "default_icon")]
    pub icon: String,
}

fn default_owner() -> String {
    "core".to_string()
}

fn default_icon() -> String {
    "file-text".to_string()
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTaxonomyRequest {
    pub slug: String,
    pub name: LocalizedMap,
    #[serde(default)]
    pub hierarchical: bool,
    #[serde(default)]
    pub content_type_slugs: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TermsQuery {
    pub taxonomy_id: Option<String>,
    pub locale: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTermRequest {
    #[serde(default = "default_vi")]
    pub locale: String,
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub parent_id: Option<String>,
    #[serde(default)]
    pub sort_order: i64,
}

fn default_vi() -> String {
    "vi".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntriesListQuery {
    pub content_type: Option<String>,
    pub locale: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntriesListResponse {
    pub items: Vec<EntryRecord>,
    pub total: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveEntryRequest {
    pub content_type_id: String,
    pub translation_group_id: Option<String>,
    #[serde(default = "default_vi")]
    pub locale: String,
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub excerpt: String,
    #[serde(default = "default_draft")]
    pub status: String,
    #[serde(default)]
    pub blocks: Vec<ContentBlock>,
    #[serde(default = "default_empty_obj")]
    pub fields: Value,
    #[serde(default)]
    pub seo: EntrySeo,
    pub featured_media_id: Option<String>,
    #[serde(default)]
    pub is_featured: bool,
    pub scheduled_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub term_ids: Vec<String>,
    #[serde(default)]
    pub relations: Vec<EntryRelationItem>,
    #[serde(default)]
    pub change_note: String,
}

fn default_draft() -> String {
    "draft".to_string()
}

fn default_empty_obj() -> Value {
    json!({})
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewTokenRequest {
    #[serde(default = "default_preview_ttl")]
    pub ttl_minutes: i64,
}

const fn default_preview_ttl() -> i64 {
    60
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OkResponse {
    pub ok: bool,
}

// ============================================================================
// Content Types
// ============================================================================

pub async fn list_content_types(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<ContentType>>, ApiError> {
    auth.require_any_permission(&["content_types.read", "content_types.manage", "content.read"])?;
    let types = ctx.db.list_content_types().await?;
    Ok(Json(types))
}

pub async fn create_content_type(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<UpsertContentTypeRequest>,
) -> Result<(StatusCode, Json<ContentType>), ApiError> {
    auth.require_any_permission(&["content_types.manage", "settings.write"])?;
    let created = ctx
        .db
        .create_content_type(UpsertContentTypeParams {
            slug: req.slug,
            name: req.name,
            description: req.description,
            module_owner: req.module_owner,
            has_archive: req.has_archive,
            url_prefix: req.url_prefix,
            schema: req.schema,
            icon: req.icon,
        })
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "content_type.created",
            "content_type",
            &created.id,
            json!({ "slug": created.slug, "fieldsCount": created.schema.len() }),
        )
        .await?;

    dispatch_webhook_event(
        ctx.clone(),
        "content_type.created",
        json!({ "id": created.id, "slug": created.slug }),
    );

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_content_type(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<UpsertContentTypeRequest>,
) -> Result<Json<ContentType>, ApiError> {
    auth.require_any_permission(&["content_types.manage", "settings.write"])?;
    let updated = ctx
        .db
        .update_content_type(
            &id,
            UpsertContentTypeParams {
                slug: req.slug,
                name: req.name,
                description: req.description,
                module_owner: req.module_owner,
                has_archive: req.has_archive,
                url_prefix: req.url_prefix,
                schema: req.schema,
                icon: req.icon,
            },
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "content_type.updated",
            "content_type",
            &updated.id,
            json!({ "slug": updated.slug, "fieldsCount": updated.schema.len() }),
        )
        .await?;

    Ok(Json(updated))
}

pub async fn delete_content_type(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    auth.require_any_permission(&["content_types.manage", "settings.write"])?;
    ctx.db.delete_content_type(&id).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "content_type.deleted",
            "content_type",
            &id,
            json!({}),
        )
        .await?;
    Ok(Json(OkResponse { ok: true }))
}

// ============================================================================
// Taxonomies & Terms
// ============================================================================

pub async fn list_taxonomies(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<TaxonomyRecord>>, ApiError> {
    auth.require_any_permission(&["content.read", "content_types.read"])?;
    let list = ctx.db.list_taxonomies().await?;
    Ok(Json(list))
}

pub async fn create_taxonomy(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<CreateTaxonomyRequest>,
) -> Result<(StatusCode, Json<TaxonomyRecord>), ApiError> {
    auth.require_any_permission(&["content_types.manage", "content.publish"])?;
    let created = ctx
        .db
        .create_taxonomy(
            &req.slug,
            req.name,
            req.hierarchical,
            req.content_type_slugs,
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "taxonomy.created",
            "taxonomy",
            &created.id,
            json!({ "slug": created.slug }),
        )
        .await?;

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn list_terms(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Query(q): Query<TermsQuery>,
) -> Result<Json<Vec<TermRecord>>, ApiError> {
    auth.require_any_permission(&["content.read", "content_types.read"])?;
    let terms = ctx
        .db
        .list_terms(q.taxonomy_id.as_deref(), q.locale.as_deref())
        .await?;
    Ok(Json(terms))
}

pub async fn list_taxonomy_terms(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path(taxonomy_id): Path<String>,
    Query(q): Query<TermsQuery>,
) -> Result<Json<Vec<TermRecord>>, ApiError> {
    auth.require_any_permission(&["content.read", "content_types.read"])?;
    let terms = ctx
        .db
        .list_terms(Some(&taxonomy_id), q.locale.as_deref())
        .await?;
    Ok(Json(terms))
}

pub async fn create_term(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(taxonomy_id): Path<String>,
    Json(req): Json<CreateTermRequest>,
) -> Result<(StatusCode, Json<TermRecord>), ApiError> {
    auth.require_any_permission(&["content.write", "content.publish"])?;
    let created = ctx
        .db
        .create_term(
            &taxonomy_id,
            &req.locale,
            &req.slug,
            &req.name,
            &req.description,
            req.parent_id,
            req.sort_order,
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "term.created",
            "term",
            &created.id,
            json!({ "taxonomyId": taxonomy_id, "slug": created.slug, "locale": created.locale }),
        )
        .await?;

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_term(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(term_id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    auth.require_any_permission(&["content.publish", "content_types.manage"])?;
    let deleted = ctx.db.delete_term(&term_id).await?;
    if !deleted {
        return Err(ApiError::from(CoreError::NotFound(
            "term not found".to_string(),
        )));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "term.deleted",
            "term",
            &term_id,
            json!({}),
        )
        .await?;
    Ok(Json(OkResponse { ok: true }))
}

// ============================================================================
// Entries, Revisions & Tokenized Previews
// ============================================================================

pub async fn list_entries(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Query(q): Query<EntriesListQuery>,
) -> Result<Json<EntriesListResponse>, ApiError> {
    auth.require_permission("content.read")?;
    let (items, total) = ctx
        .db
        .list_entries(
            q.content_type.as_deref(),
            q.locale.as_deref(),
            q.status.as_deref(),
            q.q.as_deref(),
            q.limit.unwrap_or(50),
            q.offset.unwrap_or(0),
        )
        .await?;
    Ok(Json(EntriesListResponse { items, total }))
}

pub async fn get_entry(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path(id): Path<String>,
) -> Result<Json<EntryRecord>, ApiError> {
    auth.require_permission("content.read")?;
    let entry = ctx
        .db
        .get_entry_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("entry not found".to_string())))?;
    Ok(Json(entry))
}

async fn apply_plugin_entry_hooks_before_save(
    ctx: &AppContext,
    content_type_id: &str,
    locale: &str,
    slug: &str,
    title: &str,
    excerpt: String,
    mut fields: Value,
) -> Result<(String, Value), ApiError> {
    // 1. Validate any plugin-contributed custom fields (`custom:<plugin_slug>:<field_key>`)
    if let Some(ct) = ctx.db.get_content_type(content_type_id).await? {
        if let Some(obj) = fields.as_object_mut() {
            for def in &ct.schema {
                if let Some((pslug, fkey)) = def.field_type.parse_custom_spec() {
                    if let Some(val) = obj.get(&def.key).cloned() {
                        if !val.is_null() {
                            let normalized = ctx
                                .validate_plugin_custom_field(pslug, fkey, &def.key, val, locale)
                                .await?;
                            obj.insert(def.key.clone(), normalized);
                        }
                    }
                }
            }
        }
    }

    // 2. Run `filter:entry.before_save` plugins (can augment excerpt/fields or reject save)
    let filtered = ctx
        .run_entry_before_save_filters(
            json!({
                "contentTypeId": content_type_id,
                "locale": locale,
                "slug": slug,
                "title": title,
                "excerpt": excerpt,
                "fields": fields,
            }),
            locale,
        )
        .await?;

    let next_excerpt = filtered
        .get("excerpt")
        .and_then(Value::as_str)
        .map(String::from)
        .unwrap_or(excerpt);
    let next_fields = filtered
        .get("fields")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or(fields);

    Ok((next_excerpt, next_fields))
}

pub async fn create_entry(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<SaveEntryRequest>,
) -> Result<(StatusCode, Json<EntryRecord>), ApiError> {
    auth.require_permission("content.write")?;
    let status = EntryStatus::parse(&req.status)?;
    if matches!(status, EntryStatus::Published | EntryStatus::Scheduled) {
        auth.require_permission("content.publish")?;
    }

    let (excerpt, fields) = apply_plugin_entry_hooks_before_save(
        &ctx,
        &req.content_type_id,
        &req.locale,
        &req.slug,
        &req.title,
        req.excerpt,
        req.fields,
    )
    .await?;

    let created = ctx
        .db
        .create_entry(
            SaveEntryParams {
                content_type_id: req.content_type_id,
                translation_group_id: req.translation_group_id,
                locale: req.locale,
                slug: req.slug,
                title: req.title,
                excerpt,
                status,
                blocks: req.blocks,
                fields,
                seo: req.seo,
                featured_media_id: req.featured_media_id,
                is_featured: req.is_featured,
                scheduled_at: req.scheduled_at,
                term_ids: req.term_ids,
                relations: req.relations,
                change_note: req.change_note,
            },
            &auth.user.id,
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "entry.created",
            "entry",
            &created.id,
            json!({
                "type": created.content_type_slug,
                "slug": created.slug,
                "locale": created.locale,
                "status": created.status
            }),
        )
        .await?;

    dispatch_webhook_event(
        ctx.clone(),
        "entry.created",
        json!({ "id": created.id, "type": created.content_type_slug, "slug": created.slug, "status": created.status }),
    );
    ctx.run_plugin_action_hooks(
        "action:entry.created",
        json!({
            "id": created.id,
            "type": created.content_type_slug,
            "slug": created.slug,
            "title": created.title,
            "status": created.status
        }),
        &created.locale,
    )
    .await;
    if created.status == EntryStatus::Published {
        dispatch_webhook_event(
            ctx.clone(),
            "entry.published",
            json!({ "id": created.id, "type": created.content_type_slug, "slug": created.slug }),
        );
        ctx.run_plugin_action_hooks(
            "action:entry.published",
            json!({
                "id": created.id,
                "type": created.content_type_slug,
                "slug": created.slug,
                "title": created.title
            }),
            &created.locale,
        )
        .await;
    }

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_entry(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<SaveEntryRequest>,
) -> Result<Json<EntryRecord>, ApiError> {
    auth.require_permission("content.write")?;
    let existing = ctx
        .db
        .get_entry_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("entry not found".to_string())))?;

    // Authors without `content.publish` can only modify their own entries.
    if !auth.user.has_permission("content.publish")
        && existing.author_id.as_deref() != Some(auth.user.id.as_str())
    {
        return Err(ApiError::from(CoreError::Forbidden(
            "you can only edit your own entries without content.publish permission".to_string(),
        )));
    }

    let status = EntryStatus::parse(&req.status)?;
    if matches!(status, EntryStatus::Published | EntryStatus::Scheduled)
        && existing.status != status
    {
        auth.require_permission("content.publish")?;
    }

    let (excerpt, fields) = apply_plugin_entry_hooks_before_save(
        &ctx,
        &existing.content_type_id,
        &req.locale,
        &req.slug,
        &req.title,
        req.excerpt,
        req.fields,
    )
    .await?;

    let updated = ctx
        .db
        .update_entry(
            &id,
            SaveEntryParams {
                content_type_id: existing.content_type_id.clone(),
                translation_group_id: req
                    .translation_group_id
                    .or_else(|| Some(existing.translation_group_id.clone())),
                locale: req.locale,
                slug: req.slug,
                title: req.title,
                excerpt,
                status,
                blocks: req.blocks,
                fields,
                seo: req.seo,
                featured_media_id: req.featured_media_id,
                is_featured: req.is_featured,
                scheduled_at: req.scheduled_at,
                term_ids: req.term_ids,
                relations: req.relations,
                change_note: req.change_note,
            },
            &auth.user.id,
        )
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "entry.updated",
            "entry",
            &updated.id,
            json!({ "slug": updated.slug, "status": updated.status }),
        )
        .await?;

    dispatch_webhook_event(
        ctx.clone(),
        "entry.updated",
        json!({ "id": updated.id, "type": updated.content_type_slug, "slug": updated.slug, "status": updated.status }),
    );
    ctx.run_plugin_action_hooks(
        "action:entry.updated",
        json!({
            "id": updated.id,
            "type": updated.content_type_slug,
            "slug": updated.slug,
            "title": updated.title,
            "status": updated.status
        }),
        &updated.locale,
    )
    .await;
    if existing.status != EntryStatus::Published && updated.status == EntryStatus::Published {
        dispatch_webhook_event(
            ctx.clone(),
            "entry.published",
            json!({ "id": updated.id, "type": updated.content_type_slug, "slug": updated.slug }),
        );
        ctx.run_plugin_action_hooks(
            "action:entry.published",
            json!({
                "id": updated.id,
                "type": updated.content_type_slug,
                "slug": updated.slug,
                "title": updated.title
            }),
            &updated.locale,
        )
        .await;
    }

    Ok(Json(updated))
}

pub async fn delete_entry(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    auth.require_permission("content.write")?;
    let existing = ctx
        .db
        .get_entry_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("entry not found".to_string())))?;

    if !auth.user.has_permission("content.publish")
        && existing.author_id.as_deref() != Some(auth.user.id.as_str())
    {
        return Err(ApiError::from(CoreError::Forbidden(
            "only editors or the entry author can delete this entry".to_string(),
        )));
    }

    ctx.db.delete_entry(&id).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "entry.deleted",
            "entry",
            &id,
            json!({ "slug": existing.slug, "type": existing.content_type_slug }),
        )
        .await?;

    dispatch_webhook_event(
        ctx.clone(),
        "entry.deleted",
        json!({ "id": id, "type": existing.content_type_slug, "slug": existing.slug }),
    );
    ctx.run_plugin_action_hooks(
        "action:entry.deleted",
        json!({
            "id": id,
            "type": existing.content_type_slug,
            "slug": existing.slug,
            "title": existing.title
        }),
        &existing.locale,
    )
    .await;

    Ok(Json(OkResponse { ok: true }))
}

pub async fn list_entry_revisions(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path(id): Path<String>,
) -> Result<Json<Vec<EntryRevision>>, ApiError> {
    auth.require_permission("content.read")?;
    let revs = ctx.db.list_entry_revisions(&id).await?;
    Ok(Json(revs))
}

pub async fn restore_entry_revision(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path((id, rev_id)): Path<(String, String)>,
) -> Result<Json<EntryRecord>, ApiError> {
    auth.require_permission("content.write")?;
    let existing = ctx
        .db
        .get_entry_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("entry not found".to_string())))?;
    if !auth.user.has_permission("content.publish")
        && existing.author_id.as_deref() != Some(auth.user.id.as_str())
    {
        return Err(ApiError::from(CoreError::Forbidden(
            "insufficient permissions to restore this entry".to_string(),
        )));
    }

    let restored = ctx
        .db
        .restore_entry_revision(&id, &rev_id, &auth.user.id)
        .await?;

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "entry.revision_restored",
            "entry",
            &restored.id,
            json!({ "revisionId": rev_id }),
        )
        .await?;

    dispatch_webhook_event(
        ctx.clone(),
        "entry.updated",
        json!({ "id": restored.id, "slug": restored.slug, "restoredFromRevision": rev_id }),
    );

    Ok(Json(restored))
}

pub async fn create_preview_token(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Path(id): Path<String>,
    body: Option<Json<PreviewTokenRequest>>,
) -> Result<(StatusCode, Json<PreviewTokenResponse>), ApiError> {
    auth.require_any_permission(&["content.read", "content.write"])?;
    let ttl = body.map(|b| b.0.ttl_minutes).unwrap_or(60);
    let (token, expires_at) = ctx.db.create_preview_token(&id, &auth.user.id, ttl).await?;
    Ok((
        StatusCode::CREATED,
        Json(PreviewTokenResponse {
            preview_url: format!("/preview/{token}"),
            token,
            expires_at,
        }),
    ))
}
