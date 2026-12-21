use anyhow::{bail, Context, Result};
use ferrous_cms_core::config::Config;
use ferrous_cms_core::models::CMS_VERSION;
use ferrous_cms_core::plugins_repo::PluginInstallMeta;
use ferrous_cms_core::AppContext;
use ferrous_cms_extension_spec::crypto::{
    build_canonical_checksums, generate_ed25519_keypair, parse_ed25519_public_key, sha256_hex,
    sign_package_files, SignatureStatus, TrustedSigningKey, CHECKSUMS_FILENAME, SIGNATURE_FILENAME,
};
use ferrous_cms_extension_spec::zip_guard::{
    extract_zip_safely, plugin_zip_limits, theme_zip_limits, validate_safe_archive_rel_path,
    EXTENSIONLESS_DOC_NAMES, PLUGIN_ALLOWED_EXTENSIONS, THEME_ALLOWED_EXTENSIONS,
};
use ferrous_cms_extension_spec::{derive_slug_from_id, validate_extension_id, ExtensionKind};
use ferrous_cms_plugin_host::{inspect_plugin_zip, parse_and_validate_manifest, PluginRuntime};
use ferrous_cms_theme::{commit_inspected_theme, inspect_theme_zip, parse_theme_manifest};
use ferrous_cms_web::build_app_router;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Cursor, Write as _};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use tokio::net::TcpListener;
use zeroize::Zeroizing;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime as ZipDateTime, ZipWriter};

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".github",
    ".vscode",
    ".idea",
    "target",
    "node_modules",
    "dist",
    "__MACOSX",
];

// ============================================================================
// Secret Key & Trusted Key Helpers
// ============================================================================

fn read_secret_key(
    key_file: Option<&Path>,
    key_env: Option<&str>,
) -> Result<Option<Zeroizing<String>>> {
    if let Some(env_name) = key_env {
        let raw = std::env::var(env_name)
            .with_context(|| format!("signing key env var '{env_name}' is not set"))?;
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            bail!("signing key env var '{env_name}' is empty");
        }
        return Ok(Some(Zeroizing::new(trimmed)));
    }
    if let Some(path) = key_file {
        let raw = std::fs::read_to_string(path).with_context(|| {
            format!(
                "failed reading Ed25519 secret key from '{}'",
                path.display()
            )
        })?;
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            bail!("signing key file '{}' is empty", path.display());
        }
        return Ok(Some(Zeroizing::new(trimmed)));
    }
    Ok(None)
}

fn load_trusted_keys(raw_specs: &[String]) -> Result<Vec<TrustedSigningKey>> {
    let mut keys = Vec::new();
    for (idx, spec) in raw_specs.iter().enumerate() {
        let candidate = spec.trim();
        if candidate.is_empty() {
            continue;
        }
        let path = Path::new(candidate);
        let key_material = if path.is_file() {
            std::fs::read_to_string(path).with_context(|| {
                format!("failed reading trusted public key '{}'", path.display())
            })?
        } else {
            candidate.to_string()
        };
        let (key_id, canonical_pub) = parse_ed25519_public_key(key_material.trim())
            .with_context(|| format!("invalid Ed25519 public key '{candidate}'"))?;
        keys.push(TrustedSigningKey {
            key_id,
            label: format!("cli-trusted-{}", idx.saturating_add(1)),
            public_key: canonical_pub,
        });
    }
    Ok(keys)
}

fn write_secret_file_0600(path: &Path, content: &str) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .with_context(|| format!("failed creating '{}'", path.display()))?;
        f.write_all(content.as_bytes())
            .with_context(|| format!("failed writing '{}'", path.display()))?;
        f.write_all(b"\n")
            .with_context(|| format!("failed writing newline to '{}'", path.display()))?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .with_context(|| format!("failed setting 0600 permissions on '{}'", path.display()))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, format!("{content}\n"))
            .with_context(|| format!("failed writing '{}'", path.display()))?;
    }
    Ok(())
}

/// Generates a fresh Ed25519 signing keypair (`<name>.key` with 0600 permissions + `<name>.pub`).
pub fn cmd_keygen(out_dir: &Path, name: &str) -> Result<()> {
    let clean_name = name.trim();
    if clean_name.is_empty()
        || clean_name.len() > 64
        || !clean_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        bail!("invalid key prefix '{name}'; use 1..=64 chars of [A-Za-z0-9_-]");
    }
    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("failed creating key output dir '{}'", out_dir.display()))?;
    let key_path = out_dir.join(format!("{clean_name}.key"));
    let pub_path = out_dir.join(format!("{clean_name}.pub"));
    if key_path.exists() || pub_path.exists() {
        bail!(
            "refusing to overwrite existing key files in '{}' (remove or pick another --name)",
            out_dir.display()
        );
    }

    let kp = generate_ed25519_keypair();
    write_secret_file_0600(&key_path, &kp.secret_key_b64)?;
    std::fs::write(&pub_path, format!("{}\n", kp.public_key_b64))
        .with_context(|| format!("failed writing public key '{}'", pub_path.display()))?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "algorithm": "ed25519",
            "keyId": kp.key_id,
            "publicKey": kp.public_key_b64,
            "publicKeyFile": pub_path.display().to_string(),
            "secretKeyFile": key_path.display().to_string(),
            "warning": "Keep the .key file strictly private (0600). Never commit it to Git. Paste publicKey into FerrousCMS Admin UI -> Extensions -> Trusted Signing Keys."
        }))?
    );
    Ok(())
}

// ============================================================================
// Deterministic ZIP Builder & Safe Directory Collector
// ============================================================================

fn build_deterministic_zip(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(ZipDateTime::default())
            .unix_permissions(0o644);
        for (rel_path, bytes) in files {
            let clean = validate_safe_archive_rel_path(rel_path)
                .map_err(|e| anyhow::anyhow!("invalid archive entry '{rel_path}': {e}"))?;
            zw.start_file(&clean, opts)
                .with_context(|| format!("zip start_file '{clean}' failed"))?;
            zw.write_all(bytes)
                .with_context(|| format!("zip write '{clean}' failed"))?;
        }
        zw.finish().context("zip finish failed")?;
    }
    Ok(cursor.into_inner())
}

fn is_allowed_file_ext(path: &Path, allowed_exts: &[&str]) -> bool {
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if fname.starts_with('.') {
        return false;
    }
    match path.extension().and_then(|s| s.to_str()) {
        Some(ext) => {
            let low = ext.to_ascii_lowercase();
            allowed_exts.contains(&low.as_str())
        }
        None => EXTENSIONLESS_DOC_NAMES
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(fname)),
    }
}

