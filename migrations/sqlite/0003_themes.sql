-- FerrousCMS Phase 3 Schema (SQLite 3 WAL)
-- Per-theme Live Customizer settings persistence

CREATE TABLE IF NOT EXISTS theme_settings (
    theme_slug TEXT PRIMARY KEY NOT NULL,
    values_json TEXT NOT NULL DEFAULT '{}',
    updated_at TEXT NOT NULL,
    updated_by TEXT
);
