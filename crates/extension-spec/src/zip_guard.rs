use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};
use std::path::{Component, Path};

use crate::SpecError;

pub const MAX_LOCALE_FILE_BYTES: usize = 128 * 1024;
pub const MAX_PREVIEW_IMAGE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_PREVIEW_IMAGES: usize = 6;
pub const MAX_TEXT_DOC_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone)]
pub struct SafeZipLimits {
    pub max_compressed_bytes: usize,
    pub max_uncompressed_bytes: u64,
    pub max_entries: usize,
    /// Rejects entries > 64 KiB whose expansion ratio `uncompressed / compressed` exceeds this cap.
    pub max_compression_ratio: u64,
    pub allowed_extensions: &'static [&'static str],
    /// Exact filenames without extensions allowed (e.g. `LICENSE`, `NOTICE`, `README`).
    pub allowed_extensionless_names: &'static [&'static str],
}

pub const THEME_ALLOWED_EXTENSIONS: &[&str] = &[
    "toml", "html", "htm", "css", "js", "json", "svg", "png", "jpg", "jpeg", "webp", "avif",
    "woff2", "md", "txt", "sha256",
];

pub const PLUGIN_ALLOWED_EXTENSIONS: &[&str] = &[
    "toml", "wasm", "json", "md", "txt", "sha256", "png", "jpg", "jpeg", "webp", "avif", "svg",
    "html", "css", "js",
];

pub const EXTENSIONLESS_DOC_NAMES: &[&str] = &["LICENSE", "NOTICE", "README", "CHANGELOG"];

pub fn theme_zip_limits() -> SafeZipLimits {
    SafeZipLimits {
        max_compressed_bytes: 10 * 1024 * 1024,
        max_uncompressed_bytes: 25 * 1024 * 1024,
        max_entries: 250,
        max_compression_ratio: 100,
        allowed_extensions: THEME_ALLOWED_EXTENSIONS,
        allowed_extensionless_names: EXTENSIONLESS_DOC_NAMES,
    }
}

pub fn plugin_zip_limits() -> SafeZipLimits {
    SafeZipLimits {
        max_compressed_bytes: 10 * 1024 * 1024,
        max_uncompressed_bytes: 16 * 1024 * 1024,
        max_entries: 64,
        max_compression_ratio: 100,
        allowed_extensions: PLUGIN_ALLOWED_EXTENSIONS,
        allowed_extensionless_names: EXTENSIONLESS_DOC_NAMES,
    }
}

#[derive(Debug, Clone)]
pub struct SafeExtractedZip {
    /// Normalized POSIX relative paths -> file bytes (optional single wrapper dir stripped).
    pub files: BTreeMap<String, Vec<u8>>,
    pub total_uncompressed_bytes: u64,
}

/// Validates a relative POSIX archive path, rejecting absolute paths, traversal (`..`),
/// Windows drive letters, control characters, and null bytes.
pub fn validate_safe_archive_rel_path(raw: &str) -> Result<String, SpecError> {
    if raw.is_empty()
        || raw.len() > 240
        || raw.contains('\\')
        || raw.contains('\0')
        || raw.starts_with('/')
        || raw.chars().any(char::is_control)
    {
        return Err(SpecError::Security(format!(
            "unsafe archive path '{raw}' rejected"
        )));
    }
    let normalized = raw.trim_start_matches("./");
    if normalized.is_empty() {
        return Err(SpecError::Security("empty archive path".to_string()));
    }
    let path = Path::new(normalized);
    let mut clean_parts = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_str().ok_or_else(|| {
                    SpecError::Security("non-UTF-8 archive path component".to_string())
                })?;
                if s.contains(':') {
                    return Err(SpecError::Security(format!(
                        "colon/drive prefix rejected in archive path '{raw}'"
                    )));
                }
                clean_parts.push(s);
            }
            Component::CurDir => {}
            _ => {
                return Err(SpecError::Security(format!(
                    "path traversal rejected in archive entry '{raw}' (zip-slip blocked)"
                )));
            }
        }
    }
    if clean_parts.is_empty() {
        return Err(SpecError::Security(
            "empty normalized archive path".to_string(),
        ));
    }
    Ok(clean_parts.join("/"))
}

