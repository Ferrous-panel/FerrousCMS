# FerrousCMS Extension Spec v1

**FerrousCMS Extension Spec v1** defines the standard package layout, manifest format, JSON Schemas, SemVer compatibility rules, Ed25519 cryptographic signing, and Registry Index v1 protocol for external third-party **Themes** and **WebAssembly Plugins** installed without rebuilding FerrousCMS.

---

## 1. Archive Layout (`.zip`)

An extension is distributed as a `.zip` archive (either flat at the archive root or wrapped in a single top-level directory).

```text
<id>-<version>.zip
├── theme.toml  (or plugin.toml)       # Required — Spec v1 manifest
├── README.md                          # Required for Spec v1 external packs
├── LICENSE                            # Required for Spec v1 external packs
├── CHECKSUMS.sha256                   # Canonical sorted SHA-256 of every payload file
├── SIGNATURE.json                     # Optional (recommended) detached Ed25519 signature
├── preview/                           # Optional preview images (PNG/WebP/AVIF/SVG, <= 2 MiB each, max 6)
│   ├── desktop.png
│   └── mobile.png
├── locales/                           # Optional ISO 639-1 JSON translation dictionaries (<= 128 KiB each)
│   ├── vi.json
│   └── en.json
├── templates/ ...                     # [Theme] MiniJinja templates
├── assets/ ...                        # [Theme] CSS, JS, fonts (.woff2), images
├── <name>.wasm                        # [Plugin] WebAssembly bytecode (wasm32-unknown-unknown)
└── admin_ui/ ...                      # [Plugin, optional] Static assets for sandbox_iframe admin pages
```

### Archive Security Limits (Enforced Server-Side)
- **Theme ZIP**: max `10 MiB` compressed, max `25 MiB` uncompressed (stream-counted; untrusted ZIP headers are ignored), max `250` entries.
- **Plugin ZIP**: max `10 MiB` compressed, max `16 MiB` uncompressed, max `64` entries.
- **Zip-Bomb Compression Ratio Guard**: any entry `> 64 KiB` with `uncompressed / compressed > 100` is rejected.
- **Zip-Slip & Symlink Guard**: Unix symlinks (`S_IFLNK`), absolute paths, `..`, `\`, `\0`, and Windows drive prefixes are rejected.
- **Extension Allowlist**: only safe template/asset/wasm/doc extensions (plus exact doc names `LICENSE`, `NOTICE`, `README`, `CHANGELOG`) are accepted.

---

## 2. Extension Identifiers, SemVer & Compatibility

- **Canonical `id` (`author.name`)**: `^[a-z0-9][a-z0-9-]{1,31}\.[a-z0-9][a-z0-9_-]{1,47}$` (max 80 chars, lowercase).
  - Example: `studio.nordic-journal`, `vietship.express-shipping`.
- **URL `slug`** (optional in Spec v1): `^[a-z0-9_-]{1,64}$`. If omitted, automatically derived as `id.replace('.', "-")`.
  - **Backward Compatibility**: legacy manifests declaring only `slug` (such as built-in themes `ferrous-press` or bundled ABI v1 plugins `ferrous-seo`) continue to work untouched; their canonical `id` defaults to `ferrous.<slug>` / `legacy.<slug>`.
- **`version`**: strict **SemVer 2.0.0** (`MAJOR.MINOR.PATCH[-prerelease][+build]`).
- **`[compatibility]`**:
  - `spec = 1` (Extension Spec version)
  - `cms = ">=0.1.0, <1.0.0"` (SemVer requirement matched against running `CMS_VERSION`)
  - `abi = ">=1, <2"` (for plugins; matched alongside `api_version = 1`)
- **`[[dependencies]]`**:
  - `{ id = "cms.shop", optional = false }` (core modules use `cms.<module>`)
  - `{ id = "author.other-plugin", version = "^1.0", optional = false }`

---

## 3. Authoritative JSON Schemas (Draft 2020-12)

All 5 schemas are versioned under `schemas/` and served live from every FerrousCMS instance at `GET /api/v1/schemas/{name}`:

| Schema File | Endpoint | Purpose |
| :--- | :--- | :--- |
| `theme-manifest.v1.schema.json` | `/api/v1/schemas/theme-manifest.v1.schema.json` | Validates `theme.toml` |
| `plugin-manifest.v1.schema.json` | `/api/v1/schemas/plugin-manifest.v1.schema.json` | Validates `plugin.toml` |
| `settings-schema.v1.schema.json` | `/api/v1/schemas/settings-schema.v1.schema.json` | Validates plugin settings, block props, and declarative Admin UI |
| `registry-index.v1.schema.json` | `/api/v1/schemas/registry-index.v1.schema.json` | Validates external HTTPS registry `index.json` feeds |
| `layout-config.v1.schema.json` | `/api/v1/schemas/layout-config.v1.schema.json` | Validates exported/imported No-Code Builder & Design Token bundles |

---

## 4. Integrity Checksums & Ed25519 Signing

### 4.1 Canonical `CHECKSUMS.sha256`
Every file inside the archive **except** `CHECKSUMS.sha256` and `SIGNATURE.json` is hashed with SHA-256 and sorted lexicographically by normalized POSIX relative path:

```text
<64-lowercase-hex-sha256>  LICENSE
<64-lowercase-hex-sha256>  README.md
<64-lowercase-hex-sha256>  plugin.toml
<64-lowercase-hex-sha256>  my_plugin.wasm
```

If any payload file is modified, deleted, or smuggled into the archive without matching `CHECKSUMS.sha256`, verification fails with `SignatureStatus::Invalid` and installation is **hard-rejected**.

### 4.2 Detached `SIGNATURE.json` (Ed25519)
The publisher signs the domain-separated canonical payload using Ed25519 (`verify_strict`):

```text
FERROUS-EXT-SIG-V1\n
kind=<theme|plugin>\n
id=<canonical_id>\n
version=<semver>\n
checksums_sha256=<sha256_hex_of_CHECKSUMS.sha256>\n
```

`SIGNATURE.json` format:
```json
{
  "specVersion": 1,
  "kind": "plugin",
  "id": "vietship.express-shipping",
  "version": "1.0.0",
  "algorithm": "ed25519",
  "keyId": "sha256:9f86d081884c7d65",
  "publicKey": "<base64-32-byte-ed25519-pubkey>",
  "signedAt": "2026-12-15T06:00:00Z",
  "checksumsSha256": "<64-hex-sha256>",
  "signature": "<base64-64-byte-ed25519-signature>"
}
```

### 4.3 Verification States
| Status | Meaning | Install Behavior |
| :--- | :--- | :--- |
| `verified_trusted` | Valid Ed25519 signature + valid checksums + key in Admin's Trusted Keys | Green verified badge |
| `verified_untrusted_key` | Valid Ed25519 signature + valid checksums, publisher key not yet trusted | Displays key fingerprint + option to trust publisher key |
| `unsigned` | No `SIGNATURE.json` / `[signature]` | Prominent warning banner; requires explicit confirmation (blocked if `require_signed_extensions = true`) |
| `invalid` | Bad signature, wrong `keyId`, missing/extra/tampered file | **Hard-rejected — cannot be installed** |

---

## 5. External Registry Index Protocol (`index.json`)

Third-party repositories can expose an HTTPS `index.json` conforming to `schemas/registry-index.v1.schema.json`. Optionally, the registry operator signs `FERROUS-REGISTRY-INDEX-V1\n<sha256(index_without_signature)>\n` with Ed25519 so FerrousCMS verifies the index against the pinned public key when syncing.
