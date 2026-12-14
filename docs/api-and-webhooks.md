# FerrousCMS REST API, Webhooks, Media & Backups Guide

## 1. OpenAPI 3.1 Documentation

Every running FerrousCMS instance serves its live specification and strict-CSP offline interactive documentation with zero external CDN requests:

- OpenAPI 3.1.0 JSON schema: `GET /api/v1/openapi.json`
- Interactive documentation UI: `GET /api/v1/docs`

### Authentication Modes

1. **Admin Browser Session (Cookie + CSRF)**:
   - `POST /api/v1/auth/login` sets an `HttpOnly; SameSite=Strict` cookie (`fcms_session`, plus `Secure` when HTTPS is configured) and returns a `csrfToken` in JSON.
   - All state-changing requests (`POST`, `PUT`, `PATCH`, `DELETE`) using cookie authentication MUST include `X-CSRF-Token: <csrfToken>` and match the same `Origin`/`Host`.
2. **Headless / Automation Client (`Bearer`)**:
   - Pass `Authorization: Bearer <session_token>` for programmatic integrations.

---

## 2. Dynamic Content Types, Entries & Previews

| Endpoint | Permission | Purpose |
|---|---|---|
| `GET /api/v1/content-types` | `content_types.read` / `content.read` | List seeded (`post`, `page`) and custom content types |
| `POST /api/v1/content-types` | `content_types.manage` | Create dynamic content type with custom `FieldSchema[]` |
| `PUT /api/v1/content-types/{id}` | `content_types.manage` | Update schema fields and archive settings |
| `DELETE /api/v1/content-types/{id}` | `content_types.manage` | Delete unused non-system content type |
| `GET/POST /api/v1/taxonomies` | `content.read` / `content_types.manage` | Manage categories, tags, and custom taxonomies |
| `GET/POST /api/v1/taxonomies/{id}/terms` | `content.read` / `content.write` | Manage multilingual terms |
| `GET/POST /api/v1/entries` | `content.read` / `content.write` | Filter/search entries (`contentType`, `locale`, `status`, `q`) and create block-based entries |
| `GET/PUT/DELETE /api/v1/entries/{id}` | `content.read` / `content.write` | Read, update (appends immutable revision), or delete an entry |
| `GET /api/v1/entries/{id}/revisions` | `content.read` | Inspect full revision history |
| `POST /api/v1/entries/{id}/revisions/{revId}/restore` | `content.write` | Restore entry content from a previous version |
| `POST /api/v1/entries/{id}/preview-token` | `content.read` | Generate a temporary tokenized link `/preview/{token}` (`X-Robots-Tag: noindex, nofollow`) |

### Supported Block Kinds
`heading`, `paragraph`, `image`, `quote`, `code`, `list`, `callout`, `hero`, `cta`, `html` (server-sanitized via `ammonia` before persistence and before SSR render).

### Scheduled Publishing
Entries with `status = "scheduled"` and a UTC `scheduledAt` timestamp are automatically transitioned to `published` by the background scheduler started in `ferrous-cms serve` (every 30 seconds), writing an audit log entry and dispatching `entry.published` webhooks.

---

## 3. Media Pipeline (`WebP` + `AVIF` + Responsive Resize)

- Upload endpoint: `POST /api/v1/media` (`multipart/form-data`, field `file`, optional `altVi`/`altEn`/`captionVi`/`captionEn`, hard limit 16 MiB).
- Security checks:
  1. Magic-byte format detection (`PNG`, `JPEG`, `WebP`, `GIF` only — SVG/HTML/executables rejected).
  2. Pre-decode header dimension check (`max 8192px` per side, `max 32,000,000` pixels) to block decompression bombs.
  3. Executed on Tokio's blocking pool with a concurrency cap (`Semaphore(4)`).
- Output variants stored under `<data_dir>/media/YYYY/MM/`:
  - Original file + full-size `.webp` and `.avif`
  - Responsive widths without upscaling: `thumb` (`320w`), `medium` (`800w`), `large` (`1600w`) in both **WebP** and **AVIF**.
- Served safely at `GET /media/{*path}` with canonicalized chroot verification, `X-Content-Type-Options: nosniff`, and immutable caching.

---

## 4. Webhooks (SSRF Guard & HMAC-SHA256 Verification)

Supported events: `entry.created`, `entry.updated`, `entry.published`, `entry.deleted`, `media.uploaded`, `content_type.created`, `menu.updated`, `webhook.test`.

### SSRF Protection
- Rejects non-HTTP(S) schemes, embedded URL credentials, `localhost` / `.local` / `.internal`, and any IP or DNS answer resolving to loopback (`127.0.0.0/8`, `::1`), RFC1918 private networks (`10/8`, `172.16/12`, `192.168/16`), CGNAT (`100.64/10`), link-local/cloud metadata (`169.254/16`, `fe80::/10`), ULA (`fc00::/7`), or IPv4-mapped IPv6 addresses.
- DNS answers are pinned directly onto the outbound `reqwest` client with redirects disabled to prevent DNS rebinding and 302-to-internal SSRF bypasses.

### Verifying `X-FerrousCMS-Signature`
When a webhook is created via `POST /api/v1/webhooks`, a random `whsec_...` signing secret is encrypted at rest with ChaCha20-Poly1305 and returned **once**. Every delivery includes:
- `X-FerrousCMS-Event`: event name
- `X-FerrousCMS-Delivery`: unique UUIDv7 delivery ID
- `X-FerrousCMS-Signature`: `sha256=<hex(HMAC_SHA256(signingSecret, rawRequestBody))>`

Compare the computed HMAC digest using a constant-time comparison function before processing the webhook payload.

---

## 5. Backup & Restore (`.tar.zst`)

Archives contain:
- `manifest.json`: format version, CMS version, DB driver, and SHA-256 + byte size for every file.
- `database.sqlite3` (atomic `VACUUM INTO` snapshot on SQLite) or `database-export.json` (portable metadata snapshot on PostgreSQL; combine with `pg_dump` for full PG physical dumps).
- `media/**`: all original and WebP/AVIF media assets.

During restore (`POST /api/v1/backups/{filename}/restore` or `ferrous-cms restore --input <archive.tar.zst>`):
1. Every tar entry is validated against absolute paths, `..` traversal, symlinks, hardlinks, device nodes, entry-count caps (`10,000`), and total uncompressed byte caps (`2 GiB`).
2. Every file listed in `manifest.json` is SHA-256 verified before touching the live `media/` or SQLite database file.