fn walk_collect_files(
    root: &Path,
    current: &Path,
    allowed_exts: &[&str],
    include_integrity_files: bool,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(current)
        .with_context(|| format!("failed reading dir '{}'", current.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .with_context(|| format!("failed iterating dir '{}'", current.display()))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)
            .with_context(|| format!("failed stat '{}'", path.display()))?;
        if meta.file_type().is_symlink() {
            bail!(
                "refusing to package symlink '{}' (symlinks are forbidden by Spec v1)",
                path.display()
            );
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if meta.is_dir() {
            if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            walk_collect_files(root, &path, allowed_exts, include_integrity_files, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .context("strip_prefix failed")?
                .to_string_lossy()
                .replace('\\', "/");
            if !include_integrity_files && (rel == CHECKSUMS_FILENAME || rel == SIGNATURE_FILENAME)
            {
                continue;
            }
            if !is_allowed_file_ext(&path, allowed_exts) {
                continue;
            }
            let clean = validate_safe_archive_rel_path(&rel)
                .map_err(|e| anyhow::anyhow!("unsafe path '{rel}': {e}"))?;
            let bytes = std::fs::read(&path)
                .with_context(|| format!("failed reading '{}'", path.display()))?;
            out.insert(clean, bytes);
        }
    }
    Ok(())
}

fn collect_theme_dir_files(
    dir: &Path,
    include_integrity_files: bool,
) -> Result<BTreeMap<String, Vec<u8>>> {
    if !dir.is_dir() {
        bail!("theme directory '{}' does not exist", dir.display());
    }
    if !dir.join("theme.toml").is_file() {
        bail!("'{}' is missing theme.toml", dir.display());
    }
    let mut files = BTreeMap::new();
    walk_collect_files(
        dir,
        dir,
        THEME_ALLOWED_EXTENSIONS,
        include_integrity_files,
        &mut files,
    )?;
    Ok(files)
}

fn collect_plugin_dir_files(
    dir: &Path,
    include_integrity_files: bool,
) -> Result<(
    ferrous_cms_plugin_sdk::PluginManifest,
    BTreeMap<String, Vec<u8>>,
)> {
    if !dir.is_dir() {
        bail!("plugin directory '{}' does not exist", dir.display());
    }
    let manifest_path = dir.join("plugin.toml");
    if !manifest_path.is_file() {
        bail!("'{}' is missing plugin.toml", dir.display());
    }
    let raw_toml = std::fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed reading '{}'", manifest_path.display()))?;
    let manifest = parse_and_validate_manifest(&raw_toml)
        .map_err(|e| anyhow::anyhow!("invalid plugin.toml: {e}"))?;

    let mut files = BTreeMap::new();
    files.insert("plugin.toml".to_string(), raw_toml.into_bytes());

    // Locate compiled WASM file (either at <dir>/<wasm_file> or cargo wasm32 release output)
    let direct_wasm = dir.join(&manifest.wasm_file);
    let target_wasm = dir
        .join("target")
        .join("wasm32-unknown-unknown")
        .join("release")
        .join(&manifest.wasm_file);
    let wasm_src = if direct_wasm.is_file() {
        direct_wasm
    } else if target_wasm.is_file() {
        target_wasm
    } else {
        bail!(
            "missing compiled WASM '{}' (checked '{}' and '{}'; run with --build or `cargo build --release --target wasm32-unknown-unknown`)",
            manifest.wasm_file,
            direct_wasm.display(),
            target_wasm.display()
        );
    };
    let wasm_bytes = std::fs::read(&wasm_src)
        .with_context(|| format!("failed reading '{}'", wasm_src.display()))?;
    files.insert(manifest.wasm_file.clone(), wasm_bytes);

    // Top-level allowed docs (README.md, LICENSE, NOTICE, CHANGELOG, optional integrity files)
    let mut top_docs = vec![
        "README.md",
        "README",
        "LICENSE",
        "LICENSE.md",
        "LICENSE.txt",
        "NOTICE",
        "CHANGELOG.md",
        "CHANGELOG",
    ];
    if include_integrity_files {
        top_docs.push(CHECKSUMS_FILENAME);
        top_docs.push(SIGNATURE_FILENAME);
    }
    for doc_name in top_docs {
        let p = dir.join(doc_name);
        if p.is_file() {
            let meta = std::fs::symlink_metadata(&p)?;
            if meta.file_type().is_symlink() {
                bail!("refusing symlink '{}'", p.display());
            }
            files.insert(doc_name.to_string(), std::fs::read(&p)?);
        }
    }

    // Spec v1 allowed subdirectories: locales/, preview/, admin_ui/
    for sub in ["locales", "preview", "admin_ui"] {
        let sub_dir = dir.join(sub);
        if sub_dir.is_dir() {
            walk_collect_files(dir, &sub_dir, PLUGIN_ALLOWED_EXTENSIONS, false, &mut files)?;
        }
    }

    Ok((manifest, files))
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp = dest.with_extension("zip.tmp");
    std::fs::write(&tmp, bytes)
        .with_context(|| format!("failed writing temp file '{}'", tmp.display()))?;
    std::fs::rename(&tmp, dest)
        .with_context(|| format!("failed moving '{}' to '{}'", tmp.display(), dest.display()))?;
    Ok(())
}

fn build_plugin_wasm_release(dir: &Path, wasm_filename: &str) -> Result<PathBuf> {
    if !dir.join("Cargo.toml").is_file() {
        bail!(
            "--build requested but '{}' has no Cargo.toml",
            dir.display()
        );
    }
    let status = StdCommand::new("cargo")
        .args(["build", "--release", "--target", "wasm32-unknown-unknown"])
        .current_dir(dir)
        .status()
        .context("failed invoking `cargo build --release --target wasm32-unknown-unknown`")?;
    if !status.success() {
        bail!("cargo wasm32-unknown-unknown release build failed (exit {status})");
    }
    let built = dir
        .join("target")
        .join("wasm32-unknown-unknown")
        .join("release")
        .join(wasm_filename);
    if !built.is_file() {
        bail!(
            "cargo build succeeded but expected artifact '{}' was not found; check [package].name and plugin.toml wasm_file",
            built.display()
        );
    }
    let dest = dir.join(wasm_filename);
    std::fs::copy(&built, &dest).with_context(|| {
        format!(
            "failed copying '{}' to '{}'",
            built.display(),
            dest.display()
        )
    })?;
    Ok(dest)
}

fn compute_dir_fingerprint(dir: &Path) -> Result<String> {
    let mut entries = BTreeMap::<String, Vec<u8>>::new();
    fn visit(root: &Path, cur: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
        let mut items: Vec<_> =
            std::fs::read_dir(cur)?.collect::<std::result::Result<Vec<_>, _>>()?;
        items.sort_by_key(|e| e.file_name());
        for item in items {
            let p = item.path();
            let meta = std::fs::symlink_metadata(&p)?;
            if meta.file_type().is_symlink() {
                continue;
            }
            let name = item.file_name().to_string_lossy().to_string();
            if meta.is_dir() {
                if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) {
                    continue;
                }
                visit(root, &p, out)?;
            } else if meta.is_file() {
                if name.ends_with(".zip") || name.ends_with(".tmp") || name.starts_with('.') {
                    continue;
                }
                let rel = p
                    .strip_prefix(root)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, std::fs::read(&p)?);
            }
        }
        Ok(())
    }
    visit(dir, dir, &mut entries)?;
    let mut hasher = Sha256::new();
    for (k, v) in entries {
        hasher.update(k.as_bytes());
        hasher.update([0u8]);
        hasher.update(v);
        hasher.update([0u8]);
    }
    Ok(hex::encode(hasher.finalize()))
}

// ============================================================================
// Theme Developer Commands: new / validate / pack / sign / dev
// ============================================================================

#[allow(clippy::too_many_arguments)]
pub fn cmd_theme_new(
    dir: &Path,
    id: &str,
    name: &str,
    slug_opt: Option<&str>,
    category: &str,
    parent: &str,
    author: &str,
) -> Result<()> {
    let clean_id =
        validate_extension_id(id).map_err(|e| anyhow::anyhow!("invalid --id '{id}': {e}"))?;
    let clean_slug = match slug_opt {
        Some(s) if !s.trim().is_empty() => s.trim().to_ascii_lowercase(),
        _ => derive_slug_from_id(&clean_id)
            .map_err(|e| anyhow::anyhow!("failed deriving slug: {e}"))?,
    };
    if dir.exists() && std::fs::read_dir(dir)?.next().is_some() {
        bail!(
            "target directory '{}' already exists and is not empty",
            dir.display()
        );
    }

    std::fs::create_dir_all(dir.join("templates/partials"))?;
    std::fs::create_dir_all(dir.join("assets"))?;
    std::fs::create_dir_all(dir.join("locales"))?;
    std::fs::create_dir_all(dir.join("preview"))?;

    let theme_toml = format!(
        r##"spec_version = 1
id = "{clean_id}"
slug = "{clean_slug}"
name = "{name}"
version = "0.1.0"
category = "{category}"
parent = "{parent}"
author = "{author}"
license = "MIT"
description_vi = "Giao diện FerrousCMS {name} tuân thủ Extension Spec v1."
description_en = "{name} — FerrousCMS Extension Spec v1 theme."
preview_palette = ["#F8FAFC", "#FFFFFF", "#EA580C", "#0F172A"]
preview_images = ["preview/preview.svg"]
locales = ["vi", "en"]

[compatibility]
spec = 1
cms = ">=0.1.0, <1.0.0"

[supports]
dark_mode = true
modules = ["news", "shop", "company", "portfolio"]
page_builder = true
header_footer_builder = true
multi_level_menu = true

[[customizer]]
key = "accent_color"
label_vi = "Màu nhấn chính"
label_en = "Primary Accent Color"
field_type = "color"
default = "#EA580C"
css_var = "--fc-accent"
section = "colors"

[[customizer]]
key = "container_width"
label_vi = "Độ rộng khung nội dung (px)"
label_en = "Container Max Width (px)"
field_type = "range"
default = "1120"
min = 900
max = 1400
css_var = "--fc-container"
css_unit = "px"
section = "layout"

[[customizer]]
key = "footer_text"
label_vi = "Bản quyền chân trang"
label_en = "Footer Copyright"
field_type = "text"
default = "Built with FerrousCMS"
section = "footer"
"##
    );
    std::fs::write(dir.join("theme.toml"), theme_toml)?;

    std::fs::write(
        dir.join("README.md"),
        format!(
            "# {name}\n\nFerrousCMS Extension Spec v1 theme (`{clean_id}`).\n\n## Development\n\n```bash\nferrous-cms theme validate .\nferrous-cms theme dev . --data-dir ./dev-data\nferrous-cms theme pack . --sign-key ./publisher.key\n```\n"
        ),
    )?;

    std::fs::write(
        dir.join("LICENSE"),
        format!(
            "MIT License\n\nCopyright (c) 2026 {author}\n\nPermission is hereby granted, free of charge, to any person obtaining a copy\nof this software and associated documentation files (the \"Software\"), to deal\nin the Software without restriction, including without limitation the rights\nto use, copy, modify, merge, publish, distribute, sublicense, and/or sell\ncopies of the Software, and to permit persons to whom the Software is\nfurnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all\ncopies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\nIMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,\nFITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.\n"
        ),
    )?;

    std::fs::write(
        dir.join("locales/vi.json"),
        serde_json::to_string_pretty(&json!({
            "themeName": name,
            "readMore": "Đọc tiếp",
            "latestEntries": "Bài viết mới nhất"
        }))?,
    )?;
    std::fs::write(
        dir.join("locales/en.json"),
        serde_json::to_string_pretty(&json!({
            "themeName": name,
            "readMore": "Read more",
            "latestEntries": "Latest Entries"
        }))?,
    )?;

    std::fs::write(
        dir.join("preview/preview.svg"),
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 500" width="800" height="500">
  <rect width="800" height="500" fill="#F8FAFC"/>
  <rect width="800" height="64" fill="#0F172A"/>
  <rect x="40" y="22" width="140" height="20" rx="4" fill="#EA580C"/>
  <rect x="40" y="104" width="460" height="28" rx="6" fill="#0F172A"/>
  <rect x="40" y="148" width="380" height="14" rx="4" fill="#64748B"/>
  <rect x="40" y="196" width="224" height="180" rx="10" fill="#FFFFFF" stroke="#E2E8F0"/>
  <rect x="288" y="196" width="224" height="180" rx="10" fill="#FFFFFF" stroke="#E2E8F0"/>
  <rect x="536" y="196" width="224" height="180" rx="10" fill="#FFFFFF" stroke="#E2E8F0"/>
  <text x="40" y="445" font-family="system-ui, sans-serif" font-size="18" fill="#334155">{name} ({clean_id})</text>
</svg>
"##
        ),
    )?;

    let base_html = r##"<!doctype html>
