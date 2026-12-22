use ferrous_cms_extension_spec::crypto::{
    verify_package_integrity, IntegritySpec, SignatureBlock, SignatureStatus,
    SignatureVerificationReport, TrustedSigningKey,
};
use ferrous_cms_extension_spec::zip_guard::{
    extract_and_validate_spec_docs, extract_zip_safely, theme_zip_limits,
};
use ferrous_cms_extension_spec::{
    evaluate_compatibility, parse_semver_req, resolve_id_and_slug, validate_dependencies_syntax,
    validate_optional_info_url, validate_semver, CompatibilityReport, CompatibilitySpec,
    DependencySpec, ExtensionKind, SpecError, EXTENSION_SPEC_VERSION,
};
use minijinja::{AutoEscape, Environment, Value};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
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
pub const MAX_THEME_ZIP_ENTRIES: usize = 250;
const MAX_INHERITANCE_DEPTH: usize = 3;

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

impl From<SpecError> for ThemeError {
    fn from(value: SpecError) -> Self {
        match value {
            SpecError::InvalidManifest(m) | SpecError::Incompatible(m) => Self::InvalidManifest(m),
            SpecError::InvalidPackage(m) => Self::Validation(m),
            SpecError::Security(m) | SpecError::Integrity(m) | SpecError::Crypto(m) => {
                Self::Security(m)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSupports {
    #[serde(default = "default_true", alias = "dark_mode")]
    pub dark_mode: bool,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default = "default_true", alias = "page_builder")]
    pub page_builder: bool,
    #[serde(default = "default_true", alias = "header_footer_builder")]
    pub header_footer_builder: bool,
    #[serde(default = "default_true", alias = "multi_level_menu")]
    pub multi_level_menu: bool,
}

const fn default_true() -> bool {
    true
}

const fn default_spec_version() -> u32 {
    EXTENSION_SPEC_VERSION
}

impl Default for ThemeSupports {
    fn default() -> Self {
        Self {
            dark_mode: true,
            modules: Vec::new(),
            page_builder: true,
            header_footer_builder: true,
            multi_level_menu: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeWidgetAreaDef {
    pub key: String,
    #[serde(default, alias = "label_vi")]
    pub label_vi: String,
    #[serde(default, alias = "label_en")]
    pub label_en: String,
    #[serde(default)]
    pub description: String,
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
    #[serde(default = "default_spec_version")]
    pub spec_version: u32,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub slug: String,
    pub name: String,
    pub version: String,
    pub category: String,
    #[serde(default)]
    pub parent: String,
    #[serde(default)]
    pub parent_version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub repository: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub description_vi: String,
    #[serde(default)]
    pub description_en: String,
    #[serde(default)]
    pub preview_palette: Vec<String>,
    #[serde(default)]
    pub preview_images: Vec<String>,
    #[serde(default)]
    pub locales: Vec<String>,
    #[serde(default)]
    pub compatibility: CompatibilitySpec,
    #[serde(default)]
    pub dependencies: Vec<DependencySpec>,
    #[serde(default)]
    pub supports: ThemeSupports,
    #[serde(default)]
    pub widget_areas: Vec<ThemeWidgetAreaDef>,
    #[serde(default)]
    pub customizer: Vec<CustomizerField>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrity: Option<IntegritySpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<SignatureBlock>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSummary {
    pub id: String,
    pub spec_version: u32,
    pub slug: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub parent: String,
    pub author: String,
    pub homepage: String,
    pub repository: String,
    pub license: String,
    pub description_vi: String,
    pub description_en: String,
    pub preview_palette: Vec<String>,
    pub preview_images: Vec<String>,
    pub locales: Vec<String>,
    pub compatibility: CompatibilitySpec,
    pub supports: ThemeSupports,
    pub widget_areas: Vec<ThemeWidgetAreaDef>,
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
            id: self.manifest.id.clone(),
            spec_version: self.manifest.spec_version,
            slug: self.manifest.slug.clone(),
            name: self.manifest.name.clone(),
            version: self.manifest.version.clone(),
            category: self.manifest.category.clone(),
            parent: self.manifest.parent.clone(),
            author: self.manifest.author.clone(),
            homepage: self.manifest.homepage.clone(),
            repository: self.manifest.repository.clone(),
            license: self.manifest.license.clone(),
            description_vi: self.manifest.description_vi.clone(),
            description_en: self.manifest.description_en.clone(),
            preview_palette: self.manifest.preview_palette.clone(),
            preview_images: self.manifest.preview_images.clone(),
            locales: self.manifest.locales.clone(),
            compatibility: self.manifest.compatibility.clone(),
            supports: self.manifest.supports.clone(),
            widget_areas: self.manifest.widget_areas.clone(),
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

/// Complete inspection report produced BEFORE writing any theme files to disk.
#[derive(Debug, Clone)]
pub struct InspectedThemePackage {
    pub manifest: ThemeManifest,
    pub files: BTreeMap<String, Vec<u8>>,
    pub readme_md: String,
    pub license_text: String,
    pub locales: BTreeMap<String, serde_json::Value>,
    pub preview_files: BTreeMap<String, Vec<u8>>,
    pub inheritance_chain: Vec<String>,
    pub compatibility: CompatibilityReport,
    pub signature: SignatureVerificationReport,
    pub total_uncompressed_bytes: u64,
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

/// Parses and validates a `theme.toml` manifest (Spec v1 + backward-compatible v0 built-in manifests).
pub fn parse_theme_manifest(raw_toml: &str) -> Result<ThemeManifest, ThemeError> {
    let mut manifest: ThemeManifest =
        toml::from_str(raw_toml).map_err(|e| ThemeError::InvalidManifest(e.to_string()))?;

    let default_ns = if is_builtin_theme(manifest.slug.trim()) {
        "ferrous"
    } else {
        "legacy"
    };
    let (canonical_id, slug) = resolve_id_and_slug(&manifest.id, &manifest.slug, default_ns)?;
    manifest.id = canonical_id;
    manifest.slug = slug;

    if manifest.name.trim().is_empty() || manifest.name.len() > 80 {
        return Err(ThemeError::InvalidManifest(
            "theme name must be 1..=80 characters".to_string(),
        ));
    }
    validate_semver(&manifest.version)?;
    if !matches!(
        manifest.category.trim().to_ascii_lowercase().as_str(),
        "news" | "shop" | "company" | "portfolio" | "blog" | "multipurpose"
    ) {
        return Err(ThemeError::InvalidManifest(format!(
            "unsupported theme category '{}'",
            manifest.category
        )));
    }
    manifest.category = manifest.category.trim().to_ascii_lowercase();

    validate_optional_info_url(&manifest.homepage, "homepage")?;
    validate_optional_info_url(&manifest.repository, "repository")?;
    validate_dependencies_syntax(&manifest.dependencies)?;

    if !manifest.parent.trim().is_empty() {
        manifest.parent = validate_theme_slug(&manifest.parent)?;
        if manifest.parent == manifest.slug {
            return Err(ThemeError::InvalidManifest(
                "theme cannot declare itself as its own parent".to_string(),
            ));
        }
    }
    if !manifest.parent_version.trim().is_empty() {
        parse_semver_req(&manifest.parent_version)?;
    }
    if manifest.widget_areas.len() > 16 {
        return Err(ThemeError::InvalidManifest(
            "theme may declare at most 16 widget_areas".to_string(),
        ));
    }
    for area in &manifest.widget_areas {
        if area.key.trim().is_empty()
            || area.key.len() > 48
            || !area
                .key
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            return Err(ThemeError::InvalidManifest(format!(
                "invalid widget area key '{}'; use [a-z0-9_]",
                area.key
            )));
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

/// Inspects and validates a theme `.zip` package WITHOUT touching disk:
/// enforces anti-zip-slip, anti-symlink, anti-zip-bomb (stream + compression ratio), extension
/// allowlist, Spec v1 manifest & SemVer compatibility, parent inheritance & dry-compile in
/// sandboxed MiniJinja, locales/preview extraction, and Ed25519 signature verification.
pub fn inspect_theme_zip(
    data_dir: &Path,
    raw_zip: &[u8],
    current_cms_version: &str,
    trusted_keys: &[TrustedSigningKey],
) -> Result<InspectedThemePackage, ThemeError> {
    let extracted = extract_zip_safely(raw_zip, "theme.toml", &theme_zip_limits())?;
    let files = extracted.files;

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

    let docs = extract_and_validate_spec_docs(&files, &manifest.preview_images)?;
    let signature = verify_package_integrity(
        ExtensionKind::Theme,
        &manifest.id,
        &manifest.version,
        &files,
        manifest.integrity.as_ref(),
        manifest.signature.as_ref(),
        trusted_keys,
    );
    if signature.status == SignatureStatus::Invalid {
        return Err(ThemeError::Security(format!(
            "theme integrity/signature verification failed: {}",
            signature.message
        )));
    }

    let mut compatibility = evaluate_compatibility(
        ExtensionKind::Theme,
        manifest.spec_version,
        &manifest.compatibility,
        None,
        current_cms_version,
    );

    // Verify parent exists (and optional parent_version range) if this is a child theme
    let mut test_templates = BTreeMap::new();
    let mut inheritance_chain = vec![manifest.slug.clone()];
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
        if !manifest.parent_version.trim().is_empty() {
            let req = parse_semver_req(&manifest.parent_version)?;
            if let Ok(pv) = validate_semver(&parent_loaded.manifest.version) {
                if !req.matches(&pv) {
                    compatibility.compatible = false;
                    compatibility.issues.push(format!(
                        "parent theme '{}' version {} does not satisfy required range '{}'",
                        manifest.parent, parent_loaded.manifest.version, manifest.parent_version
                    ));
                }
            }
        }
        inheritance_chain.extend(parent_loaded.inheritance_chain);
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

    Ok(InspectedThemePackage {
        manifest,
        files,
        readme_md: docs.readme_md,
        license_text: docs.license_text,
        locales: docs.locales,
        preview_files: docs.preview_files,
        inheritance_chain,
        compatibility,
        signature,
        total_uncompressed_bytes: extracted.total_uncompressed_bytes,
    })
}

/// Atomically installs a previously inspected theme package into `<data_dir>/themes/<slug>/`.
/// If `snapshot_prev_to` is provided and an older version already exists, moves/copies the old
/// version there first for instant rollback.
pub fn commit_inspected_theme(
    data_dir: &Path,
    inspected: &InspectedThemePackage,
    snapshot_prev_to: Option<&Path>,
) -> Result<ThemeSummary, ThemeError> {
    if inspected.signature.status == SignatureStatus::Invalid {
        return Err(ThemeError::Security(
            "refusing to commit theme with invalid signature".to_string(),
        ));
    }
    if is_builtin_theme(&inspected.manifest.slug) {
        return Err(ThemeError::Security(format!(
            "cannot overwrite built-in system theme '{}'",
            inspected.manifest.slug
        )));
    }

    let root = themes_dir(data_dir);
    std::fs::create_dir_all(&root).map_err(|e| ThemeError::Io(e.to_string()))?;
    let target_dir = root.join(&inspected.manifest.slug);
    let stage_dir = root.join(format!(".staging-{}", inspected.manifest.slug));
    if stage_dir.exists() {
        let _ = std::fs::remove_dir_all(&stage_dir);
    }
    std::fs::create_dir_all(&stage_dir).map_err(|e| ThemeError::Io(e.to_string()))?;

    for (rel, bytes) in &inspected.files {
        let dst = stage_dir.join(rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ThemeError::Io(e.to_string()))?;
        }
        std::fs::write(&dst, bytes).map_err(|e| ThemeError::Io(e.to_string()))?;
    }

    if target_dir.exists() {
        if let Some(snap_dir) = snapshot_prev_to {
            if let Some(p) = snap_dir.parent() {
                std::fs::create_dir_all(p).map_err(|e| ThemeError::Io(e.to_string()))?;
            }
            if snap_dir.exists() {
                let _ = std::fs::remove_dir_all(snap_dir);
            }
            std::fs::rename(&target_dir, snap_dir).map_err(|e| ThemeError::Io(e.to_string()))?;
        } else {
            std::fs::remove_dir_all(&target_dir).map_err(|e| ThemeError::Io(e.to_string()))?;
        }
    }
    std::fs::rename(&stage_dir, &target_dir).map_err(|e| ThemeError::Io(e.to_string()))?;

    let installed = load_theme(data_dir, &inspected.manifest.slug)?;
    Ok(installed.to_summary())
}

/// Safely validates and installs a theme or child theme from a `.zip` archive into `<data_dir>/themes/<slug>/`.
/// Preserves direct ZIP installation compatibility while enforcing full Spec v1 ZIP & integrity guards.
pub fn install_theme_zip(data_dir: &Path, raw_zip: &[u8]) -> Result<ThemeSummary, ThemeError> {
    let inspected = inspect_theme_zip(data_dir, raw_zip, env!("CARGO_PKG_VERSION"), &[])?;
    commit_inspected_theme(data_dir, &inspected, None)
}

/// Loads optional `locales/<locale>.json` strings from a custom or built-in theme (walking parent chain).
pub fn resolve_theme_locale(
    data_dir: &Path,
    slug: &str,
    locale: &str,
) -> BTreeMap<String, serde_json::Value> {
    let mut merged = BTreeMap::new();
    let Ok(loaded) = load_theme(data_dir, slug) else {
        return merged;
    };
    let clean_loc: String = locale
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphabetic() || *c == '-')
        .take(8)
        .collect();
    if clean_loc.is_empty() {
        return merged;
    }
    for ancestor in loaded.inheritance_chain.iter().rev() {
        let bytes = if is_builtin_theme(ancestor) {
            BuiltinThemes::get(&format!("{ancestor}/locales/{clean_loc}.json"))
                .map(|f| f.data.into_owned())
        } else {
            let path = themes_dir(data_dir)
                .join(ancestor)
                .join("locales")
                .join(format!("{clean_loc}.json"));
            std::fs::read(path).ok()
        };
        if let Some(raw) = bytes {
            if let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(&raw) {
                for (k, v) in map {
                    merged.insert(k, v);
                }
            }
        }
    }
    merged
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

/// Creates a new custom theme (either a lightweight Child Theme inheriting from `source_slug`
/// or a standalone editable copy) with a custom name, author, and SemVer `version`.
#[allow(clippy::too_many_arguments)]
pub fn create_custom_theme_fork(
    data_dir: &Path,
    source_slug: &str,
    new_slug: &str,
    new_name: &str,
    new_version: &str,
    author: &str,
    as_child: bool,
) -> Result<ThemeSummary, ThemeError> {
    let clean_src = validate_theme_slug(source_slug)?;
    let clean_new = validate_theme_slug(new_slug)?;
    if is_builtin_theme(&clean_new) {
        return Err(ThemeError::Security(format!(
            "slug '{clean_new}' is reserved for a built-in theme"
        )));
    }
    let clean_ver = new_version.trim();
    validate_semver(clean_ver)?;
    let clean_name: String = new_name.trim().chars().take(80).collect();
    if clean_name.is_empty() {
        return Err(ThemeError::Validation(
            "theme name cannot be empty".to_string(),
        ));
    }
    let clean_author: String = if author.trim().is_empty() {
        "Site Studio".to_string()
    } else {
        author.trim().chars().take(80).collect()
    };

    let source_loaded = load_theme(data_dir, &clean_src)?;
    let root = themes_dir(data_dir);
    std::fs::create_dir_all(&root).map_err(|e| ThemeError::Io(e.to_string()))?;
    let target_dir = root.join(&clean_new);
    if target_dir.exists() {
        return Err(ThemeError::Validation(format!(
            "theme '{clean_new}' already exists; choose a different slug"
        )));
    }

    let stage_dir = root.join(format!(".fork-{clean_new}"));
    if stage_dir.exists() {
        let _ = std::fs::remove_dir_all(&stage_dir);
    }
    std::fs::create_dir_all(stage_dir.join("assets")).map_err(|e| ThemeError::Io(e.to_string()))?;

    let mut manifest = source_loaded.manifest.clone();
    manifest.id = format!("custom.{clean_new}");
    manifest.slug = clean_new.clone();
    manifest.name = clean_name;
    manifest.version = clean_ver.to_string();
    manifest.author = clean_author;
    manifest.integrity = None;
    manifest.signature = None;

    if as_child {
        manifest.parent = clean_src.clone();
        manifest.parent_version = String::new();
        manifest.customizer = Vec::new();
        // Provide a clean override stylesheet that extends the parent cleanly
        let override_css = format!(
            "/* Custom child theme '{clean_new}' (v{clean_ver}) inheriting from '{clean_src}' */\n"
        );
        std::fs::write(stage_dir.join("assets").join("custom.css"), override_css)
            .map_err(|e| ThemeError::Io(e.to_string()))?;
    } else {
        manifest.parent = String::new();
        manifest.parent_version = String::new();
        manifest.customizer = source_loaded.effective_customizer.clone();
        // Copy merged templates and assets from source theme
        for (rel_tpl, content) in &source_loaded.templates {
            let dst = stage_dir.join("templates").join(rel_tpl);
            if let Some(p) = dst.parent() {
                std::fs::create_dir_all(p).map_err(|e| ThemeError::Io(e.to_string()))?;
            }
            std::fs::write(&dst, content).map_err(|e| ThemeError::Io(e.to_string()))?;
        }
        copy_theme_assets(data_dir, &source_loaded.inheritance_chain, &stage_dir)?;
    }

    let toml_str = toml::to_string_pretty(&manifest)
        .map_err(|e| ThemeError::InvalidManifest(e.to_string()))?;
    std::fs::write(stage_dir.join("theme.toml"), toml_str)
        .map_err(|e| ThemeError::Io(e.to_string()))?;

    let readme = format!(
        "# {} (v{})\n\nCreated from `{}` via FerrousCMS Theme Studio.\n",
        manifest.name, manifest.version, clean_src
    );
    std::fs::write(stage_dir.join("README.md"), readme)
        .map_err(|e| ThemeError::Io(e.to_string()))?;
    std::fs::write(stage_dir.join("LICENSE"), "MIT OR Apache-2.0\n")
        .map_err(|e| ThemeError::Io(e.to_string()))?;

    std::fs::rename(&stage_dir, &target_dir).map_err(|e| ThemeError::Io(e.to_string()))?;
    let loaded = load_theme(data_dir, &clean_new)?;
    Ok(loaded.to_summary())
}

fn copy_theme_assets(
    data_dir: &Path,
    inheritance_chain: &[String],
    dest_root: &Path,
) -> Result<(), ThemeError> {
    // Walk from base ancestor to leaf so child assets override parent assets
    for slug in inheritance_chain.iter().rev() {
        if is_builtin_theme(slug) {
            let prefix = format!("{slug}/assets/");
            for path in BuiltinThemes::iter() {
                if let Some(rel) = path.strip_prefix(&prefix) {
                    if let Some(file) = BuiltinThemes::get(path.as_ref()) {
                        let dst = dest_root.join("assets").join(rel);
                        if let Some(p) = dst.parent() {
                            std::fs::create_dir_all(p)
                                .map_err(|e| ThemeError::Io(e.to_string()))?;
                        }
                        std::fs::write(&dst, file.data.as_ref())
                            .map_err(|e| ThemeError::Io(e.to_string()))?;
                    }
                }
            }
        } else {
            let src_assets = themes_dir(data_dir).join(slug).join("assets");
            if src_assets.is_dir() {
                copy_dir_recursive(&src_assets, &dest_root.join("assets"))?;
            }
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), ThemeError> {
    std::fs::create_dir_all(dst).map_err(|e| ThemeError::Io(e.to_string()))?;
    let entries = std::fs::read_dir(src).map_err(|e| ThemeError::Io(e.to_string()))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| ThemeError::Io(e.to_string()))?;
        let meta = entry
            .metadata()
            .map_err(|e| ThemeError::Io(e.to_string()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let target = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if meta.is_file() {
            std::fs::copy(entry.path(), target).map_err(|e| ThemeError::Io(e.to_string()))?;
        }
    }
    Ok(())
}

/// Updates a custom theme's SemVer version, display name, and localized descriptions on disk.
/// Refuses to mutate built-in system themes (fork them into a child/custom theme first).
pub fn update_custom_theme_metadata(
    data_dir: &Path,
    slug: &str,
    new_version: &str,
    new_name: Option<&str>,
    description_vi: Option<&str>,
    description_en: Option<&str>,
) -> Result<(ThemeSummary, String), ThemeError> {
    let clean = validate_theme_slug(slug)?;
    if is_builtin_theme(&clean) {
        return Err(ThemeError::Security(format!(
            "built-in theme '{clean}' is immutable; fork it into a custom/child theme to customize its version"
        )));
    }
    let clean_ver = new_version.trim();
    validate_semver(clean_ver)?;

    let manifest_path = themes_dir(data_dir).join(&clean).join("theme.toml");
    let raw = std::fs::read_to_string(&manifest_path)
        .map_err(|_| ThemeError::NotFound(format!("custom theme '{clean}' not found")))?;
    let mut manifest: ThemeManifest = toml::from_str(&raw)
        .map_err(|e| ThemeError::InvalidManifest(format!("parse theme.toml: {e}")))?;

    let prev_version = manifest.version.clone();
    manifest.version = clean_ver.to_string();
    if let Some(n) = new_name {
        let trimmed: String = n.trim().chars().take(80).collect();
        if !trimmed.is_empty() {
            manifest.name = trimmed;
        }
    }
    if let Some(vi) = description_vi {
        manifest.description_vi = vi.trim().chars().take(400).collect();
    }
    if let Some(en) = description_en {
        manifest.description_en = en.trim().chars().take(400).collect();
    }
    manifest.integrity = None;
    manifest.signature = None;

    let updated_toml = toml::to_string_pretty(&manifest)
        .map_err(|e| ThemeError::InvalidManifest(e.to_string()))?;
    let tmp_path = themes_dir(data_dir).join(&clean).join(".theme.toml.tmp");
    std::fs::write(&tmp_path, updated_toml).map_err(|e| ThemeError::Io(e.to_string()))?;
    std::fs::rename(&tmp_path, &manifest_path).map_err(|e| ThemeError::Io(e.to_string()))?;

    let reloaded = load_theme(data_dir, &clean)?;
    Ok((reloaded.to_summary(), prev_version))
}

/// Packages any installed built-in or custom theme into an installable `.zip` archive in memory.
pub fn export_theme_as_zip(data_dir: &Path, slug: &str) -> Result<Vec<u8>, ThemeError> {
    use std::io::{Cursor, Write as _};
    use zip::write::SimpleFileOptions;

    let clean = validate_theme_slug(slug)?;
    let _ = load_theme(data_dir, &clean)?;

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    if is_builtin_theme(&clean) {
        let prefix = format!("{clean}/");
        for path in BuiltinThemes::iter() {
            if let Some(rel) = path.strip_prefix(&prefix) {
                if let Some(f) = BuiltinThemes::get(path.as_ref()) {
                    files.insert(rel.to_string(), f.data.into_owned());
                }
            }
        }
    } else {
        let dir = themes_dir(data_dir).join(&clean);
        collect_theme_files_for_zip(&dir, &dir, &mut files)?;
    }

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default();
        for (rel, bytes) in files {
            zw.start_file(rel, opts)
                .map_err(|e| ThemeError::Io(format!("zip write start: {e}")))?;
            zw.write_all(&bytes)
                .map_err(|e| ThemeError::Io(format!("zip write body: {e}")))?;
        }
        zw.finish()
            .map_err(|e| ThemeError::Io(format!("zip finish: {e}")))?;
    }
    Ok(cursor.into_inner())
}

fn collect_theme_files_for_zip(
    base: &Path,
    cur: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), ThemeError> {
    let entries = std::fs::read_dir(cur).map_err(|e| ThemeError::Io(e.to_string()))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| ThemeError::Io(e.to_string()))?;
        let meta = entry
            .metadata()
            .map_err(|e| ThemeError::Io(e.to_string()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let path = entry.path();
        if meta.is_dir() {
            collect_theme_files_for_zip(base, &path, out)?;
        } else if meta.is_file() {
            if let Ok(rel) = path.strip_prefix(base) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                if !rel_str.starts_with('.') {
                    let bytes = std::fs::read(&path).map_err(|e| ThemeError::Io(e.to_string()))?;
                    out.insert(rel_str, bytes);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write as _};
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

    #[test]
    fn spec_v1_signed_theme_inspect_commit_and_tamper_rejection() -> Result<(), ThemeError> {
        use ferrous_cms_extension_spec::crypto::{
            generate_ed25519_keypair, sign_package_files, CHECKSUMS_FILENAME, SIGNATURE_FILENAME,
        };

        let dir = std::env::temp_dir().join("fcms-theme-unit-specv1");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| ThemeError::Io(e.to_string()))?;

        let kp = generate_ed25519_keypair();
        let toml = r#"
spec_version = 1
id = "studio.nordic-sample"
name = "Nordic Sample"
version = "1.0.0"
category = "news"
parent = "ferrous-press"
author = "Studio Nordic"
license = "MIT"
locales = ["vi", "en"]

[compatibility]
cms = ">=0.1.0, <1.0.0"

[[widget_areas]]
key = "sidebar_primary"
label_vi = "Thanh bên"
label_en = "Sidebar"
"#;
        let home_html =
            b"{% extends \"base.html\" %}{% block content %}<h1>Nordic</h1>{% endblock %}";
        let vi_json = r#"{"read_more": "Đọc tiếp"}"#.as_bytes();
        let readme = b"# Nordic Sample Theme\n";
        let license = b"MIT License\n";

        let mut files = BTreeMap::new();
        files.insert("theme.toml".to_string(), toml.as_bytes().to_vec());
        files.insert("templates/home.html".to_string(), home_html.to_vec());
        files.insert("locales/vi.json".to_string(), vi_json.to_vec());
        files.insert("README.md".to_string(), readme.to_vec());
        files.insert("LICENSE".to_string(), license.to_vec());

        let (checksums, detached) = sign_package_files(
            ExtensionKind::Theme,
            "studio.nordic-sample",
            "1.0.0",
            &files,
            &kp.secret_key_b64,
        )?;
        let sig_bytes =
            serde_json::to_vec_pretty(&detached).map_err(|e| ThemeError::Io(e.to_string()))?;

        let signed_zip = make_zip(&[
            ("theme.toml", toml.as_bytes()),
            ("templates/home.html", home_html),
            ("locales/vi.json", vi_json),
            ("README.md", readme),
            ("LICENSE", license),
            (CHECKSUMS_FILENAME, checksums.as_bytes()),
            (SIGNATURE_FILENAME, &sig_bytes),
        ])?;

        let trusted = vec![TrustedSigningKey {
            key_id: kp.key_id.clone(),
            label: "Studio Nordic Key".to_string(),
            public_key: kp.public_key_b64.clone(),
        }];

        let inspected = inspect_theme_zip(&dir, &signed_zip, "0.1.0", &trusted)?;
        assert_eq!(inspected.manifest.id, "studio.nordic-sample");
        assert_eq!(inspected.manifest.slug, "studio-nordic-sample");
        assert_eq!(inspected.signature.status, SignatureStatus::VerifiedTrusted);
        assert!(inspected.compatibility.compatible);
        assert_eq!(inspected.readme_md.trim(), "# Nordic Sample Theme");
        assert!(inspected.locales.contains_key("vi"));

        let summary = commit_inspected_theme(&dir, &inspected, None)?;
        assert_eq!(summary.id, "studio.nordic-sample");
        assert_eq!(summary.widget_areas.len(), 1);
        let loc_map = resolve_theme_locale(&dir, &summary.slug, "vi");
        assert_eq!(
            loc_map.get("read_more").and_then(|v| v.as_str()),
            Some("Đọc tiếp")
        );

        // Tamper 1 byte in template -> must be hard-rejected!
        let tampered_zip = make_zip(&[
            ("theme.toml", toml.as_bytes()),
            (
                "templates/home.html",
                b"{% extends \"base.html\" %}{% block content %}<h1>EVIL</h1>{% endblock %}",
            ),
            ("locales/vi.json", vi_json),
            ("README.md", readme),
            ("LICENSE", license),
            (CHECKSUMS_FILENAME, checksums.as_bytes()),
            (SIGNATURE_FILENAME, &sig_bytes),
        ])?;
        assert!(inspect_theme_zip(&dir, &tampered_zip, "0.1.0", &trusted).is_err());

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
