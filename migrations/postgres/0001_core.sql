-- FerrousCMS Core Schema (PostgreSQL 15+)
-- Phase 1: Site Settings, Users, RBAC Roles & Permissions, Sessions, TOTP 2FA, Audit Logs

CREATE TABLE IF NOT EXISTS site_settings (
    key TEXT PRIMARY KEY NOT NULL,
    value_json JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    updated_by TEXT
);

CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY NOT NULL,
    email TEXT NOT NULL UNIQUE,
    username TEXT NOT NULL UNIQUE,
    display_name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    avatar_media_id TEXT,
    bio TEXT NOT NULL DEFAULT '',
    locale TEXT NOT NULL DEFAULT 'vi',
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    totp_secret_enc TEXT,
    totp_enabled BOOLEAN NOT NULL DEFAULT FALSE,
    totp_recovery_hashes_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    failed_login_count BIGINT NOT NULL DEFAULT 0,
    locked_until TIMESTAMPTZ,
    last_login_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_users_email ON users (email);
CREATE INDEX IF NOT EXISTS idx_users_username ON users (username);

CREATE TABLE IF NOT EXISTS roles (
    id TEXT PRIMARY KEY NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    is_system BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE TABLE IF NOT EXISTS role_permissions (
    role_id TEXT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    permission TEXT NOT NULL,
    PRIMARY KEY (role_id, permission)
);

CREATE TABLE IF NOT EXISTS user_roles (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role_id TEXT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, role_id)
);

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    csrf_token TEXT NOT NULL,
    totp_verified BOOLEAN NOT NULL DEFAULT FALSE,
    ip_addr TEXT NOT NULL DEFAULT '',
    user_agent TEXT NOT NULL DEFAULT '',
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sessions_user_id ON sessions (user_id);
CREATE INDEX IF NOT EXISTS idx_sessions_expires_at ON sessions (expires_at);

CREATE TABLE IF NOT EXISTS audit_logs (
    id TEXT PRIMARY KEY NOT NULL,
    actor_user_id TEXT,
    actor_label TEXT NOT NULL,
    ip_addr TEXT NOT NULL DEFAULT '',
    action TEXT NOT NULL,
    resource_type TEXT NOT NULL DEFAULT '',
    resource_id TEXT NOT NULL DEFAULT '',
    details_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_audit_logs_created_at ON audit_logs (created_at DESC);
CREATE INDEX IF NOT EXISTS idx_audit_logs_action ON audit_logs (action);

-- Seed system RBAC roles
INSERT INTO roles (id, slug, name, description, is_system) VALUES
    ('role_super_admin', 'super_admin', 'Super Administrator', 'Full unrestricted system administration access', TRUE),
    ('role_editor', 'editor', 'Editor', 'Manage and publish all content, media, menus, and taxonomies', TRUE),
    ('role_author', 'author', 'Author', 'Create and edit own content drafts and upload media', TRUE),
    ('role_shop_manager', 'shop_manager', 'Shop Manager', 'Manage catalog products, variants, coupons, and orders', TRUE),
    ('role_viewer', 'viewer', 'Viewer', 'Read-only access to dashboard and content', TRUE)
ON CONFLICT (id) DO NOTHING;

-- Seed granular permissions for each system role
INSERT INTO role_permissions (role_id, permission) VALUES
    ('role_super_admin', '*'),
    ('role_editor', 'dashboard.read'),
    ('role_editor', 'content.read'),
    ('role_editor', 'content.write'),
    ('role_editor', 'content.publish'),
    ('role_editor', 'content_types.read'),
    ('role_editor', 'media.read'),
    ('role_editor', 'media.upload'),
    ('role_editor', 'media.delete'),
    ('role_editor', 'menus.manage'),
    ('role_editor', 'settings.read'),
    ('role_author', 'dashboard.read'),
    ('role_author', 'content.read'),
    ('role_author', 'content.write'),
    ('role_author', 'media.read'),
    ('role_author', 'media.upload'),
    ('role_shop_manager', 'dashboard.read'),
    ('role_shop_manager', 'shop.products.manage'),
    ('role_shop_manager', 'shop.orders.manage'),
    ('role_shop_manager', 'media.read'),
    ('role_shop_manager', 'media.upload'),
    ('role_viewer', 'dashboard.read'),
    ('role_viewer', 'content.read'),
    ('role_viewer', 'media.read'),
    ('role_viewer', 'settings.read')
ON CONFLICT (role_id, permission) DO NOTHING;
