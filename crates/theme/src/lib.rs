use minijinja::{AutoEscape, Environment, Value};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::{Cursor, Read as _};
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

/// Default instruction budget per template render to prevent infinite loops or DoS in untrusted themes.
pub const DEFAULT_TEMPLATE_FUEL: u64 = 80_000;

/// Built-in handcrafted themes embedded directly inside the single production binary.
pub const BUILTIN_THEME_SLUGS: &[&str] = &[
    "ferrous-press",
    "ferrous-atelier",
    "ferrous-foundry",
    "ferrous-folio",
];

pub const MAX_THEME_ZIP_BYTES: usize = 10 * 1024 * 1024; // 10 MiB compressed
pub const MAX_THEME_UNCOMPRESSED_BYTES: u64 = 25 * 1024 * 1024; // 25 MiB uncompressed
pub const MAX_THEME_ZIP_ENTRIES: usize = 200;
const MAX_INHERITANCE_DEPTH: usize = 3;

const ALLOWED_ZIP_EXTENSIONS: &[&str] = &[
    "toml", "html", "htm", "css", "js", "json", "svg", "png", "jpg", "jpeg", "webp", "avif",
    "woff2", "md", "txt",
];

const ALLOWED_ASSET_EXTENSIONS: &[&str] = &[
    "css", "js", "svg", "png", "jpg", "jpeg", "webp", "avif", "woff2",
];

#[derive(RustEmbed)]
#[folder = "../../themes"]
struct BuiltinThemes;

#[derive(Debug, Error)]
pub enum ThemeError {
    #[error("invalid theme manifest: {0}")]
    InvalidManifest(String),
    #[error("theme not found: {0}")]
    NotFound(String),
    #[error("theme validation error: {0}")]
    Validation(String),
    #[error("theme security policy rejected operation: {0}")]
    Security(String),
    #[error("template render error: {0}")]
    Render(String),
    #[error("theme storage I/O error: {0}")]
    Io(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSupports {
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default)]
    pub modules: Vec<String>,
}

const fn default_true() -> bool {
    true
}

