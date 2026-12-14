-- FerrousCMS Phase 2 Schema (SQLite 3 WAL)
-- Dynamic Content Types, Entries, Blocks, Revisions, Relations, Preview Tokens,
-- Taxonomies, Terms, Media Library, Menus, Webhooks & FTS5 Search

CREATE TABLE IF NOT EXISTS content_types (
    id TEXT PRIMARY KEY NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    name_json TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    module_owner TEXT NOT NULL DEFAULT 'core',
    has_archive INTEGER NOT NULL DEFAULT 1,
    url_prefix TEXT NOT NULL DEFAULT 'p',
    schema_json TEXT NOT NULL DEFAULT '[]',
    icon TEXT NOT NULL DEFAULT 'file-text',
    is_system INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS media_items (
    id TEXT PRIMARY KEY NOT NULL,
    filename TEXT NOT NULL,
    storage_path TEXT NOT NULL UNIQUE,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    width INTEGER NOT NULL DEFAULT 0,
    height INTEGER NOT NULL DEFAULT 0,
    sha256 TEXT NOT NULL,
    alt_json TEXT NOT NULL DEFAULT '{}',
    caption_json TEXT NOT NULL DEFAULT '{}',
    variants_json TEXT NOT NULL DEFAULT '{}',
    uploaded_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_media_items_created_at ON media_items (created_at DESC);

CREATE TABLE IF NOT EXISTS entries (
    id TEXT PRIMARY KEY NOT NULL,
    content_type_id TEXT NOT NULL REFERENCES content_types(id) ON DELETE RESTRICT,
    translation_group_id TEXT NOT NULL,
    locale TEXT NOT NULL DEFAULT 'vi',
    slug TEXT NOT NULL,
    title TEXT NOT NULL,
    excerpt TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'draft',
    blocks_json TEXT NOT NULL DEFAULT '[]',
    fields_json TEXT NOT NULL DEFAULT '{}',
    seo_json TEXT NOT NULL DEFAULT '{}',
    plain_text TEXT NOT NULL DEFAULT '',
    featured_media_id TEXT REFERENCES media_items(id) ON DELETE SET NULL,
    author_id TEXT REFERENCES users(id) ON DELETE SET NULL,
    is_featured INTEGER NOT NULL DEFAULT 0,
    published_at TEXT,
    scheduled_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (content_type_id, locale, slug)
);

CREATE INDEX IF NOT EXISTS idx_entries_status_pub ON entries (status, published_at DESC);
CREATE INDEX IF NOT EXISTS idx_entries_scheduled ON entries (status, scheduled_at);
CREATE INDEX IF NOT EXISTS idx_entries_type_locale ON entries (content_type_id, locale);
CREATE INDEX IF NOT EXISTS idx_entries_translation_group ON entries (translation_group_id);

CREATE VIRTUAL TABLE IF NOT EXISTS entries_fts USING fts5(
    entry_id UNINDEXED,
    locale UNINDEXED,
    title,
    excerpt,
    plain_text,
    tokenize='unicode61'
);

CREATE TABLE IF NOT EXISTS entry_revisions (
    id TEXT PRIMARY KEY NOT NULL,
    entry_id TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    version_num INTEGER NOT NULL,
    title TEXT NOT NULL,
    excerpt TEXT NOT NULL DEFAULT '',
    blocks_json TEXT NOT NULL DEFAULT '[]',
    fields_json TEXT NOT NULL DEFAULT '{}',
    seo_json TEXT NOT NULL DEFAULT '{}',
    change_note TEXT NOT NULL DEFAULT '',
    created_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    UNIQUE (entry_id, version_num)
);

CREATE INDEX IF NOT EXISTS idx_entry_revisions_entry ON entry_revisions (entry_id, version_num DESC);

CREATE TABLE IF NOT EXISTS entry_relations (
    id TEXT PRIMARY KEY NOT NULL,
    source_entry_id TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    target_entry_id TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    field_key TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_entry_relations_source ON entry_relations (source_entry_id, field_key);

CREATE TABLE IF NOT EXISTS entry_preview_tokens (
    id TEXT PRIMARY KEY NOT NULL,
    entry_id TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    expires_at TEXT NOT NULL,
    created_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS taxonomies (
    id TEXT PRIMARY KEY NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    name_json TEXT NOT NULL,
    hierarchical INTEGER NOT NULL DEFAULT 0,
    content_type_slugs_json TEXT NOT NULL DEFAULT '["post"]',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS terms (
    id TEXT PRIMARY KEY NOT NULL,
    taxonomy_id TEXT NOT NULL REFERENCES taxonomies(id) ON DELETE CASCADE,
    locale TEXT NOT NULL DEFAULT 'vi',
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    parent_id TEXT REFERENCES terms(id) ON DELETE SET NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE (taxonomy_id, locale, slug)
);

CREATE INDEX IF NOT EXISTS idx_terms_tax_locale ON terms (taxonomy_id, locale);

CREATE TABLE IF NOT EXISTS entry_terms (
    entry_id TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    term_id TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
    PRIMARY KEY (entry_id, term_id)
);

CREATE TABLE IF NOT EXISTS menus (
    id TEXT PRIMARY KEY NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    location TEXT NOT NULL DEFAULT 'header',
    locale TEXT NOT NULL DEFAULT 'vi',
    items_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS webhooks (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    target_url TEXT NOT NULL,
    secret_enc TEXT NOT NULL,
    events_json TEXT NOT NULL DEFAULT '[]',
    is_active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS webhook_deliveries (
    id TEXT PRIMARY KEY NOT NULL,
    webhook_id TEXT NOT NULL REFERENCES webhooks(id) ON DELETE CASCADE,
    event_name TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    attempt INTEGER NOT NULL DEFAULT 1,
    status_code INTEGER,
    response_snippet TEXT NOT NULL DEFAULT '',
    delivered_at TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_webhook_deliveries_wh ON webhook_deliveries (webhook_id, created_at DESC);

-- Seed core built-in Content Types & Taxonomies
INSERT OR IGNORE INTO content_types (id, slug, name_json, description, module_owner, has_archive, url_prefix, schema_json, icon, is_system, created_at, updated_at) VALUES
    ('ct_post', 'post', '{"vi":"Bài viết / Tin tức","en":"Post / Article"}', 'Standard editorial post and blog article', 'news', 1, 'post', '[{"key":"reading_minutes","labelVi":"Thời gian đọc (phút)","labelEn":"Reading Time (min)","fieldType":"number","required":false,"options":[]},{"key":"source_name","labelVi":"Nguồn tin","labelEn":"Source","fieldType":"text","required":false,"options":[]}]', 'newspaper', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
    ('ct_page', 'page', '{"vi":"Trang tĩnh","en":"Static Page"}', 'Standalone informational or landing page', 'core', 0, 'page', '[]', 'file-text', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');

INSERT OR IGNORE INTO taxonomies (id, slug, name_json, hierarchical, content_type_slugs_json, created_at) VALUES
    ('tax_category', 'category', '{"vi":"Chuyên mục","en":"Categories"}', 1, '["post"]', '2026-01-01T00:00:00Z'),
    ('tax_tag', 'tag', '{"vi":"Thẻ (Tag)","en":"Tags"}', 0, '["post","page"]', '2026-01-01T00:00:00Z');