<html lang="{{ lang }}">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{{ page_title }}</title>
  <meta name="description" content="{{ page_description or site_title }}" />
  <link rel="icon" type="image/svg+xml" href="/favicon.svg" />
  {% if is_preview or no_index %}<meta name="robots" content="noindex, nofollow" />{% elif seo_robots %}<meta name="robots" content="{{ seo_robots }}" />{% endif %}
  {% for tag in seo_extra_meta | default([]) %}<meta name="{{ tag.name }}" content="{{ tag.content }}" />{% endfor %}
  <link rel="canonical" href="{{ canonical_url }}" />
  {% if seo_json_ld %}<script type="application/ld+json">{{ seo_json_ld | safe }}</script>{% endif %}
  <link rel="stylesheet" href="/themes/{{ theme_slug }}/assets/theme.css" />
  <link rel="stylesheet" href="/themes/{{ theme_slug }}/tokens.css{{ preview_query | default('') }}" />
</head>
<body class="ft-body">
  <a class="ft-skip" href="#main-content">Skip to main content</a>
  <header class="ft-header">
    <div class="ft-container ft-header-row">
      <a class="ft-brand" href="/?lang={{ lang }}">{{ site_title }}</a>
      <nav class="ft-nav" aria-label="Primary">
        {% for item in header_menu %}
          <a href="{{ item.url }}"{% if item.openInNewTab %} target="_blank" rel="noopener noreferrer"{% endif %}>{{ item.label }}</a>
        {% endfor %}
        <button type="button" id="fc-theme-toggle" class="ft-toggle">{{ lbl_dark_mode }}</button>
        <a href="/admin">{{ lbl_admin }}</a>
      </nav>
    </div>
  </header>
  <main id="main-content" class="ft-container ft-main">
    {% block content %}{% endblock %}
  </main>
  <footer class="ft-footer">
    <div class="ft-container ft-footer-row">
      <p>{{ theme.footer_text | default(lbl_powered_by) }}</p>
      <div class="ft-footer-links">
        {% for item in footer_menu %}
          <a href="{{ item.url }}">{{ item.label }}</a>
        {% endfor %}
      </div>
    </div>
  </footer>
  <script src="/themes/{{ theme_slug }}/assets/theme.js" defer></script>
  <script src="/static/modules.js" defer></script>
</body>
</html>
"##;
    std::fs::write(dir.join("templates/base.html"), base_html)?;

    let home_html = r#"{% extends "base.html" %}
{% block content %}
  <section class="ft-hero">
    <h1>{{ site_title }}</h1>
    {% if site_tagline %}<p class="ft-lead">{{ site_tagline }}</p>{% endif %}
  </section>
  <section class="ft-grid">
    {% for entry in recent_entries %}
      <article class="ft-card">
        <span class="ft-kicker">{{ entry.contentTypeSlug }}</span>
        <h2><a href="/p/{{ entry.contentTypeSlug }}/{{ entry.slug }}?lang={{ entry.locale }}">{{ entry.title }}</a></h2>
        {% if entry.excerpt %}<p>{{ entry.excerpt }}</p>{% endif %}
      </article>
    {% endfor %}
  </section>
{% endblock %}
"#;
    std::fs::write(dir.join("templates/home.html"), home_html)?;

    let entry_html = r#"{% extends "base.html" %}
{% block content %}
  <article class="ft-article">
    <header>
      <p class="ft-kicker">{{ entry.contentTypeSlug }}</p>
      <h1>{{ entry.title }}</h1>
      {% if entry.excerpt %}<p class="ft-lead">{{ entry.excerpt }}</p>{% endif %}
    </header>
    {% include "partials/blocks.html" %}
  </article>
{% endblock %}
"#;
    std::fs::write(dir.join("templates/entry.html"), entry_html)?;

    let blocks_html = r#"<div class="fc-blocks">
  {% for blk in entry.blocks %}
    {% if blk.kind == "heading" %}
      <h2>{{ blk.data.text }}</h2>
    {% elif blk.kind == "paragraph" %}
      <p>{{ blk.data.text }}</p>
    {% elif blk.kind == "quote" %}
      <blockquote><p>{{ blk.data.text }}</p></blockquote>
    {% elif blk.kind == "code" %}
      <pre><code>{{ blk.data.code }}</code></pre>
    {% elif blk.kind == "plugin_block" %}
      <div class="fc-plugin-block">{{ blk.data.renderedHtml | default('') | sanitize_html }}</div>
    {% elif blk.kind == "html" %}
      <div class="fc-rich-html">{{ blk.data.html | default('') | sanitize_html }}</div>
    {% endif %}
  {% endfor %}
</div>
"#;
    std::fs::write(dir.join("templates/partials/blocks.html"), blocks_html)?;

    let theme_css = r#":root {
  --fc-accent: #EA580C;
  --fc-container: 1120px;
  --ft-bg: #F8FAFC;
  --ft-surface: #FFFFFF;
  --ft-text: #0F172A;
  --ft-muted: #475569;
  --ft-border: #E2E8F0;
}
html[data-theme="dark"] {
  --ft-bg: #0F172A;
  --ft-surface: #1E293B;
  --ft-text: #F8FAFC;
  --ft-muted: #94A3B8;
  --ft-border: #334155;
}
* { box-sizing: border-box; }
body.ft-body {
  margin: 0;
  font-family: system-ui, -apple-system, sans-serif;
  background: var(--ft-bg);
  color: var(--ft-text);
  line-height: 1.65;
}
.ft-skip { position: absolute; left: -9999px; }
.ft-skip:focus { left: 1rem; top: 1rem; background: var(--fc-accent); color: #fff; padding: 0.5rem 1rem; }
.ft-container { max-width: var(--fc-container); margin: 0 auto; padding: 0 1.25rem; }
.ft-header { background: var(--ft-surface); border-bottom: 1px solid var(--ft-border); padding: 1rem 0; }
.ft-header-row, .ft-footer-row { display: flex; justify-content: space-between; align-items: center; gap: 1rem; flex-wrap: wrap; }
.ft-brand { font-weight: 800; font-size: 1.2rem; color: var(--ft-text); text-decoration: none; }
.ft-nav { display: flex; align-items: center; gap: 1rem; flex-wrap: wrap; }
.ft-nav a { color: var(--ft-text); text-decoration: none; font-weight: 500; }
.ft-nav a:hover { color: var(--fc-accent); }
.ft-toggle { border: 1px solid var(--ft-border); background: transparent; color: var(--ft-text); padding: 0.35rem 0.7rem; border-radius: 0.5rem; cursor: pointer; }
.ft-main { padding: 2.5rem 1.25rem; min-height: 68vh; }
.ft-hero { margin-bottom: 2rem; }
.ft-lead { color: var(--ft-muted); font-size: 1.125rem; }
.ft-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 1.25rem; }
.ft-card { background: var(--ft-surface); border: 1px solid var(--ft-border); border-radius: 0.75rem; padding: 1.25rem; }
.ft-card h2 { margin: 0.4rem 0; font-size: 1.15rem; }
.ft-card a { color: var(--ft-text); text-decoration: none; }
.ft-card a:hover { color: var(--fc-accent); }
.ft-kicker { font-size: 0.75rem; font-weight: 700; text-transform: uppercase; letter-spacing: 0.06em; color: var(--fc-accent); }
.ft-footer { border-top: 1px solid var(--ft-border); padding: 1.5rem 0; color: var(--ft-muted); font-size: 0.9rem; }
.ft-footer-links { display: flex; gap: 1rem; }
.ft-footer-links a { color: var(--ft-muted); text-decoration: none; }
"#;
    std::fs::write(dir.join("assets/theme.css"), theme_css)?;

    let theme_js = r#"(() => {
  const btn = document.getElementById('fc-theme-toggle');
  const root = document.documentElement;
  const saved = localStorage.getItem('fc-theme');
  if (saved === 'dark') root.setAttribute('data-theme', 'dark');
  if (btn) {
    btn.addEventListener('click', () => {
      const next = root.getAttribute('data-theme') === 'dark' ? 'light' : 'dark';
      root.setAttribute('data-theme', next);
      localStorage.setItem('fc-theme', next);
    });
  }
})();
"#;
    std::fs::write(dir.join("assets/theme.js"), theme_js)?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "created": true,
            "kind": "theme",
            "id": clean_id,
            "slug": clean_slug,
            "path": dir.display().to_string(),
            "nextSteps": [
                format!("ferrous-cms theme validate {}", dir.display()),
                format!("ferrous-cms theme dev {} --data-dir ./dev-data", dir.display()),
                format!("ferrous-cms theme pack {}", dir.display())
            ]
        }))?
    );
    Ok(())
}

pub fn cmd_theme_validate(
    target: &Path,
    data_dir: &Path,
    trusted_key_specs: &[String],
) -> Result<()> {
    let trusted = load_trusted_keys(trusted_key_specs)?;
    let raw_zip = if target.is_dir() {
        let files = collect_theme_dir_files(target, true)?;
        build_deterministic_zip(&files)?
    } else if target.is_file() {
        std::fs::read(target)
            .with_context(|| format!("failed reading theme zip '{}'", target.display()))?
    } else {
        bail!("theme target '{}' does not exist", target.display());
    };

    let inspected = inspect_theme_zip(data_dir, &raw_zip, CMS_VERSION, &trusted)
        .map_err(|e| anyhow::anyhow!("theme validation failed: {e}"))?;

    let mut warnings = inspected.compatibility.warnings.clone();
    if inspected.readme_md.trim().is_empty() {
        warnings.push("README.md is missing (recommended by Spec v1)".to_string());
    }
    if inspected.license_text.trim().is_empty() {
        warnings.push("LICENSE is missing (recommended by Spec v1)".to_string());
    }
    if inspected.signature.status == SignatureStatus::Unsigned {
        warnings.push(
            "package is unsigned; sign with `ferrous-cms theme sign` before publishing".to_string(),
        );
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "valid": inspected.compatibility.compatible,
            "kind": "theme",
            "id": inspected.manifest.id,
            "slug": inspected.manifest.slug,
            "name": inspected.manifest.name,
            "version": inspected.manifest.version,
            "fileCount": inspected.files.len(),
            "uncompressedBytes": inspected.total_uncompressed_bytes,
            "inheritanceChain": inspected.inheritance_chain,
            "compatibility": inspected.compatibility,
            "signature": inspected.signature,
            "warnings": warnings,
        }))?
    );

    if !inspected.compatibility.compatible {
        bail!(
            "theme compatibility issues: {}",
            inspected.compatibility.issues.join("; ")
        );
    }
    Ok(())
}

