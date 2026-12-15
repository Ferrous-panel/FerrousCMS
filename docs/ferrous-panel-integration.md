# Ferrous Panel Integration & Standalone Deployment Guide

**FerrousCMS** is designed with a strict dual-mode philosophy:

1. **100% Standalone**: Runs as a single self-contained Rust binary (`ferrous-cms`) with zero runtime dependency on Ferrous Panel, Node.js, or external runtimes.
2. **Native 1-Click Ferrous Panel Integration**: First-class template (`tpl-ferrous-cms`), software binary package (`pkg-ferrous-cms`), isolated per-site non-root Linux UID (`fcms_<slug>`), hardened systemd sandboxing, choice of **FerrousX** or **Nginx 1.26** reverse proxy + SSL, and live `/healthz`, `.tar.zst` backup, migration/update, logs, and clean uninstall management directly inside [Ferrous Panel](https://github.com/Ferrous-panel/Ferrous-Panel).

---

## 1. Architecture with Ferrous Panel

```text
Internet (HTTPS 443 / HTTP 80)
  └── Per-Site Reverse Proxy: FerrousX (Pure-Rust HTTP/2+TLS) OR Nginx 1.26
        └── http://127.0.0.1:<port> (auto-allocated loopback >= 8090)
              └── systemd unit: ferrous-app-<domain>.service
                    ├── User=fcms_<slug>  (dedicated non-root system user per site)
                    ├── Group=fcms_<slug>
                    ├── ProtectSystem=strict, ProtectHome=true, NoNewPrivileges=true
                    ├── CapabilityBoundingSet=, AmbientCapabilities=
                    ├── ReadWritePaths=/www/wwwroot/<domain>
                    ├── EnvironmentFile=/var/lib/ferrous-panel/app-env/<unit>.env (0600, holds DATABASE_URL)
                    └── ExecStart=/usr/local/bin/ferrous-cms serve --config /www/wwwroot/<domain>/cms.toml
```

### Security Invariants Enforced by Ferrous Panel
- **No Root Sites**: Every FerrousCMS site derives a deterministic system user `fcms_<slug>` (max 28 chars, `useradd --system --user-group --no-create-home --shell /usr/sbin/nologin`). `deploy_app` strictly rejects `system_user = "root"` with `403 Forbidden`.
- **Filesystem Isolation**:
  - `/www/wwwroot/<domain>/`: `0750` owned by `<fcms_user>:www-data`
  - `/www/wwwroot/<domain>/cms.toml`: `0640`, non-secret settings only (`bind_addr`, `data_dir`, `public_url`, `secure_cookie`, `trust_proxy_headers = true`)
  - `/www/wwwroot/<domain>/data/`: `0700` owned by `<fcms_user>:<fcms_user>` (media, SQLite WAL, themes, plugins)
  - `/var/lib/ferrous-panel/app-env/<unit>.env`: `0600` (read by `systemd` before privilege drop; stores `DATABASE_URL` and runtime env vars)
- **Zero Secret Leakage in `argv` or SQLite**:
  - `ferrous-cms install --admin-pass-stdin` receives the initial admin password strictly via **STDIN** and `DATABASE_URL` strictly via clean child **environment** (`runuser -u <fcms_user> -w DATABASE_URL -- /usr/local/bin/ferrous-cms ...`). Neither secret ever appears in `/proc/<pid>/cmdline` or `ps`.
  - Plaintext generated passwords are returned **once** in the 1-Click HTTP deploy response and stripped (`admin_password: None`) before persisting `OneClickSetupSummary` in SQLite.

---

## 2. Ferrous Panel 1-Click Flow (`tpl-ferrous-cms`)

When deploying **FerrousCMS** via **1-Click Deploy** (`POST /api/oneclick/deploy`):

| Field | Description |
|-------|-------------|
| `templateId` | `"tpl-ferrous-cms"` |
| `domain` | Validated FQDN (e.g. `news.example.vn`) |
| `cmsProfile` | `"news"` (default), `"shop"`, `"company"`, or `"portfolio"` |
| `webServerEngine` | `"FerrousX (Rust Web Server)"` or `"Nginx 1.26"` (selectable per site) |
| `createDb` | `true` → provisions dedicated **PostgreSQL 17** DB (`fcms_<slug>`) + URL-safe 24-char password; `false` → uses local **SQLite 3 WAL** under `<site_dir>/data/ferrous-cms.sqlite3` |
| `enableSsl` | Provisions SSL certificate (Let's Encrypt / OpenSSL) and sets `secure_cookie = true` |
| `siteTitle`, `adminUser`, `adminEmail`, `adminPassword` | Optional; if `adminPassword` is omitted, Panel generates an 18-character CSPRNG password (`OsRng`) |

### What Panel Provisions Automatically
1. Ensures `/usr/local/bin/ferrous-cms` is available (installable via Software package `pkg-ferrous-cms` or built locally).
2. Allocates the next free loopback port (`127.0.0.1:8090+`).
3. Writes non-secret `/www/wwwroot/<domain>/cms.toml`.
4. Creates dedicated system user `fcms_<slug>` and locks directory permissions (`0750` / `0700`).
5. Provisions PostgreSQL 17 database (or configures SQLite 3 WAL in `0600` `.env`).
6. Writes hardened systemd unit (`User=fcms_<slug>`, `ProtectSystem=strict`, `CapabilityBoundingSet=`) and activates it.
7. Renders and validates the reverse-proxy virtual host on the chosen engine (**FerrousX** `.toml` or **Nginx** `.conf`) and reloads cleanly.
8. Runs non-interactive `ferrous-cms install --admin-pass-stdin` as `fcms_<slug>`, restarts the site service, and displays the one-time admin login credentials.

---

## 3. Lifecycle Endpoints in Ferrous Panel

All endpoints are authenticated via Ferrous Panel session + CSRF middleware and audited in `auth_audit_log`:

| Endpoint | Action |
|----------|--------|
| `GET /api/apps/{id}/cms/health` | Async loopback probe of `http://127.0.0.1:<port>/healthz` (4s timeout, 64 KiB cap). Returns `status`, `version`, `dbDriver`, `installed`, `uptimeSeconds`, `activeModules`, `activeTheme`, `systemUser`. |
| `POST /api/apps/{id}/cms/backup` | Invokes `ferrous-cms backup --output /var/lib/ferrous-panel/backups/ferrous-cms-<slug>-<ts>.tar.zst` with `DATABASE_URL` via env, computes SHA-256, and registers in Panel's `cpanel_backups` ledger. |
| `POST /api/apps/{id}/cms/update` | Queries `ferrous-cms version --json`, runs `ferrous-cms migrate` under `fcms_<slug>`, restarts systemd unit, and verifies post-update `/healthz`. |
| `GET /api/apps/{id}/logs?kind=journal` | Streams `journalctl -u <unit>` logs directly in Panel. |
| `DELETE /api/apps/{id}?deleteFiles=true&deleteDb=true` | Stops/disables systemd unit, removes `.service` and `0600` `.env`, removes FerrousX/Nginx vhost, drops linked DB, wipes site files (if requested), and removes `fcms_<slug>` Linux user if no other site uses it. |

---

## 4. Installing `ferrous-cms` Binary on a VPS

### Option A — Build from Source on VPS
```bash
git clone https://github.com/Ferrous-panel/FerrousCMS.git
cd FerrousCMS
cd admin-ui && npm ci && npm run build && cd ..
cargo build --release --bin ferrous-cms
sudo install -m 0755 target/release/ferrous-cms /usr/local/bin/ferrous-cms
ferrous-cms version --json
```

### Option B — Ferrous Panel Software Store (`pkg-ferrous-cms`)
Open **Software / Packages → `FerrousCMS Pure-Rust Modular CMS Binary` (`pkg-ferrous-cms`)** to check binary status/version or install prebuilt GitHub Release binaries directly to `/usr/local/bin/ferrous-cms`.

---

## 5. Standalone Deployment (Without Ferrous Panel)

FerrousCMS works identically on any Linux server without Ferrous Panel:

### Create Isolated User & Directories
```bash
sudo useradd --system --user-group --no-create-home --shell /usr/sbin/nologin fcms_mysite
sudo install -d -o fcms_mysite -g www-data -m 0750 /srv/ferrous-cms/mysite
sudo install -d -o fcms_mysite -g fcms_mysite -m 0700 /srv/ferrous-cms/mysite/data
```

### Create `/srv/ferrous-cms/mysite/cms.toml` (`0640`)
```toml
bind_addr = "127.0.0.1:8090"
data_dir = "/srv/ferrous-cms/mysite/data"
public_url = "https://example.com"
secure_cookie = true
trust_proxy_headers = true
```

### Create `/etc/ferrous-cms/mysite.env` (`0600`)
```dotenv
# SQLite 3 (WAL) — zero external DB required:
DATABASE_URL="sqlite:///srv/ferrous-cms/mysite/data/ferrous-cms.sqlite3?mode=rwc"
# Or PostgreSQL 15+:
# DATABASE_URL="postgres://fcms_user:STRONG_URLSAFE_PASSWORD@127.0.0.1:5432/fcms_mysite"
```

### Initialize Non-Interactively (Password via STDIN)
```bash
set -a && source /etc/ferrous-cms/mysite.env && set +a
printf '%s' 'YourStrongAdminPass2026!' | sudo -u fcms_mysite --preserve-env=DATABASE_URL \
  /usr/local/bin/ferrous-cms --config /srv/ferrous-cms/mysite/cms.toml install \
  --site-title "My Site" \
  --public-url "https://example.com" \
  --profile news \
  --admin-user admin \
  --admin-email admin@example.com \
  --admin-pass-stdin
```

### Hardened `systemd` Unit (`/etc/systemd/system/ferrous-cms-mysite.service`)
```ini
[Unit]
Description=FerrousCMS — example.com
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=fcms_mysite
Group=fcms_mysite
WorkingDirectory=/srv/ferrous-cms/mysite
EnvironmentFile=/etc/ferrous-cms/mysite.env
ExecStart=/usr/local/bin/ferrous-cms serve --config /srv/ferrous-cms/mysite/cms.toml
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ProtectKernelTunables=true
ProtectControlGroups=true
RestrictSUIDSGID=true
LockPersonality=true
CapabilityBoundingSet=
AmbientCapabilities=
ReadWritePaths=/srv/ferrous-cms/mysite/data
MemoryMax=512M

[Install]
WantedBy=multi-user.target
```

### Nginx Reverse Proxy Snippet
```nginx
server {
    listen 80;
    server_name example.com;
    client_max_body_size 25m;

    location / {
        proxy_pass http://127.0.0.1:8090;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

### FerrousX Reverse Proxy Snippet (`/etc/ferrousx/sites/example.com.toml`)
```toml
domain = "example.com"
ssl_enabled = true

[handler]
type = "reverse_proxy"
upstream = "http://127.0.0.1:8090"
websocket = true
```

---

## 6. CLI & Health Probe Reference

```bash
ferrous-cms version --json                     # {"service":"ferrous-cms","version":"0.1.0","license":"MIT OR Apache-2.0"}
ferrous-cms health --url http://127.0.0.1:8090/healthz
ferrous-cms migrate --config cms.toml
ferrous-cms backup --config cms.toml --output /backups/site.tar.zst
ferrous-cms restore --config cms.toml --input /backups/site.tar.zst
ferrous-cms user list --config cms.toml
printf '%s' 'NewStrongPass#2026' | ferrous-cms user reset-password --config cms.toml --username admin --pass-stdin
```

`/healthz` returns HTTP `200` (or `503` if DB unreachable):
```json
{
  "status": "ok",
  "version": "0.1.0",
  "dbDriver": "postgres",
  "installed": true,
  "uptimeSeconds": 420,
  "activeModules": ["news"],
  "activeTheme": "ferrous-press"
}
```
