use crate::cms_models::{MediaVariantFile, MediaVariants};
use crate::error::CoreError;
use crate::security::sha256_hex;
use chrono::Utc;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat};
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use tokio::sync::Semaphore;
use uuid::Uuid;

pub const MAX_UPLOAD_BYTES: usize = 16 * 1024 * 1024; // 16 MiB
pub const MAX_IMAGE_DIM: u32 = 8192;
pub const MAX_IMAGE_PIXELS: u64 = 32_000_000;

static MEDIA_SEMAPHORE: OnceLock<Semaphore> = OnceLock::new();

fn media_semaphore() -> &'static Semaphore {
    MEDIA_SEMAPHORE.get_or_init(|| Semaphore::new(4))
}

#[derive(Debug, Clone)]
pub struct ProcessedMediaUpload {
    pub id: String,
    pub filename: String,
    pub storage_path: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub width: i64,
    pub height: i64,
    pub sha256: String,
    pub variants: MediaVariants,
}

/// Validates magic bytes, checks decompression-bomb dimensions, saves the original file under
/// `<data_dir>/media/YYYY/MM/<uuid>.<ext>`, and generates resized + WebP + AVIF variants
/// strictly on Tokio's blocking thread pool (never blocking async workers).
pub async fn process_and_store_image(
    data_dir: PathBuf,
    original_filename: String,
    raw_bytes: Vec<u8>,
) -> Result<ProcessedMediaUpload, CoreError> {
    if raw_bytes.is_empty() {
        return Err(CoreError::Validation("uploaded file is empty".to_string()));
    }
    if raw_bytes.len() > MAX_UPLOAD_BYTES {
        return Err(CoreError::Validation(format!(
            "file exceeds maximum allowed size of {} MiB",
            MAX_UPLOAD_BYTES / (1024 * 1024)
        )));
    }

    let _permit = media_semaphore()
        .acquire()
        .await
        .map_err(|_| CoreError::Internal("media worker semaphore closed".into()))?;

    tokio::task::spawn_blocking(move || {
        process_image_blocking(&data_dir, &original_filename, &raw_bytes)
    })
    .await
    .map_err(|_| CoreError::Internal("media processing task failed".into()))?
}

fn sanitize_display_filename(raw: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("upload");
    let cleaned: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(96)
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('.') {
        "image".to_string()
    } else {
        cleaned
    }
}

