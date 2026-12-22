import { ChangeEvent, useCallback, useEffect, useMemo, useState } from 'react';
import {
  ArrowLeft,
  Check,
  Download,
  GitFork,
  History,
  LayoutGrid,
  Monitor,
  Palette,
  RotateCcw,
  Save,
  Smartphone,
  Tablet,
  Tag,
  Trash2,
  Upload,
} from 'lucide-react';
import {
  apiRequest,
  apiUpload,
  CustomizerResponse,
  ExtensionVersionRecord,
  hasPermission,
  PublicUser,
  ThemesListResponse,
  ThemeWithState,
} from '../api/client';
import { ExtensionInstallPanel } from '../components/ExtensionInstallPanel';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  user: PublicUser;
  onOpenVisualBuilder?: (slug: string) => void;
}

type ViewportMode = 'desktop' | 'tablet' | 'mobile';

function bumpSemver(ver: string, part: 'major' | 'minor' | 'patch'): string {
  const clean = ver.trim().replace(/^v/i, '').split('-')[0] ?? '1.0.0';
  const nums = clean.split('.').map((n) => Number.parseInt(n, 10));
  const maj = Number.isFinite(nums[0]) ? (nums[0] as number) : 1;
  const min = Number.isFinite(nums[1]) ? (nums[1] as number) : 0;
  const pat = Number.isFinite(nums[2]) ? (nums[2] as number) : 0;
  if (part === 'major') return `${maj + 1}.0.0`;
  if (part === 'minor') return `${maj}.${min + 1}.0`;
  return `${maj}.${min}.${pat + 1}`;
}