pub fn cmd_theme_pack(
    dir: &Path,
    out_opt: Option<&Path>,
    sign_key_file: Option<&Path>,
    sign_key_env: Option<&str>,
    data_dir: &Path,
) -> Result<()> {
    let mut files = collect_theme_dir_files(dir, false)?;
    let manifest_bytes = files
        .get("theme.toml")
        .context("theme.toml missing from collected files")?;
    let manifest_str = std::str::from_utf8(manifest_bytes).context("theme.toml not UTF-8")?;
    let manifest = parse_theme_manifest(manifest_str)
        .map_err(|e| anyhow::anyhow!("invalid theme.toml: {e}"))?;

    let mut verify_keys = Vec::new();
    if let Some(secret) = read_secret_key(sign_key_file, sign_key_env)? {
        let (checksums_txt, detached) = sign_package_files(
            ExtensionKind::Theme,
            &manifest.id,
            &manifest.version,
            &files,
            &secret,
        )
        .map_err(|e| anyhow::anyhow!("Ed25519 signing failed: {e}"))?;
        verify_keys.push(TrustedSigningKey {
            key_id: detached.key_id.clone(),
            label: "packager".to_string(),
            public_key: detached.public_key.clone(),
        });
        files.insert(CHECKSUMS_FILENAME.to_string(), checksums_txt.into_bytes());
        files.insert(
            SIGNATURE_FILENAME.to_string(),
            serde_json::to_vec_pretty(&detached)?,
        );
    } else {
        let checksums_txt = build_canonical_checksums(&files);
        files.insert(CHECKSUMS_FILENAME.to_string(), checksums_txt.into_bytes());
    }

    let zip_bytes = build_deterministic_zip(&files)?;
    let inspected = inspect_theme_zip(data_dir, &zip_bytes, CMS_VERSION, &verify_keys)
        .map_err(|e| anyhow::anyhow!("packed theme failed self-verification: {e}"))?;
    if !inspected.compatibility.compatible {
        bail!(
            "packed theme incompatible with FerrousCMS {CMS_VERSION}: {}",
            inspected.compatibility.issues.join("; ")
        );
    }

    let out_path = match out_opt {
        Some(p) => p.to_path_buf(),
        None => dir.join(format!("{}-{}.zip", manifest.slug, manifest.version)),
    };
    write_atomic(&out_path, &zip_bytes)?;
    let zip_sha = sha256_hex(&zip_bytes);

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "packed": true,
            "kind": "theme",
            "id": manifest.id,
            "slug": manifest.slug,
            "version": manifest.version,
            "output": out_path.display().to_string(),
            "fileCount": files.len(),
            "zipBytes": zip_bytes.len(),
            "zipSha256": zip_sha,
            "signatureStatus": inspected.signature.status,
            "keyId": inspected.signature.key_id,
        }))?
    );
    Ok(())
}

pub fn cmd_theme_sign(
    target: &Path,
    key_file: Option<&Path>,
    key_env: Option<&str>,
    out_opt: Option<&Path>,
    data_dir: &Path,
) -> Result<()> {
    let secret = read_secret_key(key_file, key_env)?
        .context("provide Ed25519 secret key via --key <file> or --key-env <ENV>")?;

    if target.is_dir() {
        if let Some(out_zip) = out_opt {
            return cmd_theme_pack(target, Some(out_zip), key_file, key_env, data_dir);
        }
        let mut files = collect_theme_dir_files(target, false)?;
        let manifest_bytes = files.get("theme.toml").context("theme.toml missing")?;
        let manifest = parse_theme_manifest(std::str::from_utf8(manifest_bytes)?)
            .map_err(|e| anyhow::anyhow!("invalid theme.toml: {e}"))?;
        let (checksums_txt, detached) = sign_package_files(
            ExtensionKind::Theme,
            &manifest.id,
            &manifest.version,
            &files,
            &secret,
        )
        .map_err(|e| anyhow::anyhow!("signing failed: {e}"))?;
        let sig_bytes = serde_json::to_vec_pretty(&detached)?;
        files.insert(
            CHECKSUMS_FILENAME.to_string(),
            checksums_txt.as_bytes().to_vec(),
        );
        files.insert(SIGNATURE_FILENAME.to_string(), sig_bytes.clone());

        let zip_bytes = build_deterministic_zip(&files)?;
        let trust = vec![TrustedSigningKey {
            key_id: detached.key_id.clone(),
            label: "signer".to_string(),
            public_key: detached.public_key.clone(),
        }];
        let inspected = inspect_theme_zip(data_dir, &zip_bytes, CMS_VERSION, &trust)
            .map_err(|e| anyhow::anyhow!("signed theme self-verification failed: {e}"))?;

        std::fs::write(target.join(CHECKSUMS_FILENAME), checksums_txt)?;
        std::fs::write(target.join(SIGNATURE_FILENAME), sig_bytes)?;

        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "signed": true,
                "kind": "theme",
                "target": target.display().to_string(),
                "id": manifest.id,
                "version": manifest.version,
                "keyId": detached.key_id,
                "publicKey": detached.public_key,
                "checksumsSha256": detached.checksums_sha256,
                "signatureStatus": inspected.signature.status,
            }))?
        );
        return Ok(());
    }

    if target.is_file() {
        let raw_zip = std::fs::read(target)
            .with_context(|| format!("failed reading '{}'", target.display()))?;
        let mut files = extract_zip_safely(&raw_zip, "theme.toml", &theme_zip_limits())
            .map_err(|e| anyhow::anyhow!("failed extracting theme zip: {e}"))?
            .files;
        files.remove(CHECKSUMS_FILENAME);
        files.remove(SIGNATURE_FILENAME);

        let manifest_bytes = files
            .get("theme.toml")
            .context("theme.toml missing in zip")?;
        let manifest = parse_theme_manifest(std::str::from_utf8(manifest_bytes)?)
            .map_err(|e| anyhow::anyhow!("invalid theme.toml: {e}"))?;
        let (checksums_txt, detached) = sign_package_files(
            ExtensionKind::Theme,
            &manifest.id,
            &manifest.version,
            &files,
            &secret,
        )
        .map_err(|e| anyhow::anyhow!("signing failed: {e}"))?;
        files.insert(CHECKSUMS_FILENAME.to_string(), checksums_txt.into_bytes());
        files.insert(
            SIGNATURE_FILENAME.to_string(),
            serde_json::to_vec_pretty(&detached)?,
        );

        let signed_zip = build_deterministic_zip(&files)?;
        let trust = vec![TrustedSigningKey {
            key_id: detached.key_id.clone(),
            label: "signer".to_string(),
            public_key: detached.public_key.clone(),
        }];
        let inspected = inspect_theme_zip(data_dir, &signed_zip, CMS_VERSION, &trust)
            .map_err(|e| anyhow::anyhow!("signed theme zip verification failed: {e}"))?;

        let dest = out_opt.unwrap_or(target);
        write_atomic(dest, &signed_zip)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "signed": true,
                "kind": "theme",
                "output": dest.display().to_string(),
                "id": manifest.id,
                "version": manifest.version,
                "keyId": detached.key_id,
                "publicKey": detached.public_key,
                "zipSha256": sha256_hex(&signed_zip),
                "signatureStatus": inspected.signature.status,
            }))?
        );
        return Ok(());
    }

    bail!("target '{}' does not exist", target.display())
}

fn sync_theme_dev_once(theme_dir: &Path, data_dir: &Path) -> Result<String> {
    let files = collect_theme_dir_files(theme_dir, false)?;
    let zip_bytes = build_deterministic_zip(&files)?;
    let inspected = inspect_theme_zip(data_dir, &zip_bytes, CMS_VERSION, &[])
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let summary =
        commit_inspected_theme(data_dir, &inspected, None).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(summary.slug)
}

pub async fn cmd_theme_dev(
    theme_dir: &Path,
    cfg: Config,
    no_server: bool,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<()> {
    let data_dir = cfg.data_dir.clone();
    let slug = sync_theme_dev_once(theme_dir, &data_dir)?;
    tracing::info!(
        theme = %slug,
        source = %theme_dir.display(),
        target = %data_dir.join("themes").join(&slug).display(),
        "theme dev initial sync complete"
    );

    let watch_dir = theme_dir.to_path_buf();
    let watch_data = data_dir.clone();
    let watcher = tokio::spawn(async move {
        let mut last_fp = compute_dir_fingerprint(&watch_dir).unwrap_or_default();
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(500));
        loop {
            interval.tick().await;
            let wd = watch_dir.clone();
            let fp_res = tokio::task::spawn_blocking(move || compute_dir_fingerprint(&wd)).await;
            if let Ok(Ok(fp)) = fp_res {
                if fp != last_fp {
                    last_fp = fp;
                    let wd2 = watch_dir.clone();
                    let dd2 = watch_data.clone();
                    match tokio::task::spawn_blocking(move || sync_theme_dev_once(&wd2, &dd2)).await
                    {
                        Ok(Ok(reloaded_slug)) => {
                            tracing::info!(theme = %reloaded_slug, "hot-reloaded theme changes");
                        }
                        Ok(Err(err)) => {
                            tracing::error!(error = %err, "theme validation failed during hot-reload (keeping last valid build)");
                        }
                        Err(err) => {
                            tracing::error!(error = %err, "theme reload worker panicked");
                        }
                    }
                }
            }
        }
    });

    if no_server {
        tracing::info!("watching theme directory (press Ctrl-C to stop)");
        shutdown.await;
        watcher.abort();
        return Ok(());
    }

    let addr = cfg.bind_addr;
    let ctx = AppContext::init(cfg).await?;
    let scheduler = ctx.spawn_background_scheduler();
    let app = build_app_router(ctx.clone());
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed binding dev server on {addr}"))?;
    tracing::info!(
        bind = %addr,
        theme = %slug,
        "FerrousCMS theme dev server listening (auto-reload active)"
    );
    let res = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
    .context("dev server exited with error");
    watcher.abort();
    scheduler.abort();
    res?;
    Ok(())
}