impl Default for ThemeSupports {
    fn default() -> Self {
        Self {
            dark_mode: true,
            modules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CustomizerFieldType {
    Color,
    Select,
    Range,
    Text,
    Boolean,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomizerField {
    pub key: String,
    #[serde(default)]
    pub label_vi: String,
    #[serde(default)]
    pub label_en: String,
    pub field_type: CustomizerFieldType,
    #[serde(default)]
    pub default: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub min: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
    #[serde(default)]
    pub css_var: Option<String>,
    #[serde(default)]
    pub css_unit: Option<String>,
    #[serde(default = "default_section")]
    pub section: String,
}

fn default_section() -> String {
    "general".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeManifest {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub category: String,
    #[serde(default)]
    pub parent: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub description_vi: String,
    #[serde(default)]
    pub description_en: String,
    #[serde(default)]
    pub preview_palette: Vec<String>,
    #[serde(default)]
    pub supports: ThemeSupports,
    #[serde(default)]
    pub customizer: Vec<CustomizerField>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSummary {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub parent: String,
    pub author: String,
    pub license: String,
    pub description_vi: String,
    pub description_en: String,
    pub preview_palette: Vec<String>,
    pub supports: ThemeSupports,
    pub is_builtin: bool,
    pub inheritance_chain: Vec<String>,
    pub customizer: Vec<CustomizerFieldDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomizerFieldDto {
    pub key: String,
    pub label_vi: String,
    pub label_en: String,
    pub field_type: CustomizerFieldType,
    pub default: String,
    pub options: Vec<String>,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub css_var: Option<String>,
    pub css_unit: Option<String>,
    pub section: String,
}

impl From<&CustomizerField> for CustomizerFieldDto {
    fn from(f: &CustomizerField) -> Self {
        Self {
            key: f.key.clone(),
            label_vi: f.label_vi.clone(),
            label_en: f.label_en.clone(),
            field_type: f.field_type.clone(),
            default: f.default.clone(),
            options: f.options.clone(),
            min: f.min,
            max: f.max,
            css_var: f.css_var.clone(),
            css_unit: f.css_unit.clone(),
            section: f.section.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedTheme {
    pub manifest: ThemeManifest,
    pub is_builtin: bool,
    pub inheritance_chain: Vec<String>,
    pub effective_customizer: Vec<CustomizerField>,
    /// Template map (`"base.html"`, `"home.html"`, `"partials/blocks.html"`, ...) merged parent -> child.
    pub templates: BTreeMap<String, String>,
}

impl LoadedTheme {
    pub fn to_summary(&self) -> ThemeSummary {
        ThemeSummary {
            slug: self.manifest.slug.clone(),
            name: self.manifest.name.clone(),
            version: self.manifest.version.clone(),
            category: self.manifest.category.clone(),
            parent: self.manifest.parent.clone(),
            author: self.manifest.author.clone(),
            license: self.manifest.license.clone(),
            description_vi: self.manifest.description_vi.clone(),
            description_en: self.manifest.description_en.clone(),
            preview_palette: self.manifest.preview_palette.clone(),
            supports: self.manifest.supports.clone(),
            is_builtin: self.is_builtin,
            inheritance_chain: self.inheritance_chain.clone(),
            customizer: self
                .effective_customizer
                .iter()
                .map(CustomizerFieldDto::from)
                .collect(),
        }
    }
}

pub fn validate_theme_slug(slug: &str) -> Result<String, ThemeError> {
    let s = slug.trim().to_ascii_lowercase();
    if s.is_empty()
        || s.len() > 64
        || s.starts_with('-')
        || s.ends_with('-')
        || !s
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(ThemeError::InvalidManifest(
            "theme slug must be 1..=64 chars of [a-z0-9_-]".to_string(),
        ));
    }
    Ok(s)
}

pub fn is_builtin_theme(slug: &str) -> bool {
    BUILTIN_THEME_SLUGS.contains(&slug)
}

/// Sanitizes untrusted rich-text HTML using ammonia's strict allowlist before marking safe in templates.
pub fn sanitize_rich_html(raw: &str) -> String {
    ammonia::clean(raw)
}

/// Creates a sandboxed MiniJinja environment with strict HTML auto-escaping, bounded recursion/fuel,
/// and allowlisted safe filters only.
pub fn build_sandboxed_env<'a>() -> Environment<'a> {
    let mut env = Environment::new();
    env.set_auto_escape_callback(|name| {
        if name.ends_with(".html") || name.ends_with(".htm") || name.ends_with(".xml") {
            AutoEscape::Html
        } else {
            AutoEscape::None
        }
    });
    env.set_fuel(Some(DEFAULT_TEMPLATE_FUEL));
    env.set_recursion_limit(32);
    env.add_filter("sanitize_html", |raw: String| -> Value {
        Value::from_safe_string(sanitize_rich_html(&raw))
    });
    env
}

/// Parses and validates a `theme.toml` manifest (including customizer field definitions).
pub fn parse_theme_manifest(raw_toml: &str) -> Result<ThemeManifest, ThemeError> {
    let mut manifest: ThemeManifest =
        toml::from_str(raw_toml).map_err(|e| ThemeError::InvalidManifest(e.to_string()))?;
    manifest.slug = validate_theme_slug(&manifest.slug)?;
    if manifest.name.trim().is_empty() || manifest.name.len() > 80 {
        return Err(ThemeError::InvalidManifest(
            "theme name must be 1..=80 characters".to_string(),
        ));
    }
    if manifest.version.trim().is_empty() || manifest.version.len() > 32 {
        return Err(ThemeError::InvalidManifest(
            "theme version must be 1..=32 characters".to_string(),
        ));
    }
    if !manifest.parent.trim().is_empty() {
        manifest.parent = validate_theme_slug(&manifest.parent)?;
        if manifest.parent == manifest.slug {
            return Err(ThemeError::InvalidManifest(
                "theme cannot declare itself as its own parent".to_string(),
            ));
        }
    }
    for field in &manifest.customizer {
        if field.key.trim().is_empty()
            || field.key.len() > 48
            || !field
                .key
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            return Err(ThemeError::InvalidManifest(format!(
                "invalid customizer key '{}'; use [a-z0-9_]",
                field.key
            )));
        }
        if let Some(ref var) = field.css_var {
            if !var.starts_with("--")
                || var.len() > 48
                || !var
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            {
                return Err(ThemeError::InvalidManifest(format!(
                    "invalid css_var '{var}'; must start with -- and contain [a-z0-9-]"
                )));
            }
        }
        validate_single_customizer_value(field, &field.default)?;
    }
    Ok(manifest)
}

pub fn themes_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("themes")
}

fn read_single_theme_manifest(
    data_dir: &Path,
    slug: &str,
) -> Result<(ThemeManifest, bool), ThemeError> {
    let clean = validate_theme_slug(slug)?;
    if is_builtin_theme(&clean) {
        let key = format!("{clean}/theme.toml");
        let file = BuiltinThemes::get(&key)
            .ok_or_else(|| ThemeError::NotFound(format!("built-in theme '{clean}' missing")))?;
        let raw = std::str::from_utf8(file.data.as_ref())
            .map_err(|_| ThemeError::InvalidManifest("theme.toml is not UTF-8".to_string()))?;
        return Ok((parse_theme_manifest(raw)?, true));
    }
    let dir = themes_dir(data_dir).join(&clean);
    let toml_path = dir.join("theme.toml");
    if !toml_path.is_file() {
        return Err(ThemeError::NotFound(format!("theme '{clean}' not found")));
    }
    let raw = std::fs::read_to_string(&toml_path)
        .map_err(|e| ThemeError::Io(format!("read theme.toml: {e}")))?;
    let manifest = parse_theme_manifest(&raw)?;
    if manifest.slug != clean {
        return Err(ThemeError::InvalidManifest(format!(
            "theme folder '{clean}' does not match manifest slug '{}'",
            manifest.slug
        )));
    }
    Ok((manifest, false))
}

fn collect_single_theme_templates(
    data_dir: &Path,
    slug: &str,
    is_builtin: bool,
    out: &mut BTreeMap<String, String>,
) -> Result<(), ThemeError> {
    if is_builtin {
        let prefix = format!("{slug}/templates/");
        for asset_path in BuiltinThemes::iter() {
            if let Some(rel) = asset_path.strip_prefix(&prefix) {
                if let Some(file) = BuiltinThemes::get(asset_path.as_ref()) {
                    if let Ok(src) = std::str::from_utf8(file.data.as_ref()) {
                        out.insert(rel.to_string(), src.to_string());
                    }
                }
            }
        }
        return Ok(());
    }
    let tpl_root = themes_dir(data_dir).join(slug).join("templates");
    if tpl_root.is_dir() {
        collect_disk_templates(&tpl_root, &tpl_root, out)?;
    }
    Ok(())
}

fn collect_disk_templates(
    base: &Path,
    cur: &Path,
    out: &mut BTreeMap<String, String>,
) -> Result<(), ThemeError> {
    let entries =
        std::fs::read_dir(cur).map_err(|e| ThemeError::Io(format!("read templates dir: {e}")))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| ThemeError::Io(e.to_string()))?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path).map_err(|e| ThemeError::Io(e.to_string()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_disk_templates(base, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(base)
                .map_err(|_| ThemeError::Io("strip_prefix failed".to_string()))?;
            let key = rel.to_string_lossy().replace('\\', "/");
            if key.ends_with(".html") || key.ends_with(".htm") || key.ends_with(".xml") {
                let src = std::fs::read_to_string(&path)
                    .map_err(|e| ThemeError::Io(format!("read template '{key}': {e}")))?;
                out.insert(key, src);
            }
        }
    }
    Ok(())
}

/// Loads a theme along with its full parent inheritance chain (child overrides parent).
pub fn load_theme(data_dir: &Path, slug: &str) -> Result<LoadedTheme, ThemeError> {
    let mut chain: Vec<(ThemeManifest, bool)> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut current_slug = validate_theme_slug(slug)?;

    loop {
        if chain.len() >= MAX_INHERITANCE_DEPTH {
            return Err(ThemeError::InvalidManifest(
                "theme inheritance depth exceeds maximum of 3".to_string(),
            ));
        }
        if !visited.insert(current_slug.clone()) {
            return Err(ThemeError::InvalidManifest(
                "cyclic parent theme inheritance detected".to_string(),
            ));
        }
        let (manifest, is_builtin) = read_single_theme_manifest(data_dir, &current_slug)?;
        let next_parent = manifest.parent.clone();
        chain.push((manifest, is_builtin));
        if next_parent.is_empty() {
            break;
        }
        current_slug = next_parent;
    }

    let inheritance_chain: Vec<String> = chain.iter().map(|(m, _)| m.slug.clone()).collect();
    let mut templates = BTreeMap::new();
    let mut merged_fields: Vec<CustomizerField> = Vec::new();

    // Apply ancestor -> child so child templates & customizer fields cleanly override parents.
    for (manifest, is_builtin) in chain.iter().rev() {
        collect_single_theme_templates(data_dir, &manifest.slug, *is_builtin, &mut templates)?;
        for f in &manifest.customizer {
            if let Some(pos) = merged_fields.iter().position(|x| x.key == f.key) {
                if let Some(slot) = merged_fields.get_mut(pos) {
                    *slot = f.clone();
                }
            } else {
                merged_fields.push(f.clone());
            }
        }
    }

    let (leaf_manifest, leaf_builtin) = chain
        .into_iter()
        .next()
        .ok_or_else(|| ThemeError::NotFound(slug.to_string()))?;

    Ok(LoadedTheme {
        manifest: leaf_manifest,
        is_builtin: leaf_builtin,
        inheritance_chain,
        effective_customizer: merged_fields,
        templates,
    })
}

/// Lists all built-in themes plus any valid user-installed themes under `<data_dir>/themes/`.
pub fn list_themes(data_dir: &Path) -> Vec<ThemeSummary> {
    let mut slugs: Vec<String> = BUILTIN_THEME_SLUGS
        .iter()
        .map(|s| (*s).to_string())
        .collect();

    let custom_root = themes_dir(data_dir);
    if let Ok(rd) = std::fs::read_dir(&custom_root) {
        let mut custom_slugs = Vec::new();
        for entry in rd.flatten() {
            let path = entry.path();
            if let Ok(meta) = std::fs::symlink_metadata(&path) {
                if meta.is_dir() && !meta.file_type().is_symlink() {
                    if let Some(name) = entry.file_name().to_str() {
                        if !is_builtin_theme(name) && validate_theme_slug(name).is_ok() {
                            custom_slugs.push(name.to_string());
                        }
                    }
                }
            }
        }
        custom_slugs.sort();
        slugs.extend(custom_slugs);
    }

    let mut summaries = Vec::new();
    for slug in slugs {
        if let Ok(loaded) = load_theme(data_dir, &slug) {
            summaries.push(loaded.to_summary());
        }
    }
    summaries
}

/// Resolves a theme asset (checking the child theme first, then parent themes) with strict
/// path-traversal, symlink, and extension allowlist protection.
pub fn resolve_theme_asset(
    data_dir: &Path,
    slug: &str,
    rel_asset_path: &str,
) -> Result<(Vec<u8>, String), ThemeError> {
    let clean_rel = validate_safe_rel_asset(rel_asset_path)?;
    let loaded = load_theme(data_dir, slug)?;

    for candidate_slug in &loaded.inheritance_chain {
        if is_builtin_theme(candidate_slug) {
            let embed_key = format!("{candidate_slug}/assets/{clean_rel}");
            if let Some(file) = BuiltinThemes::get(&embed_key) {
                let mime = mime_for_asset(&clean_rel);
                return Ok((file.data.into_owned(), mime.to_string()));
            }
        } else {
            let assets_root = themes_dir(data_dir).join(candidate_slug).join("assets");
            if let Ok(canon_root) = assets_root.canonicalize() {
                let target = assets_root.join(&clean_rel);
                if let Ok(canon_target) = target.canonicalize() {
                    if canon_target.starts_with(&canon_root) && canon_target.is_file() {
                        let bytes = std::fs::read(&canon_target)
                            .map_err(|e| ThemeError::Io(e.to_string()))?;
                        let mime = mime_for_asset(&clean_rel);
                        return Ok((bytes, mime.to_string()));
                    }
                }
            }
        }
    }

    Err(ThemeError::NotFound(format!(
        "theme asset '{clean_rel}' not found for '{slug}'"
    )))
}

fn validate_safe_rel_asset(rel: &str) -> Result<String, ThemeError> {
    let trimmed = rel.trim_start_matches('/');
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains('\\') {
        return Err(ThemeError::Security("invalid asset path".to_string()));
    }
    let p = Path::new(trimmed);
    for comp in p.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(ThemeError::Security(
                "path traversal in theme asset rejected".to_string(),
            ));
        }
    }
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !ALLOWED_ASSET_EXTENSIONS.contains(&ext.as_str()) {
        return Err(ThemeError::Security(format!(
            "asset extension '.{ext}' is not allowed"
        )));
    }
    Ok(trimmed.to_string())
}

fn mime_for_asset(path: &str) -> &'static str {
    match Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// Validates a single customizer value strictly according to its field schema, preventing
/// CSS injection, HTML injection, and out-of-range values.
pub fn validate_single_customizer_value(
    field: &CustomizerField,
    raw: &str,
) -> Result<String, ThemeError> {
    let v = raw.trim();
    match field.field_type {
        CustomizerFieldType::Color => {
            if v.len() == 7
                && v.starts_with('#')
                && v.chars().skip(1).all(|c| c.is_ascii_hexdigit())
            {
                Ok(v.to_ascii_uppercase())
            } else {
                Err(ThemeError::Validation(format!(
                    "color field '{}' must be a 6-digit hex color like #EA580C",
                    field.key
                )))
            }
        }
        CustomizerFieldType::Select => {
            if field.options.iter().any(|o| o == v) {
                Ok(v.to_string())
            } else {
                Err(ThemeError::Validation(format!(
                    "invalid option '{v}' for field '{}'",
                    field.key
                )))
            }
        }
        CustomizerFieldType::Range => {
            let num = v.parse::<i64>().map_err(|_| {
                ThemeError::Validation(format!("field '{}' must be an integer", field.key))
            })?;
            let lo = field.min.unwrap_or(0);
            let hi = field.max.unwrap_or(10_000);
            if num < lo || num > hi {
                return Err(ThemeError::Validation(format!(
                    "field '{}' value {num} must be between {lo} and {hi}",
                    field.key
                )));
            }
            Ok(num.to_string())
        }
        CustomizerFieldType::Boolean => match v {
            "true" | "false" => Ok(v.to_string()),
            _ => Err(ThemeError::Validation(format!(
                "boolean field '{}' must be 'true' or 'false'",
                field.key
            ))),
        },
        CustomizerFieldType::Text => {
            if v.len() > 180
                || v.chars().any(char::is_control)
                || v.contains('<')
                || v.contains('>')
                || v.contains('{')
                || v.contains('}')
                || v.contains(';')
            {
                return Err(ThemeError::Validation(format!(
                    "text field '{}' must be <= 180 printable chars without < > {{ }} ;",
                    field.key
                )));
            }
            let lower = v.to_ascii_lowercase();
            if lower.contains("url(")
                || lower.contains("expression(")
                || lower.contains("javascript:")
            {
                return Err(ThemeError::Security(format!(
                    "disallowed pattern in text field '{}'",
                    field.key
                )));
            }
            Ok(v.to_string())
        }
    }
}

/// Validates an incoming map of customizer values against the theme's merged schema.
pub fn validate_customizer_values(
    schema: &[CustomizerField],
    incoming: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, ThemeError> {
    let mut clean = BTreeMap::new();
    for field in schema {
        if let Some(raw) = incoming.get(&field.key) {
            let valid = validate_single_customizer_value(field, raw)?;
            clean.insert(field.key.clone(), valid);
        }
    }
    Ok(clean)
}

/// Resolves effective values: defaults <- saved DB values <- optional validated live-preview overrides.
pub fn resolve_effective_values(
    schema: &[CustomizerField],
    saved: &BTreeMap<String, String>,
    preview_overrides: Option<&BTreeMap<String, String>>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for field in schema {
        let mut effective = field.default.clone();
        if let Some(sv) = saved.get(&field.key) {
            if let Ok(ok_v) = validate_single_customizer_value(field, sv) {
                effective = ok_v;
            }
        }
        if let Some(ov_map) = preview_overrides {
            if let Some(ov) = ov_map.get(&field.key) {
                if let Ok(ok_v) = validate_single_customizer_value(field, ov) {
                    effective = ok_v;
                }
            }
        }
        out.insert(field.key.clone(), effective);
    }
    out
}

/// Emits a strict, injection-proof `:root { ... }` CSS custom-property stylesheet for the theme.
pub fn build_tokens_css(schema: &[CustomizerField], values: &BTreeMap<String, String>) -> String {
    let mut rules = Vec::new();
    for field in schema {
        let Some(ref css_var) = field.css_var else {
            continue;
        };
        if let Some(raw) = values.get(&field.key) {
            if let Ok(clean) = validate_single_customizer_value(field, raw) {
                let unit = field.css_unit.as_deref().unwrap_or("");
                rules.push(format!("  {css_var}: {clean}{unit};"));
            }
        }
    }
    if rules.is_empty() {
        ":root {}\n".to_string()
    } else {
        format!(":root {{\n{}\n}}\n", rules.join("\n"))
    }
}

/// Renders a named template from a sandboxed MiniJinja environment with a fresh fuel budget.
pub fn render_sandboxed(
    env: &Environment<'_>,
    template_name: &str,
    ctx: serde_json::Value,
) -> Result<String, ThemeError> {
    let tmpl = env
        .get_template(template_name)
        .map_err(|e| ThemeError::Render(e.to_string()))?;
    tmpl.render(ctx)
        .map_err(|e| ThemeError::Render(e.to_string()))
}

/// Loads the requested theme (falling back to `ferrous-press` if missing), compiles its merged
/// parent+child templates inside the MiniJinja sandbox, and renders `template_name`.
pub fn render_theme_template(
    data_dir: &Path,
    theme_slug: &str,
    template_name: &str,
    ctx: serde_json::Value,
) -> Result<String, ThemeError> {
    let loaded =
        load_theme(data_dir, theme_slug).or_else(|_| load_theme(data_dir, "ferrous-press"))?;
    let mut env = build_sandboxed_env();
    for (name, src) in &loaded.templates {
        env.add_template_owned(name.clone(), src.clone())
            .map_err(|e| ThemeError::Render(format!("compile template '{name}': {e}")))?;
    }
    render_sandboxed(&env, template_name, ctx)
}

/// Safely validates and installs a theme or child theme from a `.zip` archive into `<data_dir>/themes/<slug>/`.
/// Enforces anti-zip-slip, anti-symlink, anti-zip-bomb, extension allowlist, manifest validation,
/// parent existence check, and MiniJinja template compile check before writing to disk.
pub fn install_theme_zip(data_dir: &Path, raw_zip: &[u8]) -> Result<ThemeSummary, ThemeError> {
    if raw_zip.is_empty() {
        return Err(ThemeError::Validation(
            "uploaded ZIP file is empty".to_string(),
        ));
    }
    if raw_zip.len() > MAX_THEME_ZIP_BYTES {
        return Err(ThemeError::Validation(format!(
            "theme ZIP exceeds maximum size of {} MiB",
            MAX_THEME_ZIP_BYTES / (1024 * 1024)
        )));
    }

    let mut archive = zip::ZipArchive::new(Cursor::new(raw_zip))
        .map_err(|e| ThemeError::Validation(format!("invalid ZIP archive: {e}")))?;

    if archive.len() > MAX_THEME_ZIP_ENTRIES {
        return Err(ThemeError::Security(format!(
            "theme ZIP exceeds maximum entry limit of {MAX_THEME_ZIP_ENTRIES}"
        )));
    }

    let mut raw_entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total_uncompressed = 0_u64;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| ThemeError::Validation(format!("read ZIP entry failed: {e}")))?;

        // Reject Unix symlinks (mode S_IFLNK = 0o120000)
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(ThemeError::Security(
                    "symlinks inside theme ZIP archives are forbidden".to_string(),
                ));
            }
        }

        let name = entry.name().to_string();
        if name.contains('\\') || name.starts_with('/') || name.contains('\0') {
            return Err(ThemeError::Security(format!(
                "unsafe path '{name}' in theme ZIP rejected"
            )));
        }
        let path_obj = Path::new(&name);
        for comp in path_obj.components() {
            match comp {
                Component::Normal(_) | Component::CurDir => {}
                _ => {
                    return Err(ThemeError::Security(format!(
                        "path traversal '{name}' in theme ZIP rejected (zip-slip blocked)"
                    )));
                }
            }
        }

        if entry.is_dir() {
            continue;
        }

        // Ignore macOS metadata folders cleanly
        if name.starts_with("__MACOSX/") || name.ends_with(".DS_Store") {
            continue;
        }

        let ext = path_obj
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !ALLOWED_ZIP_EXTENSIONS.contains(&ext.as_str()) {
            return Err(ThemeError::Security(format!(
                "disallowed file type '.{ext}' ('{name}') in theme ZIP"
            )));
        }

        // Stream-read with hard byte cap (never trust ZIP header's claimed uncompressed size!)
        let mut buf = Vec::new();
        let remaining = MAX_THEME_UNCOMPRESSED_BYTES.saturating_sub(total_uncompressed);
        let mut limited = (&mut entry).take(remaining.saturating_add(1));
        limited
            .read_to_end(&mut buf)
            .map_err(|e| ThemeError::Validation(format!("decompress ZIP entry '{name}': {e}")))?;
        let actual_len = u64::try_from(buf.len()).unwrap_or(u64::MAX);
        total_uncompressed = total_uncompressed.saturating_add(actual_len);
        if total_uncompressed > MAX_THEME_UNCOMPRESSED_BYTES {
            return Err(ThemeError::Security(
                "theme ZIP uncompressed content exceeds 25 MiB limit (zip-bomb blocked)"
                    .to_string(),
            ));
        }

        raw_entries.push((name, buf));
    }

    if raw_entries.is_empty() {
        return Err(ThemeError::Validation(
            "theme ZIP archive contains no files".to_string(),
        ));
    }

    // Normalize optional single top-level directory wrapper (e.g. `my-child/theme.toml` -> `theme.toml`)
    let strip_prefix: Option<String> = if raw_entries.iter().any(|(n, _)| n == "theme.toml") {
        None
    } else {
        let first_seg = raw_entries
            .first()
            .and_then(|(n, _)| n.split('/').next())
            .map(ToString::to_string);
        match first_seg {
            Some(ref seg)
                if raw_entries
                    .iter()
                    .all(|(n, _)| n.starts_with(&format!("{seg}/"))) =>
            {
                Some(format!("{seg}/"))
            }
            _ => None,
        }
    };

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (name, bytes) in raw_entries {
        let rel = match &strip_prefix {
            Some(pfx) => name.strip_prefix(pfx).unwrap_or(&name).to_string(),
            None => name,
        };
        if !rel.is_empty() {
            files.insert(rel, bytes);
        }
    }

    let manifest_bytes = files.get("theme.toml").ok_or_else(|| {
        ThemeError::InvalidManifest("theme ZIP is missing theme.toml".to_string())
    })?;
    let manifest_str = std::str::from_utf8(manifest_bytes)
        .map_err(|_| ThemeError::InvalidManifest("theme.toml must be valid UTF-8".to_string()))?;
    let manifest = parse_theme_manifest(manifest_str)?;

    if is_builtin_theme(&manifest.slug) {
        return Err(ThemeError::Security(format!(
            "cannot overwrite built-in system theme '{}'",
            manifest.slug
        )));
    }

    // Verify parent exists if this is a child theme, and check templates compile cleanly!
    let mut test_templates = BTreeMap::new();
    if !manifest.parent.is_empty() {
        let parent_loaded = load_theme(data_dir, &manifest.parent).map_err(|_| {
            ThemeError::InvalidManifest(format!(
                "declared parent theme '{}' is not installed",
                manifest.parent
            ))
        })?;
        if parent_loaded.inheritance_chain.len() >= MAX_INHERITANCE_DEPTH {
            return Err(ThemeError::InvalidManifest(
                "parent theme inheritance chain too deep".to_string(),
            ));
        }
        test_templates = parent_loaded.templates;
    }

    for (rel, bytes) in &files {
        if let Some(tpl_rel) = rel.strip_prefix("templates/") {
            if tpl_rel.ends_with(".html") || tpl_rel.ends_with(".htm") || tpl_rel.ends_with(".xml")
            {
                let src = std::str::from_utf8(bytes).map_err(|_| {
                    ThemeError::InvalidManifest(format!("template '{tpl_rel}' is not UTF-8"))
                })?;
                test_templates.insert(tpl_rel.to_string(), src.to_string());
            }
        }
    }

    if !test_templates.contains_key("home.html") || !test_templates.contains_key("entry.html") {
        return Err(ThemeError::InvalidManifest(
            "theme (including parent inheritance) must provide home.html and entry.html templates"
                .to_string(),
        ));
    }

    // Dry-compile every template in sandboxed MiniJinja before touching disk
    let mut sandbox = build_sandboxed_env();
    for (tpl_name, src) in &test_templates {
        sandbox
            .add_template_owned(tpl_name.clone(), src.clone())
            .map_err(|e| {
                ThemeError::InvalidManifest(format!("template syntax error in '{tpl_name}': {e}"))
            })?;
    }

    // Stage and atomically place into `<data_dir>/themes/<slug>`
    let root = themes_dir(data_dir);
    std::fs::create_dir_all(&root).map_err(|e| ThemeError::Io(e.to_string()))?;
    let target_dir = root.join(&manifest.slug);
    let stage_dir = root.join(format!(".staging-{}", manifest.slug));
    if stage_dir.exists() {
        let _ = std::fs::remove_dir_all(&stage_dir);
    }
    std::fs::create_dir_all(&stage_dir).map_err(|e| ThemeError::Io(e.to_string()))?;

    for (rel, bytes) in &files {
        let dst = stage_dir.join(rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ThemeError::Io(e.to_string()))?;
        }
        std::fs::write(&dst, bytes).map_err(|e| ThemeError::Io(e.to_string()))?;
    }