fn process_image_blocking(
    data_dir: &Path,
    original_filename: &str,
    raw_bytes: &[u8],
) -> Result<ProcessedMediaUpload, CoreError> {
    // Detect real format strictly from magic bytes (never trust Content-Type or file extension).
    let format = image::guess_format(raw_bytes).map_err(|_| {
        CoreError::Validation(
            "unsupported or invalid image file; allowed formats: PNG, JPEG, WebP, GIF".to_string(),
        )
    })?;

    let (ext, mime) = match format {
        ImageFormat::Png => ("png", "image/png"),
        ImageFormat::Jpeg => ("jpg", "image/jpeg"),
        ImageFormat::WebP => ("webp", "image/webp"),
        ImageFormat::Gif => ("gif", "image/gif"),
        _ => {
            return Err(CoreError::Validation(
                "unsupported image format; only PNG, JPEG, WebP, and GIF are permitted".to_string(),
            ));
        }
    };

    // Inspect dimensions before full decode to block decompression bombs.
    let reader = image::ImageReader::with_format(Cursor::new(raw_bytes), format);
    let (w, h) = reader
        .into_dimensions()
        .map_err(|_| CoreError::Validation("failed to read image dimensions".to_string()))?;
    let pixels = u64::from(w).saturating_mul(u64::from(h));
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM || pixels > MAX_IMAGE_PIXELS {
        return Err(CoreError::Validation(format!(
            "image dimensions {w}x{h} exceed safety limits ({MAX_IMAGE_DIM}px max side, {MAX_IMAGE_PIXELS} max pixels)"
        )));
    }

    let decoded = image::load_from_memory_with_format(raw_bytes, format)
        .map_err(|_| CoreError::Validation("corrupted image payload".to_string()))?;

    let now = Utc::now();
    let rel_dir = now.format("%Y/%m").to_string();
    let media_root = data_dir.join("media");
    let target_dir = media_root.join(&rel_dir);
    std::fs::create_dir_all(&target_dir)?;

    let id = Uuid::now_v7().to_string();
    let orig_rel = format!("{rel_dir}/{id}.{ext}");
    let orig_abs = media_root.join(&orig_rel);
    std::fs::write(&orig_abs, raw_bytes)?;

    let sha = sha256_hex(raw_bytes);
    let mut variants = MediaVariants::default();

    // Generate full-size WebP & AVIF variants
    if let Ok(v) = encode_variant(
        &decoded,
        &media_root,
        &rel_dir,
        &id,
        "orig",
        ImageFormat::WebP,
        "webp",
        "image/webp",
    ) {
        variants.webp = Some(v);
    }
    if let Ok(v) = encode_variant(
        &decoded,
        &media_root,
        &rel_dir,
        &id,
        "orig",
        ImageFormat::Avif,
        "avif",
        "image/avif",
    ) {
        variants.avif = Some(v);
    }

    // Generate responsive resized variants (thumb 320w, medium 800w, large 1600w) without upscaling
    for (tag, max_w) in [("thumb", 320u32), ("medium", 800u32), ("large", 1600u32)] {
        let resized = if w > max_w {
            decoded.resize(max_w, u32::MAX, FilterType::Lanczos3)
        } else {
            continue;
        };
        let webp_v = encode_variant(
            &resized,
            &media_root,
            &rel_dir,
            &id,
            tag,
            ImageFormat::WebP,
            "webp",
            "image/webp",
        )
        .ok();
        let avif_v = encode_variant(
            &resized,
            &media_root,
            &rel_dir,
            &id,
            tag,
            ImageFormat::Avif,
            "avif",
            "image/avif",
        )
        .ok();
        match tag {
            "thumb" => {
                variants.thumb_webp = webp_v;
                variants.thumb_avif = avif_v;
            }
            "medium" => {
                variants.medium_webp = webp_v;
                variants.medium_avif = avif_v;
            }
            "large" => {
                variants.large_webp = webp_v;
                variants.large_avif = avif_v;
            }
            _ => {}
        }
    }

    let size_i64 = i64::try_from(raw_bytes.len())
        .map_err(|_| CoreError::Validation("file size overflow".to_string()))?;
    Ok(ProcessedMediaUpload {
        id,
        filename: sanitize_display_filename(original_filename),
        storage_path: orig_rel,
        mime_type: mime.to_string(),
        size_bytes: size_i64,
        width: i64::from(w),
        height: i64::from(h),
        sha256: sha,
        variants,
    })
}

#[allow(clippy::too_many_arguments)]
fn encode_variant(
    img: &DynamicImage,
    media_root: &Path,
    rel_dir: &str,
    id: &str,
    tag: &str,
    format: ImageFormat,
    ext: &str,
    mime: &str,
) -> Result<MediaVariantFile, CoreError> {
    let mut buf = Cursor::new(Vec::new());
    let (vw, vh) = img.dimensions();
    match format {
        ImageFormat::Avif => {
            let rgba = img.to_rgba8();
            let enc = image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut buf, 8, 72);
            image::ImageEncoder::write_image(
                enc,
                rgba.as_raw(),
                vw,
                vh,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| CoreError::Internal(format!("encode {ext} variant failed: {e}")))?;
        }
        ImageFormat::WebP => {
            let prepared = DynamicImage::ImageRgba8(img.to_rgba8());
            prepared
                .write_to(&mut buf, format)
                .map_err(|e| CoreError::Internal(format!("encode {ext} variant failed: {e}")))?;
        }
        _ => {
            img.write_to(&mut buf, format)
                .map_err(|e| CoreError::Internal(format!("encode {ext} variant failed: {e}")))?;
        }
    }
    let bytes = buf.into_inner();
    let rel_path = format!("{rel_dir}/{id}-{tag}.{ext}");
    let abs_path = media_root.join(&rel_path);
    std::fs::write(&abs_path, &bytes)?;
    Ok(MediaVariantFile {
        url: format!("/media/{rel_path}"),
        path: rel_path,
        width: vw,
        height: vh,
        size_bytes: u64::try_from(bytes.len()).unwrap_or(0),
        mime_type: mime.to_string(),
    })
}

