-- FerrousCMS Visual Drag-and-Drop Builder & 3D Studio Layouts (PostgreSQL 15+)

CREATE TABLE IF NOT EXISTS theme_layouts (
    theme_slug TEXT NOT NULL,
    target TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    layout_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    custom_css TEXT NOT NULL DEFAULT '',
    updated_at TIMESTAMPTZ NOT NULL,
    updated_by TEXT,
    PRIMARY KEY (theme_slug, target)
);

CREATE TABLE IF NOT EXISTS layout_patterns (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'general',
    description TEXT NOT NULL DEFAULT '',
    row_json JSONB NOT NULL,
    created_by TEXT,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_layout_patterns_category ON layout_patterns(category, updated_at DESC);
