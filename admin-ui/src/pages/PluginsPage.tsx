import { ChangeEvent, FormEvent, useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  History,
  Package,
  Power,
  Puzzle,
  RotateCcw,
  Settings2,
  ShieldCheck,
  Trash2,
  Upload,
} from 'lucide-react';
import {
  apiRequest,
  apiUpload,
  BundledPluginSummary,
  ExtensionVersionRecord,
  PluginPermissions,
  PluginRecord,
  PluginsListResponse,
} from '../api/client';
import { ExtensionInstallPanel } from '../components/ExtensionInstallPanel';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
}

export function PluginsPage({ lang }: Props) {
  const [installed, setInstalled] = useState<PluginRecord[]>([]);
  const [bundled, setBundled] = useState<BundledPluginSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [busySlug, setBusySlug] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  // Permission review drawer state
  const [reviewing, setReviewing] = useState<PluginRecord | null>(null);
  const [reviewPerms, setReviewPerms] = useState<PluginPermissions | null>(null);
  const [confirmDevOnly, setConfirmDevOnly] = useState(false);

  // Settings drawer state
  const [editingSettings, setEditingSettings] = useState<PluginRecord | null>(null);
  const [settingsDraft, setSettingsDraft] = useState<Record<string, unknown>>({});

  // Version history / rollback state
  const [historySlug, setHistorySlug] = useState<string | null>(null);
  const [versions, setVersions] = useState<ExtensionVersionRecord[]>([]);

  // Phase E3: Scheduled plugin cron job runs
  const [cronRuns, setCronRuns] = useState<
    {
      pluginId: string;
      pluginSlug: string;
      pluginName: string;
      jobName: string;
      intervalSeconds: number;
      lastRunAt: string | null;
      nextRunAt: string;
      lastStatus: string;
      lastDurationMs: number;
      lastError: string;
    }[]
  >([]);

  const loadPlugins = useCallback(async () => {
    setLoading(true);
    setError('');
    try {
      const [res, crons] = await Promise.all([
        apiRequest<PluginsListResponse>('GET', '/api/v1/plugins'),
        apiRequest<typeof cronRuns>('GET', '/api/v1/plugins/cron-runs').catch(() => []),
      ]);
      setInstalled(res.installed);
      setBundled(res.bundled);
      setCronRuns(crons);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load plugins');
    } finally {
      setLoading(false);
    }
  }, []);

  async function triggerCron(slug: string, jobName: string) {
    setBusySlug(`${slug}:${jobName}`);
    setError('');
    setNotice('');
    try {
      const res = await apiRequest<{ lastStatus: string; lastDurationMs: number }>(
        'POST',
        `/api/v1/plugins/${encodeURIComponent(slug)}/cron/${encodeURIComponent(jobName)}/run`,
      );
      setNotice(
        tr(
          lang,
          `Đã chạy cron '${slug}:${jobName}' (${res.lastStatus}, ${res.lastDurationMs} ms).`,
          `Executed cron '${slug}:${jobName}' (${res.lastStatus}, ${res.lastDurationMs} ms).`,
        ),
      );
      await loadPlugins();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Cron trigger failed');
    } finally {
      setBusySlug(null);
    }
  }

  useEffect(() => {
    void loadPlugins();
  }, [loadPlugins]);

  async function installBundled(slug: string) {
    setBusySlug(slug);
    setError('');
    setNotice('');
    try {
      const rec = await apiRequest<PluginRecord>('POST', `/api/v1/plugins/install-bundled/${slug}`);
      setNotice(
        tr(
          lang,
          `Đã cài plugin '${rec.name}' ở trạng thái chờ duyệt quyền (pending_approval). Hãy kiểm tra quyền bên dưới trước khi kích hoạt.`,
          `Installed '${rec.name}' in pending_approval state. Review its permissions below before activating.`,
        ),
      );
      await loadPlugins();
      openReview(rec);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Install failed');
    } finally {
      setBusySlug(null);
    }
  }

  async function handleZipUpload(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    setBusySlug('__upload__');
    setError('');
    setNotice('');
    try {
      const form = new FormData();
      form.append('file', file);
      const rec = await apiUpload<PluginRecord>('/api/v1/plugins/upload', form);
      setNotice(
        tr(
          lang,
          `Đã tải lên plugin '${rec.name}' (SHA-256 đã xác minh). Hãy duyệt quyền để kích hoạt.`,
          `Uploaded plugin '${rec.name}' (WASM verified). Review permissions to activate.`,
        ),
      );
      await loadPlugins();
      openReview(rec);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Plugin ZIP upload failed');
    } finally {
      setBusySlug(null);
    }
  }

  function openReview(p: PluginRecord) {
    setReviewing(p);
    setReviewPerms(structuredClone(p.requestedPermissions));
    setConfirmDevOnly(false);
  }

  function toggleStringPerm(field: 'routes' | 'hooks' | 'blocks' | 'httpOutbound', val: string) {
    if (!reviewPerms) return;
    const list = reviewPerms[field];
    const next = list.includes(val) ? list.filter((x) => x !== val) : [...list, val];
    setReviewPerms({ ...reviewPerms, [field]: next });
  }

  async function handleApproveSubmit(e: FormEvent) {
    e.preventDefault();
    if (!reviewing || !reviewPerms) return;
    setBusySlug(reviewing.slug);
    setError('');
    setNotice('');
    try {
      const updated = await apiRequest<PluginRecord>(
        'POST',
        `/api/v1/plugins/${reviewing.slug}/approve`,
        {
          approvedPermissions: reviewPerms,
          confirmDevOnly,
        },
      );
      setNotice(
        tr(
          lang,
          `Đã duyệt quyền và kích hoạt plugin '${updated.name}' trong Wasmtime sandbox.`,
          `Approved permissions and activated '${updated.name}' inside Wasmtime sandbox.`,
        ),
      );
      setReviewing(null);
      setReviewPerms(null);
      await loadPlugins();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Approval failed');
    } finally {
      setBusySlug(null);
    }
  }

  async function disablePlugin(slug: string) {
    setBusySlug(slug);
    setError('');
    try {
      await apiRequest<PluginRecord>('POST', `/api/v1/plugins/${slug}/disable`);
      setNotice(tr(lang, `Đã tạm dừng plugin '${slug}'.`, `Disabled plugin '${slug}'.`));
      await loadPlugins();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Disable failed');
    } finally {
      setBusySlug(null);
    }
  }

  async function enablePlugin(slug: string) {
    setBusySlug(slug);
    setError('');
    try {
      await apiRequest<PluginRecord>('POST', `/api/v1/plugins/${slug}/enable`);
      setNotice(
        tr(
          lang,
          `Đã bật lại plugin '${slug}' (đã reset bộ đếm lỗi).`,
          `Re-enabled plugin '${slug}' (fault counter reset).`,
        ),
      );
      await loadPlugins();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Enable failed');
    } finally {
      setBusySlug(null);
    }
  }

  async function openHistory(slug: string) {
    setError('');
    try {
      const res = await apiRequest<{ items: ExtensionVersionRecord[] }>(
        'GET',
        `/api/v1/extensions/plugin/${encodeURIComponent(slug)}/versions`,
      );
      setVersions(res.items);
      setHistorySlug(slug);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Load history failed');
    }
  }

  async function rollbackPlugin(slug: string, version?: string) {
    setBusySlug(slug);
    setError('');
    try {
      const res = await apiRequest<{ version: string }>(
        'POST',
        `/api/v1/extensions/plugin/${encodeURIComponent(slug)}/rollback`,
        { version: version ?? null },
      );
      setNotice(
        tr(
          lang,
          `Đã rollback plugin '${slug}' về v${res.version} (giữ nguyên dữ liệu KV & cấu hình).`,
          `Rolled back plugin '${slug}' to v${res.version} (KV data & settings preserved).`,
        ),
      );
      setHistorySlug(null);
      await loadPlugins();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Rollback failed');
    } finally {
      setBusySlug(null);
    }
  }

  async function uninstallPlugin(slug: string, purgeData = false) {
    setBusySlug(slug);
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/plugins/${slug}?purgeData=${purgeData ? 'true' : 'false'}`);
      setNotice(
        purgeData
          ? tr(lang, `Đã gỡ hoàn toàn plugin '${slug}' và xóa sạch dữ liệu sandbox/KV.`, `Uninstalled '${slug}' and permanently purged its sandbox/KV data.`)
          : tr(lang, `Đã gỡ mã thực thi plugin '${slug}' (dữ liệu KV & cấu hình được bảo toàn an toàn).`, `Uninstalled '${slug}' binary (KV data & settings safely preserved).`),
      );
      if (reviewing?.slug === slug) setReviewing(null);
      if (editingSettings?.slug === slug) setEditingSettings(null);
      await loadPlugins();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Uninstall failed');
    } finally {
      setBusySlug(null);
    }
  }

  function openSettings(p: PluginRecord) {
    setEditingSettings(p);
    setSettingsDraft({ ...(p.settings ?? {}) });
  }

  async function saveSettings(e: FormEvent) {
    e.preventDefault();
    if (!editingSettings) return;
    setBusySlug(editingSettings.slug);
    setError('');
    try {
      await apiRequest<PluginRecord>('PUT', `/api/v1/plugins/${editingSettings.slug}/settings`, {
        settings: settingsDraft,
      });
      setNotice(tr(lang, `Đã lưu cấu hình plugin '${editingSettings.name}'.`, `Saved settings for '${editingSettings.name}'.`));
      setEditingSettings(null);
      await loadPlugins();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save plugin settings');
    } finally {
      setBusySlug(null);
    }
  }

  if (loading) {
    return <div className="text-sm text-slate-500">{tr(lang, 'Đang tải danh sách plugin WASM…', 'Loading WASM plugins…')}</div>;
  }

  return (
    <div className="space-y-6 max-w-5xl">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2">
            <Puzzle className="w-6 h-6 text-orange-600" />
            {tr(lang, 'Plugin WebAssembly (Wasmtime Sandbox)', 'WebAssembly Plugins (Wasmtime Sandbox)')}
          </h1>
          <p className="text-sm text-slate-600 dark:text-slate-400 mt-1">
            {tr(
              lang,
              'Mọi plugin chạy cách ly bằng Wasmtime với giới hạn RAM, CPU fuel, timeout & circuit breaker tự tắt khi lỗi; xác minh chữ ký Ed25519 và duyệt quyền trước khi kích hoạt.',
              'All plugins run inside an isolated Wasmtime sandbox with RAM/fuel/timeout caps and fault circuit breaker; Ed25519 signature verification and admin permission approval required.',
            )}
          </p>
        </div>

        <label className="inline-flex items-center gap-2 px-3 py-1.5 rounded-xl text-xs font-semibold border border-slate-300 dark:border-slate-700 cursor-pointer">
          <Upload className="w-3.5 h-3.5" />
          <span>{busySlug === '__upload__' ? tr(lang, 'Đang tải…', 'Uploading…') : tr(lang, 'Tải nhanh .zip cũ', 'Quick .zip Upload')}</span>
          <input
            type="file"
            accept=".zip,application/zip"
            className="hidden"
            onChange={(e) => void handleZipUpload(e)}
            disabled={busySlug !== null}
          />
        </label>
      </div>

      <ExtensionInstallPanel
        kind="plugin"
        lang={lang}
        onInstalled={async (msg) => {
          setNotice(msg);
          await loadPlugins();
        }}
      />

      {error && (
        <div className="p-3.5 rounded-xl border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 text-sm text-red-700 dark:text-red-300">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3.5 rounded-xl border border-emerald-300 dark:border-emerald-800 bg-emerald-50 dark:bg-emerald-950/40 text-sm text-emerald-700 dark:text-emerald-300">
          {notice}
        </div>
      )}

      {/* Permission Review Modal / Panel */}
      {reviewing && reviewPerms && (
        <form
          onSubmit={(e) => void handleApproveSubmit(e)}
          className="rounded-2xl border-2 border-orange-500 bg-white dark:bg-slate-900 p-5 space-y-4 shadow-sm"
        >
          <div className="flex items-start justify-between gap-3">
            <div>
              <h2 className="text-base font-bold flex items-center gap-2">
                <ShieldCheck className="w-5 h-5 text-orange-600" />
                {tr(lang, 'Duyệt quyền trước khi kích hoạt:', 'Approve Permissions Before Activation:')}{' '}
                <span>{reviewing.name}</span>
              </h2>
              <p className="text-xs text-slate-500 font-mono mt-0.5">
                slug: {reviewing.slug} · v{reviewing.version} · API v{reviewing.apiVersion} · SHA-256:{' '}
                {reviewing.wasmSha256.slice(0, 16)}…
              </p>
            </div>
            <button
              type="button"
              onClick={() => setReviewing(null)}
              className="text-xs px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer"
            >
              {tr(lang, 'Đóng', 'Close')}
            </button>
          </div>

          <div className="grid sm:grid-cols-3 gap-2 text-xs bg-slate-50 dark:bg-slate-950 p-3 rounded-xl border border-slate-200 dark:border-slate-800">
            <div>
              <span className="text-slate-500">RAM cap:</span>{' '}
              <strong className="font-mono">{reviewing.manifest.limits.maxMemoryMb} MB</strong>
            </div>
            <div>
              <span className="text-slate-500">Timeout:</span>{' '}
              <strong className="font-mono">{reviewing.manifest.limits.maxExecutionMs} ms</strong>
            </div>
            <div>
              <span className="text-slate-500">CPU Fuel:</span>{' '}
              <strong className="font-mono">{reviewing.manifest.limits.maxFuel.toLocaleString()}</strong>
            </div>
          </div>

          {reviewing.devOnly && (
            <div className="p-3.5 rounded-xl border border-red-400 dark:border-red-800 bg-red-50 dark:bg-red-950/50 text-xs text-red-800 dark:text-red-200 space-y-2">
              <div className="font-bold flex items-center gap-1.5">
                <AlertTriangle className="w-4 h-4 shrink-0" />
                {tr(
                  lang,
                  'CẢNH BÁO DEV ONLY: Plugin này chỉ dùng cho phát triển / kiểm thử, tuyệt đối không bật trên website thật!',
                  'DEV-ONLY WARNING: This plugin is for development/testing only and must NOT be enabled in production!',
                )}
              </div>
              <label className="flex items-center gap-2 cursor-pointer font-semibold">
                <input
                  type="checkbox"
                  checked={confirmDevOnly}
                  onChange={(e) => setConfirmDevOnly(e.target.checked)}
                />
                {tr(
                  lang,
                  'Tôi xác nhận đây là môi trường dev/thử nghiệm và đồng ý bật plugin DEV ONLY này.',
                  'I confirm this is a development/test environment and explicitly approve this DEV-ONLY plugin.',
                )}
              </label>
            </div>
          )}

          <div className="grid sm:grid-cols-2 gap-4 text-xs">
            <div className="space-y-2">
              <div className="font-semibold">{tr(lang, 'Quyền hệ thống & dữ liệu', 'Storage & Sandbox Capabilities')}</div>
              {reviewing.requestedPermissions.kvStorage && (
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={reviewPerms.kvStorage}
                    onChange={(e) => setReviewPerms({ ...reviewPerms, kvStorage: e.target.checked })}
                  />
                  <span>KV Database cách ly (`plugin_kv`)</span>
                </label>
              )}
              {reviewing.requestedPermissions.fsData && (
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={reviewPerms.fsData}
                    onChange={(e) => setReviewPerms({ ...reviewPerms, fsData: e.target.checked })}
                  />
                  <span>Thư mục file riêng (`plugin_data/{reviewing.slug}`)</span>
                </label>
              )}
              {reviewing.requestedPermissions.httpOutbound.length > 0 && (
                <div className="space-y-1">
                  <div className="text-slate-500">HTTP Outbound (SSRF-guarded):</div>
                  {reviewing.requestedPermissions.httpOutbound.map((h) => (
                    <label key={h} className="flex items-center gap-2 cursor-pointer font-mono">
                      <input
                        type="checkbox"
                        checked={reviewPerms.httpOutbound.includes(h)}
                        onChange={() => toggleStringPerm('httpOutbound', h)}
                      />
                      <span>{h}</span>
                    </label>
                  ))}
                </div>
              )}
              {!reviewing.requestedPermissions.kvStorage &&
                !reviewing.requestedPermissions.fsData &&
                reviewing.requestedPermissions.httpOutbound.length === 0 && (
                  <div className="text-slate-500">{tr(lang, 'Không yêu cầu quyền lưu trữ hay mạng ngoài.', 'No storage or outbound HTTP permissions requested.')}</div>
                )}
            </div>

            <div className="space-y-2">
              <div className="font-semibold">{tr(lang, 'Hook, Route, Block & Content Type', 'Hooks, Routes, Blocks & Content Types')}</div>
              {reviewing.requestedPermissions.hooks.map((hk) => (
                <label key={hk} className="flex items-center gap-2 cursor-pointer font-mono">
                  <input
                    type="checkbox"
                    checked={reviewPerms.hooks.includes(hk)}
                    onChange={() => toggleStringPerm('hooks', hk)}
                  />
                  <span>hook: {hk}</span>
                </label>
              ))}
              {reviewing.requestedPermissions.routes.map((rt) => (
                <label key={rt} className="flex items-center gap-2 cursor-pointer font-mono">
                  <input
                    type="checkbox"
                    checked={reviewPerms.routes.includes(rt)}
                    onChange={() => toggleStringPerm('routes', rt)}
                  />
                  <span>route: {rt}</span>
                </label>
              ))}
              {reviewing.requestedPermissions.blocks.map((bk) => (
                <label key={bk} className="flex items-center gap-2 cursor-pointer font-mono">
                  <input
                    type="checkbox"
                    checked={reviewPerms.blocks.includes(bk)}
                    onChange={() => toggleStringPerm('blocks', bk)}
                  />
                  <span>block: {bk}</span>
                </label>
              ))}
              {reviewing.requestedPermissions.contentTypes.map((ct) => (
                <label key={ct.slug} className="flex items-center gap-2 cursor-pointer font-mono">
                  <input
                    type="checkbox"
                    checked={reviewPerms.contentTypes.some((x) => x.slug === ct.slug)}
                    onChange={(e) => {
                      const next = e.target.checked
                        ? [...reviewPerms.contentTypes, ct]
                        : reviewPerms.contentTypes.filter((x) => x.slug !== ct.slug);
                      setReviewPerms({ ...reviewPerms, contentTypes: next });
                    }}
                  />
                  <span>content_type: {ct.slug}</span>
                </label>
              ))}
            </div>
          </div>

          <div className="flex items-center gap-3 pt-2">
            <button
              type="submit"
              disabled={busySlug !== null || (reviewing.devOnly && !confirmDevOnly)}
              className="px-4 py-2 rounded-xl text-sm font-semibold bg-emerald-600 hover:bg-emerald-700 text-white disabled:opacity-50 cursor-pointer"
            >
              {tr(lang, 'Duyệt quyền & Kích hoạt', 'Approve & Activate')}
            </button>
          </div>
        </form>
      )}

      {/* Dynamic Plugin Settings Editor */}
      {editingSettings && (
        <form
          onSubmit={(e) => void saveSettings(e)}
          className="rounded-2xl border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 p-5 space-y-4"
        >
          <div className="flex items-center justify-between">
            <h2 className="text-base font-bold flex items-center gap-2">
              <Settings2 className="w-5 h-5 text-orange-600" />
              {tr(lang, 'Cài đặt plugin:', 'Plugin Settings:')} {editingSettings.name}
            </h2>
            <button
              type="button"
              onClick={() => setEditingSettings(null)}
              className="text-xs px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer"
            >
              {tr(lang, 'Đóng', 'Close')}
            </button>
          </div>
          {editingSettings.manifest.settingsSchema.length === 0 ? (
            <div className="text-xs text-slate-500">
              {tr(lang, 'Plugin này không khai báo trường cài đặt tùy chỉnh.', 'This plugin declares no configurable settings.')}
            </div>
          ) : (
            <div className="grid sm:grid-cols-2 gap-4">
              {editingSettings.manifest.settingsSchema.map((field) => {
                const val = settingsDraft[field.key] ?? field.defaultValue;
                return (
                  <label key={field.key} className="block space-y-1">
                    <span className="text-xs font-semibold">
                      {lang === 'en' ? field.labelEn : field.labelVi}
                    </span>
                    {field.kind === 'select' ? (
                      <select
                        value={String(val)}
                        onChange={(e) =>
                          setSettingsDraft({ ...settingsDraft, [field.key]: e.target.value })
                        }
                        className="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
                      >
                        {field.options.map((opt) => (
                          <option key={opt} value={opt}>
                            {opt}
                          </option>
                        ))}
                      </select>
                    ) : field.kind === 'boolean' ? (
                      <div className="pt-1">
                        <input
                          type="checkbox"
                          checked={Boolean(val)}
                          onChange={(e) =>
                            setSettingsDraft({ ...settingsDraft, [field.key]: e.target.checked })
                          }
                        />
                      </div>
                    ) : (
                      <input
                        type="text"
                        value={String(val)}
                        onChange={(e) =>
                          setSettingsDraft({ ...settingsDraft, [field.key]: e.target.value })
                        }
                        className="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
                      />
                    )}
                    {field.description && (
                      <span className="block text-[11px] text-slate-500">{field.description}</span>
                    )}
                  </label>
                );
              })}
            </div>
          )}
          <button
            type="submit"
            disabled={busySlug !== null}
            className="px-4 py-2 rounded-xl text-sm font-semibold bg-orange-600 hover:bg-orange-700 text-white cursor-pointer"
          >
            {tr(lang, 'Lưu cấu hình plugin', 'Save Plugin Settings')}
          </button>
        </form>
      )}

      {/* Version History & Rollback Drawer */}
      {historySlug && (
        <div className="rounded-2xl border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 p-5 space-y-3">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-bold flex items-center gap-2">
              <History className="w-4 h-4 text-orange-600" />
              {tr(lang, 'Lịch sử phiên bản & Rollback:', 'Version History & Rollback:')} {historySlug}
            </h2>
            <button
              type="button"
              onClick={() => setHistorySlug(null)}
              className="text-xs px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer"
            >
              {tr(lang, 'Đóng', 'Close')}
            </button>
          </div>
          {versions.length === 0 ? (
            <p className="text-xs text-slate-500">
              {tr(lang, 'Chưa có bản chụp lịch sử nào.', 'No version snapshots recorded yet.')}
            </p>
          ) : (
            <div className="space-y-2">
              {versions.map((v) => (
                <div
                  key={v.id}
                  className="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded-lg border border-slate-200 dark:border-slate-800 text-xs"
                >
                  <div>
                    <span className="font-mono font-bold">v{v.version}</span>{' '}
                    {v.isCurrent && (
                      <span className="px-2 py-0.5 rounded-full bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300 text-[10px] font-semibold">
                        {tr(lang, 'Hiện tại', 'Current')}
                      </span>
                    )}{' '}
                    <span className="font-mono text-slate-500">
                      {v.signatureStatus} · {new Date(v.installedAt).toLocaleString()}
                    </span>
                  </div>
                  {!v.isCurrent && (
                    <button
                      type="button"
                      disabled={busySlug !== null}
                      onClick={() => void rollbackPlugin(historySlug, v.version)}
                      className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 font-semibold cursor-pointer"
                    >
                      <RotateCcw className="w-3 h-3" />
                      {tr(lang, 'Rollback về bản này', 'Rollback')}
                    </button>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Installed Plugins List */}
      <section className="space-y-3">
        <h2 className="text-sm font-semibold uppercase tracking-wide text-slate-500">
          {tr(lang, 'Plugin đã cài đặt', 'Installed Plugins')} ({installed.length})
        </h2>
        {installed.length === 0 ? (
          <div className="p-6 rounded-xl border border-dashed border-slate-300 dark:border-slate-700 text-sm text-slate-500 text-center">
            {tr(
              lang,
              'Chưa có plugin nào được cài. Bạn có thể cài từ bên ngoài ở trên hoặc cài 3 plugin mẫu WASM phía dưới.',
              'No plugins installed yet. Install externally above or install one of the 3 bundled sample WASM plugins below.',
            )}
          </div>
        ) : (
          <div className="space-y-3">
            {installed.map((p) => (
              <div
                key={p.id}
                className={`rounded-xl border bg-white dark:bg-slate-900 p-4 space-y-3 ${
                  p.status === 'auto_disabled'
                    ? 'border-red-400 dark:border-red-800'
                    : 'border-slate-200 dark:border-slate-800'
                }`}
              >
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <h3 className="font-bold text-sm">{p.name}</h3>
                      <span className="text-[11px] font-mono px-2 py-0.5 rounded bg-slate-100 dark:bg-slate-800">
                        v{p.version}
                      </span>
                      <span
                        className={`text-[11px] font-semibold px-2 py-0.5 rounded-full ${
                          p.status === 'active'
                            ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300'
                            : p.status === 'auto_disabled'
                              ? 'bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300'
                              : p.status === 'pending_approval'
                                ? 'bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300'
                                : 'bg-slate-200 text-slate-700 dark:bg-slate-800 dark:text-slate-300'
                        }`}
                      >
                        {p.status}
                      </span>
                      {p.signatureStatus && (
                        <span
                          className={`text-[10px] font-mono px-2 py-0.5 rounded-full ${
                            p.signatureStatus === 'verified_trusted' || p.signatureStatus === 'bundled'
                              ? 'bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300'
                              : 'bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300'
                          }`}
                        >
                          {p.signatureStatus}
                        </span>
                      )}
                      {p.devOnly && (
                        <span className="text-[11px] font-bold px-2 py-0.5 rounded-full bg-red-100 text-red-700 dark:bg-red-950 dark:text-red-300">
                          DEV ONLY
                        </span>
                      )}
                    </div>
                    <p className="text-xs text-slate-600 dark:text-slate-400">{p.description}</p>
                    <div className="text-[11px] font-mono text-slate-500">
                      {p.extensionId ? `id: ${p.extensionId} · ` : ''}SHA-256: {p.wasmSha256.slice(0, 16)}… · Limits:{' '}
                      {p.manifest.limits.maxMemoryMb}MB / {p.manifest.limits.maxExecutionMs}ms /{' '}
                      {p.manifest.limits.maxFuel.toLocaleString()} fuel
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5">
                    {p.status === 'pending_approval' && (
                      <button
                        type="button"
                        onClick={() => openReview(p)}
                        className="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg text-xs font-semibold bg-emerald-600 text-white cursor-pointer"
                      >
                        <CheckCircle2 className="w-3.5 h-3.5" />
                        {tr(lang, 'Duyệt quyền & Bật', 'Review & Activate')}
                      </button>
                    )}
                    {(p.status === 'disabled' || p.status === 'auto_disabled') && (
                      <>
                        <button
                          type="button"
                          disabled={busySlug !== null}
                          onClick={() => void enablePlugin(p.slug)}
                          className="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg text-xs font-semibold bg-emerald-600 text-white cursor-pointer"
                        >
                          <Power className="w-3.5 h-3.5" />
                          {tr(lang, 'Bật lại', 'Enable')}
                        </button>
                        <button
                          type="button"
                          onClick={() => openReview(p)}
                          className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-xs border border-slate-300 dark:border-slate-700 cursor-pointer"
                        >
                          <ShieldCheck className="w-3.5 h-3.5" />
                          {tr(lang, 'Quyền', 'Perms')}
                        </button>
                      </>
                    )}
                    {p.status === 'active' && (
                      <button
                        type="button"
                        onClick={() => void disablePlugin(p.slug)}
                        disabled={busySlug !== null}
                        className="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg text-xs font-semibold border border-slate-300 dark:border-slate-700 cursor-pointer"
                      >
                        <Power className="w-3.5 h-3.5" />
                        {tr(lang, 'Tạm dừng', 'Disable')}
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => void openHistory(p.slug)}
                      className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-xs border border-slate-300 dark:border-slate-700 cursor-pointer"
                      title={tr(lang, 'Lịch sử & Rollback', 'Version history & rollback')}
                    >
                      <History className="w-3.5 h-3.5" />
                    </button>
                    {p.manifest.settingsSchema.length > 0 && (
                      <button
                        type="button"
                        onClick={() => openSettings(p)}
                        className="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg text-xs font-semibold border border-slate-300 dark:border-slate-700 cursor-pointer"
                      >
                        <Settings2 className="w-3.5 h-3.5" />
                        {tr(lang, 'Cài đặt', 'Settings')}
                      </button>
                    )}
                    {p.status !== 'uninstalled_preserved' ? (
                      <button
                        type="button"
                        onClick={() => void uninstallPlugin(p.slug, false)}
                        disabled={busySlug !== null}
                        title={tr(lang, 'Gỡ an toàn (giữ dữ liệu KV & cài đặt)', 'Safe uninstall (keep KV & settings)')}
                        className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-xs font-semibold text-red-600 border border-red-200 dark:border-red-900 cursor-pointer"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                        {tr(lang, 'Gỡ', 'Uninstall')}
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => void uninstallPlugin(p.slug, true)}
                        disabled={busySlug !== null}
                        className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-xs font-semibold bg-red-600 text-white cursor-pointer"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                        {tr(lang, 'Xóa sạch dữ liệu', 'Purge Data')}
                      </button>
                    )}
                  </div>
                </div>

                {p.status === 'auto_disabled' && (
                  <div className="p-3 rounded-lg bg-red-50 dark:bg-red-950/50 border border-red-300 dark:border-red-800 text-xs text-red-800 dark:text-red-200 flex items-center gap-2">
                    <AlertTriangle className="w-4 h-4 shrink-0" />
                    <span>
                      {tr(
                        lang,
                        `Circuit Breaker đã tự động tắt plugin sau ${p.consecutiveFailures ?? 3} lỗi liên tiếp để bảo vệ CMS.`,
                        `Circuit breaker automatically disabled this plugin after ${p.consecutiveFailures ?? 3} consecutive runtime faults.`,
                      )}
                    </span>
                  </div>
                )}

                {p.status === 'uninstalled_preserved' && (
                  <div className="p-2.5 rounded-lg bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-800 text-xs text-slate-600 dark:text-slate-400">
                    {tr(
                      lang,
                      'Mã thực thi đã gỡ; dữ liệu KV & cấu hình vẫn được bảo toàn. Cài lại plugin để khôi phục hoặc bấm "Xóa sạch dữ liệu" để xóa vĩnh viễn.',
                      'Executable removed; KV data & settings are safely preserved. Reinstall to restore or click "Purge Data" to delete permanently.',
                    )}
                  </div>
                )}

                {p.status === 'active' && p.approvedPermissions.routes.length > 0 && (
                  <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-slate-100 dark:border-slate-800 text-xs">
                    <span className="text-slate-500">{tr(lang, 'Route đang mở:', 'Live Routes:')}</span>
                    {p.approvedPermissions.routes.map((rt) => (
                      <a
                        key={rt}
                        href={rt}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="inline-flex items-center gap-1 font-mono text-orange-600 hover:underline"
                      >
                        {rt}
                        <ExternalLink className="w-3 h-3" />
                      </a>
                    ))}
                  </div>
                )}

                {p.lastError && (
                  <div className="p-2.5 rounded-lg bg-red-50 dark:bg-red-950/40 text-xs text-red-700 dark:text-red-300 font-mono">
                    Last sandbox error: {p.lastError}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Phase E3: Scheduled Plugin Cron Jobs */}
      {cronRuns.length > 0 && (
        <section className="space-y-3">
          <h2 className="text-sm font-semibold uppercase tracking-wide text-slate-500">
            {tr(lang, 'Tác vụ định kỳ Plugin (Cron Sandbox)', 'Scheduled Plugin Cron Jobs')}
          </h2>
          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-x-auto">
            <table className="w-full text-xs">
              <thead className="bg-slate-50 dark:bg-slate-950 text-left">
                <tr>
                  <th className="px-3.5 py-2 font-semibold">Plugin / Job</th>
                  <th className="px-3.5 py-2 font-semibold">{tr(lang, 'Chu kỳ', 'Interval')}</th>
                  <th className="px-3.5 py-2 font-semibold">{tr(lang, 'Trạng thái', 'Status')}</th>
                  <th className="px-3.5 py-2 font-semibold">{tr(lang, 'Chạy gần nhất', 'Last Run')}</th>
                  <th className="px-3.5 py-2 font-semibold text-right">{tr(lang, 'Thao tác', 'Action')}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
                {cronRuns.map((c) => (
                  <tr key={`${c.pluginId}:${c.jobName}`}>
                    <td className="px-3.5 py-2.5">
                      <div className="font-mono font-semibold">
                        {c.pluginSlug}:{c.jobName}
                      </div>
                      {c.lastError && (
                        <div className="text-[11px] text-red-600 dark:text-red-400 truncate max-w-md">
                          {c.lastError}
                        </div>
                      )}
                    </td>
                    <td className="px-3.5 py-2.5 font-mono">{c.intervalSeconds}s</td>
                    <td className="px-3.5 py-2.5">
                      <span
                        className={`px-2 py-0.5 rounded-full text-[11px] font-semibold ${
                          c.lastStatus === 'ok'
                            ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300'
                            : c.lastStatus === 'error'
                              ? 'bg-red-100 text-red-700 dark:bg-red-950 dark:text-red-300'
                              : 'bg-slate-200 text-slate-700 dark:bg-slate-800 dark:text-slate-300'
                        }`}
                      >
                        {c.lastStatus}
                        {c.lastDurationMs > 0 ? ` · ${c.lastDurationMs}ms` : ''}
                      </span>
                    </td>
                    <td className="px-3.5 py-2.5 font-mono text-slate-500">
                      {c.lastRunAt ? new Date(c.lastRunAt).toLocaleString() : '—'}
                    </td>
                    <td className="px-3.5 py-2.5 text-right">
                      <button
                        type="button"
                        disabled={busySlug !== null}
                        onClick={() => void triggerCron(c.pluginSlug, c.jobName)}
                        className="px-2.5 py-1 rounded-lg bg-orange-600 text-white font-semibold hover:bg-orange-700 cursor-pointer disabled:opacity-50"
                      >
                        {tr(lang, 'Chạy ngay', 'Run Now')}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}

      {/* Bundled Official Sample WASM Plugins */}
      <section className="space-y-3">
        <h2 className="text-sm font-semibold uppercase tracking-wide text-slate-500">
          {tr(lang, '3 Plugin mẫu WASM đi kèm (Biên dịch sẵn từ Rust)', '3 Official Sample WASM Plugins (Pre-compiled Rust)')}
        </h2>
        <div className="grid md:grid-cols-3 gap-4">
          {bundled.map((b) => {
            const already = installed.some((x) => x.slug === b.slug);
            return (
              <div
                key={b.slug}
                className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-4 flex flex-col justify-between gap-3"
              >
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="inline-flex items-center gap-1.5 font-bold text-sm">
                      <Package className="w-4 h-4 text-orange-600" />
                      {b.manifest.name}
                    </span>
                  </div>
                  {b.manifest.devOnly && (
                    <span className="inline-block text-[10px] font-bold px-2 py-0.5 rounded bg-red-100 text-red-700 dark:bg-red-950 dark:text-red-300">
                      DEV ONLY — MOCK GATEWAY
                    </span>
                  )}
                  <p className="text-xs text-slate-600 dark:text-slate-400">{b.manifest.description}</p>
                  <div className="text-[11px] font-mono text-slate-500">
                    {(b.wasmSizeBytes / 1024).toFixed(1)} KB `.wasm` · Hooks: {b.manifest.permissions.hooks.join(', ') || 'none'}
                  </div>
                </div>
                <button
                  type="button"
                  disabled={busySlug !== null}
                  onClick={() => void installBundled(b.slug)}
                  className="w-full py-2 rounded-lg text-xs font-semibold border border-orange-600 text-orange-600 hover:bg-orange-600 hover:text-white transition cursor-pointer disabled:opacity-50"
                >
                  {already
                    ? tr(lang, 'Cài lại để duyệt quyền', 'Re-install for Review')
                    : tr(lang, 'Cài đặt & Duyệt quyền', 'Install for Permission Review')}
                </button>
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}
