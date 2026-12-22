use crate::cms_models::{validate_slug, EntryRecord, MenuItemNode};
use crate::error::CoreError;
use crate::models::ModuleDescriptor;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub const MAX_CUSTOM_CSS_BYTES: usize = 32 * 1024;
pub const MAX_LAYOUT_ROWS: usize = 40;
pub const MAX_ITEMS_PER_ROW: usize = 16;

pub const VALID_SCENE_3D_PRESETS: &[&str] = &[
    "metallic_torus",
    "wireframe_terrain",
    "crystal_icosahedron",
    "orbital_rings",
    "floating_cubes",
];

pub const VALID_LAYOUT_ITEM_KINDS: &[&str] = &[
    "scene_3d",
    "hero",
    "heading",
    "paragraph",
    "image",
    "cta",
    "services",
    "pricing",
    "faq",
    "contact_form",
    "quote",
    "code",
    "list",
    "callout",
    "stats",
    "spacer",
    "divider",
    "recent_entries",
    "active_modules",
    "html",
];

pub const VALID_HEADER_WIDGETS: &[&str] = &[
    "brand",
    "tagline",
    "nav",
    "lang",
    "theme_toggle",
    "cta",
    "admin",
];

const fn default_schema_version() -> u32 {
    1
}

const fn default_columns() -> u8 {
    1
}

const fn default_col_span() -> u8 {
    1
}

fn default_gap() -> String {
    "md".to_string()
}

fn default_padding_y() -> String {
    "md".to_string()
}

fn default_background() -> String {
    "transparent".to_string()
}

fn default_radius() -> String {
    "md".to_string()
}

fn default_max_width() -> String {
    "container".to_string()
}

fn default_align() -> String {
    "left".to_string()
}