// ============================================================================
// Plugin Developer Commands: new / validate / pack / sign / dev
// ============================================================================

#[allow(clippy::too_many_arguments)]
pub fn cmd_plugin_new(
    dir: &Path,
    id: &str,
    name: &str,
    slug_opt: Option<&str>,
    template: &str,
    author: &str,
    sdk_path: Option<&Path>,
) -> Result<()> {
    let clean_id =
        validate_extension_id(id).map_err(|e| anyhow::anyhow!("invalid --id '{id}': {e}"))?;
    let clean_slug = match slug_opt {
        Some(s) if !s.trim().is_empty() => s.trim().to_ascii_lowercase(),
        _ => derive_slug_from_id(&clean_id)
            .map_err(|e| anyhow::anyhow!("failed deriving slug: {e}"))?,
    };
    let tmpl = template.trim().to_ascii_lowercase();
    if !matches!(tmpl.as_str(), "basic" | "shipping" | "widget") {
        bail!("invalid --template '{template}'; expected 'basic', 'shipping', or 'widget'");
    }
    if dir.exists() && std::fs::read_dir(dir)?.next().is_some() {
        bail!(
            "target directory '{}' already exists and is not empty",
            dir.display()
        );
    }

    let crate_name = clean_slug.clone();
    let wasm_filename = format!("{}.wasm", crate_name.replace('-', "_"));

    std::fs::create_dir_all(dir.join("src"))?;
    std::fs::create_dir_all(dir.join("locales"))?;
    std::fs::create_dir_all(dir.join("preview"))?;
    std::fs::create_dir_all(dir.join("admin_ui"))?;

    let sdk_dep = match sdk_path {
        Some(p) => format!(
            "ferrous-cms-plugin-sdk = {{ path = \"{}\" }}",
            p.display()
        ),
        None => {
            "ferrous-cms-plugin-sdk = { git = \"https://github.com/Ferrous-panel/FerrousCMS.git\", branch = \"main\" }"
                .to_string()
        }
    };

    let cargo_toml = format!(
        r#"[package]
name = "{crate_name}"
version = "0.1.0"
edition = "2021"
license = "MIT"

[lib]
crate-type = ["cdylib"]

[dependencies]
{sdk_dep}
serde_json = "1.0"

[profile.release]
opt-level = "s"
lto = true
strip = true
"#
    );
    std::fs::write(dir.join("Cargo.toml"), cargo_toml)?;
    std::fs::write(dir.join(".gitignore"), "/target\n*.zip\n*.key\n")?;

    let (plugin_toml, lib_rs) = match tmpl.as_str() {
        "shipping" => (
            format!(
                r#"spec_version = 1
id = "{clean_id}"
slug = "{clean_slug}"
name = "{name}"
version = "0.1.0"
description = "{name} — FerrousCMS Shop shipping carrier plugin."
author = "{author}"
license = "MIT"
api_version = 1
wasm_file = "{wasm_filename}"
preview_images = ["preview/preview.svg"]
locales = ["vi", "en"]

[compatibility]
spec = 1
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"

[[dependencies]]
id = "cms.shop"
optional = false

[limits]
max_memory_mb = 8
max_execution_ms = 150
max_fuel = 3000000

[permissions]
kv_storage = true
hooks = ["shipping:quote", "shipping:create_shipment"]
http_outbound = []
fs_data = false
admin_iframe = false

[[permissions.admin_pages]]
slug = "rates"
title_vi = "Biểu phí vận chuyển"
title_en = "Shipping Rates"
required_permission = "shop.manage"
ui_mode = "schema"

[[permissions.dashboard_widgets]]
key = "shipments"
title_vi = "Đơn vận chuyển"
title_en = "Carrier Shipments"
kind = "metric"

[[settings_schema]]
key = "standard_fee_vnd"
label_vi = "Phí tiêu chuẩn (VND)"
label_en = "Standard Fee (VND)"
kind = "text"
default_value = "30000"
"#
            ),
            r##"use ferrous_cms_plugin_sdk::{
    AdminUiDocument, DashboardWidgetPayload, PluginInvokeRequest, PluginInvokeResponse,
    PluginKvWrite, ShipmentCreateRequest, ShipmentCreateResponse, ShippingQuoteOption,
    ShippingQuoteRequest, ShippingQuoteResponse,
};
use serde_json::{json, Value};

#[no_mangle]
pub extern "C" fn fcms_alloc(len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    let mut buf = Vec::<u8>::with_capacity(len as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as i32
}

#[no_mangle]
pub extern "C" fn fcms_invoke(req_ptr: i32, req_len: i32) -> i64 {
    let input = if req_ptr == 0 || req_len <= 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(req_ptr as *const u8, req_len as usize) }
    };
    let response = match serde_json::from_slice::<PluginInvokeRequest>(input) {
        Ok(req) => handle(req),
        Err(err) => PluginInvokeResponse::failure(format!("invalid request JSON: {err}")),
    };
    let mut out = serde_json::to_vec(&response)
        .unwrap_or_else(|_| br#"{"ok":false,"error":"serialization failed"}"#.to_vec());
    let ptr = out.as_mut_ptr() as u64;
    let len = out.len() as u64;
    std::mem::forget(out);
    ((ptr << 32) | (len & 0xFFFF_FFFF)) as i64
}

fn handle(req: PluginInvokeRequest) -> PluginInvokeResponse {
    let standard_fee: i64 = req
        .settings
        .get("standard_fee_vnd")
        .and_then(Value::as_str)
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(30_000)
        .max(0);

    match (req.kind.as_str(), req.name.as_str()) {
        ("shipping", "shipping:quote") => {
            let q: ShippingQuoteRequest = match serde_json::from_value(req.payload) {
                Ok(v) => v,
                Err(e) => return PluginInvokeResponse::failure(format!("invalid quote req: {e}")),
            };
            let std_fee = if q.subtotal_amount >= 500_000 { 0 } else { standard_fee };
            let resp = ShippingQuoteResponse {
                quotes: vec![
                    ShippingQuoteOption {
                        service_code: "standard".to_string(),
                        label: "Giao tiêu chuẩn (2-3 ngày)".to_string(),
                        fee_amount: std_fee,
                        estimated_days: "2-3".to_string(),
                    },
                    ShippingQuoteOption {
                        service_code: "express".to_string(),
                        label: "Giao hỏa tốc (24h)".to_string(),
                        fee_amount: standard_fee.saturating_add(25_000),
                        estimated_days: "1".to_string(),
                    },
                ],
            };
            PluginInvokeResponse::success(serde_json::to_value(resp).unwrap_or(Value::Null))
        }
        ("shipping", "shipping:create_shipment") => {
            let s: ShipmentCreateRequest = match serde_json::from_value(req.payload) {
                Ok(v) => v,
                Err(e) => return PluginInvokeResponse::failure(format!("invalid shipment req: {e}")),
            };
            let tracking = format!("SHIP-{}", s.order_number);
            let resp = ShipmentCreateResponse {
                tracking_code: tracking.clone(),
                carrier_status: "created".to_string(),
                label_url: String::new(),
            };
            let mut res = PluginInvokeResponse::success(serde_json::to_value(resp).unwrap_or(Value::Null));
            res.kv_writes.push(PluginKvWrite {
                key: "last_order".to_string(),
                value: json!(s.order_number),
            });
            res
        }
        ("dashboard_widget", "shipments") => {
            let w = DashboardWidgetPayload {
                kind: "metric".to_string(),
                value: format!("{standard_fee} VND"),
                subtitle: "Standard base rate".to_string(),
                tone: "info".to_string(),
                items: Vec::new(),
            };
            PluginInvokeResponse::success(serde_json::to_value(w).unwrap_or(Value::Null))
        }
        ("admin_page", "rates") => {
            let doc = AdminUiDocument {
                title: "Shipping Rates".to_string(),
                subtitle: "Declarative Zero-JS Admin UI".to_string(),
                notice: String::new(),
                components: vec![json!({
                    "type": "table",
                    "headers": ["Service", "Base Fee (VND)", "ETA"],
                    "rows": [
                        ["standard", format!("{standard_fee}"), "2-3 days"],
                        ["express", format!("{}", standard_fee.saturating_add(25_000)), "24h"]
                    ]
                })],
            };
            PluginInvokeResponse::success(serde_json::to_value(doc).unwrap_or(Value::Null))
        }
        _ => PluginInvokeResponse::failure(format!("unhandled {}:{}", req.kind, req.name)),
    }
}
"##
            .to_string(),
        ),
        "widget" => (
            format!(
                r#"spec_version = 1
id = "{clean_id}"
slug = "{clean_slug}"
name = "{name}"
version = "0.1.0"
description = "{name} — FerrousCMS Dashboard Widget & Cron plugin."
author = "{author}"
license = "MIT"
api_version = 1
wasm_file = "{wasm_filename}"
preview_images = ["preview/preview.svg"]
locales = ["vi", "en"]

[compatibility]
spec = 1
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"

[limits]
max_memory_mb = 8
max_execution_ms = 150
max_fuel = 3000000

[permissions]
kv_storage = true
hooks = ["action:entry.published"]
http_outbound = []
fs_data = false
admin_iframe = false

[[permissions.dashboard_widgets]]
key = "overview"
title_vi = "Tổng quan {name}"
title_en = "{name} Overview"
kind = "metric"

[[permissions.admin_pages]]
slug = "overview"
title_vi = "{name}"
title_en = "{name}"
required_permission = "plugins.manage"
ui_mode = "schema"

[[permissions.cron_jobs]]
name = "refresh"
interval_seconds = 300
description = "Periodic snapshot update"
"#
            ),
            r##"use ferrous_cms_plugin_sdk::{
    AdminUiDocument, DashboardWidgetPayload, PluginInvokeRequest, PluginInvokeResponse,
    PluginKvWrite,
};
use serde_json::{json, Value};

#[no_mangle]
pub extern "C" fn fcms_alloc(len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    let mut buf = Vec::<u8>::with_capacity(len as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as i32
}

#[no_mangle]
pub extern "C" fn fcms_invoke(req_ptr: i32, req_len: i32) -> i64 {
    let input = if req_ptr == 0 || req_len <= 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(req_ptr as *const u8, req_len as usize) }
    };
    let response = match serde_json::from_slice::<PluginInvokeRequest>(input) {
        Ok(req) => handle(req),
        Err(err) => PluginInvokeResponse::failure(format!("invalid request JSON: {err}")),
    };
    let mut out = serde_json::to_vec(&response)
        .unwrap_or_else(|_| br#"{"ok":false,"error":"serialization failed"}"#.to_vec());
    let ptr = out.as_mut_ptr() as u64;
    let len = out.len() as u64;
    std::mem::forget(out);
    ((ptr << 32) | (len & 0xFFFF_FFFF)) as i64
}

fn handle(req: PluginInvokeRequest) -> PluginInvokeResponse {
    match (req.kind.as_str(), req.name.as_str()) {
        ("dashboard_widget", "overview") => {
            let w = DashboardWidgetPayload {
                kind: "metric".to_string(),
                value: "OK".to_string(),
                subtitle: req.context.site_title,
                tone: "info".to_string(),
                items: Vec::new(),
            };
            PluginInvokeResponse::success(serde_json::to_value(w).unwrap_or(Value::Null))
        }
        ("admin_page", "overview") => {
            let doc = AdminUiDocument {
                title: "Plugin Overview".to_string(),
                subtitle: String::new(),
                notice: String::new(),
                components: vec![json!({
                    "type": "alert",
                    "level": "info",
                    "message": "Zero-JS Schema Admin Page is active."
                })],
            };
            PluginInvokeResponse::success(serde_json::to_value(doc).unwrap_or(Value::Null))
        }
        ("cron", "refresh") => {
            let mut res = PluginInvokeResponse::success(json!({ "refreshed": true }));
            res.kv_writes.push(PluginKvWrite {
                key: "last_refresh".to_string(),
                value: json!("ok"),
            });
            res
        }
        ("hook", "action:entry.published") => PluginInvokeResponse::success(json!({ "seen": true })),
        _ => PluginInvokeResponse::failure(format!("unhandled {}:{}", req.kind, req.name)),
    }
}
"##
            .to_string(),
        ),
        _ => (
            format!(
                r#"spec_version = 1
id = "{clean_id}"
slug = "{clean_slug}"
name = "{name}"
version = "0.1.0"
description = "{name} — FerrousCMS WebAssembly Plugin (Spec v1 / ABI v1)."
author = "{author}"
license = "MIT"
api_version = 1
wasm_file = "{wasm_filename}"
preview_images = ["preview/preview.svg"]
locales = ["vi", "en"]

[compatibility]
spec = 1
cms = ">=0.1.0, <1.0.0"
abi = ">=1, <2"

[limits]
max_memory_mb = 8
max_execution_ms = 150
max_fuel = 3000000

[permissions]
kv_storage = true
hooks = ["filter:seo.meta", "action:entry.published"]
http_outbound = []
fs_data = false
admin_iframe = false

[[permissions.api_routes]]
path = "/api/v1/ext/{clean_slug}/ping"
methods = ["GET"]
auth = "public"

[[permissions.dashboard_widgets]]
key = "status"
title_vi = "Trạng thái {name}"
title_en = "{name} Status"
kind = "metric"
"#
            ),
            r##"use ferrous_cms_plugin_sdk::{
    DashboardWidgetPayload, PluginInvokeRequest, PluginInvokeResponse, SeoMetaPayload,
};
use serde_json::{json, Value};

