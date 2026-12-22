import { useCallback, useEffect, useState } from 'react';
import {
  ArrowUpCircle,
  Check,
  CloudDownload,
  Copy,
  ExternalLink,
  GitBranch,
  PackageCheck,
  RefreshCw,
  RotateCcw,
  Save,
  ShieldCheck,
  Terminal,
} from 'lucide-react';
import {
  apiRequest,
  ApplyUpdateResult,
  ExtensionInspectReport,
  ExtensionUpdateItem,
  hasPermission,
  PublicUser,
  RollbackBinaryResult,
  UpdateConfig,
  UpdateStatusReport,
} from '../api/client';
import { fmtDateTime, tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  user: PublicUser;
}

export function UpdatesPage({ lang, user }: Props) {
  const [status, setStatus] = useState<UpdateStatusReport | null>(null);
  const [draftConfig, setDraftConfig] = useState<UpdateConfig | null>(null);
  const [selectedTag, setSelectedTag] = useState('');
  const [expectedSha256, setExpectedSha256] = useState('');
  const [applyResult, setApplyResult] = useState<ApplyUpdateResult | null>(null);

  const [loading, setLoading] = useState(true);
  const [checking, setChecking] = useState(false);
  const [savingCfg, setSavingCfg] = useState(false);
  const [applying, setApplying] = useState(false);
  const [extBusyId, setExtBusyId] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const canWrite = hasPermission(user, 'settings.write');

  const loadStatus = useCallback(async () => {
    setLoading(true);
    setError('');
    try {
      const res = await apiRequest<UpdateStatusReport>('GET', '/api/v1/system/updates/status');
      setStatus(res);
      setDraftConfig(res.config);
      setSelectedTag((prev) => prev || res.latestRelease?.tag || res.config.pinnedVersion || '');
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load update status');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  async function handleSaveConfig() {
    if (!draftConfig) return;
    setSavingCfg(true);
    setError('');
    setNotice('');
    try {
      const updated = await apiRequest<UpdateStatusReport>(
        'PUT',
        '/api/v1/system/updates/config',
        draftConfig,
      );
      setStatus(updated);
      setDraftConfig(updated.config);
      setNotice(
        tr(
          lang,
          'Đã lưu cấu hình kênh phát hành & chính sách cập nhật phiên bản.',
          'Saved release channel & version update preferences.',
        ),
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Save update config failed');
    } finally {
      setSavingCfg(false);
    }
  }

  async function handleCheckNow() {
    setChecking(true);
    setError('');
    setNotice('');
    try {
      const res = await apiRequest<UpdateStatusReport>('POST', '/api/v1/system/updates/check', {});
      setStatus(res);
      setDraftConfig(res.config);
      if (res.latestRelease) {
        setSelectedTag(res.latestRelease.tag);
      }
      if (res.lastError) {
        setError(res.lastError);
      } else if (res.updateAvailable && res.latestRelease) {
        setNotice(
          tr(
            lang,
            `Đã phát hiện phiên bản mới ${res.latestRelease.tag} (hiện tại v${res.currentVersion}).`,
            `New version ${res.latestRelease.tag} is available (currently v${res.currentVersion}).`,
          ),
        );
      } else {
        setNotice(
          tr(
            lang,
            `Hệ thống đang ở phiên bản mới nhất (v${res.currentVersion}).`,
            `FerrousCMS is up to date (v${res.currentVersion}).`,
          ),
        );
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Update check failed');
    } finally {
      setChecking(false);
    }
  }

  async function handleApplyUpdate(tagOverride?: string) {
    setApplying(true);
    setError('');
    setNotice('');
    setApplyResult(null);
    try {
      const res = await apiRequest<ApplyUpdateResult>('POST', '/api/v1/system/updates/apply', {
        targetTag: (tagOverride ?? selectedTag).trim() || null,
        expectedSha256: expectedSha256.trim() || null,
      });
      setApplyResult(res);
      setNotice(res.message);
      await loadStatus();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Apply update failed');
    } finally {
      setApplying(false);
    }
  }

  async function handleRollbackBinary() {
    setApplying(true);
    setError('');
    setNotice('');
    try {
      const res = await apiRequest<RollbackBinaryResult>(
        'POST',
        '/api/v1/system/updates/rollback',
        {},
      );
      setNotice(res.message);
      await loadStatus();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Binary rollback failed');
    } finally {
      setApplying(false);
    }
  }

  async function handleUpdateExtension(ext: ExtensionUpdateItem) {
    setExtBusyId(`${ext.kind}:${ext.slug}`);
    setError('');
    setNotice('');
    try {
      const inspected = await apiRequest<ExtensionInspectReport>(
        'POST',
        '/api/v1/extensions/inspect-source',
        {
          kind: ext.kind,
          sourceType: 'registry',
          registryId: ext.registryId,
          extensionId: ext.extensionId,
        },
      );
      if (inspected.blockedBySignedPolicy) {
        throw new Error(
          tr(
            lang,
            'Gói cập nhật bị chặn bởi chính sách chỉ cho phép gói đã ký Ed25519 tin cậy.',
            'Blocked by signed-extension policy (untrusted or unsigned package).',
          ),
        );
      }
      await apiRequest('POST', `/api/v1/extensions/commit/${encodeURIComponent(inspected.stageId)}`, {
        acknowledgeUnsigned: inspected.requiresUnsignedAck,
        approvePermissions: true,
      });
      setNotice(
        tr(
          lang,
          `Đã cập nhật ${ext.kind} '${ext.name}' lên v${ext.latestVersion} (đã tạo snapshot để rollback).`,
          `Updated ${ext.kind} '${ext.name}' to v${ext.latestVersion} (rollback snapshot saved).`,
        ),
      );
      await loadStatus();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Extension update failed');
    } finally {
      setExtBusyId(null);
    }
  }

  if (loading || !status || !draftConfig) {
    return (
      <div className="p-8 text-sm text-stone-500">
        {tr(lang, 'Đang tải trung tâm phiên bản & cập nhật…', 'Loading Version & Update Center…')}
      </div>
    );
  }

  const extPendingCount = status.extensionUpdates.filter((x) => x.updateAvailable).length;

  return (
    <div className="space-y-6">
      {/* Header Banner */}
      <div className="fc-surface rounded-2xl p-6 flex flex-wrap items-center justify-between gap-4">
        <div className="space-y-1">
          <div className="inline-flex items-center gap-1.5 text-[11px] font-mono uppercase tracking-[0.14em] text-orange-600 dark:text-orange-400 font-semibold">
            <ArrowUpCircle className="w-3.5 h-3.5" />
            {tr(lang, 'Quản lý phiên bản & Cập nhật', 'Version & Update Center')}
          </div>
          <h1 className="text-2xl font-bold">
            FerrousCMS <span className="font-mono text-orange-600">v{status.currentVersion}</span>
          </h1>
          <p className="text-xs text-stone-500 font-mono">
            {status.targetPlatform} · DB: {status.dbDriver.toUpperCase()}
            {status.lastCheckedAt
              ? ` · ${tr(lang, 'Kiểm tra lúc', 'Checked')}: ${fmtDateTime(status.lastCheckedAt, lang)}`
              : ''}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={checking}
            onClick={() => void handleCheckNow()}
            className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold disabled:opacity-50 cursor-pointer"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${checking ? 'animate-spin' : ''}`} />
            {checking
              ? tr(lang, 'Đang kiểm tra…', 'Checking…')
              : tr(lang, 'Kiểm tra bản cập nhật', 'Check for Updates')}
          </button>
          {canWrite && status.hasBinaryRollback && (
            <button
              type="button"
              disabled={applying}
              onClick={() => void handleRollbackBinary()}
              className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl fc-surface-muted hover:border-orange-500 text-xs font-semibold cursor-pointer"
            >
              <RotateCcw className="w-3.5 h-3.5" />
              {tr(lang, 'Khôi phục bản trước (Rollback)', 'Rollback Binary')}
            </button>
          )}
        </div>
      </div>

      {error && (
        <div className="p-3.5 rounded-xl border border-red-300 dark:border-red-900 bg-red-50 dark:bg-red-950/40 text-xs text-red-700 dark:text-red-300">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3.5 rounded-xl border border-emerald-300 dark:border-emerald-900 bg-emerald-50 dark:bg-emerald-950/40 text-xs text-emerald-700 dark:text-emerald-300 flex items-center gap-2">
          <Check className="w-4 h-4 shrink-0" />
          <span>{notice}</span>
        </div>
      )}

      {applyResult && (
        <div className="fc-surface rounded-2xl p-5 space-y-3 border-orange-500/60">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="text-sm font-bold flex items-center gap-2">
              <ShieldCheck className="w-4 h-4 text-orange-600" />
              {applyResult.applied
                ? tr(lang, 'Đã cài đặt binary mới thành công', 'Updated binary installed atomically')
                : tr(lang, 'Đã sao lưu an toàn & chuẩn bị cập nhật', 'Pre-update backup ready')}
            </div>
            <span className="font-mono text-xs px-2 py-0.5 rounded-full fc-surface-muted">
              v{applyResult.previousVersion} → {applyResult.targetVersion}
            </span>
          </div>
          <p className="text-xs text-stone-600 dark:text-stone-300">{applyResult.message}</p>
          {applyResult.backupFilename && (
            <div className="text-xs font-mono text-emerald-700 dark:text-emerald-400">
              ✓ Pre-update backup: {applyResult.backupFilename}
            </div>
          )}
          {applyResult.verifiedSha256 && (
            <div className="text-[11px] font-mono text-stone-500 break-all">
              SHA-256: {applyResult.verifiedSha256}
            </div>
          )}
          {applyResult.fallbackCommand && (
            <div className="space-y-1.5">
              <div className="text-[11px] font-semibold text-stone-500 flex items-center gap-1.5">
                <Terminal className="w-3.5 h-3.5" />
                {tr(
                  lang,
                  'Lệnh cập nhật từ mã nguồn (nếu chạy dịch vụ non-root / chưa có binary cho kiến trúc này):',
                  'Source build upgrade command (when binary path is read-only or no prebuilt asset exists):',
                )}
              </div>
              <div className="flex items-start gap-2 p-3 rounded-xl bg-stone-950 text-stone-100 font-mono text-[11px]">
                <code className="flex-1 break-all">{applyResult.fallbackCommand}</code>
                <button
                  type="button"
                  onClick={() => void navigator.clipboard.writeText(applyResult.fallbackCommand ?? '')}
                  className="p-1.5 rounded-lg bg-white/10 hover:bg-white/20 shrink-0 cursor-pointer"
                  title="Copy"
                >
                  <Copy className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          )}
        </div>
      )}

      <div className="grid lg:grid-cols-2 gap-6">
        {/* Left: Customizable Update Channel, Source & Version Pinning */}
        <section className="fc-surface rounded-2xl p-5 space-y-4">
          <div className="flex items-center justify-between gap-2 pb-2.5 border-b border-stone-200 dark:border-stone-800">
            <h2 className="text-sm font-bold flex items-center gap-2">
              <GitBranch className="w-4 h-4 text-orange-600" />
              {tr(lang, 'Tuỳ chỉnh nguồn & chính sách cập nhật', 'Customize Update Source & Policy')}
            </h2>
            <span className="text-[11px] font-mono text-stone-500 uppercase">
              {draftConfig.channel}
            </span>
          </div>

          <div className="space-y-3 text-xs">
            <div className="grid sm:grid-cols-3 gap-2">
              {(
                [
                  { id: 'stable', vi: 'Ổn định (Stable)', en: 'Stable' },
                  { id: 'prerelease', vi: 'Beta / Pre-release', en: 'Prerelease' },
                  { id: 'custom', vi: 'Nguồn JSON riêng', en: 'Custom Feed' },
                ] as const
              ).map((ch) => (
                <button
                  key={ch.id}
                  type="button"
                  disabled={!canWrite}
                  onClick={() => setDraftConfig({ ...draftConfig, channel: ch.id })}
                  className={`py-2 px-3 rounded-xl font-semibold border transition cursor-pointer ${
                    draftConfig.channel === ch.id
                      ? 'bg-orange-600 text-white border-orange-600'
                      : 'fc-surface-muted text-stone-700 dark:text-stone-300'
                  }`}
                >
                  {lang === 'en' ? ch.en : ch.vi}
                </button>
              ))}
            </div>

            <div className="grid sm:grid-cols-2 gap-3">
              <label className="block space-y-1">
                <span className="text-stone-500 font-medium">
                  {tr(lang, 'Chủ kho GitHub (Owner)', 'GitHub Owner')}
                </span>
                <input
                  type="text"
                  disabled={!canWrite}
                  value={draftConfig.repoOwner}
                  onChange={(e) => setDraftConfig({ ...draftConfig, repoOwner: e.target.value })}
                  className="w-full px-3 py-2 rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                />
              </label>
              <label className="block space-y-1">
                <span className="text-stone-500 font-medium">
                  {tr(lang, 'Tên kho (Repo)', 'Repository Name')}
                </span>
                <input
                  type="text"
                  disabled={!canWrite}
                  value={draftConfig.repoName}
                  onChange={(e) => setDraftConfig({ ...draftConfig, repoName: e.target.value })}
                  className="w-full px-3 py-2 rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                />
              </label>
            </div>

            <label className="block space-y-1">
              <span className="text-stone-500 font-medium">
                {tr(
                  lang,
                  'Ghim phiên bản mục tiêu (Pinned SemVer, để trống = mới nhất)',
                  'Pinned Target Version (SemVer, leave blank for latest)',
                )}
              </span>
              <input
                type="text"
                disabled={!canWrite}
                value={draftConfig.pinnedVersion}
                onChange={(e) => setDraftConfig({ ...draftConfig, pinnedVersion: e.target.value })}
                placeholder="v0.3.0"
                className="w-full px-3 py-2 rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
              />
            </label>

            {draftConfig.channel === 'custom' && (
              <label className="block space-y-1">
                <span className="text-stone-500 font-medium">
                  {tr(lang, 'URL JSON phát hành riêng (HTTPS)', 'Custom Release Feed URL (HTTPS)')}
                </span>
                <input
                  type="url"
                  disabled={!canWrite}
                  value={draftConfig.customManifestUrl}
                  onChange={(e) =>
                    setDraftConfig({ ...draftConfig, customManifestUrl: e.target.value })
                  }
                  placeholder="https://releases.yourdomain.com/ferrous-cms.json"
                  className="w-full px-3 py-2 rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                />
              </label>
            )}

            <div className="space-y-2 pt-1">
              <label className="flex items-center gap-2.5 cursor-pointer">
                <input
                  type="checkbox"
                  disabled={!canWrite}
                  checked={draftConfig.autoBackupBeforeUpdate}
                  onChange={(e) =>
                    setDraftConfig({ ...draftConfig, autoBackupBeforeUpdate: e.target.checked })
                  }
                  className="accent-orange-600"
                />
                <span>
                  {tr(
                    lang,
                    'Tự động sao lưu (.tar.zst) toàn bộ DB & Media trước khi cập nhật',
                    'Automatically create crash-consistent .tar.zst backup before updating',
                  )}
                </span>
              </label>
              <label className="flex items-center gap-2.5 cursor-pointer">
                <input
                  type="checkbox"
                  disabled={!canWrite}
                  checked={draftConfig.autoCheckEnabled}
                  onChange={(e) =>
                    setDraftConfig({ ...draftConfig, autoCheckEnabled: e.target.checked })
                  }
                  className="accent-orange-600"
                />
                <span>
                  {tr(
                    lang,
                    'Cho phép tự động ghi nhớ lần kiểm tra phiên bản gần nhất',
                    'Enable cached release check tracking',
                  )}
                </span>
              </label>
            </div>

            {canWrite && (
              <button
                type="button"
                disabled={savingCfg}
                onClick={() => void handleSaveConfig()}
                className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900 text-xs font-semibold cursor-pointer"
              >
                <Save className="w-3.5 h-3.5" />
                {savingCfg
                  ? tr(lang, 'Đang lưu…', 'Saving…')
                  : tr(lang, 'Lưu cấu hình cập nhật', 'Save Update Policy')}
              </button>
            )}
          </div>
        </section>

        {/* Right: Version Picker & Safe 1-Click Update Trigger */}
        <section className="fc-surface rounded-2xl p-5 space-y-4">
          <div className="flex items-center justify-between gap-2 pb-2.5 border-b border-stone-200 dark:border-stone-800">
            <h2 className="text-sm font-bold flex items-center gap-2">
              <CloudDownload className="w-4 h-4 text-orange-600" />
              {tr(lang, 'Chọn phiên bản & Cập nhật an toàn', 'Select Version & Apply Update')}
            </h2>
            <span
              className={`text-[10px] font-mono px-2 py-0.5 rounded-full font-semibold ${
                status.canSelfReplaceBinary
                  ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300'
                  : 'bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300'
              }`}
            >
              {status.canSelfReplaceBinary
                ? tr(lang, 'Hỗ trợ tự thay binary', 'Self-Update Ready')
                : tr(lang, 'Hardened Read-Only Binary', 'Hardened Read-Only')}
            </span>
          </div>

          <div className="space-y-3 text-xs">
            <label className="block space-y-1">
              <span className="text-stone-500 font-medium">
                {tr(lang, 'Phiên bản / Tag mục tiêu', 'Target Version / Release Tag')}
              </span>
              {status.availableReleases.length > 0 ? (
                <select
                  value={selectedTag}
                  onChange={(e) => setSelectedTag(e.target.value)}
                  className="w-full px-3 py-2 rounded-xl border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900 font-mono"
                >
                  {status.availableReleases.map((r) => (
                    <option key={r.tag} value={r.tag}>
                      {r.tag} {r.prerelease ? '(pre-release)' : ''} — {r.name}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  type="text"
                  value={selectedTag}
                  onChange={(e) => setSelectedTag(e.target.value)}
                  placeholder="v0.3.0"
                  className="w-full px-3 py-2 rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                />
              )}
            </label>

            <label className="block space-y-1">
              <span className="text-stone-500 font-medium">
                {tr(
                  lang,
                  'SHA-256 kỳ vọng (tùy chọn — tự lấy file .sha256 từ release nếu để trống)',
                  'Expected SHA-256 (optional — auto-fetches .sha256 sidecar if blank)',
                )}
              </span>
              <input
                type="text"
                value={expectedSha256}
                onChange={(e) => setExpectedSha256(e.target.value)}
                placeholder="64-character hex checksum…"
                className="w-full px-3 py-2 rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
              />
            </label>

            {canWrite && (
              <button
                type="button"
                disabled={applying}
                onClick={() => void handleApplyUpdate()}
                className="w-full inline-flex items-center justify-center gap-2 py-2.5 rounded-xl bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold disabled:opacity-50 cursor-pointer"
              >
                <ArrowUpCircle className="w-4 h-4" />
                {applying
                  ? tr(lang, 'Đang sao lưu & xử lý cập nhật…', 'Backing up & updating…')
                  : tr(lang, 'Sao lưu & Cập nhật phiên bản đã chọn', 'Backup & Update Selected Version')}
              </button>
            )}

            {status.availableReleases.length > 0 && (
              <div className="pt-2 space-y-2 max-h-60 overflow-y-auto">
                <div className="text-[10px] font-bold uppercase tracking-wider text-stone-500">
                  {tr(lang, 'Các bản phát hành gần đây', 'Recent Releases')}
                </div>
                {status.availableReleases.map((rel) => (
                  <div
                    key={rel.tag}
                    className="p-3 rounded-xl fc-surface-muted flex items-start justify-between gap-2"
                  >
                    <div className="min-w-0 space-y-0.5">
                      <div className="font-mono font-bold flex items-center gap-1.5">
                        <span>{rel.tag}</span>
                        {rel.prerelease && (
                          <span className="text-[10px] px-1.5 py-0.5 rounded bg-amber-500/20 text-amber-700 dark:text-amber-300">
                            beta
                          </span>
                        )}
                      </div>
                      {rel.notes && (
                        <p className="text-[11px] text-stone-500 line-clamp-2">{rel.notes}</p>
                      )}
                    </div>
                    {rel.htmlUrl && (
                      <a
                        href={rel.htmlUrl}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="p-1 text-stone-400 hover:text-orange-600 shrink-0"
                        title="Release notes"
                      >
                        <ExternalLink className="w-3.5 h-3.5" />
                      </a>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
        </section>
      </div>

      {/* Synced Theme & Plugin Updates */}
      <section className="fc-surface rounded-2xl p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2 pb-2.5 border-b border-stone-200 dark:border-stone-800">
          <h2 className="text-sm font-bold flex items-center gap-2">
            <PackageCheck className="w-4 h-4 text-orange-600" />
            {tr(lang, 'Cập nhật Theme & Plugin từ Registry', 'Theme & Plugin Registry Updates')}
          </h2>
          <span className="text-xs font-mono text-stone-500">
            {extPendingCount} {tr(lang, 'bản mới khả dụng', 'updates available')}
          </span>
        </div>

        {status.extensionUpdates.length === 0 ? (
          <p className="text-xs text-stone-500">
            {tr(
              lang,
              'Chưa có gói Theme/Plugin nào khớp với Registry đã đồng bộ. Bạn có thể thêm kho (Registry) trong mục Giao diện & Theme hoặc Plugin WASM, hoặc tuỳ chỉnh phiên bản theme trực tiếp ngay trong kho Theme.',
              'No installed themes/plugins matched synced registries yet. Add external registries in Themes or Plugins, or fork & bump custom theme versions directly in Themes.',
            )}
          </p>
        ) : (
          <div className="grid md:grid-cols-2 gap-3">
            {status.extensionUpdates.map((ext) => {
              const key = `${ext.kind}:${ext.slug}`;
              return (
                <div
                  key={key}
                  className="p-3.5 rounded-xl fc-surface-muted flex items-center justify-between gap-3"
                >
                  <div className="min-w-0">
                    <div className="text-xs font-bold truncate flex items-center gap-2">
                      <span>{ext.name}</span>
                      <span className="text-[10px] font-mono uppercase px-1.5 py-0.5 rounded bg-black/5 dark:bg-white/10">
                        {ext.kind}
                      </span>
                    </div>
                    <div className="text-[11px] font-mono text-stone-500 mt-0.5">
                      v{ext.currentVersion} →{' '}
                      <span className={ext.updateAvailable ? 'text-orange-600 font-bold' : ''}>
                        v{ext.latestVersion}
                      </span>{' '}
                      · {ext.registryName}
                    </div>
                  </div>
                  {ext.updateAvailable ? (
                    <button
                      type="button"
                      disabled={extBusyId === key || !canWrite}
                      onClick={() => void handleUpdateExtension(ext)}
                      className="shrink-0 px-3 py-1.5 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold disabled:opacity-50 cursor-pointer"
                    >
                      {extBusyId === key
                        ? tr(lang, 'Đang cập nhật…', 'Updating…')
                        : tr(lang, 'Cập nhật 1-Click', '1-Click Update')}
                    </button>
                  ) : (
                    <span className="text-[11px] font-mono text-emerald-600 dark:text-emerald-400 shrink-0">
                      ✓ Latest
                    </span>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
