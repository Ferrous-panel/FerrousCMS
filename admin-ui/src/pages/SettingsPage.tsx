import React, { useEffect, useState } from 'react';
import {
  apiRequest,
  ExtensionPolicy,
  hasPermission,
  ModuleDescriptor,
  PublicUser,
  SiteSettings,
} from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  user: PublicUser;
  onSettingsSaved?: (settings: SiteSettings) => void;
}

export function SettingsPage({ lang, user, onSettingsSaved }: Props) {
  const [settings, setSettings] = useState<SiteSettings | null>(null);
  const [modules, setModules] = useState<ModuleDescriptor[]>([]);
  const [extPolicy, setExtPolicy] = useState<ExtensionPolicy>({
    requireSignedExtensions: false,
    circuitBreakerThreshold: 5,
  });
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const canWrite = hasPermission(user, 'settings.write');

  async function load() {
    setLoading(true);
    setError('');
    try {
      const [res, pol] = await Promise.all([
        apiRequest<{ settings: SiteSettings; modules: ModuleDescriptor[] }>('GET', '/api/v1/settings'),
        apiRequest<ExtensionPolicy>('GET', '/api/v1/extensions/policy').catch(() => ({
          requireSignedExtensions: false,
          circuitBreakerThreshold: 5,
        })),
      ]);
      setSettings(res.settings);
      setModules(res.modules);
      setExtPolicy(pol);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void load();
  }, []);

  function toggleModule(id: string) {
    if (!settings) return;
    const exists = settings.activeModules.includes(id);
    const next = exists
      ? settings.activeModules.filter((m) => m !== id)
      : [...settings.activeModules, id];
    setSettings({ ...settings, activeModules: next });
  }

  function toggleLocale(code: string) {
    if (!settings) return;
    const exists = settings.enabledLocales.includes(code);
    if (exists && code === settings.defaultLocale) return;
    const next = exists
      ? settings.enabledLocales.filter((l) => l !== code)
      : [...settings.enabledLocales, code];
    setSettings({ ...settings, enabledLocales: next });
  }

  async function handleSave(e: React.FormEvent) {
    e.preventDefault();
    if (!settings) return;
    setSaving(true);
    setError('');
    setNotice('');
    try {
      const res = await apiRequest<{ settings: SiteSettings; modules: ModuleDescriptor[] }>(
        'PUT',
        '/api/v1/settings',
        {
          siteTitle: settings.siteTitle,
          siteTagline: settings.siteTagline,
          publicUrl: settings.publicUrl,
          defaultLocale: settings.defaultLocale,
          enabledLocales: settings.enabledLocales,
          activeModules: settings.activeModules,
          activeTheme: settings.activeTheme,
        },
      );
      const savedPolicy = await apiRequest<ExtensionPolicy>(
        'PUT',
        '/api/v1/extensions/policy',
        extPolicy,
      );
      setSettings(res.settings);
      setModules(res.modules);
      setExtPolicy(savedPolicy);
      onSettingsSaved?.(res.settings);
      setNotice(
        tr(
          lang,
          'Đã lưu cài đặt website, module & chính sách bảo mật mở rộng.',
          'Saved site settings, modules & extension security policy.',
        ),
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  if (loading || !settings) {
    return <div className="text-sm text-slate-500">{tr(lang, 'Đang tải cài đặt…', 'Loading settings…')}</div>;
  }

  return (
    <form onSubmit={handleSave} className="space-y-6 max-w-4xl">
      <div>
        <h1 className="text-2xl font-bold">{tr(lang, 'Cài đặt Website & Module', 'Site Settings & Modules')}</h1>
        <p className="text-sm text-slate-600 dark:text-slate-400">
          {tr(lang, 'Cấu hình thông tin chung, đa ngôn ngữ (Tiếng Việt / Tiếng Anh) và bật/tắt module theo loại site.', 'Configure general site metadata, i18n locales (Vietnamese / English), and toggle site modules.')}
        </p>
      </div>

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

      <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-4">
        <h2 className="text-sm font-semibold">{tr(lang, 'Thông tin chung & Đa ngôn ngữ', 'General & Localization')}</h2>
        <div className="grid sm:grid-cols-2 gap-4">
          <label className="block">
            <span className="text-xs font-medium">{tr(lang, 'Tên Website', 'Site Title')}</span>
            <input
              disabled={!canWrite}
              required
              value={settings.siteTitle}
              onChange={(e) => setSettings({ ...settings, siteTitle: e.target.value })}
              className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
            />
          </label>
          <label className="block">
            <span className="text-xs font-medium">{tr(lang, 'URL Công khai', 'Public URL')}</span>
            <input
              disabled={!canWrite}
              required
              value={settings.publicUrl}
              onChange={(e) => setSettings({ ...settings, publicUrl: e.target.value })}
              className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm font-mono"
            />
          </label>
        </div>
        <label className="block">
          <span className="text-xs font-medium">{tr(lang, 'Khẩu hiệu / Mô tả', 'Tagline / Description')}</span>
          <input
            disabled={!canWrite}
            value={settings.siteTagline}
            onChange={(e) => setSettings({ ...settings, siteTagline: e.target.value })}
            className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
          />
        </label>

        <div className="grid sm:grid-cols-2 gap-4 pt-2">
          <label className="block">
            <span className="text-xs font-medium">{tr(lang, 'Ngôn ngữ mặc định', 'Default Locale')}</span>
            <select
              disabled={!canWrite}
              value={settings.defaultLocale}
              onChange={(e) => {
                const nextDef = e.target.value;
                const enabled = settings.enabledLocales.includes(nextDef)
                  ? settings.enabledLocales
                  : [...settings.enabledLocales, nextDef];
                setSettings({ ...settings, defaultLocale: nextDef, enabledLocales: enabled });
              }}
              className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
            >
              <option value="vi">Tiếng Việt (vi)</option>
              <option value="en">English (en)</option>
            </select>
          </label>
          <div>
            <span className="text-xs font-medium">{tr(lang, 'Ngôn ngữ được kích hoạt', 'Enabled Locales')}</span>
            <div className="flex gap-3 mt-2">
              {(['vi', 'en'] as const).map((code) => (
                <label key={code} className="inline-flex items-center gap-1.5 text-sm cursor-pointer">
                  <input
                    disabled={!canWrite || code === settings.defaultLocale}
                    type="checkbox"
                    checked={settings.enabledLocales.includes(code)}
                    onChange={() => toggleLocale(code)}
                  />
                  <span>{code === 'vi' ? 'Tiếng Việt (vi)' : 'English (en)'}</span>
                </label>
              ))}
            </div>
          </div>
        </div>
      </section>

      <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-3">
        <h2 className="text-sm font-semibold">{tr(lang, 'Module theo loại site (bật / tắt độc lập)', 'Toggleable Site Modules')}</h2>
        <div className="grid sm:grid-cols-2 gap-3">
          {modules.map((m) => {
            const active = settings.activeModules.includes(m.id);
            return (
              <label
                key={m.id}
                className={`flex items-start gap-3 p-3.5 rounded-xl border cursor-pointer transition ${
                  active
                    ? 'border-orange-500 bg-orange-50/50 dark:bg-orange-950/20'
                    : 'border-slate-200 dark:border-slate-800'
                }`}
              >
                <input
                  disabled={!canWrite}
                  type="checkbox"
                  checked={active}
                  onChange={() => toggleModule(m.id)}
                  className="mt-1"
                />
                <div>
                  <div className="text-sm font-semibold">{tr(lang, m.nameVi, m.nameEn)}</div>
                  <div className="text-xs text-slate-500 mt-0.5">
                    {tr(lang, m.descriptionVi, m.descriptionEn)}
                  </div>
                </div>
              </label>
            );
          })}
        </div>
      </section>

      <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-4">
        <h2 className="text-sm font-semibold">
          {tr(lang, 'Bảo mật Theme & Plugin bên ngoài (Extension Spec v1)', 'External Extension Security Policy (Spec v1)')}
        </h2>
        <label className="flex items-start gap-2.5 text-sm cursor-pointer">
          <input
            disabled={!canWrite}
            type="checkbox"
            checked={extPolicy.requireSignedExtensions}
            onChange={(e) =>
              setExtPolicy({ ...extPolicy, requireSignedExtensions: e.target.checked })
            }
            className="mt-1"
          />
          <span>
            <strong>{tr(lang, 'Bắt buộc chữ ký Ed25519 tin cậy', 'Require trusted Ed25519 signatures')}</strong>
            <span className="block text-xs text-slate-500">
              {tr(
                lang,
                'Khi bật, CMS sẽ chặn cứng mọi gói theme/plugin chưa ký hoặc khóa chưa nằm trong danh sách tin cậy.',
                'When enabled, CMS strictly blocks installing unsigned packages or untrusted keys.',
              )}
            </span>
          </span>
        </label>
        <label className="block max-w-xs">
          <span className="text-xs font-medium">
            {tr(lang, 'Ngưỡng tự tắt plugin lỗi (Circuit Breaker)', 'Fault Circuit Breaker Threshold (consecutive errors)')}
          </span>
          <input
            disabled={!canWrite}
            type="number"
            min={1}
            max={20}
            value={extPolicy.circuitBreakerThreshold}
            onChange={(e) =>
              setExtPolicy({
                ...extPolicy,
                circuitBreakerThreshold: Math.max(1, Math.min(20, Number(e.target.value) || 3)),
              })
            }
            className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm font-mono"
          />
        </label>
      </section>

      {canWrite && (
        <button
          type="submit"
          disabled={saving}
          className="px-5 py-2.5 rounded-xl text-sm font-semibold text-white bg-orange-600 hover:bg-orange-700 disabled:opacity-60 cursor-pointer"
        >
          {saving ? tr(lang, 'Đang lưu…', 'Saving…') : tr(lang, 'Lưu cài đặt', 'Save Settings')}
        </button>
      )}
    </form>
  );
}
