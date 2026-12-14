-- FerrousCMS Phase 2 Schema (PostgreSQL 15+)
-- Dynamic Content Types, Entries, Blocks, Revisions, Relations, Preview Tokens,
-- Taxonomies, Terms, Media Library, Menus, Webhooks & tsvector Full-Text Search

CREATE TABLE IF NOT EXISTS content_types (
    id TEXT PRIMARY KEY NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    name_json JSONB NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    module_owner TEXT NOT NULL DEFAULT 'core',
    has_archive BOOLEAN NOT NULL DEFAULT TRUE,
    url_prefix TEXT NOT NULL DEFAULT 'p',
    schema_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    icon TEXT NOT NULL DEFAULT 'file-text',
    is_system BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS media_items (
    id TEXT PRIMARY KEY NOT NULL,
    filename TEXT NOT NULL,
    storage_path TEXT NOT NULL UNIQUE,
    mime_type TEXT NOT NULL,
    size_bytes BIGINT NOT NULL,
    width BIGINT NOT NULL DEFAULT 0,
    height BIGINT NOT NULL DEFAULT 0,
    sha256 TEXT NOT NULL,
    alt_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    caption_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    variants_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    uploaded_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL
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
    blocks_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    fields_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    seo_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    plain_text TEXT NOT NULL DEFAULT '',
    search_tsv TSVECTOR GENERATED ALWAYS AS (
        to_tsvector('simple', coalesce(title, '') || ' ' || coalesce(excerpt, '') || ' ' || coalesce(plain_text, ''))
    ) STORED,
    featured_media_id TEXT REFERENCES media_items(id) ON DELETE SET NULL,
    author_id TEXT REFERENCES users(id) ON DELETE SET NULL,
    is_featured BOOLEAN NOT NULL DEFAULT FALSE,
    published_at TIMESTAMPTZ,
    scheduled_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    UNIQUE (content_type_id, locale, slug)
);

CREATE INDEX IF NOT EXISTS idx_entries_status_pub ON entries (status, published_at DESC);
CREATE INDEX IF NOT EXISTS idx_entries_scheduled ON entries (status, scheduled_at);
CREATE INDEX IF NOT EXISTS idx_entries_type_locale ON entries (content_type_id, locale);
CREATE INDEX IF NOT EXISTS idx_entries_translation_group ON entries (translation_group_id);
CREATE INDEX IF NOT EXISTS idx_entries_search_tsv ON entries USING GIN (search_tsv);

CREATE TABLE IF NOT EXISTS entry_revisions (
    id TEXT PRIMARY KEY NOT NULL,
    entry_id TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    version_num BIGINT NOT NULL,
    title TEXT NOT NULL,
    excerpt TEXT NOT NULL DEFAULT '',
    blocks_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    fields_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    seo_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    change_note TEXT NOT NULL DEFAULT '',
    created_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL,
    UNIQUE (entry_id, version_num)
);

CREATE INDEX IF NOT EXISTS idx_entry_revisions_entry ON entry_revisions (entry_id, version_num DESC);

CREATE TABLE IF NOT EXISTS entry_relations (
    id TEXT PRIMARY KEY NOT NULL,
    source_entry_id TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    target_entry_id TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    field_key TEXT NOT NULL,
    sort_order BIGINT NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_entry_relations_source ON entry_relations (source_entry_id, field_key);

CREATE TABLE IF NOT EXISTS entry_preview_tokens (
    id TEXT PRIMARY KEY NOT NULL,
    entry_id TEXT NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    expires_at TIMESTAMPTZ NOT NULL,
    created_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS taxonomies (
    id TEXT PRIMARY KEY NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    name_json JSONB NOT NULL,
    hierarchical BOOLEAN NOT NULL DEFAULT FALSE,
    content_type_slugs_json JSONB NOT NULL DEFAULT '["post"]'::jsonb,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS terms (
    id TEXT PRIMARY KEY NOT NULL,
    taxonomy_id TEXT NOT NULL REFERENCES taxonomies(id) ON DELETE CASCADE,
    locale TEXT NOT NULL DEFAULT 'vi',
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    parent_id TEXT REFERENCES terms(id) ON DELETE SET NULL,
    sort_order BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL,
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
    items_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS webhooks (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    target_url TEXT NOT NULL,
    secret_enc TEXT NOT NULL,
    events_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS webhook_deliveries (
    id TEXT PRIMARY KEY NOT NULL,
    webhook_id TEXT NOT NULL REFERENCES webhooks(id) ON DELETE CASCADE,
    event_name TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    attempt BIGINT NOT NULL DEFAULT 1,
    status_code BIGINT,
    response_snippet TEXT NOT NULL DEFAULT '',
    delivered_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_webhook_deliveries_wh ON webhook_deliveries (webhook_id, created_at DESC);

-- Seed core built-in Content Types & Taxonomies
INSERT INTO content_types (id, slug, name_json, description, module_owner, has_archive, url_prefix, schema_json, icon, is_system, created_at, updated_at) VALUES
    ('ct_post', 'post', '{"vi":"Bài viết / Tin tức","en":"Post / Article"}'::jsonb, 'Standard editorial post and blog article', 'news', TRUE, 'post', '[{"key":"reading_minutes","labelVi":"Thời gian đọc (phút)","labelEn":"Reading Time (min)","fieldType":"number","required":false,"options":[]},{"key":"source_name","labelVi":"Nguồn tin","labelEn":"Source","fieldType":"text","required":false,"options":[]}]'::jsonb, 'newspaper', TRUE, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
    ('ct_page', 'page', '{"vi":"Trang tĩnh","en":"Static Page"}'::jsonb, 'Standalone informational or landing page', 'core', FALSE, 'page', '[]'::jsonb, 'file-text', TRUE, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')
ON CONFLICT (id) DO NOTHING;

INSERT INTO taxonomies (id, slug, name_json, hierarchical, content_type_slugs_json, created_at) VALUES
    ('tax_category', 'category', '{"vi":"Chuyên mục","en":"Categories"}'::jsonb, TRUE, '["post"]'::jsonb, '2026-01-01T00:00:00Z'),
    ('tax_tag', 'tag', '{"vi":"Thẻ (Tag)","en":"Tags"}'::jsonb, FALSE, '["post","page"]'::jsonb, '2026-01-01T00:00:00Z')
ON CONFLICT (id) DO NOTHING;