/// Hardened ZIP extractor enforcing:
/// - Compressed size limit
/// - Entry count limit
/// - Anti-symlink (Unix mode `S_IFLNK = 0o120000`)
/// - Anti-zip-slip (`..`, `/`, `\`, drive prefixes)
/// - Extension & filename allowlist
/// - Stream-counted uncompressed byte cap (never trusts ZIP header sizes!)
/// - Compression ratio zip-bomb guard (`uncompressed / compressed > max_compression_ratio` for >64 KiB entries)
/// - Optional single top-level wrapper folder stripping (anchored on `manifest_filename`)
pub fn extract_zip_safely(
    raw_zip: &[u8],
    manifest_filename: &str,
    limits: &SafeZipLimits,
) -> Result<SafeExtractedZip, SpecError> {
    if raw_zip.is_empty() {
        return Err(SpecError::InvalidPackage(
            "ZIP archive is empty".to_string(),
        ));
    }
    if raw_zip.len() > limits.max_compressed_bytes {
        return Err(SpecError::InvalidPackage(format!(
            "ZIP archive exceeds maximum compressed size of {} bytes",
            limits.max_compressed_bytes
        )));
    }

    let mut archive = zip::ZipArchive::new(Cursor::new(raw_zip))
        .map_err(|e| SpecError::InvalidPackage(format!("invalid ZIP archive: {e}")))?;

    if archive.is_empty() {
        return Err(SpecError::InvalidPackage(
            "ZIP archive contains no entries".to_string(),
        ));
    }
    if archive.len() > limits.max_entries {
        return Err(SpecError::Security(format!(
            "ZIP archive exceeds maximum entry limit of {}",
            limits.max_entries
        )));
    }

    let mut raw_entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total_uncompressed: u64 = 0;

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| SpecError::InvalidPackage(format!("ZIP entry error: {e}")))?;

        // Explicitly reject Unix symlinks
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(SpecError::Security(
                    "symlinks inside extension ZIP archives are forbidden".to_string(),
                ));
            }
        }

        let entry_name = entry.name().to_string();
        if entry_name.starts_with("__MACOSX/")
            || entry_name.ends_with("/.DS_Store")
            || entry_name == ".DS_Store"
        {
            continue;
        }

        if entry.is_dir() {
            let trimmed = entry_name.trim_end_matches('/');
            if !trimmed.is_empty() {
                validate_safe_archive_rel_path(trimmed)?;
            }
            continue;
        }

        let clean_name = validate_safe_archive_rel_path(&entry_name)?;
        let path_obj = Path::new(&clean_name);
        let file_name = path_obj
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();

        let ext = path_obj
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase);

        let ext_ok = match ext.as_deref() {
            Some(e) => limits.allowed_extensions.contains(&e),
            None => limits
                .allowed_extensionless_names
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(file_name)),
        };
        if !ext_ok {
            return Err(SpecError::Security(format!(
                "disallowed file type in ZIP entry '{clean_name}'"
            )));
        }

        let compressed_size = entry.compressed_size();
        let remaining = limits
            .max_uncompressed_bytes
            .saturating_sub(total_uncompressed);
        let mut buf = Vec::new();
        (&mut entry)
            .take(remaining.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|e| {
                SpecError::InvalidPackage(format!("failed decompressing '{clean_name}': {e}"))
            })?;

        let actual_len = u64::try_from(buf.len()).unwrap_or(u64::MAX);
        total_uncompressed = total_uncompressed.saturating_add(actual_len);
        if total_uncompressed > limits.max_uncompressed_bytes {
            return Err(SpecError::Security(format!(
                "ZIP uncompressed size exceeds {} bytes limit (zip-bomb blocked)",
                limits.max_uncompressed_bytes
            )));
        }

        // Compression ratio zip-bomb check for non-trivial entries (> 64 KiB)
        if actual_len > 64 * 1024 {
            let suspicious_ratio = actual_len
                .checked_div(compressed_size)
                .map(|ratio| ratio > limits.max_compression_ratio)
                .unwrap_or(true);
            if suspicious_ratio {
                return Err(SpecError::Security(format!(
                    "suspicious compression ratio on '{clean_name}' exceeds {}:1 (zip-bomb blocked)",
                    limits.max_compression_ratio
                )));
            }
        }

        raw_entries.push((clean_name, buf));
    }

    if raw_entries.is_empty() {
        return Err(SpecError::InvalidPackage(
            "ZIP archive contains no payload files".to_string(),
        ));
    }

    // Strip optional single top-level directory wrapper if manifest is nested 1 level deep
    let strip_prefix: Option<String> = if raw_entries.iter().any(|(n, _)| n == manifest_filename) {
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

    let mut files = BTreeMap::new();
    for (name, bytes) in raw_entries {
        let rel = match &strip_prefix {
            Some(pfx) => name.strip_prefix(pfx).unwrap_or(&name).to_string(),
            None => name,
        };
        if !rel.is_empty() && files.insert(rel.clone(), bytes).is_some() {
            return Err(SpecError::Security(format!(
                "duplicate file path '{rel}' inside ZIP archive"
            )));
        }
    }

    Ok(SafeExtractedZip {
        files,
        total_uncompressed_bytes: total_uncompressed,
    })
}