    if target_dir.exists() {
        std::fs::remove_dir_all(&target_dir).map_err(|e| ThemeError::Io(e.to_string()))?;
    }
    std::fs::rename(&stage_dir, &target_dir).map_err(|e| ThemeError::Io(e.to_string()))?;

    let installed = load_theme(data_dir, &manifest.slug)?;
    Ok(installed.to_summary())
}

/// Uninstalls a custom theme from `<data_dir>/themes/<slug>/` (refuses built-in themes).
pub fn delete_custom_theme(data_dir: &Path, slug: &str) -> Result<(), ThemeError> {
    let clean = validate_theme_slug(slug)?;
    if is_builtin_theme(&clean) {
        return Err(ThemeError::Security(format!(
            "built-in theme '{clean}' cannot be deleted"
        )));
    }
    let dir = themes_dir(data_dir).join(&clean);
    if !dir.is_dir() {
        return Err(ThemeError::NotFound(format!("theme '{clean}' not found")));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| ThemeError::Io(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use zip::write::SimpleFileOptions;

    fn make_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, ThemeError> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default();
            for (name, data) in entries {
                zw.start_file(*name, opts)
                    .map_err(|e| ThemeError::Io(e.to_string()))?;
                zw.write_all(data)
                    .map_err(|e| ThemeError::Io(e.to_string()))?;
            }
            zw.finish().map_err(|e| ThemeError::Io(e.to_string()))?;
        }
        Ok(cursor.into_inner())
    }

    #[test]
    fn sandbox_auto_escapes_html_and_sanitizes_rich_html() -> Result<(), ThemeError> {
        let mut env = build_sandboxed_env();
        env.add_template(
            "page.html",
            "<h1>{{ title }}</h1><div>{{ body | sanitize_html }}</div>",
        )
        .map_err(|e| ThemeError::Render(e.to_string()))?;
        let rendered = render_sandboxed(
            &env,
            "page.html",
            serde_json::json!({
                "title": "<script>alert(1)</script>",
                "body": "<p>Xin chào</p><script>evil()</script><img src=x onerror=alert(1)>"
            }),
        )?;
        assert!(!rendered.contains("<script>"));
        assert!(rendered.contains("&lt;script&gt;alert(1)"));
        assert!(rendered.contains("<p>Xin chào</p>"));
        assert!(!rendered.contains("evil()"));
        assert!(!rendered.contains("onerror"));
        Ok(())
    }

    #[test]
    fn sandbox_halts_runaway_loops_with_fuel_limit() {
        let mut env = build_sandboxed_env();
        env.set_fuel(Some(500));
        let added = env.add_template("dos.html", "{% for i in range(10000) %}{{ i }}{% endfor %}");
        assert!(added.is_ok());
        let res = render_sandboxed(&env, "dos.html", serde_json::json!({}));
        assert!(res.is_err());
    }

    #[test]
    fn all_four_builtin_themes_load_render_and_emit_safe_tokens() -> Result<(), ThemeError> {
        let dir = std::env::temp_dir().join("fcms-theme-unit-builtins");
        let _ = std::fs::create_dir_all(&dir);
        let list = list_themes(&dir);
        assert!(list.len() >= 4);

        for slug in BUILTIN_THEME_SLUGS {
            let loaded = load_theme(&dir, slug)?;
            assert!(loaded.is_builtin);
            let vals =
                resolve_effective_values(&loaded.effective_customizer, &BTreeMap::new(), None);
            let css = build_tokens_css(&loaded.effective_customizer, &vals);
            assert!(css.contains("--fc-accent:"));

            let html = render_theme_template(
                &dir,
                slug,
                "home.html",
                serde_json::json!({
                    "lang": "vi",
                    "theme_slug": slug,
                    "theme_name": loaded.manifest.name,
                    "theme": vals,
                    "version": "0.1.0",
                    "db_driver": "sqlite",
                    "installed": true,
                    "site_title": "Test Site",
                    "site_tagline": "Tagline",
                    "public_url": "http://localhost:8080",
                    "canonical_url": "http://localhost:8080/",
                    "page_title": "Test Site",
                    "page_description": "Desc",
                    "modules": [],
                    "header_menu": [],
                    "footer_menu": [],
                    "recent_entries": [],
                    "lbl_admin": "Admin",
                    "lbl_powered_by": "FerrousCMS",
                    "lbl_active_modules": "Modules",
                    "lbl_dark_mode": "Dark",
                    "lbl_not_installed_title": "Setup",
                    "lbl_not_installed_desc": "Desc",
                    "lbl_open_setup": "Open"
                }),
            )?;
            assert!(html.contains("Test Site"));
            assert!(html.contains(&format!("/themes/{slug}/assets/theme.css")));
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn child_theme_zip_inherits_parent_and_security_blocks_zip_slip_and_css_injection(
    ) -> Result<(), ThemeError> {
        let dir = std::env::temp_dir().join("fcms-theme-unit-child");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| ThemeError::Io(e.to_string()))?;

        // 1. Zip-slip must be rejected
        let evil_zip = make_zip(&[("../pwned.txt", b"escape")])?;
        assert!(install_theme_zip(&dir, &evil_zip).is_err());

        // 2. Disallowed executable extension must be rejected
        let sh_zip = make_zip(&[
            (
                "theme.toml",
                b"slug='x'\nname='X'\nversion='1.0'\ncategory='news'\n",
            ),
            ("evil.sh", b"#!/bin/sh\nid"),
        ])?;
        assert!(install_theme_zip(&dir, &sh_zip).is_err());

        // 3. Built-in slug overwrite must be rejected
        let overwrite_zip = make_zip(&[(
            "theme.toml",
            b"slug='ferrous-press'\nname='Hijack'\nversion='1.0'\ncategory='news'\n",
        )])?;
        assert!(install_theme_zip(&dir, &overwrite_zip).is_err());

        // 4. Valid child theme inheriting from ferrous-press succeeds
        let child_toml = r#"
slug = "press-child"
name = "Press Child"
version = "1.0.0"
category = "news"
parent = "ferrous-press"
"#;
        let child_home = r#"{% extends "base.html" %}{% block content %}<h1>CHILD-OVERRIDE: {{ site_title }}</h1>{% endblock %}"#;
        let good_zip = make_zip(&[
            ("press-child/theme.toml", child_toml.as_bytes()),
            ("press-child/templates/home.html", child_home.as_bytes()),
        ])?;
        let summary = install_theme_zip(&dir, &good_zip)?;
        assert_eq!(summary.slug, "press-child");
        assert_eq!(
            summary.inheritance_chain,
            vec!["press-child", "ferrous-press"]
        );

        // Inherited CSS from parent resolves cleanly
        let (css_bytes, mime) = resolve_theme_asset(&dir, "press-child", "theme.css")?;
        assert_eq!(mime, "text/css; charset=utf-8");
        assert!(!css_bytes.is_empty());

        // CSS injection in customizer is rejected
        let loaded = load_theme(&dir, "press-child")?;
        let mut bad_vals = BTreeMap::new();
        bad_vals.insert(
            "accent_color".to_string(),
            "#000000; } body { background: url(https://evil) }".to_string(),
        );
        assert!(validate_customizer_values(&loaded.effective_customizer, &bad_vals).is_err());

        delete_custom_theme(&dir, "press-child")?;
        assert!(load_theme(&dir, "press-child").is_err());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