fn default_footer_style() -> String {
    "columns".to_string()
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutItem {
    pub id: String,
    pub kind: String,
    #[serde(default = "default_col_span")]
    pub col_span: u8,
    #[serde(default = "default_align")]
    pub align: String,
    #[serde(default)]
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutRow {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_columns")]
    pub columns: u8,
    #[serde(default = "default_gap")]
    pub gap: String,
    #[serde(default = "default_padding_y")]
    pub padding_y: String,
    #[serde(default = "default_background")]
    pub background: String,
    #[serde(default)]
    pub custom_bg: String,
    #[serde(default)]
    pub custom_text: String,
    #[serde(default = "default_radius")]
    pub radius: String,
    #[serde(default = "default_max_width")]
    pub max_width: String,
    #[serde(default)]
    pub hide_on_desktop: bool,
    #[serde(default)]
    pub hide_on_tablet: bool,
    #[serde(default)]
    pub hide_on_mobile: bool,
    #[serde(default)]
    pub items: Vec<LayoutItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeaderBuilderConfig {
    #[serde(default = "default_true")]
    pub sticky: bool,
    #[serde(default)]
    pub show_tagline: bool,
    #[serde(default = "default_true")]
    pub show_lang_switch: bool,
    #[serde(default = "default_true")]
    pub show_theme_toggle: bool,
    #[serde(default)]
    pub cta_label: String,
    #[serde(default)]
    pub cta_url: String,
    #[serde(default)]
    pub left_widgets: Vec<String>,
    #[serde(default)]
    pub center_widgets: Vec<String>,
    #[serde(default)]
    pub right_widgets: Vec<String>,
}

impl Default for HeaderBuilderConfig {
    fn default() -> Self {
        Self {
            sticky: true,
            show_tagline: false,
            show_lang_switch: true,
            show_theme_toggle: true,
            cta_label: String::new(),
            cta_url: "/admin".to_string(),
            left_widgets: vec!["brand".to_string()],
            center_widgets: vec!["nav".to_string()],
            right_widgets: vec![
                "lang".to_string(),
                "theme_toggle".to_string(),
                "admin".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FooterLinkConfig {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FooterColumnConfig {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub links: Vec<FooterLinkConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FooterBuilderConfig {
    #[serde(default = "default_footer_style")]
    pub layout_style: String,
    #[serde(default)]
    pub copyright: String,
    #[serde(default = "default_true")]
    pub show_api_links: bool,
    #[serde(default)]
    pub columns: Vec<FooterColumnConfig>,
}

impl Default for FooterBuilderConfig {
    fn default() -> Self {
        Self {
            layout_style: "columns".to_string(),
            copyright: String::new(),
            show_api_links: true,
            columns: vec![
                FooterColumnConfig {
                    id: "col_about".to_string(),
                    title: "About".to_string(),
                    text: "Powered by FerrousCMS — Pure Rust SSR & WebGL Studio.".to_string(),
                    links: Vec::new(),
                },
                FooterColumnConfig {
                    id: "col_nav".to_string(),
                    title: "Explore".to_string(),
                    text: String::new(),
                    links: vec![
                        FooterLinkConfig {
                            label: "Home".to_string(),
                            url: "/".to_string(),
                        },
                        FooterLinkConfig {
                            label: "Admin".to_string(),
                            url: "/admin".to_string(),
                        },
                    ],
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualLayoutDoc {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub rows: Vec<LayoutRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<HeaderBuilderConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<FooterBuilderConfig>,
    #[serde(default)]
    pub custom_css: String,
}

impl Default for VisualLayoutDoc {
    fn default() -> Self {
        Self {
            schema_version: 1,
            enabled: false,
            rows: Vec::new(),
            header: None,
            footer: None,
            custom_css: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeLayoutRecord {
    pub theme_slug: String,
    pub target: String,
    pub enabled: bool,
    pub layout: VisualLayoutDoc,
    pub custom_css: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutPatternRecord {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub row: LayoutRow,
    pub created_by: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeLayoutExportBundle {
    pub schema_version: u32,
    pub theme_slug: String,
    pub exported_at: DateTime<Utc>,
    pub customizer_values: BTreeMap<String, String>,
    pub layouts: BTreeMap<String, VisualLayoutDoc>,
}

/// Validates a Visual Builder target (`home`, `header`, `footer`, or `page:<slug>`).
pub fn validate_layout_target(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "home" | "header" | "footer" => Ok(trimmed),
        other => {
            if let Some(slug) = other.strip_prefix("page:") {
                let valid = validate_slug(slug, "page target")?;
                Ok(format!("page:{valid}"))
            } else {
                Err(CoreError::Validation(
                    "layout target must be 'home', 'header', 'footer', or 'page:<slug>'"
                        .to_string(),
                ))
            }
        }
    }
}

/// Sanitizes custom CSS entered by an admin in the Visual Builder.
/// Rejects style-tag breakout, script injection, external `@import`, remote `url(...)`, and legacy CSS execution vectors.
pub fn sanitize_custom_css(raw: &str) -> Result<String, CoreError> {
    if raw.len() > MAX_CUSTOM_CSS_BYTES {
        return Err(CoreError::Validation(format!(
            "custom CSS exceeds {} KiB limit",
            MAX_CUSTOM_CSS_BYTES / 1024
        )));
    }
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_control() || matches!(*c, '\n' | '\r' | '\t'))
        .collect();
    let lower = clean.to_ascii_lowercase();
    let forbidden = [
        "</style",
        "<script",
        "<iframe",
        "@import",
        "expression(",
        "javascript:",
        "vbscript:",
        "-moz-binding",
        "behavior:",
        "url(http:",
        "url(https:",
        "url(//",
        "url(\"http",
        "url('http",
        "url(\"//",
        "url('//",
        "url(data:text/html",
    ];
    for needle in forbidden {
        if lower.contains(needle) {
            return Err(CoreError::Validation(format!(
                "custom CSS contains disallowed pattern '{needle}'"
            )));
        }
    }
    Ok(clean)
}

pub fn validate_hex_color(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if (trimmed.len() == 4 || trimmed.len() == 7)
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        trimmed.to_string()
    } else {
        fallback.to_string()
    }
}

pub fn sanitize_href(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "#".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.starts_with('/')
        || trimmed.starts_with('#')
        || trimmed.starts_with('?')
        || lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:")
    {
        trimmed.to_string()
    } else {
        "#".to_string()
    }
}

pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn clean_enum<'a>(raw: &str, allowed: &[&'a str], fallback: &'a str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if let Some(matched) = allowed.iter().find(|a| **a == lower) {
        (*matched).to_string()
    } else {
        fallback.to_string()
    }
}

pub fn validate_layout_row(row: &LayoutRow, idx: usize) -> Result<LayoutRow, CoreError> {
    if row.items.len() > MAX_ITEMS_PER_ROW {
        return Err(CoreError::Validation(format!(
            "row may contain at most {MAX_ITEMS_PER_ROW} blocks"
        )));
    }
    let id = if row.id.trim().is_empty() {
        format!("row_{idx}")
    } else {
        row.id.trim().chars().take(48).collect()
    };
    let columns = row.columns.clamp(1, 4);
    let background = clean_enum(
        &row.background,
        &[
            "transparent",
            "surface",
            "muted",
            "dark",
            "accent",
            "custom",
        ],
        "transparent",
    );
    let custom_bg = if background == "custom" {
        validate_hex_color(&row.custom_bg, "#ffffff")
    } else {
        String::new()
    };
    let custom_text = if row.custom_text.trim().is_empty() {
        String::new()
    } else {
        validate_hex_color(&row.custom_text, "")
    };

    let mut clean_items = Vec::with_capacity(row.items.len());
    for (item_idx, item) in row.items.iter().enumerate() {
        let kind = item.kind.trim().to_ascii_lowercase();
        if !VALID_LAYOUT_ITEM_KINDS.contains(&kind.as_str()) {
            return Err(CoreError::Validation(format!(
                "unsupported visual layout block kind '{kind}'"
            )));
        }
        let item_id = if item.id.trim().is_empty() {
            format!("item_{idx}_{item_idx}")
        } else {
            item.id.trim().chars().take(48).collect()
        };
        let mut data = item.data.clone();
        if kind == "html" {
            if let Some(obj) = data.as_object_mut() {
                if let Some(raw_html) = obj.get("html").and_then(Value::as_str) {
                    obj.insert("html".to_string(), Value::String(ammonia::clean(raw_html)));
                }
            }
        } else if kind == "scene_3d" {
            data = normalize_scene_3d_data(&data);
        }
        clean_items.push(LayoutItem {
            id: item_id,
            kind,
            col_span: item.col_span.clamp(1, columns),
            align: clean_enum(&item.align, &["left", "center", "right"], "left"),
            data,
        });
    }

    Ok(LayoutRow {
        id,
        label: row.label.trim().chars().take(80).collect(),
        columns,
        gap: clean_enum(&row.gap, &["none", "sm", "md", "lg"], "md"),
        padding_y: clean_enum(&row.padding_y, &["none", "sm", "md", "lg", "xl"], "md"),
        background,
        custom_bg,
        custom_text,
        radius: clean_enum(&row.radius, &["none", "sm", "md", "lg"], "md"),
        max_width: clean_enum(
            &row.max_width,
            &["container", "narrow", "wide", "full"],
            "container",
        ),
        hide_on_desktop: row.hide_on_desktop,
        hide_on_tablet: row.hide_on_tablet,
        hide_on_mobile: row.hide_on_mobile,
        items: clean_items,
    })
}

pub fn normalize_scene_3d_data(raw: &Value) -> Value {
    let preset = raw
        .get("preset")
        .and_then(Value::as_str)
        .map(|s| clean_enum(s, VALID_SCENE_3D_PRESETS, "metallic_torus"))
        .unwrap_or_else(|| "metallic_torus".to_string());
    let primary_color = validate_hex_color(
        raw.get("primaryColor")
            .and_then(Value::as_str)
            .unwrap_or("#EA580C"),
        "#EA580C",
    );
    let accent_color = validate_hex_color(
        raw.get("accentColor")
            .and_then(Value::as_str)
            .unwrap_or("#F59E0B"),
        "#F59E0B",
    );
    let bg_color = validate_hex_color(
        raw.get("bgColor")
            .and_then(Value::as_str)
            .unwrap_or("#111318"),
        "#111318",
    );
    let height = raw
        .get("height")
        .and_then(Value::as_u64)
        .unwrap_or(420)
        .clamp(180, 760);
    let speed = raw
        .get("speed")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(0.6)
        .clamp(0.0, 3.0);
    let wireframe = raw
        .get("wireframe")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let interactive = raw
        .get("interactive")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let kicker: String = raw
        .get("kicker")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(80)
        .collect();
    let title: String = raw
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(160)
        .collect();
    let subtitle: String = raw
        .get("subtitle")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(320)
        .collect();
    let cta_label: String = raw
        .get("ctaLabel")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(64)
        .collect();
    let cta_url = raw
        .get("ctaUrl")
        .and_then(Value::as_str)
        .map(sanitize_href)
        .unwrap_or_default();

    json!({
        "preset": preset,
        "primaryColor": primary_color,
        "accentColor": accent_color,
        "bgColor": bg_color,
        "height": height,
        "speed": speed,
        "wireframe": wireframe,
        "interactive": interactive,
        "kicker": kicker,
        "title": title,
        "subtitle": subtitle,
        "ctaLabel": cta_label,
        "ctaUrl": cta_url,
    })
}

fn clean_widget_list(raw: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for w in raw.iter().take(8) {
        let lower = w.trim().to_ascii_lowercase();
        if VALID_HEADER_WIDGETS.contains(&lower.as_str()) && !out.contains(&lower) {
            out.push(lower);
        }
    }
    out
}

pub fn validate_visual_layout(doc: &VisualLayoutDoc) -> Result<VisualLayoutDoc, CoreError> {
    if doc.rows.len() > MAX_LAYOUT_ROWS {
        return Err(CoreError::Validation(format!(
            "visual layout may contain at most {MAX_LAYOUT_ROWS} rows"
        )));
    }
    let clean_css = sanitize_custom_css(&doc.custom_css)?;
    let mut clean_rows = Vec::with_capacity(doc.rows.len());
    for (idx, row) in doc.rows.iter().enumerate() {
        clean_rows.push(validate_layout_row(row, idx)?);
    }

    let clean_header = doc.header.as_ref().map(|h| HeaderBuilderConfig {
        sticky: h.sticky,
        show_tagline: h.show_tagline,
        show_lang_switch: h.show_lang_switch,
        show_theme_toggle: h.show_theme_toggle,
        cta_label: h.cta_label.trim().chars().take(48).collect(),
        cta_url: if h.cta_url.trim().is_empty() {
            String::new()
        } else {
            sanitize_href(&h.cta_url)
        },
        left_widgets: clean_widget_list(&h.left_widgets),
        center_widgets: clean_widget_list(&h.center_widgets),
        right_widgets: clean_widget_list(&h.right_widgets),
    });

    let clean_footer = doc.footer.as_ref().map(|f| FooterBuilderConfig {
        layout_style: clean_enum(
            &f.layout_style,
            &["columns", "minimal", "centered"],
            "columns",
        ),
        copyright: f.copyright.trim().chars().take(240).collect(),
        show_api_links: f.show_api_links,
        columns: f
            .columns
            .iter()
            .take(4)
            .enumerate()
            .map(|(i, c)| FooterColumnConfig {
                id: if c.id.trim().is_empty() {
                    format!("fcol_{i}")
                } else {
                    c.id.trim().chars().take(36).collect()
                },
                title: c.title.trim().chars().take(80).collect(),
                text: c.text.trim().chars().take(400).collect(),
                links: c
                    .links
                    .iter()
                    .take(12)
                    .filter(|l| !l.label.trim().is_empty())
                    .map(|l| FooterLinkConfig {
                        label: l.label.trim().chars().take(64).collect(),
                        url: sanitize_href(&l.url),
                    })
                    .collect(),
            })
            .collect(),
    });

    Ok(VisualLayoutDoc {
        schema_version: 1,
        enabled: doc.enabled,
        rows: clean_rows,
        header: clean_header,
        footer: clean_footer,
        custom_css: clean_css,
    })
}

/// Generates a starter Visual Builder document for a target when none is stored in the database yet.
pub fn default_starter_layout(target: &str) -> VisualLayoutDoc {
    match target {
        "header" => VisualLayoutDoc {
            schema_version: 1,
            enabled: false,
            rows: Vec::new(),
            header: Some(HeaderBuilderConfig::default()),
            footer: None,
            custom_css: String::new(),
        },
        "footer" => VisualLayoutDoc {
            schema_version: 1,
            enabled: false,
            rows: Vec::new(),
            header: None,
            footer: Some(FooterBuilderConfig::default()),
            custom_css: String::new(),
        },
        _ => VisualLayoutDoc {
            schema_version: 1,
            enabled: false,
            rows: vec![
                LayoutRow {
                    id: "row_stage_3d".to_string(),
                    label: "Hero 3D Showcase".to_string(),
                    columns: 1,
                    gap: "md".to_string(),
                    padding_y: "sm".to_string(),
                    background: "transparent".to_string(),
                    custom_bg: String::new(),
                    custom_text: String::new(),
                    radius: "lg".to_string(),
                    max_width: "container".to_string(),
                    hide_on_desktop: false,
                    hide_on_tablet: false,
                    hide_on_mobile: false,
                    items: vec![LayoutItem {
                        id: "blk_scene_hero".to_string(),
                        kind: "scene_3d".to_string(),
                        col_span: 1,
                        align: "left".to_string(),
                        data: json!({
                            "preset": "metallic_torus",
                            "primaryColor": "#D94E14",
                            "accentColor": "#F59E0B",
                            "bgColor": "#12141A",
                            "height": 420,
                            "speed": 0.55,
                            "wireframe": false,
                            "interactive": true,
                            "kicker": "FERROUSCMS · RUST + THREE.JS",
                            "title": "Xây dựng Website siêu tốc với đồ họa 3D thời gian thực",
                            "subtitle": "Kéo thả bố cục trực quan, render phía server bằng Rust SSR và tích hợp Three.js WebGL ngay trong một binary duy nhất.",
                            "ctaLabel": "Khám phá bài viết",
                            "ctaUrl": "/news"
                        }),
                    }],
                },
                LayoutRow {
                    id: "row_entries".to_string(),
                    label: "Latest Content".to_string(),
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
                    items: vec![LayoutItem {
                        id: "blk_recent".to_string(),
                        kind: "recent_entries".to_string(),
                        col_span: 1,
                        align: "left".to_string(),
                        data: json!({
                            "heading": "Nội dung mới xuất bản",
                            "limit": 6,
                            "columns": 3
                        }),
                    }],
                },
                LayoutRow {
                    id: "row_modules".to_string(),
                    label: "Active Modules".to_string(),
                    columns: 1,
                    gap: "md".to_string(),
                    padding_y: "md".to_string(),
                    background: "muted".to_string(),
                    custom_bg: String::new(),
                    custom_text: String::new(),
                    radius: "lg".to_string(),
                    max_width: "container".to_string(),
                    hide_on_desktop: false,
                    hide_on_tablet: false,
                    hide_on_mobile: false,
                    items: vec![LayoutItem {
                        id: "blk_mods".to_string(),
                        kind: "active_modules".to_string(),
                        col_span: 1,
                        align: "left".to_string(),
                        data: json!({
                            "heading": "Module đang kích hoạt"
                        }),
                    }],
                },
            ],
            header: None,
            footer: None,
            custom_css: String::new(),
        },
    }
}

// ============================================================================
// Pure Rust SSR Renderers (Strict CSP — zero inline <script>!)
// ============================================================================

pub fn render_scene_3d_html(data: &Value) -> String {
    let norm = normalize_scene_3d_data(data);
    let preset = norm
        .get("preset")
        .and_then(Value::as_str)
        .unwrap_or("metallic_torus");
    let primary = norm
        .get("primaryColor")
        .and_then(Value::as_str)
        .unwrap_or("#EA580C");
    let accent = norm
        .get("accentColor")
        .and_then(Value::as_str)
        .unwrap_or("#F59E0B");
    let bg = norm
        .get("bgColor")
        .and_then(Value::as_str)
        .unwrap_or("#111318");
    let height = norm.get("height").and_then(Value::as_u64).unwrap_or(420);
    let speed = norm.get("speed").and_then(Value::as_f64).unwrap_or(0.6);
    let wireframe = norm
        .get("wireframe")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let interactive = norm
        .get("interactive")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let kicker = norm.get("kicker").and_then(Value::as_str).unwrap_or("");
    let title = norm.get("title").and_then(Value::as_str).unwrap_or("");
    let subtitle = norm.get("subtitle").and_then(Value::as_str).unwrap_or("");
    let cta_label = norm.get("ctaLabel").and_then(Value::as_str).unwrap_or("");
    let cta_url = norm.get("ctaUrl").and_then(Value::as_str).unwrap_or("");

    let mut html = String::with_capacity(512);
    let _ = write!(
        html,
        r#"<section class="fc-scene3d-wrap" data-fc-scene3d="1" data-preset="{}" data-primary="{}" data-accent="{}" data-bg="{}" data-speed="{:.2}" data-wireframe="{}" data-interactive="{}" style="min-height:{height}px;background:{};">"#,
        escape_html(preset),
        escape_html(primary),
        escape_html(accent),
        escape_html(bg),
        speed,
        if wireframe { "1" } else { "0" },
        if interactive { "1" } else { "0" },
        escape_html(bg),
    );
    html.push_str(r#"<canvas class="fc-scene3d-canvas" aria-hidden="true"></canvas>"#);
    if !kicker.is_empty() || !title.is_empty() || !subtitle.is_empty() || !cta_label.is_empty() {
        html.push_str(r#"<div class="fc-scene3d-overlay">"#);
        if !kicker.is_empty() {
            let _ = write!(
                html,
                r#"<p class="fc-scene3d-kicker">{}</p>"#,
                escape_html(kicker)
            );
        }
        if !title.is_empty() {
            let _ = write!(
                html,
                r#"<h2 class="fc-scene3d-title">{}</h2>"#,
                escape_html(title)
            );
        }
        if !subtitle.is_empty() {
            let _ = write!(
                html,
                r#"<p class="fc-scene3d-sub">{}</p>"#,
                escape_html(subtitle)
            );
        }
        if !cta_label.is_empty() && !cta_url.is_empty() {
            let _ = write!(
                html,
                r#"<a class="fc-scene3d-cta" href="{}">{} →</a>"#,
                escape_html(&sanitize_href(cta_url)),
                escape_html(cta_label)
            );
        }
        html.push_str("</div>");
    }
    if interactive {
        html.push_str(r#"<span class="fc-scene3d-hint" aria-hidden="true">3D · Drag</span>"#);
    }
    html.push_str("</section>");
    html
}

fn render_layout_item_html(
    item: &LayoutItem,
    lang: &str,
    recent_entries: &[EntryRecord],
    modules: &[ModuleDescriptor],
) -> String {
    let mut inner = String::new();
    let d = &item.data;
    match item.kind.as_str() {
        "scene_3d" => {
            inner.push_str(&render_scene_3d_html(d));
        }
        "heading" => {
            let lvl = d
                .get("level")
                .and_then(Value::as_u64)
                .unwrap_or(2)
                .clamp(1, 4);
            let text = d.get("text").and_then(Value::as_str).unwrap_or("");
            let _ = write!(
                inner,
                "<h{lvl} class=\"fc-vb-heading\">{}</h{lvl}>",
                escape_html(text)
            );
        }
        "paragraph" => {
            let text = d.get("text").and_then(Value::as_str).unwrap_or("");
            let _ = write!(
                inner,
                "<p class=\"fc-vb-paragraph\">{}</p>",
                escape_html(text)
            );
        }
        "image" => {
            let url = sanitize_href(d.get("url").and_then(Value::as_str).unwrap_or(""));
            let alt = d.get("alt").and_then(Value::as_str).unwrap_or("");
            let caption = d.get("caption").and_then(Value::as_str).unwrap_or("");
            if url != "#" {
                let _ = write!(
                    inner,
                    r#"<figure class="fc-vb-figure"><img src="{}" alt="{}" loading="lazy" />"#,
                    escape_html(&url),
                    escape_html(alt)
                );
                if !caption.is_empty() {
                    let _ = write!(inner, "<figcaption>{}</figcaption>", escape_html(caption));
                }
                inner.push_str("</figure>");
            }
        }
        "hero" => {
            let kicker = d.get("kicker").and_then(Value::as_str).unwrap_or("");
            let headline = d.get("headline").and_then(Value::as_str).unwrap_or("");
            let subheadline = d.get("subheadline").and_then(Value::as_str).unwrap_or("");
            let cta_label = d.get("ctaLabel").and_then(Value::as_str).unwrap_or("");
            let cta_url = sanitize_href(d.get("ctaUrl").and_then(Value::as_str).unwrap_or(""));
            inner.push_str(r#"<div class="fc-vb-hero">"#);
            if !kicker.is_empty() {
                let _ = write!(
                    inner,
                    r#"<p class="fc-vb-kicker">{}</p>"#,
                    escape_html(kicker)
                );
            }
            let _ = write!(inner, "<h1>{}</h1>", escape_html(headline));
            if !subheadline.is_empty() {
                let _ = write!(
                    inner,
                    r#"<p class="fc-vb-lead">{}</p>"#,
                    escape_html(subheadline)
                );
            }
            if !cta_label.is_empty() && cta_url != "#" {
                let _ = write!(
                    inner,
                    r#"<a class="fc-vb-btn" href="{}">{} →</a>"#,
                    escape_html(&cta_url),
                    escape_html(cta_label)
                );
            }
            inner.push_str("</div>");
        }
        "cta" => {
            let title = d.get("title").and_then(Value::as_str).unwrap_or("");
            let desc = d.get("description").and_then(Value::as_str).unwrap_or("");
            let label = d.get("buttonLabel").and_then(Value::as_str).unwrap_or("");
            let url = sanitize_href(d.get("buttonUrl").and_then(Value::as_str).unwrap_or(""));
            inner.push_str(r#"<div class="fc-vb-cta">"#);
            let _ = write!(inner, "<h3>{}</h3>", escape_html(title));
            if !desc.is_empty() {
                let _ = write!(inner, "<p>{}</p>", escape_html(desc));
            }
            if !label.is_empty() && url != "#" {
                let _ = write!(
                    inner,
                    r#"<a class="fc-vb-btn" href="{}">{}</a>"#,
                    escape_html(&url),
                    escape_html(label)
                );
            }
            inner.push_str("</div>");
        }
        "stats" => {
            let heading = d.get("heading").and_then(Value::as_str).unwrap_or("");
            inner.push_str(r#"<div class="fc-vb-stats">"#);
            if !heading.is_empty() {
                let _ = write!(inner, "<h3>{}</h3>", escape_html(heading));
            }
            inner.push_str(r#"<div class="fc-vb-stats-grid">"#);
            if let Some(arr) = d.get("items").and_then(Value::as_array) {
                for stat in arr.iter().take(6) {
                    let val = stat.get("value").and_then(Value::as_str).unwrap_or("");
                    let lbl = stat.get("label").and_then(Value::as_str).unwrap_or("");
                    let _ = write!(
                        inner,
                        r#"<div class="fc-vb-stat-card"><strong>{}</strong><span>{}</span></div>"#,
                        escape_html(val),
                        escape_html(lbl)
                    );
                }
            }
            inner.push_str("</div></div>");
        }
        "services" => {
            let heading = d.get("heading").and_then(Value::as_str).unwrap_or("");
            inner.push_str(r#"<div class="fc-vb-section">"#);
            if !heading.is_empty() {
                let _ = write!(inner, "<h2>{}</h2>", escape_html(heading));
            }
            inner.push_str(r#"<div class="fc-vb-cards">"#);
            if let Some(arr) = d.get("items").and_then(Value::as_array) {
                for svc in arr.iter().take(12) {
                    let t = svc.get("title").and_then(Value::as_str).unwrap_or("");
                    let desc = svc.get("description").and_then(Value::as_str).unwrap_or("");
                    let _ = write!(
                        inner,
                        r#"<article class="fc-vb-card"><h3>{}</h3><p>{}</p></article>"#,
                        escape_html(t),
                        escape_html(desc)
                    );
                }
            }
            inner.push_str("</div></div>");
        }
        "pricing" => {
            let heading = d.get("heading").and_then(Value::as_str).unwrap_or("");
            inner.push_str(r#"<div class="fc-vb-section">"#);
            if !heading.is_empty() {
                let _ = write!(inner, "<h2>{}</h2>", escape_html(heading));
            }
            inner.push_str(r#"<div class="fc-vb-cards">"#);
            if let Some(arr) = d.get("tiers").and_then(Value::as_array) {
                for tier in arr.iter().take(6) {
                    let name = tier.get("name").and_then(Value::as_str).unwrap_or("");
                    let price = tier.get("price").and_then(Value::as_str).unwrap_or("");
                    let cta_l = tier.get("ctaLabel").and_then(Value::as_str).unwrap_or("");
                    let cta_u =
                        sanitize_href(tier.get("ctaUrl").and_then(Value::as_str).unwrap_or(""));
                    let _ = write!(
                        inner,
                        r#"<article class="fc-vb-card"><h3>{}</h3><p class="fc-vb-price">{}</p>"#,
                        escape_html(name),
                        escape_html(price)
                    );
                    if let Some(feats) = tier.get("features").and_then(Value::as_array) {
                        inner.push_str("<ul>");
                        for f in feats.iter().take(12) {
                            if let Some(ft) = f.as_str() {
                                let _ = write!(inner, "<li>{}</li>", escape_html(ft));
                            }
                        }
                        inner.push_str("</ul>");
                    }
                    if !cta_l.is_empty() && cta_u != "#" {
                        let _ = write!(
                            inner,
                            r#"<a class="fc-vb-btn" href="{}">{}</a>"#,
                            escape_html(&cta_u),
                            escape_html(cta_l)
                        );
                    }
                    inner.push_str("</article>");
                }
            }
            inner.push_str("</div></div>");
        }
        "faq" => {
            let heading = d.get("heading").and_then(Value::as_str).unwrap_or("");
            inner.push_str(r#"<div class="fc-vb-section">"#);
            if !heading.is_empty() {
                let _ = write!(inner, "<h2>{}</h2>", escape_html(heading));
            }
            inner.push_str(r#"<div class="fc-vb-faq">"#);
            if let Some(arr) = d.get("items").and_then(Value::as_array) {
                for qa in arr.iter().take(20) {
                    let q = qa.get("question").and_then(Value::as_str).unwrap_or("");
                    let a = qa.get("answer").and_then(Value::as_str).unwrap_or("");
                    let _ = write!(
                        inner,
                        r#"<details class="fc-vb-faq-item"><summary>{}</summary><p>{}</p></details>"#,
                        escape_html(q),
                        escape_html(a)
                    );
                }
            }
            inner.push_str("</div></div>");
        }
        "contact_form" => {
            let heading = d
                .get("heading")
                .and_then(Value::as_str)
                .unwrap_or("Liên hệ / Contact Us");
            let desc = d.get("description").and_then(Value::as_str).unwrap_or("");
            let submit = d
                .get("submitLabel")
                .and_then(Value::as_str)
                .unwrap_or("Send Message");
            let _ = write!(
                inner,
                r#"<div class="fc-vb-section"><h3>{}</h3>"#,
                escape_html(heading)
            );
            if !desc.is_empty() {
                let _ = write!(inner, "<p>{}</p>", escape_html(desc));
            }
            let _ = write!(
                inner,
                r#"<form class="fc-contact-form fc-vb-form" data-fc-contact="1"><input type="text" name="website" tabindex="-1" autocomplete="off" style="position:absolute;left:-9999px" aria-hidden="true" /><label>Name <input required name="name" type="text" /></label><label>Email <input required name="email" type="email" /></label><label>Phone <input name="phone" type="tel" /></label><label>Message <textarea required name="message" rows="4"></textarea></label><button type="submit" class="fc-vb-btn">{}</button><p class="fc-form-status" role="status" aria-live="polite"></p></form></div>"#,
                escape_html(submit)
            );
        }
        "quote" => {
            let text = d.get("text").and_then(Value::as_str).unwrap_or("");
            let author = d.get("author").and_then(Value::as_str).unwrap_or("");
            let _ = write!(
                inner,
                r#"<blockquote class="fc-vb-quote"><p>{}</p>"#,
                escape_html(text)
            );
            if !author.is_empty() {
                let _ = write!(inner, "<cite>— {}</cite>", escape_html(author));
            }
            inner.push_str("</blockquote>");
        }
        "code" => {
            let code = d.get("code").and_then(Value::as_str).unwrap_or("");
            let _ = write!(
                inner,
                r#"<pre class="fc-vb-code"><code>{}</code></pre>"#,
                escape_html(code)
            );
        }
        "list" => {
            let ordered = d.get("ordered").and_then(Value::as_bool).unwrap_or(false);
            let tag = if ordered { "ol" } else { "ul" };
            let _ = write!(inner, "<{tag} class=\"fc-vb-list\">");
            if let Some(arr) = d.get("items").and_then(Value::as_array) {
                for it in arr.iter().take(50) {
                    if let Some(s) = it.as_str() {
                        let _ = write!(inner, "<li>{}</li>", escape_html(s));
                    }
                }
            }
            let _ = write!(inner, "</{tag}>");
        }
        "callout" => {
            let title = d.get("title").and_then(Value::as_str).unwrap_or("");
            let text = d.get("text").and_then(Value::as_str).unwrap_or("");
            inner.push_str(r#"<aside class="fc-vb-callout">"#);
            if !title.is_empty() {
                let _ = write!(inner, "<strong>{}</strong>", escape_html(title));
            }
            let _ = write!(inner, "<p>{}</p></aside>", escape_html(text));
        }
        "spacer" => {
            let h = d
                .get("height")
                .and_then(Value::as_u64)
                .unwrap_or(32)
                .clamp(8, 240);
            let _ = write!(
                inner,
                r#"<div class="fc-vb-spacer" style="height:{h}px" aria-hidden="true"></div>"#
            );
        }
        "divider" => {
            inner.push_str(r#"<hr class="fc-vb-divider" />"#);
        }
        "recent_entries" => {
            let heading = d
                .get("heading")
                .and_then(Value::as_str)
                .unwrap_or(if lang == "en" {
                    "Latest Dispatches"
                } else {
                    "Mới xuất bản"
                });
            let limit = d
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(6)
                .clamp(1, 12) as usize;
            let _ = write!(
                inner,
                r#"<div class="fc-vb-section"><h2>{}</h2>"#,
                escape_html(heading)
            );
            if recent_entries.is_empty() {
                let msg = if lang == "en" {
                    "Publish entries in Admin to populate this section."
                } else {
                    "Xuất bản bài viết trong trang quản trị để hiển thị tại đây."
                };
                let _ = write!(inner, r#"<p class="fc-vb-empty">{}</p>"#, escape_html(msg));
            } else {
                inner.push_str(r#"<div class="fc-vb-cards">"#);
                for entry in recent_entries.iter().take(limit) {
                    let href = format!(
                        "/p/{}/{}?lang={}",
                        escape_html(&entry.content_type_slug),
                        escape_html(&entry.slug),
                        escape_html(&entry.locale)
                    );
                    let _ = write!(
                        inner,
                        r#"<article class="fc-vb-card"><span class="fc-vb-meta">{}</span><h3><a href="{}">{}</a></h3>"#,
                        escape_html(&entry.content_type_slug),
                        href,
                        escape_html(&entry.title)
                    );
                    if !entry.excerpt.is_empty() {
                        let _ = write!(inner, "<p>{}</p>", escape_html(&entry.excerpt));
                    }
                    inner.push_str("</article>");
                }
                inner.push_str("</div>");
            }
            inner.push_str("</div>");
        }
        "active_modules" => {
            let heading = d
                .get("heading")
                .and_then(Value::as_str)
                .unwrap_or(if lang == "en" {
                    "Active Modules"
                } else {
                    "Module đang bật"
                });
            let _ = write!(
                inner,
                r#"<div class="fc-vb-section"><h2>{}</h2><div class="fc-vb-cards">"#,
                escape_html(heading)
            );
            for m in modules.iter().filter(|m| m.enabled) {
                let name = if lang == "en" { &m.name_en } else { &m.name_vi };
                let desc = if lang == "en" {
                    &m.description_en
                } else {
                    &m.description_vi
                };
                let _ = write!(
                    inner,
                    r#"<article class="fc-vb-card"><span class="fc-vb-meta">{}</span><h3>{}</h3><p>{}</p></article>"#,
                    escape_html(&m.id),
                    escape_html(name),
                    escape_html(desc)
                );
            }
            inner.push_str("</div></div>");
        }
        "html" => {
            let raw = d.get("html").and_then(Value::as_str).unwrap_or("");
            let _ = write!(
                inner,
                r#"<div class="fc-vb-html">{}</div>"#,
                ammonia::clean(raw)
            );
        }
        _ => {}
    }

    let span_class = format!("fc-vb-span-{}", item.col_span.clamp(1, 4));
    let align_class = format!("fc-vb-align-{}", item.align);
    format!(r#"<div class="fc-vb-item {span_class} {align_class}">{inner}</div>"#)
}

pub fn render_visual_home_html(
    doc: &VisualLayoutDoc,
    lang: &str,
    recent_entries: &[EntryRecord],
    modules: &[ModuleDescriptor],
) -> String {
    if !doc.enabled || doc.rows.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(2048);
    out.push_str(r#"<div class="fc-vb-page">"#);
    for row in &doc.rows {
        let mut classes = vec![
            "fc-vb-row".to_string(),
            format!("fc-vb-bg-{}", row.background),
            format!("fc-vb-py-{}", row.padding_y),
            format!("fc-vb-radius-{}", row.radius),
            format!("fc-vb-mw-{}", row.max_width),
        ];
        if row.hide_on_desktop {
            classes.push("fc-vb-hide-desktop".to_string());
        }
        if row.hide_on_tablet {
            classes.push("fc-vb-hide-tablet".to_string());
        }
        if row.hide_on_mobile {
            classes.push("fc-vb-hide-mobile".to_string());
        }
        let mut style = String::new();
        if row.background == "custom" && !row.custom_bg.is_empty() {
            let _ = write!(style, "background:{};", escape_html(&row.custom_bg));
        }
        if !row.custom_text.is_empty() {
            let _ = write!(style, "color:{};", escape_html(&row.custom_text));
        }
        let style_attr = if style.is_empty() {
            String::new()
        } else {
            format!(r#" style="{style}""#)
        };
        let _ = write!(
            out,
            r#"<section class="{}"{}><div class="fc-vb-grid fc-vb-cols-{} fc-vb-gap-{}">"#,
            classes.join(" "),
            style_attr,
            row.columns.clamp(1, 4),
            escape_html(&row.gap)
        );
        for item in &row.items {
            out.push_str(&render_layout_item_html(
                item,
                lang,
                recent_entries,
                modules,
            ));
        }
        out.push_str("</div></section>");
    }
    out.push_str("</div>");
    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_visual_header_html(
    doc: &VisualLayoutDoc,
    site_title: &str,
    site_tagline: &str,
    lang: &str,
    header_menu: &[MenuItemNode],
    lbl_dark_mode: &str,
    lbl_admin: &str,
) -> String {
    if !doc.enabled {
        return String::new();
    }
    let cfg = doc.header.clone().unwrap_or_default();

    let render_widget = |w: &str| -> String {
        match w {
            "brand" => {
                let mut s = format!(
                    r#"<a class="fc-vb-brand" href="/?lang={}">{}</a>"#,
                    escape_html(lang),
                    escape_html(site_title)
                );
                if cfg.show_tagline && !site_tagline.is_empty() {
                    let _ = write!(
                        s,
                        r#"<span class="fc-vb-tagline">{}</span>"#,
                        escape_html(site_tagline)
                    );
                }
                s
            }
            "tagline" => {
                if site_tagline.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<span class="fc-vb-tagline">{}</span>"#,
                        escape_html(site_tagline)
                    )
                }
            }
            "nav" => {
                let home_lbl = if lang == "en" { "Home" } else { "Trang chủ" };
                let mut nav = format!(
                    r#"<nav class="fc-vb-nav" aria-label="Primary"><a class="fc-vb-nav-link" href="/?lang={}">{}</a>"#,
                    escape_html(lang),
                    escape_html(home_lbl)
                );
                for item in header_menu {
                    let href = sanitize_href(&item.url);
                    let target_attr = if item.open_in_new_tab {
                        r#" target="_blank" rel="noopener noreferrer""#
                    } else {
                        ""
                    };
                    let _ = write!(
                        nav,
                        r#"<a class="fc-vb-nav-link" href="{}"{}>{}</a>"#,
                        escape_html(&href),
                        target_attr,
                        escape_html(&item.label)
                    );
                }
                nav.push_str("</nav>");
                nav
            }
            "lang" if cfg.show_lang_switch => {
                let vi_cur = if lang == "vi" {
                    r#" aria-current="page""#
                } else {
                    ""
                };
                let en_cur = if lang == "en" {
                    r#" aria-current="page""#
                } else {
                    ""
                };
                format!(
                    r#"<span class="fc-vb-lang"><a href="/?lang=vi"{vi_cur}>VI</a><span>·</span><a href="/?lang=en"{en_cur}>EN</a></span>"#
                )
            }
            "theme_toggle" if cfg.show_theme_toggle => {
                format!(
                    r#"<button type="button" id="fc-theme-toggle" class="fc-vb-ghost-btn">{}</button>"#,
                    escape_html(lbl_dark_mode)
                )
            }
            "cta" => {
                if !cfg.cta_label.is_empty() && !cfg.cta_url.is_empty() {
                    format!(
                        r#"<a class="fc-vb-btn fc-vb-btn-sm" href="{}">{}</a>"#,
                        escape_html(&sanitize_href(&cfg.cta_url)),
                        escape_html(&cfg.cta_label)
                    )
                } else {
                    String::new()
                }
            }
            "admin" => {
                format!(
                    r#"<a class="fc-vb-admin-link" href="/admin">{}</a>"#,
                    escape_html(lbl_admin)
                )
            }
            _ => String::new(),
        }
    };

    let sticky_cls = if cfg.sticky {
        " fc-vb-header-sticky"
    } else {
        ""
    };
    let mut left_html = String::new();
    for w in &cfg.left_widgets {
        left_html.push_str(&render_widget(w));
    }
    let mut center_html = String::new();
    for w in &cfg.center_widgets {
        center_html.push_str(&render_widget(w));
    }
    let mut right_html = String::new();
    for w in &cfg.right_widgets {
        right_html.push_str(&render_widget(w));
    }
    // Guarantee WCAG `<nav>` landmark exists even if user cleared `nav` from slots
    let has_nav = cfg.left_widgets.iter().any(|w| w == "nav")
        || cfg.center_widgets.iter().any(|w| w == "nav")
        || cfg.right_widgets.iter().any(|w| w == "nav");
    if !has_nav {
        center_html.push_str(&render_widget("nav"));
    }

    format!(
        r#"<header class="fc-vb-header{sticky_cls}"><div class="fc-vb-header-inner"><div class="fc-vb-slot fc-vb-slot-left">{left_html}</div><div class="fc-vb-slot fc-vb-slot-center">{center_html}</div><div class="fc-vb-slot fc-vb-slot-right">{right_html}</div></div></header>"#
    )
}

pub fn render_visual_footer_html(
    doc: &VisualLayoutDoc,
    site_title: &str,
    footer_menu: &[MenuItemNode],
    lbl_powered_by: &str,
) -> String {
    if !doc.enabled {
        return String::new();
    }
    let cfg = doc.footer.clone().unwrap_or_default();
    let copy = if cfg.copyright.trim().is_empty() {
        lbl_powered_by.to_string()
    } else {
        cfg.copyright.clone()
    };

    let mut cols_html = String::new();
    if cfg.layout_style == "columns" && !cfg.columns.is_empty() {
        let _ = write!(
            cols_html,
            r#"<div class="fc-vb-footer-cols fc-vb-cols-{}">"#,
            cfg.columns.len().clamp(1, 4)
        );
        for col in &cfg.columns {
            let _ = write!(
                cols_html,
                r#"<div class="fc-vb-footer-col"><h4>{}</h4>"#,
                escape_html(&col.title)
            );
            if !col.text.is_empty() {
                let _ = write!(cols_html, "<p>{}</p>", escape_html(&col.text));
            }
            if !col.links.is_empty() {
                cols_html.push_str("<ul>");
                for l in &col.links {
                    let _ = write!(
                        cols_html,
                        r#"<li><a href="{}">{}</a></li>"#,
                        escape_html(&sanitize_href(&l.url)),
                        escape_html(&l.label)
                    );
                }
                cols_html.push_str("</ul>");
            }
            cols_html.push_str("</div>");
        }
        cols_html.push_str("</div>");
    }

    let mut bottom_links = String::new();
    for item in footer_menu {
        let href = sanitize_href(&item.url);
        let _ = write!(
            bottom_links,
            r#"<a href="{}">{}</a>"#,
            escape_html(&href),
            escape_html(&item.label)
        );
    }
    if cfg.show_api_links {
        bottom_links
            .push_str(r#"<a href="/api/v1/docs">OpenAPI</a><a href="/healthz">healthz</a>"#);
    }

    format!(
        r#"<footer class="fc-vb-footer fc-vb-footer-{}"><div class="fc-vb-footer-inner">{cols_html}<div class="fc-vb-footer-bottom"><div><strong>{}</strong> · <span>{}</span></div><div class="fc-vb-footer-links">{bottom_links}</div></div></div></footer>"#,
        escape_html(&cfg.layout_style),
        escape_html(site_title),
        escape_html(&copy)
    )
}

/// Shared stylesheet served at `/static/visual-builder.css` powering Visual Builder grids,
/// custom headers/footers, and Three.js `scene_3d` blocks across all themes.
pub const VISUAL_BUILDER_CSS: &str = r#"
/* FerrousCMS Visual Drag-and-Drop Builder & Three.js Scene Styles */
.fc-vb-page { display: flex; flex-direction: column; gap: 1.5rem; }
.fc-vb-row { width: 100%; box-sizing: border-box; }
.fc-vb-mw-narrow { max-width: 780px; margin-inline: auto; }
.fc-vb-mw-container { max-width: 100%; }
.fc-vb-mw-wide { max-width: 1280px; margin-inline: auto; }
.fc-vb-mw-full { width: 100%; }
.fc-vb-py-none { padding-block: 0; }
.fc-vb-py-sm { padding-block: 1rem; padding-inline: 1rem; }
.fc-vb-py-md { padding-block: 2rem; padding-inline: 1.5rem; }
.fc-vb-py-lg { padding-block: 3.25rem; padding-inline: 2rem; }
.fc-vb-py-xl { padding-block: 4.5rem; padding-inline: 2.25rem; }
.fc-vb-radius-none { border-radius: 0; }
.fc-vb-radius-sm { border-radius: 0.5rem; }
.fc-vb-radius-md { border-radius: 0.875rem; }
.fc-vb-radius-lg { border-radius: 1.375rem; }
.fc-vb-bg-transparent { background: transparent; }
.fc-vb-bg-surface { background: var(--fc-surface, #ffffff); border: 1px solid var(--fc-border, rgba(15,23,42,0.1)); }
.fc-vb-bg-muted { background: var(--fc-surface-alt, rgba(15,23,42,0.035)); border: 1px solid var(--fc-border, rgba(15,23,42,0.08)); }
.fc-vb-bg-dark { background: #111318; color: #f3f1ed; }
.fc-vb-bg-dark a { color: #fb923c; }
.fc-vb-bg-accent { background: var(--fc-accent, #d94e14); color: #ffffff; }
.fc-vb-bg-accent a.fc-vb-btn { background: #111318; color: #ffffff; }
.fc-vb-grid { display: grid; align-items: start; }
.fc-vb-cols-1 { grid-template-columns: minmax(0, 1fr); }
.fc-vb-cols-2 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
.fc-vb-cols-3 { grid-template-columns: repeat(3, minmax(0, 1fr)); }
.fc-vb-cols-4 { grid-template-columns: repeat(4, minmax(0, 1fr)); }
.fc-vb-gap-none { gap: 0; }
.fc-vb-gap-sm { gap: 0.75rem; }
.fc-vb-gap-md { gap: 1.5rem; }
.fc-vb-gap-lg { gap: 2.25rem; }
.fc-vb-span-1 { grid-column: span 1; }
.fc-vb-span-2 { grid-column: span 2; }
.fc-vb-span-3 { grid-column: span 3; }
.fc-vb-span-4 { grid-column: span 4; }
.fc-vb-align-left { text-align: left; }
.fc-vb-align-center { text-align: center; }
.fc-vb-align-right { text-align: right; }
.fc-vb-kicker { font-size: 0.75rem; font-weight: 700; letter-spacing: 0.12em; text-transform: uppercase; color: var(--fc-accent, #d94e14); margin: 0 0 0.5rem; }
.fc-vb-hero h1 { font-size: clamp(2rem, 4vw, 3.25rem); line-height: 1.08; letter-spacing: -0.025em; margin: 0 0 0.75rem; }
.fc-vb-lead { font-size: 1.0625rem; opacity: 0.82; max-width: 62ch; margin: 0 0 1.25rem; line-height: 1.6; }
.fc-vb-align-center .fc-vb-lead { margin-inline: auto; }
.fc-vb-btn { display: inline-flex; align-items: center; gap: 0.45rem; padding: 0.65rem 1.2rem; border-radius: 0.6rem; background: var(--fc-accent, #d94e14); color: #ffffff; text-decoration: none; font-weight: 600; font-size: 0.875rem; border: 0; cursor: pointer; transition: opacity 0.15s ease; }
.fc-vb-btn:hover { opacity: 0.9; }
.fc-vb-btn-sm { padding: 0.42rem 0.85rem; font-size: 0.8rem; }
.fc-vb-cta { padding: 1.75rem; border-radius: 1rem; border: 1px solid var(--fc-border, rgba(15,23,42,0.12)); background: var(--fc-surface, rgba(255,255,255,0.6)); }
.fc-vb-cta h3 { margin: 0 0 0.5rem; font-size: 1.35rem; }
.fc-vb-section h2 { font-size: 1.5rem; letter-spacing: -0.015em; margin: 0 0 1rem; }
.fc-vb-cards { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 1.125rem; }
.fc-vb-card { padding: 1.25rem; border-radius: 0.875rem; border: 1px solid var(--fc-border, rgba(15,23,42,0.1)); background: var(--fc-surface, rgba(255,255,255,0.72)); display: flex; flex-direction: column; gap: 0.45rem; }
.fc-vb-bg-dark .fc-vb-card { background: rgba(255,255,255,0.04); border-color: rgba(255,255,255,0.12); }
.fc-vb-card h3 { margin: 0; font-size: 1.05rem; line-height: 1.3; }
.fc-vb-card h3 a { color: inherit; text-decoration: none; }
.fc-vb-card h3 a:hover { color: var(--fc-accent, #d94e14); }
.fc-vb-card p { margin: 0; font-size: 0.9rem; opacity: 0.78; line-height: 1.55; }
.fc-vb-meta { font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.08em; opacity: 0.65; font-family: ui-monospace, SFMono-Regular, monospace; }
.fc-vb-price { font-size: 1.45rem; font-weight: 700; color: var(--fc-accent, #d94e14); margin: 0.25rem 0; }
.fc-vb-stats-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 1rem; }
.fc-vb-stat-card { padding: 1.1rem 1.25rem; border-radius: 0.85rem; border: 1px solid var(--fc-border, rgba(15,23,42,0.1)); display: flex; flex-direction: column; gap: 0.25rem; }
.fc-vb-stat-card strong { font-size: 1.75rem; font-family: ui-monospace, SFMono-Regular, monospace; color: var(--fc-accent, #d94e14); }
.fc-vb-stat-card span { font-size: 0.8rem; opacity: 0.75; }
.fc-vb-figure { margin: 0; }
.fc-vb-figure img { width: 100%; height: auto; border-radius: 0.75rem; display: block; }
.fc-vb-figure figcaption { font-size: 0.82rem; opacity: 0.7; margin-top: 0.45rem; }
.fc-vb-quote { margin: 0; padding: 1rem 1.25rem; border-left: 3px solid var(--fc-accent, #d94e14); background: rgba(15,23,42,0.03); border-radius: 0 0.5rem 0.5rem 0; }
.fc-vb-code { margin: 0; padding: 1rem; border-radius: 0.75rem; background: #111318; color: #f3f1ed; overflow-x: auto; font-size: 0.85rem; }
.fc-vb-callout { padding: 1rem 1.25rem; border-radius: 0.75rem; border: 1px solid var(--fc-accent, #d94e14); background: rgba(217,78,20,0.06); }
.fc-vb-divider { border: 0; border-top: 1px solid var(--fc-border, rgba(15,23,42,0.12)); margin: 0.75rem 0; }
.fc-vb-faq { display: flex; flex-direction: column; gap: 0.6rem; }
.fc-vb-faq-item { border: 1px solid var(--fc-border, rgba(15,23,42,0.12)); border-radius: 0.7rem; padding: 0.8rem 1rem; }
.fc-vb-faq-item summary { font-weight: 600; cursor: pointer; }
.fc-vb-form { display: grid; gap: 0.75rem; max-width: 560px; }
.fc-vb-form label { display: flex; flex-direction: column; gap: 0.3rem; font-size: 0.85rem; font-weight: 500; }
.fc-vb-form input, .fc-vb-form textarea { padding: 0.55rem 0.75rem; border-radius: 0.5rem; border: 1px solid var(--fc-border, rgba(15,23,42,0.2)); background: transparent; color: inherit; font: inherit; }

/* Custom Visual Header & Footer */
.fc-vb-header { border-bottom: 1px solid var(--fc-border, rgba(15,23,42,0.1)); background: var(--fc-surface, rgba(255,255,255,0.92)); backdrop-filter: blur(10px); z-index: 40; }
.fc-vb-header-sticky { position: sticky; top: 0; }
.fc-vb-header-inner { max-width: 1200px; margin: 0 auto; padding: 0.85rem 1.25rem; display: flex; align-items: center; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
.fc-vb-slot { display: flex; align-items: center; gap: 0.85rem; flex-wrap: wrap; }
.fc-vb-brand { font-weight: 800; font-size: 1.05rem; letter-spacing: -0.02em; text-decoration: none; color: inherit; }
.fc-vb-tagline { font-size: 0.8rem; opacity: 0.65; }
.fc-vb-nav { display: flex; align-items: center; gap: 1.1rem; flex-wrap: wrap; }
.fc-vb-nav-link { text-decoration: none; color: inherit; font-size: 0.875rem; font-weight: 500; opacity: 0.84; }
.fc-vb-nav-link:hover { color: var(--fc-accent, #d94e14); opacity: 1; }
.fc-vb-lang { display: inline-flex; gap: 0.35rem; font-size: 0.75rem; font-weight: 700; }
.fc-vb-lang a { text-decoration: none; color: inherit; opacity: 0.65; }
.fc-vb-lang a[aria-current="page"] { color: var(--fc-accent, #d94e14); opacity: 1; }
.fc-vb-ghost-btn { border: 1px solid var(--fc-border, rgba(15,23,42,0.18)); background: transparent; color: inherit; padding: 0.35rem 0.7rem; border-radius: 0.5rem; font-size: 0.78rem; cursor: pointer; }
.fc-vb-admin-link { font-size: 0.8rem; font-weight: 600; text-decoration: none; color: var(--fc-accent, #d94e14); }
.fc-vb-footer { border-top: 1px solid var(--fc-border, rgba(15,23,42,0.1)); margin-top: 3rem; padding: 2.5rem 1.25rem; }
.fc-vb-footer-inner { max-width: 1200px; margin: 0 auto; display: flex; flex-direction: column; gap: 1.75rem; }
.fc-vb-footer-cols { display: grid; gap: 1.5rem; }
.fc-vb-footer-col h4 { margin: 0 0 0.6rem; font-size: 0.85rem; text-transform: uppercase; letter-spacing: 0.08em; opacity: 0.7; }
.fc-vb-footer-col p { margin: 0; font-size: 0.875rem; opacity: 0.78; line-height: 1.55; }
.fc-vb-footer-col ul { list-style: none; padding: 0; margin: 0; display: flex; flex-direction: column; gap: 0.4rem; }
.fc-vb-footer-col a { text-decoration: none; color: inherit; font-size: 0.875rem; opacity: 0.82; }
.fc-vb-footer-col a:hover { color: var(--fc-accent, #d94e14); }
.fc-vb-footer-bottom { display: flex; align-items: center; justify-content: space-between; gap: 1rem; flex-wrap: wrap; font-size: 0.82rem; opacity: 0.75; border-top: 1px solid var(--fc-border, rgba(15,23,42,0.08)); padding-top: 1.25rem; }
.fc-vb-footer-links { display: flex; gap: 1rem; flex-wrap: wrap; }
.fc-vb-footer-links a { color: inherit; text-decoration: none; }
.fc-vb-footer-centered .fc-vb-footer-bottom { flex-direction: column; text-align: center; }

/* Three.js Interactive 3D Scene Stage */
.fc-scene3d-wrap { position: relative; width: 100%; border-radius: 1.125rem; overflow: hidden; display: flex; align-items: flex-end; border: 1px solid rgba(255,255,255,0.1); color: #f5f3ef; isolation: isolate; }
.fc-scene3d-canvas { position: absolute; inset: 0; width: 100%; height: 100%; display: block; z-index: 0; touch-action: pan-y; }
.fc-scene3d-overlay { position: relative; z-index: 2; padding: clamp(1.25rem, 3vw, 2.5rem); max-width: 660px; background: linear-gradient(180deg, rgba(13,15,18,0) 0%, rgba(13,15,18,0.72) 55%, rgba(13,15,18,0.88) 100%); width: 100%; pointer-events: none; }
.fc-scene3d-overlay a, .fc-scene3d-overlay button { pointer-events: auto; }
.fc-scene3d-kicker { margin: 0 0 0.45rem; font-size: 0.72rem; font-weight: 700; letter-spacing: 0.14em; text-transform: uppercase; color: #fb923c; font-family: ui-monospace, SFMono-Regular, monospace; }
.fc-scene3d-title { margin: 0 0 0.5rem; font-size: clamp(1.5rem, 3.2vw, 2.5rem); line-height: 1.1; letter-spacing: -0.02em; color: #f8f6f2; }
.fc-scene3d-sub { margin: 0 0 1.1rem; font-size: 0.96rem; line-height: 1.55; color: rgba(248,246,242,0.82); max-width: 54ch; }
.fc-scene3d-cta { display: inline-flex; align-items: center; gap: 0.4rem; padding: 0.62rem 1.15rem; border-radius: 0.6rem; background: #ea580c; color: #ffffff; text-decoration: none; font-size: 0.875rem; font-weight: 600; }
.fc-scene3d-cta:hover { background: #c2410c; }
.fc-scene3d-hint { position: absolute; top: 0.85rem; right: 0.95rem; z-index: 3; font-size: 0.68rem; font-family: ui-monospace, SFMono-Regular, monospace; letter-spacing: 0.08em; text-transform: uppercase; padding: 0.25rem 0.55rem; border-radius: 999px; background: rgba(13,15,18,0.62); border: 1px solid rgba(255,255,255,0.16); color: rgba(248,246,242,0.8); pointer-events: none; }

@media (min-width: 1025px) {
  .fc-vb-hide-desktop { display: none !important; }
}
@media (max-width: 1024px) and (min-width: 641px) {
  .fc-vb-hide-tablet { display: none !important; }
  .fc-vb-cols-3, .fc-vb-cols-4 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .fc-vb-span-3, .fc-vb-span-4 { grid-column: span 2; }
}
@media (max-width: 640px) {
  .fc-vb-hide-mobile { display: none !important; }
  .fc-vb-cols-2, .fc-vb-cols-3, .fc-vb-cols-4 { grid-template-columns: minmax(0, 1fr); }
  .fc-vb-span-2, .fc-vb-span-3, .fc-vb-span-4 { grid-column: span 1; }
}
"#;
