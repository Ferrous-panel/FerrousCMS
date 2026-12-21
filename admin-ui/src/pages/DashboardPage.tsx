import { useEffect, useState } from 'react';
import { apiRequest, RenderedDashboardWidget, SystemOverview } from '../api/client';
import { fmtDateTime, fmtUptime, tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
}

export function DashboardPage({ lang }: Props) {
  const [data, setData] = useState<SystemOverview | null>(null);
  const [widgets, setWidgets] = useState<RenderedDashboardWidget[]>([]);
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);

  async function load() {
    setLoading(true);
    setError('');
    try {
      const [ov, wList] = await Promise.all([
        apiRequest<SystemOverview>('GET', '/api/v1/system/overview'),
        apiRequest<RenderedDashboardWidget[]>(
          'GET',
          `/api/v1/plugins/widgets?lang=${encodeURIComponent(lang)}`,
        ).catch(() => []),
      ]);
      setData(ov);
      setWidgets(wList);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void load();
  }, [lang]);

  if (loading) {
    return (
      <div className="p-6 text-sm text-slate-500">
        {tr(lang, 'Đang tải tổng quan hệ thống…', 'Loading system overview…')}
      </div>
    );
  }

  if (error || !data) {
    return (
      <div className="p-4 rounded-xl border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 text-sm text-red-700 dark:text-red-300">
        {error || tr(lang, 'Không tải được dữ liệu tổng quan.', 'Unable to load system overview.')}
      </div>
    );
  }

  const cards = [
    {
      label: tr(lang, 'Người dùng hoạt động', 'Active Users'),
      value: `${data.activeUsers} / ${data.totalUsers}`,
      sub: `${data.totalRoles} ${tr(lang, 'vai trò RBAC', 'RBAC roles')}`,
    },
    {
      label: tr(lang, 'Phiên đăng nhập mở', 'Active Sessions'),
      value: String(data.activeSessions),
      sub: 'HttpOnly · SameSite=Strict',
    },
    {
      label: tr(lang, 'Cơ sở dữ liệu', 'Database Engine'),
      value: data.dbDriver.toUpperCase(),
      sub: `FerrousCMS v${data.version}`,
    },
    {
      label: tr(lang, 'Thời gian hoạt động', 'Server Uptime'),
      value: fmtUptime(data.uptimeSeconds),
      sub: `${data.auditEventsCount} ${tr(lang, 'sự kiện audit', 'audit events')}`,
    },
  ];

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">{data.settings.siteTitle}</h1>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            {data.settings.siteTagline} · Theme:{' '}
            <code className="font-mono text-xs">{data.settings.activeTheme}</code>
          </p>
        </div>
        <div className="flex gap-2">
          <button
            type="button"
            onClick={() => void load()}
            className="px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
          >
            ↻ {tr(lang, 'Làm mới', 'Refresh')}
          </button>
          <a
            href="/"
            target="_blank"
            rel="noopener noreferrer"
            className="px-3 py-1.5 text-xs font-semibold rounded-lg bg-orange-600 text-white hover:bg-orange-700"
          >
            {tr(lang, 'Mở trang công khai ↗', 'View Public Site ↗')}
          </a>
        </div>
      </div>

      <div className="grid sm:grid-cols-2 lg:grid-cols-4 gap-4">
        {cards.map((c) => (
          <div
            key={c.label}
            className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-4"
          >
            <div className="text-xs font-medium text-slate-500">{c.label}</div>
            <div className="text-2xl font-bold mt-1 font-mono">{c.value}</div>
            <div className="text-xs text-slate-500 mt-1">{c.sub}</div>
          </div>
        ))}
      </div>

      {widgets.length > 0 && (
        <section className="space-y-3">
          <h2 className="text-sm font-semibold">
            {tr(lang, 'Widget từ Plugin WASM', 'WASM Plugin Widgets')}
          </h2>
          <div className="grid sm:grid-cols-2 lg:grid-cols-3 gap-4">
            {widgets.map((w) => {
              const title = lang === 'en' ? w.titleEn || w.key : w.titleVi || w.key;
              const colSpan = w.size === 'lg' ? 'sm:col-span-2 lg:col-span-3' : '';
              return (
                <div
                  key={`${w.pluginSlug}:${w.key}`}
                  className={`rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-4 space-y-2 ${colSpan}`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="text-xs font-semibold">{title}</div>
                    <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800 text-slate-500">
                      {w.pluginSlug}
                    </span>
                  </div>
                  {!w.ok || !w.payload ? (
                    <div className="text-xs text-red-600 dark:text-red-400">
                      {w.error || tr(lang, 'Lỗi tải widget', 'Widget failed to render')}
                    </div>
                  ) : w.payload.kind === 'metric' || w.payload.kind === 'status' ? (
                    <div>
                      <div className="text-2xl font-bold font-mono text-orange-600 dark:text-orange-400">
                        {w.payload.value}
                      </div>
                      {w.payload.subtitle && (
                        <div className="text-xs text-slate-500 mt-0.5">{w.payload.subtitle}</div>
                      )}
                    </div>
                  ) : (
                    <div className="space-y-1.5">
                      {w.payload.subtitle && (
                        <div className="text-xs text-slate-500">{w.payload.subtitle}</div>
                      )}
                      {w.payload.items.map((it, i) => (
                        <div key={i} className="space-y-1 text-xs">
                          <div className="flex items-center justify-between gap-2">
                            <span className="text-slate-600 dark:text-slate-300 truncate">
                              {it.label}
                            </span>
                            <span className="font-mono font-semibold shrink-0">{it.value}</span>
                          </div>
                          {typeof it.percent === 'number' && (
                            <div className="h-1.5 rounded-full bg-slate-200 dark:bg-slate-800 overflow-hidden">
                              <div
                                className="h-full bg-orange-600 rounded-full"
                                style={{ width: `${Math.max(0, Math.min(100, it.percent))}%` }}
                              />
                            </div>
                          )}
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </section>
      )}

      <div className="grid lg:grid-cols-2 gap-6">
        <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5">
          <h2 className="text-sm font-semibold mb-3">
            {tr(lang, 'Trạng thái Module theo loại site', 'Site Module Status')}
          </h2>
          <div className="space-y-2.5">
            {data.modules.map((m) => (
              <div
                key={m.id}
                className="flex items-start justify-between gap-3 p-3 rounded-lg bg-slate-50 dark:bg-slate-950 border border-slate-200/70 dark:border-slate-800"
              >
                <div>
                  <div className="text-sm font-semibold">{tr(lang, m.nameVi, m.nameEn)}</div>
                  <div className="text-xs text-slate-500 mt-0.5">
                    {tr(lang, m.descriptionVi, m.descriptionEn)}
                  </div>
                </div>
                <span
                  className={`shrink-0 px-2 py-0.5 rounded-full text-xs font-semibold ${
                    m.enabled
                      ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300'
                      : 'bg-slate-200 text-slate-600 dark:bg-slate-800 dark:text-slate-400'
                  }`}
                >
                  {m.enabled ? tr(lang, 'Đang bật', 'Enabled') : tr(lang, 'Tắt', 'Disabled')}
                </span>
              </div>
            ))}
          </div>
        </section>

        <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5">
          <h2 className="text-sm font-semibold mb-3">
            {tr(lang, 'Nhật ký bảo mật gần đây', 'Recent Audit Events')}
          </h2>
          {data.recentAudit.length === 0 ? (
            <p className="text-xs text-slate-500">
              {tr(lang, 'Chưa có sự kiện nào.', 'No audit events recorded yet.')}
            </p>
          ) : (
            <div className="divide-y divide-slate-200 dark:divide-slate-800">
              {data.recentAudit.map((ev) => (
                <div key={ev.id} className="py-2.5 flex items-center justify-between gap-3 text-xs">
                  <div>
                    <span className="font-mono font-semibold text-orange-600 dark:text-orange-400">
                      {ev.action}
                    </span>
                    <span className="mx-1.5 text-slate-400">·</span>
                    <span className="font-medium">{ev.actorLabel}</span>
                    <span className="mx-1.5 text-slate-400">·</span>
                    <span className="font-mono text-slate-500">{ev.ipAddr}</span>
                  </div>
                  <span className="text-slate-500 shrink-0">{fmtDateTime(ev.createdAt, lang)}</span>
                </div>
              ))}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