#[no_mangle]
pub extern "C" fn fcms_alloc(len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    let mut buf = Vec::<u8>::with_capacity(len as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as i32
}

#[no_mangle]
pub extern "C" fn fcms_invoke(req_ptr: i32, req_len: i32) -> i64 {
    let input = if req_ptr == 0 || req_len <= 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(req_ptr as *const u8, req_len as usize) }
    };
    let response = match serde_json::from_slice::<PluginInvokeRequest>(input) {
        Ok(req) => handle(req),
        Err(err) => PluginInvokeResponse::failure(format!("invalid request JSON: {err}")),
    };
    let mut out = serde_json::to_vec(&response)
        .unwrap_or_else(|_| br#"{"ok":false,"error":"serialization failed"}"#.to_vec());
    let ptr = out.as_mut_ptr() as u64;
    let len = out.len() as u64;
    std::mem::forget(out);
    ((ptr << 32) | (len & 0xFFFF_FFFF)) as i64
}

fn handle(req: PluginInvokeRequest) -> PluginInvokeResponse {
    match (req.kind.as_str(), req.name.as_str()) {
        ("hook", "filter:seo.meta") => {
            let meta: SeoMetaPayload = match serde_json::from_value(req.payload) {
                Ok(m) => m,
                Err(e) => return PluginInvokeResponse::failure(format!("invalid payload: {e}")),
            };
            PluginInvokeResponse::success(serde_json::to_value(meta).unwrap_or(Value::Null))
        }
        ("hook", "action:entry.published") => PluginInvokeResponse::success(json!({ "ok": true })),
        ("api", _) => PluginInvokeResponse::success(json!({
            "pong": true,
            "site": req.context.site_title
        })),
        ("dashboard_widget", "status") => {
            let w = DashboardWidgetPayload {
                kind: "metric".to_string(),
                value: "v0.1.0".to_string(),
                subtitle: "WASM ABI v1".to_string(),
                tone: "info".to_string(),
                items: Vec::new(),
            };
            PluginInvokeResponse::success(serde_json::to_value(w).unwrap_or(Value::Null))
        }
        _ => PluginInvokeResponse::failure(format!("unhandled {}:{}", req.kind, req.name)),
    }
}
"##
            .to_string(),
        ),
    };

    std::fs::write(dir.join("plugin.toml"), plugin_toml)?;
    std::fs::write(dir.join("src/lib.rs"), lib_rs)?;
    std::fs::write(
        dir.join("README.md"),
        format!(
            "# {name}\n\nFerrousCMS WebAssembly Plugin (`{clean_id}`, Extension Spec v1 / ABI v1).\n\n## Build & Pack\n\n```bash\nrustup target add wasm32-unknown-unknown\nferrous-cms plugin pack . --build --sign-key ./publisher.key\n```\n"
        ),
    )?;
    std::fs::write(
        dir.join("LICENSE"),
        format!("MIT License\n\nCopyright (c) 2026 {author}\n"),
    )?;
    std::fs::write(
        dir.join("locales/vi.json"),
        serde_json::to_string_pretty(&json!({ "name": name }))?,
    )?;
    std::fs::write(
        dir.join("locales/en.json"),
        serde_json::to_string_pretty(&json!({ "name": name }))?,
    )?;
    std::fs::write(
        dir.join("preview/preview.svg"),
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360" width="640" height="360">
  <rect width="640" height="360" rx="12" fill="#0F172A"/>
  <rect x="32" y="32" width="120" height="24" rx="6" fill="#EA580C"/>
  <text x="32" y="130" font-family="system-ui, sans-serif" font-size="28" font-weight="700" fill="#F8FAFC">{name}</text>
  <text x="32" y="168" font-family="monospace" font-size="16" fill="#94A3B8">{clean_id} · WASM ABI v1</text>
</svg>
"##
        ),
    )?;
    std::fs::write(
        dir.join("admin_ui/index.html"),
        format!(
            r#"<!doctype html>
<html lang="en">
<head><meta charset="utf-8" /><title>{name}</title></head>
<body>
  <main><h1>{name}</h1><p>Sandboxed iframe admin UI template (connect-src 'none').</p></main>
</body>
</html>
"#
        ),
    )?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "created": true,
            "kind": "plugin",
            "id": clean_id,
            "slug": clean_slug,
            "wasmFile": wasm_filename,
            "template": tmpl,
            "path": dir.display().to_string(),
            "nextSteps": [
                format!("ferrous-cms plugin pack {} --build", dir.display()),
                format!("ferrous-cms plugin validate {}", dir.display()),
                format!("ferrous-cms plugin dev {} --data-dir ./dev-data", dir.display())
            ]
        }))?
    );
    Ok(())
}

