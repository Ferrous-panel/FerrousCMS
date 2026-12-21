-- FerrousCMS Phase E2 — Extension Ecosystem, Signing Trust, Registries, Rollback & Circuit Breaker (PostgreSQL)

ALTER TABLE plugins ADD COLUMN IF NOT EXISTS extension_id TEXT NOT NULL DEFAULT '';
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS source_type TEXT NOT NULL DEFAULT 'upload';
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS source_ref TEXT NOT NULL DEFAULT '';
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS signature_status TEXT NOT NULL DEFAULT 'unsigned';
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS signer_key_id TEXT NOT NULL DEFAULT '';
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS checksum_sha256 TEXT NOT NULL DEFAULT '';
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS consecutive_failures INTEGER NOT NULL DEFAULT 0;
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS total_failures INTEGER NOT NULL DEFAULT 0;
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS last_error_at TIMESTAMPTZ;
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS auto_disabled_at TIMESTAMPTZ;
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS previous_version TEXT NOT NULL DEFAULT '';
ALTER TABLE plugins ADD COLUMN IF NOT EXISTS data_preserved BOOLEAN NOT NULL DEFAULT FALSE;

ALTER TABLE orders ADD COLUMN IF NOT EXISTS shipping_provider TEXT NOT NULL DEFAULT 'builtin';
ALTER TABLE orders ADD COLUMN IF NOT EXISTS shipping_service TEXT NOT NULL DEFAULT '';
ALTER TABLE orders ADD COLUMN IF NOT EXISTS shipping_tracking_code TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS installed_themes (
    slug TEXT PRIMARY KEY NOT NULL,
    extension_id TEXT NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    parent_slug TEXT NOT NULL DEFAULT '',
    source_type TEXT NOT NULL DEFAULT 'upload',
    source_ref TEXT NOT NULL DEFAULT '',
    signature_status TEXT NOT NULL DEFAULT 'unsigned',
    signer_key_id TEXT NOT NULL DEFAULT '',
    checksum_sha256 TEXT NOT NULL DEFAULT '',
    previous_version TEXT NOT NULL DEFAULT '',
    manifest_json JSONB NOT NULL,
    status TEXT NOT NULL DEFAULT 'installed',
    installed_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS extension_versions (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    slug TEXT NOT NULL,
    extension_id TEXT NOT NULL,
    version TEXT NOT NULL,
    checksum_sha256 TEXT NOT NULL DEFAULT '',
    signature_status TEXT NOT NULL DEFAULT 'unsigned',
    signer_key_id TEXT NOT NULL DEFAULT '',
    manifest_json JSONB NOT NULL,
    snapshot_path TEXT NOT NULL DEFAULT '',
    is_current BOOLEAN NOT NULL DEFAULT FALSE,
    installed_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_ext_versions_lookup ON extension_versions(kind, slug, installed_at DESC);

CREATE TABLE IF NOT EXISTS extension_registries (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    url TEXT NOT NULL UNIQUE,
    public_key TEXT NOT NULL DEFAULT '',
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    last_synced_at TIMESTAMPTZ,
    last_error TEXT NOT NULL DEFAULT '',
    cached_index_json JSONB,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS trusted_signing_keys (
    id TEXT PRIMARY KEY NOT NULL,
    key_id TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL,
    public_key TEXT NOT NULL,
    added_by TEXT,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS extension_staging (
    stage_id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    slug TEXT NOT NULL,
    extension_id TEXT NOT NULL,
    version TEXT NOT NULL,
    source_type TEXT NOT NULL,
    source_ref TEXT NOT NULL DEFAULT '',
    zip_path TEXT NOT NULL,
    package_sha256 TEXT NOT NULL,
    report_json JSONB NOT NULL,
    created_by TEXT,
    created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_ext_staging_expires ON extension_staging(expires_at);

CREATE TABLE IF NOT EXISTS plugin_cron_runs (
    plugin_id TEXT NOT NULL REFERENCES plugins(id) ON DELETE CASCADE,
    job_name TEXT NOT NULL,
    interval_seconds BIGINT NOT NULL,
    last_run_at TIMESTAMPTZ,
    next_run_at TIMESTAMPTZ NOT NULL,
    last_status TEXT NOT NULL DEFAULT 'pending',
    last_duration_ms BIGINT NOT NULL DEFAULT 0,
    last_error TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (plugin_id, job_name)
);
