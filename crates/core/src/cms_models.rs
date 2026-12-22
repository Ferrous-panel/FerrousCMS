use crate::error::CoreError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub type LocalizedMap = BTreeMap<String, String>;

pub const VALID_BLOCK_KINDS: &[&str] = &[
    "heading",
    "paragraph",
    "image",
    "quote",
    "code",
    "list",
    "callout",
    "hero",
    "cta",
    "services",
    "pricing",
    "faq",
    "contact_form",
    "plugin_block",
    "scene_3d",
    "html",
];

pub const VALID_WEBHOOK_EVENTS: &[&str] = &[
    "entry.created",
    "entry.updated",
    "entry.published",
    "entry.deleted",
    "media.uploaded",
    "content_type.created",
    "menu.updated",
    "order.created",
    "lead.created",
    "webhook.test",
];

pub fn validate_slug(raw: &str, label: &str) -> Result<String, CoreError> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s.len() > 96 {
        return Err(CoreError::Validation(format!(
            "{label} slug must be 1..=96 characters"
        )));
    }
    if s.starts_with('-') || s.ends_with('-') || s.contains("--") {
        return Err(CoreError::Validation(format!(
            "{label} slug cannot start/end with '-' or contain '--'"
        )));
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(CoreError::Validation(format!(
            "{label} slug may only contain [a-z0-9_-]"
        )));
    }
    Ok(s)
}

pub fn validate_field_key(raw: &str) -> Result<String, CoreError> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s.len() > 48 {
        return Err(CoreError::Validation(
            "field key must be 1..=48 characters".to_string(),
        ));
    }
    let first_ok = s
        .chars()
        .next()
        .map(|c| c.is_ascii_lowercase())
        .unwrap_or(false);
    if !first_ok
        || !s
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(CoreError::Validation(
            "field key must start with a lowercase letter and contain only [a-z0-9_]".to_string(),
        ));
    }
    Ok(s)
}

// ============================================================================
// Dynamic Content Types
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldType {
    Text,
    Textarea,
    Number,
    Boolean,
    Select,
    Date,
    Media,
    Relation,
    /// Plugin-contributed field type formatted as `custom:<plugin_slug>:<field_key>`.
    Custom(String),
}

impl FieldType {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Text => "text",
            Self::Textarea => "textarea",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Select => "select",
            Self::Date => "date",
            Self::Media => "media",
            Self::Relation => "relation",
            Self::Custom(s) => s.as_str(),
        }
    }

    /// Parses `"custom:<plugin_slug>:<field_key>"` into `(plugin_slug, field_key)` if valid.
    pub fn parse_custom_spec(&self) -> Option<(&str, &str)> {
        let Self::Custom(raw) = self else {
            return None;
        };
        let rest = raw.strip_prefix("custom:")?;
        let (slug, key) = rest.split_once(':')?;
        let ok_part = |p: &str| {
            !p.is_empty()
                && p.len() <= 64
                && p.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
        };
        if ok_part(slug) && ok_part(key) {
            Some((slug, key))
        } else {
            None
        }
    }
}

