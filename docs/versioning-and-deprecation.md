# FerrousCMS Extension Versioning, Compatibility & Deprecation Policy

This policy governs stability for third-party **Themes** and **WebAssembly Plugins** built against **FerrousCMS Extension Spec v1** and **Plugin ABI v1**.

---

## 1. Independent Version Axes

FerrousCMS separates three version dimensions so extensions stay compatible across CMS upgrades without rebuilding:

| Axis | Format | Current | Stability Contract |
| :--- | :--- | :--- | :--- |
| **CMS Version** | SemVer 2.0.0 (`MAJOR.MINOR.PATCH`) | `0.2.0` | Declared in `[compatibility].cms` (e.g. `">=0.1.0, <1.0.0"`). |
| **Extension Spec** | Integer (`spec_version`) | `1` | Governs `.zip` archive structure, `theme.toml`/`plugin.toml`, `CHECKSUMS.sha256`, `SIGNATURE.json`, and Registry Index v1. |
| **Plugin ABI** | Integer (`api_version`) | `1` | Governs `fcms_alloc`, `fcms_invoke`, `PluginInvokeRequest`/`Response` JSON envelope, and `ferrous_host::*` Wasmtime imports. |

---

## 2. Backward-Compatibility Guarantees

1. **Additive-Only Evolution within Spec v1 & ABI v1**:
   - New optional manifest fields, new hooks, new Schema UI component types, and new host imports may be added in minor CMS releases (`0.x` / `1.x`) with safe defaults.
   - Existing required fields, JSON keys, and `ferrous_host` function signatures will **never** be removed or changed incompatibly while `api_version = 1` / `spec_version = 1`.
2. **Legacy v0 Theme & Plugin Manifests**:
   - Built-in themes (`ferrous-press`, `ferrous-atelier`, `ferrous-foundry`, `ferrous-folio`) and bundled ABI v1 sample plugins using legacy `slug`-only manifests remain supported.
3. **Unknown Fields & Forward Compatibility**:
   - Plugins should ignore unknown keys in `PluginInvokeRequest.payload` and `context`.
   - Themes should always provide sensible `| default(...)` fallbacks for optional customizer tokens.

---

## 3. Deprecation Window & Removal Process

Before any public hook, manifest field, schema property, or host import can be removed in a future major Spec/ABI version:

1. **Formal Announcement**: Marked `[DEPRECATED]` in `docs/plugin-hooks-reference.md`, release notes, and OpenAPI schema.
2. **Tooling Warnings**: `ferrous-cms theme validate` and `ferrous-cms plugin validate` emit non-fatal warnings whenever a deprecated hook or field is used.
3. **Minimum Deprecation Window**: At least **2 minor releases AND 6 months** of full backward-compatible support before removal.
4. **Major Version Bump**: Breaking changes require bumping `spec_version` or `api_version` (e.g., ABI v2) while keeping ABI v1 runnable in parallel during the migration period.

---

## 4. Runtime Fault Isolation, Circuit Breaker & Rollback

1. **Plugin Fault Circuit Breaker**:
   - Any WASM trap (`unreachable`, OOM, fuel exhaustion, epoch timeout, or malformed JSON response) increments `consecutive_failures` and `total_failures` and records `last_error`.
   - Reaching the configured `circuitBreakerThreshold` (default `3`, configurable `1..=20` in Admin Settings → Extensions Policy) automatically transitions the plugin to `status = "auto_disabled"` and logs `plugin.auto_disabled` to the audit log.
   - A successful execution resets `consecutive_failures` to `0`.
   - Shop checkout follows a **fail-open policy** for core payment methods (COD & VietQR always remain selectable) and shipping plugins (failing carriers are skipped with fallback to Shop built-in shipping fee).
2. **Atomic Upgrades & 1-Click Rollback**:
   - Upgrading an installed extension snapshots up to **5 previous versions** under `<data_dir>/.history/<kind>/<slug>/`.
   - Rollback (`POST /api/v1/extensions/{kind}/{slug}/rollback`) atomically restores files and manifest metadata without modifying `plugin_kv`, plugin settings, or theme customizer values.
3. **Non-Destructive Uninstall**:
   - Default uninstall (`?purgeData=false`) removes executable/template files while preserving user configuration and `plugin_kv` for seamless re-installation.

---

## 5. Ed25519 Key Rotation Best Practices

1. Publishers should generate dedicated Ed25519 release signing keys using `ferrous-cms keygen --out ~/.ferrous-keys --name publisher`.
2. **Never commit `.key` files to Git.** In CI (GitHub Actions), store the base64 secret key in an encrypted repository secret (e.g., `FERROUS_SIGNING_KEY`) and pass `--sign-key-env FERROUS_SIGNING_KEY` to `ferrous-cms theme|plugin pack`.
3. When rotating keys:
   - Publish the new `keyId` + `publicKey` in your README and registry `index.json` at least 1 release ahead.
   - Administrators add the new key in **Admin UI → Extensions → Trusted Signing Keys** before revoking the old key.
4. Packages signed with a tampered file or corrupted signature (`SignatureStatus::Invalid`) are **always hard-rejected** regardless of trust policy.
