use crate::cms_models::{BackupFileEntry, BackupManifest, BackupSummary};
use crate::db::DbPool;
use crate::error::CoreError;
use crate::models::CMS_VERSION;
use crate::AppContext;
use chrono::Utc;
use std::fs::File;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

const MAX_ARCHIVE_ENTRIES: usize = 10_000;
const MAX_RESTORE_UNCOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB

pub fn backups_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

pub fn validate_backup_filename(name: &str) -> Result<String, CoreError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed.ends_with(".tar.zst")
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(CoreError::Validation(
            "invalid backup archive filename (must end with .tar.zst and use [A-Za-z0-9._-])"
                .to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn resolve_backup_file(data_dir: &Path, filename: &str) -> Result<PathBuf, CoreError> {
    let clean = validate_backup_filename(filename)?;
    let dir = backups_dir(data_dir);
    let canonical_dir = dir
        .canonicalize()
        .map_err(|_| CoreError::NotFound("backup archive not found".to_string()))?;
    let candidate = dir.join(&clean);
    let canonical_file = candidate
        .canonicalize()
        .map_err(|_| CoreError::NotFound("backup archive not found".to_string()))?;
    if !canonical_file.starts_with(&canonical_dir) || !canonical_file.is_file() {
        return Err(CoreError::Forbidden(
            "backup path escapes backups directory".to_string(),
        ));
    }
    Ok(canonical_file)
}

/// Creates a crash-consistent `.tar.zst` archive containing a database snapshot, `media/` files,
/// and a SHA-256 `manifest.json`.
pub async fn create_backup(
    ctx: &AppContext,
    custom_output: Option<PathBuf>,
) -> Result<BackupSummary, CoreError> {
    let now = Utc::now();
    let dir = backups_dir(&ctx.config.data_dir);
    std::fs::create_dir_all(&dir)?;

    let short_id: String = Uuid::now_v7().to_string().chars().take(8).collect();
    let default_name = format!(
        "ferrous-cms-{}-{}.tar.zst",
        now.format("%Y%m%d-%H%M%S"),
        short_id
    );
    let output_path = custom_output.unwrap_or_else(|| dir.join(&default_name));
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let stage_dir = ctx
        .config
        .data_dir
        .join("tmp")
        .join(format!("backup-stage-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&stage_dir)?;

    let db_driver = ctx.db.driver_name().to_string();
    let db_snapshot_res: Result<(), CoreError> = match &ctx.db {
        DbPool::Sqlite(pool) => {
            let db_snap = stage_dir.join("database.sqlite3");
            let snap_str = db_snap.display().to_string();
            // `VACUUM INTO` produces a 100% consistent standalone snapshot even under active WAL writes.
            sqlx::query("VACUUM INTO ?1")
                .bind(&snap_str)
                .execute(pool)
                .await?;
            Ok(())
        }
        DbPool::Postgres(_) => {
            // Export core settings/users/content metadata snapshot as portable JSON for PostgreSQL
            // (production VPS with pg_dump can pair this with Ferrous Panel's native pg_dump archive).
            let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
            let users = ctx.db.list_users().await?;
            let content_types = ctx.db.list_content_types().await?;
            let entries = ctx
                .db
                .list_entries(None, None, None, None, 10_000, 0)
                .await?;
            let menus = ctx.db.list_menus().await?;
            let dump = serde_json::json!({
                "driver": "postgres",
                "exportedAt": now.to_rfc3339(),
                "settings": settings,
                "users": users,
                "contentTypes": content_types,
                "entries": entries.0,
                "menus": menus,
            });
            std::fs::write(
                stage_dir.join("database-export.json"),
                serde_json::to_vec_pretty(&dump)
                    .map_err(|e| CoreError::Internal(format!("serialize pg export: {e}")))?,
            )?;
            Ok(())
        }
    };

    if let Err(err) = db_snapshot_res {
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(err);
    }

    let data_dir = ctx.config.data_dir.clone();
    let out_clone = output_path.clone();
    let driver_clone = db_driver.clone();
    let summary_res = tokio::task::spawn_blocking(move || {
        pack_backup_blocking(&data_dir, &stage_dir, &out_clone, &driver_clone, now)
    })
    .await
    .map_err(|_| CoreError::Internal("backup packing task panicked".into()))?;

    summary_res
}

fn pack_backup_blocking(
    data_dir: &Path,
    stage_dir: &Path,
    output_path: &Path,
    db_driver: &str,
    created_at: chrono::DateTime<Utc>,
) -> Result<BackupSummary, CoreError> {
    let mut manifest_files: Vec<BackupFileEntry> = Vec::new();
    let mut files_to_pack: Vec<(String, PathBuf)> = Vec::new();

    for name in ["database.sqlite3", "database-export.json"] {
        let p = stage_dir.join(name);
        if p.is_file() {
            let (sz, digest) = file_size_and_sha256(&p)?;
            manifest_files.push(BackupFileEntry {
                path: name.to_string(),
                size_bytes: sz,
                sha256: digest,
            });
            files_to_pack.push((name.to_string(), p));
        }
    }

    let media_dir = data_dir.join("media");
    if media_dir.is_dir() {
        collect_dir_files(
            &media_dir,
            &media_dir,
            "media",
            &mut files_to_pack,
            &mut manifest_files,
        )?;
    }

    let manifest = BackupManifest {
        format_version: 1,
        cms_version: CMS_VERSION.to_string(),
        db_driver: db_driver.to_string(),
        created_at,
        files: manifest_files,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| CoreError::Internal(format!("serialize manifest: {e}")))?;
    let manifest_path = stage_dir.join("manifest.json");
    std::fs::write(&manifest_path, &manifest_bytes)?;

    let out_file = File::create(output_path)?;
    let encoder = zstd::stream::write::Encoder::new(out_file, 3)?;
    let mut tar_builder = tar::Builder::new(encoder);
    tar_builder.append_path_with_name(&manifest_path, "manifest.json")?;
    for (archive_rel, abs_path) in &files_to_pack {
        tar_builder.append_path_with_name(abs_path, archive_rel)?;
    }
    let encoder = tar_builder.into_inner()?;
    encoder.finish()?;

    let _ = std::fs::remove_dir_all(stage_dir);

    let (size_bytes, archive_sha) = file_size_and_sha256(output_path)?;
    let filename = output_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("backup.tar.zst")
        .to_string();

    Ok(BackupSummary {
        filename,
        size_bytes,
        sha256: archive_sha,
        db_driver: db_driver.to_string(),
        created_at,
    })
}

fn collect_dir_files(
    base_dir: &Path,
    cur_dir: &Path,
    prefix: &str,
    out_pack: &mut Vec<(String, PathBuf)>,
    out_manifest: &mut Vec<BackupFileEntry>,
) -> Result<(), CoreError> {
    for entry_res in std::fs::read_dir(cur_dir)? {
        let entry = entry_res?;
        let meta = std::fs::symlink_metadata(entry.path())?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let path = entry.path();
        if meta.is_dir() {
            collect_dir_files(base_dir, &path, prefix, out_pack, out_manifest)?;
        } else if meta.is_file() {
            if out_pack.len() >= MAX_ARCHIVE_ENTRIES {
                return Err(CoreError::Validation(
                    "too many files in media directory for archive".to_string(),
                ));
            }
            let rel = path
                .strip_prefix(base_dir)
                .map_err(|_| CoreError::Internal("strip_prefix failed".into()))?;
            let archive_path = format!("{prefix}/{}", rel.to_string_lossy().replace('\\', "/"));
            let (sz, digest) = file_size_and_sha256(&path)?;
            out_manifest.push(BackupFileEntry {
                path: archive_path.clone(),
                size_bytes: sz,
                sha256: digest,
            });
            out_pack.push((archive_path, path));
        }
    }
    Ok(())
}

pub fn list_backups(data_dir: &Path) -> Result<Vec<BackupSummary>, CoreError> {
    let dir = backups_dir(data_dir);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry_res in std::fs::read_dir(&dir)? {
        let entry = entry_res?;
        let meta = std::fs::symlink_metadata(entry.path())?;
        if !meta.is_file() {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().to_string();
        if !fname.ends_with(".tar.zst") {
            continue;
        }
        let path = entry.path();
        let (size_bytes, sha256) = file_size_and_sha256(&path)?;
        let modified = meta
            .modified()
            .ok()
            .map(chrono::DateTime::<Utc>::from)
            .unwrap_or_else(Utc::now);
        items.push(BackupSummary {
            filename: fname,
            size_bytes,
            sha256,
            db_driver: "archive".to_string(),
            created_at: modified,
        });
    }
    items.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    Ok(items)
}

/// Safely verifies and extracts a `.tar.zst` backup (anti-zip-slip, anti-symlink, SHA-256 manifest
/// verified) and restores `media/` + SQLite database snapshot cleanly.
pub async fn restore_backup(
    ctx: &AppContext,
    archive_path: PathBuf,
) -> Result<BackupManifest, CoreError> {
    let data_dir = ctx.config.data_dir.clone();
    let db_url = ctx.config.database_url.clone();
    let is_sqlite = matches!(ctx.db, DbPool::Sqlite(_));

    if let DbPool::Sqlite(pool) = &ctx.db {
        // Flush and truncate active WAL frames before replacing the underlying SQLite file.
        let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(pool)
            .await;
    }

    tokio::task::spawn_blocking(move || {
        restore_backup_blocking(&data_dir, &archive_path, is_sqlite, &db_url)
    })
    .await
    .map_err(|_| CoreError::Internal("backup restore task panicked".into()))?
}

fn restore_backup_blocking(
    data_dir: &Path,
    archive_path: &Path,
    is_sqlite: bool,
    db_url: &str,
) -> Result<BackupManifest, CoreError> {
    let stage_dir = data_dir
        .join("tmp")
        .join(format!("restore-stage-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&stage_dir)?;

    let extract_res = (|| -> Result<BackupManifest, CoreError> {
        let f = File::open(archive_path)?;
        let decoder = zstd::stream::read::Decoder::new(f)?;
        let mut archive = tar::Archive::new(decoder);

        let mut entry_count = 0usize;
        let mut total_bytes = 0u64;

        for entry_res in archive.entries()? {
            let entry = entry_res?;
            entry_count = entry_count.saturating_add(1);
            if entry_count > MAX_ARCHIVE_ENTRIES {
                return Err(CoreError::Validation(
                    "backup archive exceeds maximum entry count limit".to_string(),
                ));
            }
            let etype = entry.header().entry_type();
            if !(etype.is_file() || etype.is_dir()) {
                return Err(CoreError::Forbidden(
                    "backup archive contains disallowed symlink, hardlink, or special device"
                        .to_string(),
                ));
            }
            let rel_path = entry.path()?.into_owned();
            validate_safe_archive_rel_path(&rel_path)?;
            let header_sz = entry.header().size()?;
            if total_bytes
                .checked_add(header_sz)
                .is_none_or(|sum| sum > MAX_RESTORE_UNCOMPRESSED_BYTES)
            {
                return Err(CoreError::Validation(
                    "backup archive exceeds maximum uncompressed size limit".to_string(),
                ));
            }
            let dst = stage_dir.join(&rel_path);
            if etype.is_dir() {
                std::fs::create_dir_all(&dst)?;
            } else {
                if let Some(parent) = dst.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let remaining = MAX_RESTORE_UNCOMPRESSED_BYTES.saturating_sub(total_bytes);
                let mut out_file = File::create(&dst)?;
                let mut limited = entry.take(remaining.saturating_add(1));
                let written = std::io::copy(&mut limited, &mut out_file)?;
                if written > remaining {
                    return Err(CoreError::Validation(
                        "backup archive actual uncompressed stream exceeds size limit".to_string(),
                    ));
                }
                total_bytes = total_bytes.saturating_add(written);
            }
        }

        let manifest_path = stage_dir.join("manifest.json");
        if !manifest_path.is_file() {
            return Err(CoreError::Validation(
                "backup archive is missing manifest.json".to_string(),
            ));
        }
        let manifest_raw = std::fs::read_to_string(&manifest_path)?;
        let manifest: BackupManifest = serde_json::from_str(&manifest_raw)
            .map_err(|_| CoreError::Validation("invalid backup manifest.json".to_string()))?;

        // Verify SHA-256 checksum of every single file declared in manifest before applying restore.
        for item in &manifest.files {
            validate_safe_archive_rel_path(Path::new(&item.path))?;
            let fpath = stage_dir.join(&item.path);
            if !fpath.is_file() {
                return Err(CoreError::Validation(format!(
                    "manifest file '{}' missing from archive",
                    item.path
                )));
            }
            let (_, actual_sha) = file_size_and_sha256(&fpath)?;
            if !crate::security::ct_eq_str(&actual_sha, &item.sha256) {
                return Err(CoreError::Validation(format!(
                    "SHA-256 checksum mismatch for '{}'",
                    item.path
                )));
            }
        }

        // Restore media files cleanly
        let staged_media = stage_dir.join("media");
        if staged_media.is_dir() {
            let target_media = data_dir.join("media");
            std::fs::create_dir_all(&target_media)?;
            copy_dir_recursive(&staged_media, &target_media)?;
        }

        // Restore SQLite database file if present and target is file-backed SQLite
        let staged_sqlite = stage_dir.join("database.sqlite3");
        if is_sqlite && staged_sqlite.is_file() {
            if let Some(db_file) = sqlite_file_path_from_url(db_url) {
                let tmp_db = db_file.with_extension("sqlite3.restoring");
                std::fs::copy(&staged_sqlite, &tmp_db)?;
                // Remove stale WAL and SHM files so SQLite never replays old WAL frames onto the restored DB!
                let wal_path = PathBuf::from(format!("{}-wal", db_file.display()));
                let shm_path = PathBuf::from(format!("{}-shm", db_file.display()));
                let _ = std::fs::remove_file(&wal_path);
                let _ = std::fs::remove_file(&shm_path);
                std::fs::rename(&tmp_db, &db_file)?;
            }
        }

        Ok(manifest)
    })();

    let _ = std::fs::remove_dir_all(&stage_dir);
    extract_res
}

fn validate_safe_archive_rel_path(rel: &Path) -> Result<(), CoreError> {
    if rel.is_absolute() {
        return Err(CoreError::Forbidden(
            "absolute path in backup archive rejected".to_string(),
        ));
    }
    for comp in rel.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            _ => {
                return Err(CoreError::Forbidden(
                    "path traversal component in backup archive rejected".to_string(),
                ));
            }
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), CoreError> {
    std::fs::create_dir_all(dst)?;
    for entry_res in std::fs::read_dir(src)? {
        let entry = entry_res?;
        let meta = std::fs::symlink_metadata(entry.path())?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let target = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if meta.is_file() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn sqlite_file_path_from_url(url: &str) -> Option<PathBuf> {
    if url.contains(":memory:") || url.contains("mode=memory") {
        return None;
    }
    let without = url
        .strip_prefix("sqlite://")
        .or_else(|| url.strip_prefix("sqlite:"))?;
    let path_str = without.split('?').next()?;
    if path_str.is_empty() {
        None
    } else {
        Some(PathBuf::from(path_str))
    }
}

fn file_size_and_sha256(path: &Path) -> Result<(u64, String), CoreError> {
    use sha2::{Digest as _, Sha256};

    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if let Some(chunk) = buf.get(..n) {
            hasher.update(chunk);
        }
        total = total.saturating_add(u64::try_from(n).unwrap_or(0));
    }
    Ok((total, hex::encode(hasher.finalize())))
}