/// Strictly confines a requested relative media path under `<data_dir>/media`, blocking
/// `..`, absolute paths, NUL bytes, and symlink escapes.
pub fn safe_resolve_media_path(data_dir: &Path, rel: &str) -> Result<PathBuf, CoreError> {
    if rel.is_empty() || rel.contains('\0') || rel.contains('\\') {
        return Err(CoreError::Validation("invalid media path".to_string()));
    }
    let clean_rel = rel.trim_start_matches('/');
    let rel_path = Path::new(clean_rel);
    for comp in rel_path.components() {
        match comp {
            Component::Normal(_) => {}
            _ => {
                return Err(CoreError::Forbidden(
                    "path traversal in media path rejected".to_string(),
                ));
            }
        }
    }
    let media_root = data_dir.join("media");
    let canonical_root = media_root
        .canonicalize()
        .map_err(|_| CoreError::NotFound("media asset not found".to_string()))?;
    let target = media_root.join(rel_path);
    let canonical_target = target
        .canonicalize()
        .map_err(|_| CoreError::NotFound("media asset not found".to_string()))?;
    if !canonical_target.starts_with(&canonical_root) || !canonical_target.is_file() {
        return Err(CoreError::Forbidden(
            "media path escapes storage directory".to_string(),
        ));
    }
    Ok(canonical_target)
}

/// Deletes an original media file and all of its generated WebP/AVIF/resized variants safely.
pub fn remove_media_files(data_dir: &Path, storage_path: &str, variants: &MediaVariants) {
    let mut paths = vec![storage_path.to_string()];
    for v in [
        &variants.webp,
        &variants.avif,
        &variants.thumb_webp,
        &variants.thumb_avif,
        &variants.medium_webp,
        &variants.medium_avif,
        &variants.large_webp,
        &variants.large_avif,
    ]
    .into_iter()
    .flatten()
    {
        paths.push(v.path.clone());
    }
    for rel in paths {
        if let Ok(resolved) = safe_resolve_media_path(data_dir, &rel) {
            let _ = std::fs::remove_file(resolved);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[tokio::test]
    async fn processes_png_into_resized_webp_and_avif_and_rejects_svg() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("fcms-media-test-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir)?;

        // Reject SVG/HTML XSS payloads
        let bad = process_and_store_image(
            dir.clone(),
            "evil.svg".to_string(),
            b"<svg onload=alert(1)></svg>".to_vec(),
        )
        .await;
        assert!(bad.is_err());

        // Generate a real 400x300 PNG in memory so thumb (320w) + orig WebP & AVIF are produced
        let img = ImageBuffer::from_fn(400, 300, |x, y| {
            Rgba([
                u8::try_from(x % 256).unwrap_or(0),
                u8::try_from(y % 256).unwrap_or(0),
                180,
                255,
            ])
        });
        let mut png_bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(img)
            .write_to(&mut png_bytes, ImageFormat::Png)
            .map_err(|e| CoreError::Internal(e.to_string()))?;

        let processed = process_and_store_image(
            dir.clone(),
            "hero banner!!.png".to_string(),
            png_bytes.into_inner(),
        )
        .await?;
        assert_eq!(processed.mime_type, "image/png");
        assert_eq!(processed.width, 400);
        assert_eq!(processed.height, 300);
        assert!(processed.variants.webp.is_some());
        assert!(processed.variants.avif.is_some());
        assert!(processed.variants.thumb_webp.is_some());
        assert!(processed.variants.thumb_avif.is_some());

        // Path traversal blocked
        assert!(safe_resolve_media_path(&dir, "../secret.key").is_err());
        assert!(safe_resolve_media_path(&dir, &processed.storage_path).is_ok());

        remove_media_files(&dir, &processed.storage_path, &processed.variants);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