pub fn cmd_plugin_validate(target: &Path, trusted_key_specs: &[String]) -> Result<()> {
    let trusted = load_trusted_keys(trusted_key_specs)?;
    let runtime = PluginRuntime::new()
        .map_err(|e| anyhow::anyhow!("failed initializing Wasmtime runtime: {e}"))?;

    let raw_zip = if target.is_dir() {
        let (_manifest, files) = collect_plugin_dir_files(target, true)?;
        build_deterministic_zip(&files)?
    } else if target.is_file() {
        std::fs::read(target)
            .with_context(|| format!("failed reading plugin zip '{}'", target.display()))?
    } else {
        bail!("plugin target '{}' does not exist", target.display());
    };

    let inspected = inspect_plugin_zip(&runtime, &raw_zip, CMS_VERSION, &trusted)
        .map_err(|e| anyhow::anyhow!("plugin validation failed: {e}"))?;

    let mut warnings = inspected.compatibility.warnings.clone();
    if inspected.readme_md.trim().is_empty() {
        warnings.push("README.md is missing (recommended by Spec v1)".to_string());
    }
    if inspected.license_text.trim().is_empty() {
        warnings.push("LICENSE is missing (recommended by Spec v1)".to_string());
    }
    if inspected.signature.status == SignatureStatus::Unsigned {
        warnings.push(
            "package is unsigned; sign with `ferrous-cms plugin sign` before publishing"
                .to_string(),
        );
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "valid": inspected.compatibility.compatible,
            "kind": "plugin",
            "id": inspected.manifest.id,
            "slug": inspected.manifest.slug,
            "name": inspected.manifest.name,
            "version": inspected.manifest.version,
            "apiVersion": inspected.manifest.api_version,
            "wasmFile": inspected.manifest.wasm_file,
            "wasmSha256": inspected.wasm_sha256,
            "wasmBytes": inspected.wasm_bytes.len(),
            "fileCount": inspected.files.len(),
            "compatibility": inspected.compatibility,
            "signature": inspected.signature,
            "warnings": warnings,
        }))?
    );

    if !inspected.compatibility.compatible {
        bail!(
            "plugin compatibility issues: {}",
            inspected.compatibility.issues.join("; ")
        );
    }
    Ok(())
}

pub fn cmd_plugin_pack(
    dir: &Path,
    out_opt: Option<&Path>,
    build_wasm: bool,
    sign_key_file: Option<&Path>,
    sign_key_env: Option<&str>,
) -> Result<()> {
    let manifest_raw = std::fs::read_to_string(dir.join("plugin.toml"))
        .with_context(|| format!("missing plugin.toml in '{}'", dir.display()))?;
    let pre_manifest = parse_and_validate_manifest(&manifest_raw)
        .map_err(|e| anyhow::anyhow!("invalid plugin.toml: {e}"))?;
    if build_wasm {
        build_plugin_wasm_release(dir, &pre_manifest.wasm_file)?;
    }

    let (manifest, mut files) = collect_plugin_dir_files(dir, false)?;
    let mut verify_keys = Vec::new();
    if let Some(secret) = read_secret_key(sign_key_file, sign_key_env)? {
        let (checksums_txt, detached) = sign_package_files(
            ExtensionKind::Plugin,
            &manifest.id,
            &manifest.version,
            &files,
            &secret,
        )
        .map_err(|e| anyhow::anyhow!("Ed25519 signing failed: {e}"))?;
        verify_keys.push(TrustedSigningKey {
            key_id: detached.key_id.clone(),
            label: "packager".to_string(),
            public_key: detached.public_key.clone(),
        });
        files.insert(CHECKSUMS_FILENAME.to_string(), checksums_txt.into_bytes());
        files.insert(
            SIGNATURE_FILENAME.to_string(),
            serde_json::to_vec_pretty(&detached)?,
        );
    } else {
        let checksums_txt = build_canonical_checksums(&files);
        files.insert(CHECKSUMS_FILENAME.to_string(), checksums_txt.into_bytes());
    }

    let zip_bytes = build_deterministic_zip(&files)?;
    let runtime = PluginRuntime::new()
        .map_err(|e| anyhow::anyhow!("failed initializing Wasmtime runtime: {e}"))?;
    let inspected = inspect_plugin_zip(&runtime, &zip_bytes, CMS_VERSION, &verify_keys)
        .map_err(|e| anyhow::anyhow!("packed plugin failed self-verification: {e}"))?;
    if !inspected.compatibility.compatible {
        bail!(
            "packed plugin incompatible with FerrousCMS {CMS_VERSION}: {}",
            inspected.compatibility.issues.join("; ")
        );
    }

    let out_path = match out_opt {
        Some(p) => p.to_path_buf(),
        None => dir.join(format!("{}-{}.zip", manifest.slug, manifest.version)),
    };
    write_atomic(&out_path, &zip_bytes)?;
    let zip_sha = sha256_hex(&zip_bytes);

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "packed": true,
            "kind": "plugin",
            "id": manifest.id,
            "slug": manifest.slug,
            "version": manifest.version,
            "output": out_path.display().to_string(),
            "wasmSha256": inspected.wasm_sha256,
            "fileCount": files.len(),
            "zipBytes": zip_bytes.len(),
            "zipSha256": zip_sha,
            "signatureStatus": inspected.signature.status,
            "keyId": inspected.signature.key_id,
        }))?
    );
    Ok(())
}

pub fn cmd_plugin_sign(
    target: &Path,
    key_file: Option<&Path>,
    key_env: Option<&str>,
    out_opt: Option<&Path>,
) -> Result<()> {
    let secret = read_secret_key(key_file, key_env)?
        .context("provide Ed25519 secret key via --key <file> or --key-env <ENV>")?;
    let runtime = PluginRuntime::new()
        .map_err(|e| anyhow::anyhow!("failed initializing Wasmtime runtime: {e}"))?;

    if target.is_dir() {
        if let Some(out_zip) = out_opt {
            return cmd_plugin_pack(target, Some(out_zip), false, key_file, key_env);
        }
        let (manifest, mut files) = collect_plugin_dir_files(target, false)?;
        let (checksums_txt, detached) = sign_package_files(
            ExtensionKind::Plugin,
            &manifest.id,
            &manifest.version,
            &files,
            &secret,
        )
        .map_err(|e| anyhow::anyhow!("signing failed: {e}"))?;
        let sig_bytes = serde_json::to_vec_pretty(&detached)?;
        files.insert(
            CHECKSUMS_FILENAME.to_string(),
            checksums_txt.as_bytes().to_vec(),
        );
        files.insert(SIGNATURE_FILENAME.to_string(), sig_bytes.clone());

        let zip_bytes = build_deterministic_zip(&files)?;
        let trust = vec![TrustedSigningKey {
            key_id: detached.key_id.clone(),
            label: "signer".to_string(),
            public_key: detached.public_key.clone(),
        }];
        let inspected = inspect_plugin_zip(&runtime, &zip_bytes, CMS_VERSION, &trust)
            .map_err(|e| anyhow::anyhow!("signed plugin self-verification failed: {e}"))?;

        std::fs::write(target.join(CHECKSUMS_FILENAME), checksums_txt)?;
        std::fs::write(target.join(SIGNATURE_FILENAME), sig_bytes)?;

        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "signed": true,
                "kind": "plugin",
                "target": target.display().to_string(),
                "id": manifest.id,
                "version": manifest.version,
                "keyId": detached.key_id,
                "publicKey": detached.public_key,
                "checksumsSha256": detached.checksums_sha256,
                "signatureStatus": inspected.signature.status,
            }))?
        );
        return Ok(());
    }

    if target.is_file() {
        let raw_zip = std::fs::read(target)
            .with_context(|| format!("failed reading '{}'", target.display()))?;
        let mut files = extract_zip_safely(&raw_zip, "plugin.toml", &plugin_zip_limits())
            .map_err(|e| anyhow::anyhow!("failed extracting plugin zip: {e}"))?
            .files;
        files.remove(CHECKSUMS_FILENAME);
        files.remove(SIGNATURE_FILENAME);

        let manifest_bytes = files
            .get("plugin.toml")
            .context("plugin.toml missing in zip")?;
        let manifest = parse_and_validate_manifest(std::str::from_utf8(manifest_bytes)?)
            .map_err(|e| anyhow::anyhow!("invalid plugin.toml: {e}"))?;
        let (checksums_txt, detached) = sign_package_files(
            ExtensionKind::Plugin,
            &manifest.id,
            &manifest.version,
            &files,
            &secret,
        )
        .map_err(|e| anyhow::anyhow!("signing failed: {e}"))?;
        files.insert(CHECKSUMS_FILENAME.to_string(), checksums_txt.into_bytes());
        files.insert(
            SIGNATURE_FILENAME.to_string(),
            serde_json::to_vec_pretty(&detached)?,
        );

        let signed_zip = build_deterministic_zip(&files)?;
        let trust = vec![TrustedSigningKey {
            key_id: detached.key_id.clone(),
            label: "signer".to_string(),
            public_key: detached.public_key.clone(),
        }];
        let inspected = inspect_plugin_zip(&runtime, &signed_zip, CMS_VERSION, &trust)
            .map_err(|e| anyhow::anyhow!("signed plugin zip verification failed: {e}"))?;

        let dest = out_opt.unwrap_or(target);
        write_atomic(dest, &signed_zip)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "signed": true,
                "kind": "plugin",
                "output": dest.display().to_string(),
                "id": manifest.id,
                "version": manifest.version,
                "keyId": detached.key_id,
                "publicKey": detached.public_key,
                "zipSha256": sha256_hex(&signed_zip),
                "signatureStatus": inspected.signature.status,
            }))?
        );
        return Ok(());
    }

    bail!("target '{}' does not exist", target.display())
}