export function ThemesPage({ lang, user, onOpenVisualBuilder }: Props) {
  const [themes, setThemes] = useState<ThemeWithState[]>([]);
  const [activeTheme, setActiveTheme] = useState('');
  const [customizing, setCustomizing] = useState<ThemeWithState | null>(null);
  const [draftValues, setDraftValues] = useState<Record<string, string>>({});
  const [viewport, setViewport] = useState<ViewportMode>('desktop');
  const [busy, setBusy] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [historySlug, setHistorySlug] = useState<string | null>(null);
  const [versions, setVersions] = useState<ExtensionVersionRecord[]>([]);

  // Easy Theme Fork & Version Bump Modals
  const [forkSource, setForkSource] = useState<ThemeWithState | null>(null);
  const [forkSlug, setForkSlug] = useState('');
  const [forkName, setForkName] = useState('');
  const [forkVersion, setForkVersion] = useState('1.0.0');
  const [forkAsChild, setForkAsChild] = useState(true);

  const [editingMeta, setEditingMeta] = useState<ThemeWithState | null>(null);
  const [metaVersion, setMetaVersion] = useState('');
  const [metaName, setMetaName] = useState('');

  const canManage =
    hasPermission(user, 'themes.manage') || hasPermission(user, 'settings.write');

  const loadThemes = useCallback(async () => {
    try {
      const res = await apiRequest<ThemesListResponse>('GET', '/api/v1/themes');
      setThemes(res.themes);
      setActiveTheme(res.activeTheme);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load themes');
    }
  }, []);

  useEffect(() => {
    void loadThemes();
  }, [loadThemes]);

  function openCustomizer(t: ThemeWithState) {
    setCustomizing(t);
    setDraftValues({ ...t.values });
    setViewport('desktop');
    setError('');
    setNotice('');
  }

  async function handleActivate(slug: string) {
    setBusy(true);
    setError('');
    setNotice('');
    try {
      await apiRequest('POST', `/api/v1/themes/${encodeURIComponent(slug)}/activate`);
      setActiveTheme(slug);
      setNotice(
        tr(lang, `Đã kích hoạt giao diện '${slug}'.`, `Activated theme '${slug}'.`),
      );
      await loadThemes();
      if (customizing && customizing.slug === slug) {
        setCustomizing({ ...customizing, isActive: true });
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Activation failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleSaveCustomizer() {
    if (!customizing) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const saved = await apiRequest<CustomizerResponse>(
        'PUT',
        `/api/v1/themes/${encodeURIComponent(customizing.slug)}/customize`,
        { values: draftValues },
      );
      setDraftValues(saved.values);
      setNotice(
        tr(
          lang,
          'Đã lưu tùy chỉnh giao diện (áp dụng ngay trên website công khai).',
          'Theme customizations saved and applied live.',
        ),
      );
      await loadThemes();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Save customizer failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleResetCustomizer() {
    if (!customizing) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const reset = await apiRequest<CustomizerResponse>(
        'POST',
        `/api/v1/themes/${encodeURIComponent(customizing.slug)}/reset`,
      );
      setDraftValues(reset.values);
      setNotice(tr(lang, 'Đã khôi phục mặc định của theme.', 'Theme reset to defaults.'));
      await loadThemes();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Reset failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleZipUpload(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    setUploading(true);
    setError('');
    setNotice('');
    try {
      const fd = new FormData();
      fd.append('file', file);
      const installed = await apiUpload<{ slug: string; name: string; parent: string }>(
        '/api/v1/themes/install',
        fd,
      );
      setNotice(
        tr(
          lang,
          `Đã cài đặt theme '${installed.name}' (${installed.slug})${installed.parent ? ` — kế thừa từ ${installed.parent}` : ''}.`,
          `Installed theme '${installed.name}' (${installed.slug})${installed.parent ? ` — child of ${installed.parent}` : ''}.`,
        ),
      );
      await loadThemes();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'ZIP install failed');
    } finally {
      setUploading(false);
    }
  }

  async function handleDelete(slug: string, purgeData = false) {
    setError('');
    setNotice('');
    try {
      await apiRequest(
        'DELETE',
        `/api/v1/themes/${encodeURIComponent(slug)}?purgeData=${purgeData ? 'true' : 'false'}`,
      );
      setNotice(
        purgeData
          ? tr(lang, `Đã gỡ hoàn toàn theme '${slug}' và xóa tùy chỉnh.`, `Uninstalled '${slug}' and purged saved customizer data.`)
          : tr(lang, `Đã gỡ theme '${slug}' (giữ lại tùy chỉnh nếu cài lại sau).`, `Uninstalled '${slug}' (customizer settings safely preserved).`),
      );
      await loadThemes();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Uninstall failed');
    }
  }

  async function openHistory(slug: string) {
    setError('');
    try {
      const res = await apiRequest<{ items: ExtensionVersionRecord[] }>(
        'GET',
        `/api/v1/extensions/theme/${encodeURIComponent(slug)}/versions`,
      );
      setVersions(res.items);
      setHistorySlug(slug);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Load theme history failed');
    }
  }

  async function handleRollback(slug: string, version?: string) {
    setBusy(true);
    setError('');
    try {
      const res = await apiRequest<{ version: string }>(
        'POST',
        `/api/v1/extensions/theme/${encodeURIComponent(slug)}/rollback`,
        { version: version ?? null },
      );
      setNotice(tr(lang, `Đã rollback theme '${slug}' về v${res.version}.`, `Rolled back theme '${slug}' to v${res.version}.`));
      setHistorySlug(null);
      await loadThemes();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Theme rollback failed');
    } finally {
      setBusy(false);
    }
  }

  function openForkModal(t: ThemeWithState) {
    setForkSource(t);
    setForkSlug(`${t.slug}-custom`);
    setForkName(`${t.name} Custom`);
    setForkVersion('1.0.0');
    setForkAsChild(true);
    setError('');
    setNotice('');
  }

  async function handleForkSubmit() {
    if (!forkSource) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const created = await apiRequest<{ slug: string; name: string; version: string }>(
        'POST',
        `/api/v1/themes/${encodeURIComponent(forkSource.slug)}/fork`,
        {
          newSlug: forkSlug.trim(),
          name: forkName.trim(),
          version: forkVersion.trim(),
          author: user.displayName || user.username,
          asChild: forkAsChild,
        },
      );
      setNotice(
        tr(
          lang,
          `Đã tạo theme tùy chỉnh '${created.name}' (${created.slug} · v${created.version}).`,
          `Created custom theme '${created.name}' (${created.slug} · v${created.version}).`,
        ),
      );
      setForkSource(null);
      await loadThemes();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Fork theme failed');
    } finally {
      setBusy(false);
    }
  }

  function openMetaModal(t: ThemeWithState) {
    setEditingMeta(t);
    setMetaVersion(bumpSemver(t.version, 'patch'));
    setMetaName(t.name);
    setError('');
    setNotice('');
  }

  async function handleMetaSubmit() {
    if (!editingMeta) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const updated = await apiRequest<{ slug: string; name: string; version: string }>(
        'PUT',
        `/api/v1/themes/${encodeURIComponent(editingMeta.slug)}/metadata`,
        {
          version: metaVersion.trim(),
          name: metaName.trim(),
        },
      );
      setNotice(
        tr(
          lang,
          `Đã cập nhật '${updated.name}' lên phiên bản v${updated.version}.`,
          `Updated '${updated.name}' to version v${updated.version}.`,
        ),
      );
      setEditingMeta(null);
      await loadThemes();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Update theme version failed');
    } finally {
      setBusy(false);
    }
  }

  const previewUrl = useMemo(() => {
    if (!customizing) return '';
    const params = new URLSearchParams();
    params.set('lang', lang);
    for (const [k, v] of Object.entries(draftValues)) {
      params.set(k, v);
    }
    return `/theme-preview/${encodeURIComponent(customizing.slug)}?${params.toString()}`;
  }, [customizing, draftValues, lang]);

  if (customizing) {
    const sections = Array.from(new Set(customizing.customizer.map((f) => f.section)));
    const frameWidth =
      viewport === 'mobile' ? '390px' : viewport === 'tablet' ? '768px' : '100%';

    return (
      <div className="space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={() => setCustomizing(null)}
              className="inline-flex items-center gap-1.5 text-sm text-slate-600 dark:text-slate-300 hover:text-orange-600 cursor-pointer"
            >
              <ArrowLeft className="w-4 h-4" />
              {tr(lang, 'Quay lại kho Theme', 'Back to Themes')}
            </button>
            <span className="font-bold text-sm">
              {customizing.name}{' '}
              <span className="font-mono text-xs text-slate-500">({customizing.slug})</span>
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div className="inline-flex rounded-lg border border-slate-300 dark:border-slate-700 overflow-hidden">
              {(
                [
                  ['desktop', Monitor],
                  ['tablet', Tablet],
                  ['mobile', Smartphone],
                ] as const
              ).map(([mode, Icon]) => (
                <button
                  key={mode}
                  type="button"
                  onClick={() => setViewport(mode)}
                  aria-label={mode}
                  className={`p-1.5 cursor-pointer ${
                    viewport === mode
                      ? 'bg-orange-600 text-white'
                      : 'bg-white dark:bg-slate-900 text-slate-600 dark:text-slate-300'
                  }`}
                >
                  <Icon className="w-4 h-4" />
                </button>
              ))}
            </div>
            {canManage && (
              <>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleResetCustomizer()}
                  className="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-xs font-medium cursor-pointer"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                  {tr(lang, 'Mặc định', 'Reset')}
                </button>
                {activeTheme !== customizing.slug && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleActivate(customizing.slug)}
                    className="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 text-xs font-semibold cursor-pointer"
                  >
                    <Check className="w-3.5 h-3.5" />
                    {tr(lang, 'Kích hoạt', 'Activate')}
                  </button>
                )}
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleSaveCustomizer()}
                  className="inline-flex items-center gap-1 px-3.5 py-1.5 rounded-lg bg-orange-600 text-white text-xs font-semibold cursor-pointer"
                >
                  <Save className="w-3.5 h-3.5" />
                  {tr(lang, 'Lưu tùy chỉnh', 'Save Changes')}
                </button>
              </>
            )}
          </div>
        </div>

        {error && (
          <div className="p-3 rounded-xl bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-red-700 dark:text-red-300 text-sm">
            {error}
          </div>
        )}
        {notice && (
          <div className="p-3 rounded-xl bg-emerald-50 dark:bg-emerald-950/40 border border-emerald-200 dark:border-emerald-900 text-emerald-700 dark:text-emerald-300 text-sm">
            {notice}
          </div>
        )}

        <div className="grid lg:grid-cols-12 gap-5 items-start">
          <div className="lg:col-span-4 space-y-4">
            {sections.map((section) => (
              <div
                key={section}
                className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-3"
              >
                <h2 className="text-xs font-mono uppercase tracking-wider text-slate-500 font-semibold">
                  {section}
                </h2>
                {customizing.customizer
                  .filter((f) => f.section === section)
                  .map((field) => {
                    const label = lang === 'en' ? field.labelEn || field.key : field.labelVi || field.key;
                    const value = draftValues[field.key] ?? field.default;
                    return (
                      <div key={field.key} className="space-y-1">
                        <label className="block text-xs font-medium">{label}</label>
                        {field.fieldType === 'color' ? (
                          <div className="flex items-center gap-2">
                            <input
                              type="color"
                              value={value}
                              onChange={(e) =>
                                setDraftValues({ ...draftValues, [field.key]: e.target.value })
                              }
                              className="w-10 h-8 rounded border border-slate-300 dark:border-slate-700 cursor-pointer"
                            />
                            <input
                              type="text"
                              value={value}
                              onChange={(e) =>
                                setDraftValues({ ...draftValues, [field.key]: e.target.value })
                              }
                              className="flex-1 px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                            />
                          </div>
                        ) : field.fieldType === 'select' ? (
                          <select
                            value={value}
                            onChange={(e) =>
                              setDraftValues({ ...draftValues, [field.key]: e.target.value })
                            }
                            className="w-full px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          >
                            {field.options.map((opt) => (
                              <option key={opt} value={opt}>
                                {opt}
                              </option>
                            ))}
                          </select>
                        ) : field.fieldType === 'range' ? (
                          <div className="flex items-center gap-2">
                            <input
                              type="range"
                              min={field.min ?? 800}
                              max={field.max ?? 1440}
                              step={20}
                              value={Number(value) || field.min || 1160}
                              onChange={(e) =>
                                setDraftValues({ ...draftValues, [field.key]: e.target.value })
                              }
                              className="flex-1"
                            />
                            <span className="text-xs font-mono w-16 text-right">
                              {value}
                              {field.cssUnit ?? ''}
                            </span>
                          </div>
                        ) : field.fieldType === 'boolean' ? (
                          <input
                            type="checkbox"
                            checked={value === 'true'}
                            onChange={(e) =>
                              setDraftValues({
                                ...draftValues,
                                [field.key]: e.target.checked ? 'true' : 'false',
                              })
                            }
                          />
                        ) : (
                          <input
                            type="text"
                            value={value}
                            onChange={(e) =>
                              setDraftValues({ ...draftValues, [field.key]: e.target.value })
                            }
                            className="w-full px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          />
                        )}
                      </div>
                    );
                  })}
              </div>
            ))}
          </div>

          <div className="lg:col-span-8 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-200/70 dark:bg-slate-900 p-3 flex justify-center overflow-x-auto">
            <iframe
              title={`Live preview of ${customizing.name}`}
              src={previewUrl}
              style={{ width: frameWidth, height: '72vh' }}
              className="bg-white rounded-lg border border-slate-300 dark:border-slate-700 shadow-sm transition-all"
            />
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="max-w-6xl space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">
            {tr(lang, 'Giao diện & Live Customizer', 'Themes & Live Customizer')}
          </h1>
          <p className="text-sm text-slate-500">
            {tr(
              lang,
              '4 giao diện thiết kế riêng (News, Shop, Company, Portfolio), hỗ trợ Child Theme, cài đặt từ ZIP an toàn và xem trước trực tiếp.',
              '4 handcrafted themes (News, Shop, Company, Portfolio), Child Theme inheritance, safe ZIP installation, and real SSR live customizer.',
            )}
          </p>
        </div>
        {canManage && (
          <label className="inline-flex items-center gap-2 px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer">
            <Upload className="w-4 h-4" />
            {uploading
              ? tr(lang, 'Đang kiểm duyệt ZIP…', 'Validating ZIP…')
              : tr(lang, 'Cài Theme từ ZIP', 'Install Theme (.zip)')}
            <input
              type="file"
              accept=".zip,application/zip"
              disabled={uploading}
              onChange={(e) => void handleZipUpload(e)}
              className="hidden"
            />
          </label>
        )}
      </div>

      {canManage && (
        <ExtensionInstallPanel
          kind="theme"
          lang={lang}
          onInstalled={async (msg) => {
            setNotice(msg);
            await loadThemes();
          }}
        />
      )}

      {historySlug && (
        <div className="rounded-2xl border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 p-5 space-y-3">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-bold flex items-center gap-2">
              <History className="w-4 h-4 text-orange-600" />
              {tr(lang, 'Lịch sử phiên bản & Rollback Theme:', 'Theme Version History & Rollback:')} {historySlug}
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
              {tr(lang, 'Chưa có bản chụp lịch sử nào.', 'No snapshots recorded yet.')}
            </p>
          ) : (
            <div className="space-y-2">
              {versions.map((v) => (
                <div
                  key={v.id}
                  className="flex items-center justify-between gap-2 p-2.5 rounded-lg border border-slate-200 dark:border-slate-800 text-xs"
                >
                  <div>
                    <span className="font-mono font-bold">v{v.version}</span>{' '}
                    {v.isCurrent && (
                      <span className="px-2 py-0.5 rounded-full bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300 text-[10px] font-semibold">
                        {tr(lang, 'Hiện tại', 'Current')}
                      </span>
                    )}{' '}
                    <span className="font-mono text-slate-500">{v.signatureStatus}</span>
                  </div>
                  {!v.isCurrent && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleRollback(historySlug, v.version)}
                      className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 font-semibold cursor-pointer"
                    >
                      <RotateCcw className="w-3 h-3" />
                      {tr(lang, 'Rollback', 'Rollback')}
                    </button>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {error && (
        <div className="p-3 rounded-xl bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-red-700 dark:text-red-300 text-sm">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3 rounded-xl bg-emerald-50 dark:bg-emerald-950/40 border border-emerald-200 dark:border-emerald-900 text-emerald-700 dark:text-emerald-300 text-sm">
          {notice}
        </div>
      )}

      {forkSource && (
        <div className="fc-surface rounded-2xl p-5 space-y-3 border-orange-500">
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-sm font-bold flex items-center gap-2">
              <GitFork className="w-4 h-4 text-orange-600" />
              {tr(lang, 'Nhân bản / Tạo Child Theme từ:', 'Fork / Create Child Theme from:')}{' '}
              <span className="font-mono text-orange-600">{forkSource.name}</span>
            </h2>
            <button
              type="button"
              onClick={() => setForkSource(null)}
              className="text-xs px-2.5 py-1 rounded-lg fc-surface-muted cursor-pointer"
            >
              {tr(lang, 'Đóng', 'Close')}
            </button>
          </div>
          <div className="grid sm:grid-cols-3 gap-3 text-xs">
            <label className="block space-y-1">
              <span className="text-stone-500 font-medium">Slug (URL ID)</span>
              <input
                type="text"
                value={forkSlug}
                onChange={(e) => setForkSlug(e.target.value)}
                className="w-full px-3 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
              />
            </label>
            <label className="block space-y-1">
              <span className="text-stone-500 font-medium">{tr(lang, 'Tên giao diện mới', 'New Theme Name')}</span>
              <input
                type="text"
                value={forkName}
                onChange={(e) => setForkName(e.target.value)}
                className="w-full px-3 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
              />
            </label>
            <label className="block space-y-1">
              <span className="text-stone-500 font-medium">{tr(lang, 'Phiên bản khởi tạo (SemVer)', 'Initial Version (SemVer)')}</span>
              <input
                type="text"
                value={forkVersion}
                onChange={(e) => setForkVersion(e.target.value)}
                placeholder="1.0.0"
                className="w-full px-3 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
              />
            </label>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-3 text-xs">
            <label className="inline-flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={forkAsChild}
                onChange={(e) => setForkAsChild(e.target.checked)}
                className="accent-orange-600"
              />
              <span>
                {tr(
                  lang,
                  'Tạo dạng Child Theme (tự động thừa hưởng bản cập nhật từ theme gốc)',
                  'Create as Child Theme (automatically inherits updates from parent)',
                )}
              </span>
            </label>
            <button
              type="button"
              disabled={busy || !forkSlug.trim() || !forkName.trim()}
              onClick={() => void handleForkSubmit()}
              className="px-4 py-1.5 rounded-lg bg-orange-600 hover:bg-orange-700 text-white font-semibold disabled:opacity-50 cursor-pointer"
            >
              {busy ? tr(lang, 'Đang tạo…', 'Creating…') : tr(lang, 'Tạo giao diện ngay', 'Create Theme')}
            </button>
          </div>
        </div>
      )}

      {editingMeta && (
        <div className="fc-surface rounded-2xl p-5 space-y-3 border-orange-500">
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-sm font-bold flex items-center gap-2">
              <Tag className="w-4 h-4 text-orange-600" />
              {tr(lang, 'Cập nhật phiên bản giao diện:', 'Update Custom Theme Version:')}{' '}
              <span className="font-mono text-orange-600">
                {editingMeta.slug} (v{editingMeta.version})
              </span>
            </h2>
            <button
              type="button"
              onClick={() => setEditingMeta(null)}
              className="text-xs px-2.5 py-1 rounded-lg fc-surface-muted cursor-pointer"
            >
              {tr(lang, 'Đóng', 'Close')}
            </button>
          </div>
          <div className="grid sm:grid-cols-2 gap-3 text-xs">
            <label className="block space-y-1">
              <span className="text-stone-500 font-medium">{tr(lang, 'Tên hiển thị', 'Display Name')}</span>
              <input
                type="text"
                value={metaName}
                onChange={(e) => setMetaName(e.target.value)}
                className="w-full px-3 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
              />
            </label>
            <label className="block space-y-1">
              <span className="text-stone-500 font-medium">{tr(lang, 'Số phiên bản mới (SemVer)', 'New SemVer Version')}</span>
              <div className="flex gap-1.5">
                <input
                  type="text"
                  value={metaVersion}
                  onChange={(e) => setMetaVersion(e.target.value)}
                  className="flex-1 px-3 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                />
                {(['patch', 'minor', 'major'] as const).map((part) => (
                  <button
                    key={part}
                    type="button"
                    onClick={() => setMetaVersion(bumpSemver(editingMeta.version, part))}
                    className="px-2 py-1 rounded-lg fc-surface-muted hover:border-orange-500 font-mono text-[11px] cursor-pointer"
                  >
                    +{part}
                  </button>
                ))}
              </div>
            </label>
          </div>
          <div className="flex justify-end">
            <button
              type="button"
              disabled={busy || !metaVersion.trim()}
              onClick={() => void handleMetaSubmit()}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold cursor-pointer"
            >
              <Save className="w-3.5 h-3.5" />
              {tr(lang, 'Lưu phiên bản mới', 'Save New Version')}
            </button>
          </div>
        </div>
      )}

      <div className="grid md:grid-cols-2 gap-5">
        {themes.map((t) => {
          const isActive = t.slug === activeTheme;
          const swatches =
            t.previewPalette.length > 0
              ? t.previewPalette
              : ['#F8FAFC', '#FFFFFF', t.values.accent_color ?? '#EA580C', '#0F172A'];
          const bgHex = swatches[0] ?? '#F8F5EF';
          const surfaceHex = swatches[1] ?? '#FFFFFF';
          const accentHex = swatches[2] ?? '#D94E14';
          const inkHex = swatches[3] ?? '#151412';

          return (
            <div
              key={t.slug}
              className={`rounded-2xl fc-surface overflow-hidden flex flex-col transition ${
                isActive ? 'border-orange-500 ring-2 ring-orange-500/25' : ''
              }`}
            >
              {/* Architectural Miniature Live Wireframe Preview */}
              <div
                className="h-32 p-4 flex flex-col justify-between border-b border-stone-200 dark:border-stone-800 relative overflow-hidden"
                style={{ backgroundColor: bgHex }}
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5">
                    <span className="w-2.5 h-2.5 rounded-full" style={{ backgroundColor: accentHex }} />
                    <span
                      className="text-[11px] font-bold tracking-tight px-2 py-0.5 rounded-md"
                      style={{ backgroundColor: surfaceHex, color: inkHex }}
                    >
                      {t.name}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <span
                      className="text-[10px] font-mono px-2 py-0.5 rounded-full font-bold"
                      style={{ backgroundColor: inkHex, color: surfaceHex }}
                    >
                      v{t.version}
                    </span>
                    <span className="text-[10px] font-mono px-2 py-0.5 rounded-full bg-white/90 text-stone-900 font-semibold uppercase">
                      {t.category}
                    </span>
                  </div>
                </div>

                {/* Mini layout composition bar */}
                <div className="grid grid-cols-3 gap-2 items-end">
                  <div
                    className="col-span-2 rounded-lg p-2 border border-black/10 space-y-1"
                    style={{ backgroundColor: surfaceHex }}
                  >
                    <div className="h-1.5 w-14 rounded-full" style={{ backgroundColor: accentHex }} />
                    <div className="h-2 w-28 rounded-full opacity-80" style={{ backgroundColor: inkHex }} />
                    <div className="h-1.5 w-20 rounded-full opacity-30" style={{ backgroundColor: inkHex }} />
                  </div>
                  <div className="flex justify-end gap-1">
                    {swatches.map((hex, i) => (
                      <span
                        key={i}
                        title={hex}
                        className="w-5 h-5 rounded-full border border-black/15 shadow-xs"
                        style={{ backgroundColor: hex }}
                      />
                    ))}
                  </div>
                </div>
              </div>

              <div className="p-5 space-y-3 flex-1 flex flex-col">
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <h2 className="font-bold text-base flex flex-wrap items-center gap-2">
                      <span>{t.name}</span>
                      {isActive && (
                        <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded-full bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300">
                          {tr(lang, 'Đang dùng', 'Active')}
                        </span>
                      )}
                      {t.customizer.some((f) => f.key === 'hero_3d_mode') && (
                        <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded-full bg-orange-500/15 text-orange-600 dark:text-orange-400">
                          3D Ready
                        </span>
                      )}
                    </h2>
                    <div className="text-xs font-mono text-stone-500">
                      {t.slug} · v{t.version}
                      {t.parent ? ` · child of ${t.parent}` : ''}
                    </div>
                  </div>
                </div>

                <p className="text-xs text-stone-600 dark:text-stone-400 leading-relaxed flex-1">
                  {lang === 'en' ? t.descriptionEn : t.descriptionVi}
                </p>

                <div className="pt-3 border-t border-stone-200/70 dark:border-stone-800 flex flex-wrap items-center gap-1.5">
                  {onOpenVisualBuilder && (
                    <button
                      type="button"
                      onClick={() => onOpenVisualBuilder(t.slug)}
                      className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold cursor-pointer"
                    >
                      <LayoutGrid className="w-3.5 h-3.5" />
                      {tr(lang, 'Thiết kế kéo thả', 'Visual Builder')}
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => openCustomizer(t)}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900 text-xs font-semibold cursor-pointer"
                  >
                    <Palette className="w-3.5 h-3.5" />
                    {tr(lang, 'Tùy chỉnh', 'Customize')}
                  </button>
                  {canManage && !isActive && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleActivate(t.slug)}
                      className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-orange-500 text-orange-600 dark:text-orange-400 text-xs font-semibold cursor-pointer"
                    >
                      <Check className="w-3.5 h-3.5" />
                      {tr(lang, 'Kích hoạt', 'Activate')}
                    </button>
                  )}
                  {canManage && (
                    <button
                      type="button"
                      onClick={() => openForkModal(t)}
                      className="p-1.5 rounded-lg fc-surface-muted hover:border-orange-500 cursor-pointer"
                      title={tr(lang, 'Nhân bản / Tạo Child Theme với phiên bản riêng', 'Fork / Create Child Theme')}
                    >
                      <GitFork className="w-3.5 h-3.5" />
                    </button>
                  )}
                  {canManage && !t.isBuiltin && (
                    <button
                      type="button"
                      onClick={() => openMetaModal(t)}
                      className="p-1.5 rounded-lg fc-surface-muted hover:border-orange-500 cursor-pointer"
                      title={tr(lang, 'Đổi phiên bản (SemVer) & tên', 'Bump SemVer Version & Name')}
                    >
                      <Tag className="w-3.5 h-3.5" />
                    </button>
                  )}
                  <a
                    href={`/api/v1/themes/${encodeURIComponent(t.slug)}/export-zip`}
                    className="p-1.5 rounded-lg fc-surface-muted hover:border-orange-500"
                    title={tr(lang, 'Xuất gói .zip', 'Export .zip package')}
                  >
                    <Download className="w-3.5 h-3.5" />
                  </a>
                  {canManage && !t.isBuiltin && (
                    <button
                      type="button"
                      onClick={() => void openHistory(t.slug)}
                      className="p-1.5 rounded-lg fc-surface-muted hover:border-orange-500 cursor-pointer"
                      title={tr(lang, 'Lịch sử & Rollback', 'Version history & rollback')}
                    >
                      <History className="w-3.5 h-3.5" />
                    </button>
                  )}
                  {canManage && !t.isBuiltin && !isActive && (
                    <button
                      type="button"
                      onClick={() => void handleDelete(t.slug, false)}
                      className="ml-auto p-1.5 rounded-lg border border-red-200 dark:border-red-900 text-red-600 cursor-pointer"
                      title={tr(lang, 'Gỡ an toàn (giữ tùy chỉnh)', 'Safe uninstall (keep settings)')}
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