/// Validates and extracts optional `README.md`, `LICENSE`, `locales/*.json`, and `preview/*` metadata
/// from an extracted Spec v1 package.
#[derive(Debug, Clone, Default)]
pub struct ExtractedSpecDocs {
    pub readme_md: String,
    pub license_text: String,
    pub locales: BTreeMap<String, serde_json::Value>,
    pub preview_files: BTreeMap<String, Vec<u8>>,
}

pub fn extract_and_validate_spec_docs(
    files: &BTreeMap<String, Vec<u8>>,
    declared_preview_images: &[String],
) -> Result<ExtractedSpecDocs, SpecError> {
    let mut docs = ExtractedSpecDocs::default();

    for key in ["README.md", "readme.md", "README.txt", "README"] {
        if let Some(bytes) = files.get(key) {
            if bytes.len() > MAX_TEXT_DOC_BYTES {
                return Err(SpecError::InvalidPackage(format!(
                    "{key} exceeds 256 KiB limit"
                )));
            }
            docs.readme_md = std::str::from_utf8(bytes)
                .map_err(|_| SpecError::InvalidPackage(format!("{key} must be valid UTF-8")))?
                .to_string();
            break;
        }
    }

    for key in ["LICENSE", "LICENSE.md", "LICENSE.txt", "license"] {
        if let Some(bytes) = files.get(key) {
            if bytes.len() > MAX_TEXT_DOC_BYTES {
                return Err(SpecError::InvalidPackage(format!(
                    "{key} exceeds 256 KiB limit"
                )));
            }
            docs.license_text = std::str::from_utf8(bytes)
                .map_err(|_| SpecError::InvalidPackage(format!("{key} must be valid UTF-8")))?
                .to_string();
            break;
        }
    }

    // Validate all `locales/<lang>.json` bundles
    for (rel, bytes) in files {
        if let Some(rest) = rel.strip_prefix("locales/") {
            if let Some(code) = rest.strip_suffix(".json") {
                if code.contains('/')
                    || code.len() < 2
                    || code.len() > 8
                    || !code.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
                {
                    return Err(SpecError::InvalidPackage(format!(
                        "invalid locale filename '{rel}'"
                    )));
                }
                if bytes.len() > MAX_LOCALE_FILE_BYTES {
                    return Err(SpecError::InvalidPackage(format!(
                        "locale file '{rel}' exceeds 128 KiB limit"
                    )));
                }
                let parsed: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| {
                    SpecError::InvalidPackage(format!("invalid JSON in locale '{rel}': {e}"))
                })?;
                if !parsed.is_object() {
                    return Err(SpecError::InvalidPackage(format!(
                        "locale file '{rel}' root must be a JSON object"
                    )));
                }
                docs.locales.insert(code.to_string(), parsed);
            }
        }
    }

    // Collect preview images (either declared or inside `preview/`)
    let mut preview_candidates: Vec<String> = declared_preview_images
        .iter()
        .map(|p| p.trim_start_matches('/').to_string())
        .collect();
    for rel in files.keys() {
        if rel.starts_with("preview/") && !preview_candidates.contains(rel) {
            preview_candidates.push(rel.clone());
        }
    }
    if preview_candidates.len() > MAX_PREVIEW_IMAGES {
        return Err(SpecError::InvalidPackage(format!(
            "package may include at most {MAX_PREVIEW_IMAGES} preview images"
        )));
    }
    for rel in preview_candidates {
        let clean = validate_safe_archive_rel_path(&rel)?;
        let ext = Path::new(&clean)
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "avif" | "svg"
        ) {
            return Err(SpecError::InvalidPackage(format!(
                "preview image '{clean}' must be png, jpg, webp, avif, or svg"
            )));
        }
        if let Some(bytes) = files.get(&clean) {
            if bytes.len() > MAX_PREVIEW_IMAGE_BYTES {
                return Err(SpecError::InvalidPackage(format!(
                    "preview image '{clean}' exceeds 2 MiB limit"
                )));
            }
            docs.preview_files.insert(clean, bytes.clone());
        }
    }

    Ok(docs)
}