impl Serialize for FieldType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for FieldType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        let clean = raw.trim().to_ascii_lowercase();
        match clean.as_str() {
            "text" => Ok(Self::Text),
            "textarea" => Ok(Self::Textarea),
            "number" => Ok(Self::Number),
            "boolean" => Ok(Self::Boolean),
            "select" => Ok(Self::Select),
            "date" => Ok(Self::Date),
            "media" => Ok(Self::Media),
            "relation" => Ok(Self::Relation),
            other if other.starts_with("custom:") => Ok(Self::Custom(other.to_string())),
            other => Err(serde::de::Error::custom(format!(
                "unsupported fieldType '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldSchema {
    pub key: String,
    pub label_vi: String,
    pub label_en: String,
    pub field_type: FieldType,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_content_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentType {
    pub id: String,
    pub slug: String,
    pub name: LocalizedMap,
    pub description: String,
    pub module_owner: String,
    pub has_archive: bool,
    pub url_prefix: String,
    pub schema: Vec<FieldSchema>,
    pub icon: String,
    pub is_system: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub fn validate_field_schemas(fields: &[FieldSchema]) -> Result<Vec<FieldSchema>, CoreError> {
    if fields.len() > 64 {
        return Err(CoreError::Validation(
            "content type can define at most 64 custom fields".to_string(),
        ));
    }
    let mut seen = Vec::new();
    let mut clean = Vec::with_capacity(fields.len());
    for f in fields {
        let key = validate_field_key(&f.key)?;
        if seen.contains(&key) {
            return Err(CoreError::Validation(format!(
                "duplicate field key '{key}'"
            )));
        }
        seen.push(key.clone());
        let label_vi = f.label_vi.trim();
        let label_en = f.label_en.trim();
        if label_vi.is_empty() || label_en.is_empty() || label_vi.len() > 80 || label_en.len() > 80
        {
            return Err(CoreError::Validation(format!(
                "field '{key}' requires both Vietnamese and English labels (1..=80 chars)"
            )));
        }
        if f.field_type == FieldType::Select && f.options.is_empty() {
            return Err(CoreError::Validation(format!(
                "select field '{key}' must specify at least one option"
            )));
        }
        if matches!(f.field_type, FieldType::Custom(_))
            && f.field_type.parse_custom_spec().is_none()
        {
            return Err(CoreError::Validation(format!(
                "custom field '{key}' must use format 'custom:<plugin_slug>:<field_key>'"
            )));
        }
        let target = match &f.target_content_type {
            Some(t) if !t.trim().is_empty() => Some(validate_slug(t, "targetContentType")?),
            _ => None,
        };
        clean.push(FieldSchema {
            key,
            label_vi: label_vi.to_string(),
            label_en: label_en.to_string(),
            field_type: f.field_type.clone(),
            required: f.required,
            options: f
                .options
                .iter()
                .map(|o| o.trim().to_string())
                .filter(|o| !o.is_empty())
                .collect(),
            target_content_type: target,
        });
    }
    Ok(clean)
}

pub fn validate_entry_fields_against_schema(
    schema: &[FieldSchema],
    fields: &Value,
) -> Result<Value, CoreError> {
    let Some(obj) = fields.as_object() else {
        return Err(CoreError::Validation(
            "fields must be a JSON object".to_string(),
        ));
    };
    let mut clean = Map::new();
    for def in schema {
        let val = obj.get(&def.key);
        let is_missing = match val {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => s.trim().is_empty(),
            _ => false,
        };
        if def.required && is_missing {
            return Err(CoreError::Validation(format!(
                "required custom field '{}' is missing",
                def.key
            )));
        }
        let Some(v) = val else {
            continue;
        };
        if v.is_null() {
            continue;
        }
        match def.field_type {
            FieldType::Text | FieldType::Textarea | FieldType::Date | FieldType::Media => {
                if !v.is_string() {
                    return Err(CoreError::Validation(format!(
                        "field '{}' must be a string",
                        def.key
                    )));
                }
            }
            FieldType::Number => {
                if !v.is_number() {
                    return Err(CoreError::Validation(format!(
                        "field '{}' must be a number",
                        def.key
                    )));
                }
            }
            FieldType::Boolean => {
                if !v.is_boolean() {
                    return Err(CoreError::Validation(format!(
                        "field '{}' must be a boolean",
                        def.key
                    )));
                }
            }
            FieldType::Select => {
                let s = v.as_str().ok_or_else(|| {
                    CoreError::Validation(format!("select field '{}' must be a string", def.key))
                })?;
                if !s.is_empty() && !def.options.iter().any(|o| o == s) {
                    return Err(CoreError::Validation(format!(
                        "invalid option '{s}' for select field '{}'",
                        def.key
                    )));
                }
            }
            FieldType::Relation => {
                if !(v.is_string() || v.is_array()) {
                    return Err(CoreError::Validation(format!(
                        "relation field '{}' must be an entry ID or array of IDs",
                        def.key
                    )));
                }
            }
            FieldType::Custom(_) => {
                // Plugin-contributed custom field values may be string, number, boolean, or structured JSON
                // (bounded to 16 KiB per field); active plugins further validate via `field_type` hook.
                let encoded_len = serde_json::to_vec(v).map(|b| b.len()).unwrap_or(0);
                if encoded_len > 16 * 1024 {
                    return Err(CoreError::Validation(format!(
                        "custom field '{}' exceeds 16 KiB size limit",
                        def.key
                    )));
                }
            }
        }
        clean.insert(def.key.clone(), v.clone());
    }
    Ok(Value::Object(clean))
}

// ============================================================================
// Block Editor, Entries, Revisions & Preview Tokens
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentBlock {
    pub id: String,
    pub kind: String,
    pub data: Value,
}

/// Validates block types, sanitizes any raw HTML blocks via `ammonia`, and extracts plain text for FTS.
pub fn sanitize_blocks_and_extract_text(
    blocks: &[ContentBlock],
) -> Result<(Vec<ContentBlock>, String), CoreError> {
    if blocks.len() > 200 {
        return Err(CoreError::Validation(
            "entry may contain at most 200 blocks".to_string(),
        ));
    }
    let mut clean = Vec::with_capacity(blocks.len());
    let mut plain_parts = Vec::new();
    for (idx, b) in blocks.iter().enumerate() {
        let kind = b.kind.trim().to_ascii_lowercase();
        if !VALID_BLOCK_KINDS.contains(&kind.as_str()) {
            return Err(CoreError::Validation(format!(
                "unsupported block kind '{kind}'"
            )));
        }
        let id = if b.id.trim().is_empty() {
            format!("blk_{idx}")
        } else {
            b.id.trim().chars().take(48).collect()
        };
        let mut data = b.data.clone();
        if kind == "html" {
            if let Some(obj) = data.as_object_mut() {
                if let Some(raw_html) = obj.get("html").and_then(Value::as_str) {
                    let safe = ammonia::clean(raw_html);
                    plain_parts.push(strip_html_tags(&safe));
                    obj.insert("html".to_string(), Value::String(safe));
                }
            }
        } else if kind == "scene_3d" {
            data = crate::layout_builder::normalize_scene_3d_data(&data);
            collect_strings_for_search(&data, &mut plain_parts);
        } else {
            collect_strings_for_search(&data, &mut plain_parts);
        }
        clean.push(ContentBlock { id, kind, data });
    }
    Ok((clean, plain_parts.join(" ")))
}

fn collect_strings_for_search(val: &Value, out: &mut Vec<String>) {
    match val {
        Value::String(s) => {
            let t = s.trim();
            if !t.is_empty()
                && !t.starts_with('/')
                && !t.starts_with("http://")
                && !t.starts_with("https://")
            {
                out.push(t.to_string());
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_strings_for_search(v, out);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                if matches!(
                    k.as_str(),
                    "url" | "src" | "mediaId" | "href" | "level" | "language"
                ) {
                    continue;
                }
                collect_strings_for_search(v, out);
            }
        }
        _ => {}
    }
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryStatus {
    Draft,
    Scheduled,
    Published,
    Archived,
}

impl EntryStatus {
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "draft" => Ok(Self::Draft),
            "scheduled" => Ok(Self::Scheduled),
            "published" => Ok(Self::Published),
            "archived" => Ok(Self::Archived),
            other => Err(CoreError::Validation(format!(
                "invalid entry status '{other}'; expected draft, scheduled, published, or archived"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Scheduled => "scheduled",
            Self::Published => "published",
            Self::Archived => "archived",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntrySeo {
    #[serde(default)]
    pub meta_title: String,
    #[serde(default)]
    pub meta_description: String,
    #[serde(default)]
    pub og_image_url: String,
    #[serde(default)]
    pub canonical_url: String,
    #[serde(default)]
    pub no_index: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryRelationItem {
    pub field_key: String,
    pub target_entry_id: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryRecord {
    pub id: String,
    pub content_type_id: String,
    pub content_type_slug: String,
    pub translation_group_id: String,
    pub locale: String,
    pub slug: String,
    pub title: String,
    pub excerpt: String,
    pub status: EntryStatus,
    pub blocks: Vec<ContentBlock>,
    pub fields: Value,
    pub seo: EntrySeo,
    pub featured_media_id: Option<String>,
    pub author_id: Option<String>,
    pub is_featured: bool,
    pub term_ids: Vec<String>,
    pub relations: Vec<EntryRelationItem>,
    pub published_at: Option<DateTime<Utc>>,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryRevision {
    pub id: String,
    pub entry_id: String,
    pub version_num: i64,
    pub title: String,
    pub excerpt: String,
    pub blocks: Vec<ContentBlock>,
    pub fields: Value,
    pub seo: EntrySeo,
    pub change_note: String,
    pub created_by: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewTokenResponse {
    pub preview_url: String,
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

// ============================================================================
// Taxonomies & Terms
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaxonomyRecord {
    pub id: String,
    pub slug: String,
    pub name: LocalizedMap,
    pub hierarchical: bool,
    pub content_type_slugs: Vec<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TermRecord {
    pub id: String,
    pub taxonomy_id: String,
    pub locale: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub parent_id: Option<String>,
    pub sort_order: i64,
    pub created_at: DateTime<Utc>,
}

// ============================================================================
// Media Library
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaVariantFile {
    pub path: String,
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    pub mime_type: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaVariants {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webp: Option<MediaVariantFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avif: Option<MediaVariantFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb_webp: Option<MediaVariantFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb_avif: Option<MediaVariantFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medium_webp: Option<MediaVariantFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medium_avif: Option<MediaVariantFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_webp: Option<MediaVariantFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_avif: Option<MediaVariantFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaItem {
    pub id: String,
    pub filename: String,
    pub storage_path: String,
    pub url: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub width: i64,
    pub height: i64,
    pub sha256: String,
    pub alt: LocalizedMap,
    pub caption: LocalizedMap,
    pub variants: MediaVariants,
    pub uploaded_by: Option<String>,
    pub created_at: DateTime<Utc>,
}

// ============================================================================
// Navigation Menus
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuItemNode {
    pub id: String,
    pub label: String,
    pub url: String,
    #[serde(default)]
    pub open_in_new_tab: bool,
    #[serde(default)]
    pub children: Vec<MenuItemNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuRecord {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub location: String,
    pub locale: String,
    pub items: Vec<MenuItemNode>,
    pub updated_at: DateTime<Utc>,
}

pub fn validate_menu_items(items: &[MenuItemNode], depth: usize) -> Result<(), CoreError> {
    if depth > 4 {
        return Err(CoreError::Validation(
            "menu nesting depth cannot exceed 4 levels".to_string(),
        ));
    }
    if items.len() > 100 {
        return Err(CoreError::Validation(
            "menu level cannot exceed 100 items".to_string(),
        ));
    }
    for item in items {
        let lbl = item.label.trim();
        let url = item.url.trim();
        if lbl.is_empty() || lbl.len() > 80 || lbl.chars().any(char::is_control) {
            return Err(CoreError::Validation(
                "menu item label must be 1..=80 printable characters".to_string(),
            ));
        }
        let safe_url = url.starts_with('/')
            || url.starts_with('#')
            || url.starts_with("https://")
            || url.starts_with("http://");
        if !safe_url || url.len() > 512 || url.chars().any(char::is_control) {
            return Err(CoreError::Validation(format!(
                "unsafe menu URL '{url}'; must start with /, #, http://, or https://"
            )));
        }
        validate_menu_items(&item.children, depth + 1)?;
    }
    Ok(())
}

// ============================================================================
// Webhooks & Backups
// ============================================================================

#[derive(Clone)]
pub struct WebhookRecord {
    pub id: String,
    pub name: String,
    pub target_url: String,
    pub secret_enc: String,
    pub events: Vec<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl std::fmt::Debug for WebhookRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebhookRecord")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("target_url", &self.target_url)
            .field("secret_enc", &"[REDACTED]")
            .field("is_active", &self.is_active)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicWebhook {
    pub id: String,
    pub name: String,
    pub target_url: String,
    pub events: Vec<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookDeliveryRecord {
    pub id: String,
    pub webhook_id: String,
    pub event_name: String,
    pub payload: Value,
    pub attempt: i64,
    pub status_code: Option<i64>,
    pub response_snippet: String,
    pub delivered_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFileEntry {
    pub path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub format_version: u32,
    pub cms_version: String,
    pub db_driver: String,
    pub created_at: DateTime<Utc>,
    pub files: Vec<BackupFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummary {
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub db_driver: String,
    pub created_at: DateTime<Utc>,
}