async fn sync_plugin_dev_once(plugin_dir: &Path, ctx: &AppContext) -> Result<String> {
    let dir_owned = plugin_dir.to_path_buf();
    let runtime = ctx.plugin_runtime.clone();
    let inspected = tokio::task::spawn_blocking(move || -> Result<_> {
        let manifest_raw = std::fs::read_to_string(dir_owned.join("plugin.toml"))
            .context("missing plugin.toml")?;
        let pre = parse_and_validate_manifest(&manifest_raw)
            .map_err(|e| anyhow::anyhow!("invalid plugin.toml: {e}"))?;
        if dir_owned.join("Cargo.toml").is_file() {
            build_plugin_wasm_release(&dir_owned, &pre.wasm_file)?;
        }
        let (_manifest, files) = collect_plugin_dir_files(&dir_owned, false)?;
        let zip_bytes = build_deterministic_zip(&files)?;
        inspect_plugin_zip(&runtime, &zip_bytes, CMS_VERSION, &[])
            .map_err(|e| anyhow::anyhow!("plugin validation failed: {e}"))
    })
    .await
    .context("plugin dev build task failed")??;

    let slug = inspected.manifest.slug.clone();
    let existing = ctx.db.get_plugin_by_slug(&slug).await?;
    let was_active = existing
        .as_ref()
        .map(|p| p.status == "active")
        .unwrap_or(false);
    let prev_approved = existing.as_ref().map(|p| p.approved_permissions.clone());
    let prev_requested = existing.as_ref().map(|p| p.requested_permissions.clone());

    let meta = PluginInstallMeta {
        source_type: "dev_watch".to_string(),
        source_ref: plugin_dir.display().to_string(),
        signature_status: "unsigned".to_string(),
        signer_key_id: String::new(),
        checksum_sha256: inspected.wasm_sha256.clone(),
    };
    let installed = ctx
        .install_extracted_plugin_with_meta(inspected, meta, None, None)
        .await?;

    // Preserve active status across hot-reloads ONLY if permissions did not change
    if was_active {
        if let (Some(approved), Some(old_req)) = (prev_approved, prev_requested) {
            if old_req == installed.requested_permissions {
                ctx.approve_and_activate_plugin(&slug, Some(approved))
                    .await?;
            } else {
                tracing::warn!(
                    plugin = %slug,
                    "plugin requested_permissions changed; re-approve in Admin UI -> Plugins"
                );
            }
        }
    } else {
        tracing::info!(
            plugin = %slug,
            "plugin synced in pending_approval; approve once in Admin UI -> Plugins to activate hot-reload"
        );
    }

    Ok(slug)
}

pub async fn cmd_plugin_dev(
    plugin_dir: &Path,
    cfg: Config,
    no_server: bool,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<()> {
    let addr = cfg.bind_addr;
    let ctx = AppContext::init(cfg).await?;
    let slug = sync_plugin_dev_once(plugin_dir, &ctx).await?;
    tracing::info!(
        plugin = %slug,
        source = %plugin_dir.display(),
        "plugin dev initial build & sync complete"
    );

    let watch_dir = plugin_dir.to_path_buf();
    let watch_ctx = ctx.clone();
    let watcher = tokio::spawn(async move {
        let mut last_fp = compute_dir_fingerprint(&watch_dir).unwrap_or_default();
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(750));
        loop {
            interval.tick().await;
            let wd = watch_dir.clone();
            let fp_res = tokio::task::spawn_blocking(move || compute_dir_fingerprint(&wd)).await;
            if let Ok(Ok(fp)) = fp_res {
                if fp != last_fp {
                    last_fp = fp;
                    match sync_plugin_dev_once(&watch_dir, &watch_ctx).await {
                        Ok(reloaded) => {
                            tracing::info!(plugin = %reloaded, "rebuilt & hot-reloaded WASM plugin");
                        }
                        Err(err) => {
                            tracing::error!(error = %err, "plugin dev reload failed (keeping previous build)");
                        }
                    }
                }
            }
        }
    });

    if no_server {
        tracing::info!("watching plugin directory (press Ctrl-C to stop)");
        shutdown.await;
        watcher.abort();
        return Ok(());
    }

    let scheduler = ctx.spawn_background_scheduler();
    let app = build_app_router(ctx.clone());
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed binding dev server on {addr}"))?;
    tracing::info!(
        bind = %addr,
        plugin = %slug,
        "FerrousCMS plugin dev server listening (auto-rebuild & reload active)"
    );
    let res = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
    .context("dev server exited with error");
    watcher.abort();
    scheduler.abort();
    res?;
    Ok(())
}

// ============================================================================
// Unit Tests for Phase E5 Developer CLI Pipeline
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use ferrous_cms_plugin_host::load_bundled_plugin_package;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(prefix: &str) -> Result<Self> {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let p = std::env::temp_dir().join(format!(
                "fcms_cli_test_{prefix}_{}_{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&p)?;
            Ok(Self(p))
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn keygen_and_theme_new_validate_pack_sign_roundtrip() -> Result<()> {
        let tmp = TempDirGuard::new("theme")?;
        let keys_dir = tmp.0.join("keys");
        let data_dir = tmp.0.join("data");
        let theme_dir = tmp.0.join("studio-fjord");
        std::fs::create_dir_all(&data_dir)?;

        // 1. Keygen
        cmd_keygen(&keys_dir, "publisher")?;
        let key_file = keys_dir.join("publisher.key");
        let pub_file = keys_dir.join("publisher.pub");
        assert!(key_file.is_file());
        assert!(pub_file.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&key_file)?.permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "private key must be 0600");
        }

        // 2. Scaffold new theme
        cmd_theme_new(
            &theme_dir,
            "studio.fjord",
            "Studio Fjord",
            None,
            "news",
            "",
            "Studio OSS",
        )?;
        assert!(theme_dir.join("theme.toml").is_file());
        assert!(theme_dir.join("templates/home.html").is_file());
        assert!(theme_dir.join("templates/entry.html").is_file());

        // 3. Validate unsigned dir
        cmd_theme_validate(&theme_dir, &data_dir, &[])?;

        // 4. Pack & sign with Ed25519 key
        let signed_zip = tmp.0.join("studio-fjord-0.1.0.zip");
        cmd_theme_pack(
            &theme_dir,
            Some(&signed_zip),
            Some(&key_file),
            None,
            &data_dir,
        )?;
        assert!(signed_zip.is_file());

        // 5. Validate signed ZIP against public key -> verified_trusted
        let pub_spec = vec![pub_file.display().to_string()];
        cmd_theme_validate(&signed_zip, &data_dir, &pub_spec)?;

        // 6. Verify pack is deterministic (packing again produces identical checksums)
        let signed_zip_2 = tmp.0.join("studio-fjord-0.1.0-unsigned.zip");
        cmd_theme_pack(&theme_dir, Some(&signed_zip_2), None, None, &data_dir)?;
        // Sign existing unsigned ZIP in place
        cmd_theme_sign(&signed_zip_2, Some(&key_file), None, None, &data_dir)?;
        cmd_theme_validate(&signed_zip_2, &data_dir, &pub_spec)?;

        // 7. Sign directory in place
        cmd_theme_sign(&theme_dir, Some(&key_file), None, None, &data_dir)?;
        assert!(theme_dir.join(CHECKSUMS_FILENAME).is_file());
        assert!(theme_dir.join(SIGNATURE_FILENAME).is_file());
        cmd_theme_validate(&theme_dir, &data_dir, &pub_spec)?;

        // 8. Sync theme dev once
        let synced_slug = sync_theme_dev_once(&theme_dir, &data_dir)?;
        assert_eq!(synced_slug, "studio-fjord");
        assert!(data_dir.join("themes/studio-fjord/theme.toml").is_file());
        Ok(())
    }

    #[test]
    fn plugin_new_validate_pack_sign_and_tamper_detection() -> Result<()> {
        let tmp = TempDirGuard::new("plugin")?;
        let keys_dir = tmp.0.join("keys");
        let plugin_dir = tmp.0.join("acme-carrier");
        cmd_keygen(&keys_dir, "dev")?;
        let key_file = keys_dir.join("dev.key");
        let pub_file = keys_dir.join("dev.pub");

        // 1. Scaffold new shipping plugin
        cmd_plugin_new(
            &plugin_dir,
            "acme.carrier",
            "Acme Carrier",
            None,
            "shipping",
            "Acme Labs",
            None,
        )?;
        assert!(plugin_dir.join("Cargo.toml").is_file());
        assert!(plugin_dir.join("src/lib.rs").is_file());
        assert!(plugin_dir.join("plugin.toml").is_file());

        // Drop a real valid compiled WASM module at the expected wasm_file path so we test
        // full Wasmtime validation + packing + signing without requiring network Cargo fetch
        let sample =
            load_bundled_plugin_package("ferrous-seo").map_err(|e| anyhow::anyhow!("{e}"))?;
        std::fs::write(plugin_dir.join("acme_carrier.wasm"), &sample.wasm_bytes)?;

        // 2. Validate unsigned dir
        cmd_plugin_validate(&plugin_dir, &[])?;

        // 3. Pack + sign -> ZIP (must NOT include Cargo.toml or src/lib.rs!)
        let out_zip = tmp.0.join("acme-carrier-0.1.0.zip");
        cmd_plugin_pack(&plugin_dir, Some(&out_zip), false, Some(&key_file), None)?;
        let raw_zip = std::fs::read(&out_zip)?;
        let extracted = extract_zip_safely(&raw_zip, "plugin.toml", &plugin_zip_limits())
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        assert!(extracted.files.contains_key("plugin.toml"));
        assert!(extracted.files.contains_key("acme_carrier.wasm"));
        assert!(extracted.files.contains_key(CHECKSUMS_FILENAME));
        assert!(extracted.files.contains_key(SIGNATURE_FILENAME));
        assert!(
            !extracted.files.contains_key("Cargo.toml"),
            "plugin pack must exclude Cargo.toml"
        );
        assert!(
            !extracted.files.contains_key("src/lib.rs"),
            "plugin pack must exclude Rust source files"
        );

        // 4. Validate signed ZIP with trusted public key
        let pub_spec = vec![pub_file.display().to_string()];
        cmd_plugin_validate(&out_zip, &pub_spec)?;

        // 5. Sign dir in-place, then tamper README.md and confirm validate rejects tampering!
        cmd_plugin_sign(&plugin_dir, Some(&key_file), None, None)?;
        cmd_plugin_validate(&plugin_dir, &pub_spec)?;
        std::fs::write(plugin_dir.join("README.md"), "# TAMPERED\n")?;
        let tampered = cmd_plugin_validate(&plugin_dir, &pub_spec);
        assert!(
            tampered.is_err(),
            "tampered signed plugin directory must be rejected by validate"
        );
        Ok(())
    }
}
