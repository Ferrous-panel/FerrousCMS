import { ChangeEvent, useCallback, useEffect, useMemo, useState } from 'react';
import {
  ArrowLeft,
  Check,
  History,
  LayoutGrid,
  Monitor,
  Palette,
  RotateCcw,
  Save,
  Smartphone,
  Tablet,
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

      <div className="grid md:grid-cols-2 gap-5">
        {themes.map((t) => {
          const isActive = t.slug === activeTheme;
          const swatches =
            t.previewPalette.length > 0
              ? t.previewPalette
              : ['#F8FAFC', '#FFFFFF', t.values.accent_color ?? '#EA580C', '#0F172A'];
          return (
            <div
              key={t.slug}
              className={`rounded-2xl bg-white dark:bg-slate-900 border overflow-hidden flex flex-col ${
                isActive
                  ? 'border-orange-500 ring-1 ring-orange-500/40'
                  : 'border-slate-200 dark:border-slate-800'
              }`}
            >
              <div className="h-24 p-4 flex items-end justify-between border-b border-slate-200 dark:border-slate-800" style={{ backgroundColor: swatches[0] }}>
                <div className="flex gap-1.5">
                  {swatches.map((hex, i) => (
                    <span
                      key={i}
                      title={hex}
                      className="w-6 h-6 rounded-full border border-black/15 shadow-xs"
                      style={{ backgroundColor: hex }}
                    />
                  ))}
                </div>
                <span className="text-[11px] font-mono px-2 py-0.5 rounded-full bg-white/90 text-slate-900 font-semibold uppercase">
                  {t.category}
                </span>
              </div>

              <div className="p-5 space-y-3 flex-1 flex flex-col">
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <h2 className="font-bold text-base flex items-center gap-2">
                      <span>{t.name}</span>
                      {isActive && (
                        <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded-full bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300">
                          {tr(lang, 'Đang dùng', 'Active')}
                        </span>
                      )}
                    </h2>
                    <div className="text-xs font-mono text-slate-500">
                      {t.slug} · v{t.version}
                      {t.parent ? ` · child of ${t.parent}` : ''}
                    </div>
                  </div>
                </div>

                <p className="text-xs text-slate-600 dark:text-slate-400 leading-relaxed flex-1">
                  {lang === 'en' ? t.descriptionEn : t.descriptionVi}
                </p>

                <div className="pt-3 border-t border-stone-200/70 dark:border-stone-800 flex flex-wrap items-center gap-2">
                  {onOpenVisualBuilder && (
                    <button
                      type="button"
                      onClick={() => onOpenVisualBuilder(t.slug)}
                      className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold cursor-pointer"
                    >
                      <LayoutGrid className="w-3.5 h-3.5" />
                      {tr(lang, 'Thiết kế kéo thả (3D)', 'Visual Builder (3D)')}
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => openCustomizer(t)}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900 text-xs font-semibold cursor-pointer"
                  >
                    <Palette className="w-3.5 h-3.5" />
                    {tr(lang, 'Tùy chỉnh & Xem trước', 'Customize & Preview')}
                  </button>
                  {canManage && !isActive && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleActivate(t.slug)}
                      className="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg border border-orange-500 text-orange-600 dark:text-orange-400 text-xs font-semibold cursor-pointer"
                    >
                      <Check className="w-3.5 h-3.5" />
                      {tr(lang, 'Kích hoạt', 'Activate')}
                    </button>
                  )}
                  {canManage && !t.isBuiltin && (
                    <button
                      type="button"
                      onClick={() => void openHistory(t.slug)}
                      className="p-1.5 rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer"
                      title={tr(lang, 'Lịch sử & Rollback', 'Version history & rollback')}
                    >
                      <History className="w-3.5 h-3.5" />
                    </button>
                  )}
                  {canManage && !t.isBuiltin && !isActive && (
                    <button
                      type="button"
                      onClick={() => void handleDelete(t.slug, false)}
                      className="ml-auto p-1.5 rounded-lg border border-red-200 text-red-600 cursor-pointer"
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
