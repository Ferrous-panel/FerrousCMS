-- FerrousCMS Phase 3 Schema (PostgreSQL 15+)
-- Per-theme Live Customizer settings persistence

CREATE TABLE IF NOT EXISTS theme_settings (
    theme_slug TEXT PRIMARY KEY NOT NULL,
    values_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    updated_at TIMESTAMPTZ NOT NULL,
    updated_by TEXT
);
