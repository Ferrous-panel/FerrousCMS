import { useEffect, useState } from 'react';
import {
  Activity,
  Box,
  Database,
  ExternalLink,
  FileText,
  LayoutGrid,
  Palette,
  RefreshCw,
  Shield,
  Users,
} from 'lucide-react';
import { apiRequest, RenderedDashboardWidget, SystemOverview } from '../api/client';
import { ThreeSceneCanvas } from '../components/ThreeSceneCanvas';
import { fmtDateTime, fmtUptime, tr, UiLang } from '../i18n';
import { SCENE_3D_PRESETS, Scene3DPreset } from '../lib/threeEngine';

interface Props {
  lang: UiLang;
  onNavigate?: (nav: 'visual_builder' | 'entries' | 'themes') => void;
}

export function DashboardPage({ lang, onNavigate }: Props) {
  const [data, setData] = useState<SystemOverview | null>(null);
  const [widgets, setWidgets] = useState<RenderedDashboardWidget[]>([]);
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);
  const [stagePreset, setStagePreset] = useState<Scene3DPreset>('floating_cubes');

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
      <div className="p-8 text-sm text-stone-500">
        {tr(lang, 'Đang tải tổng quan hệ thống…', 'Loading system overview…')}
      </div>
    );
  }

  if (error || !data) {
    return (
      <div className="p-4 rounded-2xl border border-red-300 dark:border-red-900 bg-red-50 dark:bg-red-950/40 text-sm text-red-700 dark:text-red-300">
        {error || tr(lang, 'Không tải được dữ liệu tổng quan.', 'Unable to load system overview.')}
      </div>
    );
  }

  const cards = [
    {
      label: tr(lang, 'Người dùng hoạt động', 'Active Users'),
      value: `${data.activeUsers} / ${data.totalUsers}`,
      sub: `${data.totalRoles} ${tr(lang, 'vai trò RBAC', 'RBAC roles')}`,
      icon: Users,
    },
    {
      label: tr(lang, 'Phiên đăng nhập mở', 'Active Sessions'),
      value: String(data.activeSessions),
      sub: 'HttpOnly · SameSite=Strict',
      icon: Shield,
    },
    {
      label: tr(lang, 'Cơ sở dữ liệu', 'Database Engine'),
      value: data.dbDriver.toUpperCase(),
      sub: `FerrousCMS v${data.version}`,
      icon: Database,
    },
    {
      label: tr(lang, 'Thời gian hoạt động', 'Server Uptime'),
      value: fmtUptime(data.uptimeSeconds),
      sub: `${data.auditEventsCount} ${tr(lang, 'sự kiện audit', 'audit events')}`,
      icon: Activity,
    },
  ];

  return (
    <div className="space-y-6">
      {/* Studio Editorial Hero + Interactive Three.js 3D Stage */}
      <section className="rounded-2xl fc-surface overflow-hidden grid lg:grid-cols-[1.2fr_1fr]">
        <div className="p-6 sm:p-8 flex flex-col justify-between gap-6">
          <div className="space-y-3">
            <div className="flex items-center gap-2 text-[11px] font-mono uppercase tracking-[0.14em] text-orange-600 dark:text-orange-400 font-semibold">
              <Box className="w-3.5 h-3.5" />
              <span>
                Theme: {data.settings.activeTheme} · v{data.version}
              </span>
            </div>
            <h1 className="text-2xl sm:text-3xl font-bold leading-tight">
              {data.settings.siteTitle}
            </h1>
            <p className="text-sm text-stone-600 dark:text-stone-400 max-w-xl leading-relaxed">
              {data.settings.siteTagline ||
                tr(
                  lang,
                  'Không gian quản trị FerrousCMS Studio — thiết kế bố cục kéo thả, nhúng cảnh 3D Three.js và xuất bản siêu tốc bằng Rust SSR.',
                  'FerrousCMS Studio workspace — drag-and-drop layouts, real-time Three.js 3D stages, and pure Rust SSR.',
                )}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2.5">
            {onNavigate && (
              <>
                <button
                  type="button"
                  onClick={() => onNavigate('visual_builder')}
                  className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold transition cursor-pointer"
                >
                  <LayoutGrid className="w-3.5 h-3.5" />
                  {tr(lang, 'Mở Thiết kế kéo thả (3D)', 'Open Visual Builder (3D)')}
                </button>
                <button
                  type="button"
                  onClick={() => onNavigate('entries')}
                  className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl fc-surface-muted hover:border-orange-500 text-xs font-semibold transition cursor-pointer"
                >
                  <FileText className="w-3.5 h-3.5" />
                  {tr(lang, 'Soạn bài viết', 'Content Editor')}
                </button>
                <button
                  type="button"
                  onClick={() => onNavigate('themes')}
                  className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl fc-surface-muted hover:border-orange-500 text-xs font-semibold transition cursor-pointer"
                >
                  <Palette className="w-3.5 h-3.5" />
                  {tr(lang, 'Kho Theme', 'Themes')}
                </button>
              </>
            )}
            <a
              href="/"
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl fc-surface hover:border-orange-500 text-xs font-semibold transition"
            >
              <ExternalLink className="w-3.5 h-3.5" />
              {tr(lang, 'Mở trang công khai', 'View Public Site')}
            </a>
            <button
              type="button"
              onClick={() => void load()}
              title={tr(lang, 'Làm mới dữ liệu', 'Refresh overview')}
              className="p-2 rounded-xl fc-surface hover:border-orange-500 text-stone-500 cursor-pointer"
            >
              <RefreshCw className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        <div className="relative min-h-[250px] bg-[#111318] border-t lg:border-t-0 lg:border-l border-stone-200 dark:border-stone-800">
          <ThreeSceneCanvas
            preset={stagePreset}
            primaryColor="#D94E14"
            accentColor="#F59E0B"
            bgColor="#111318"
            speed={0.6}
            interactive
            height="100%"
          />
          <div className="absolute top-3 right-3 z-10 text-[10px] font-mono uppercase tracking-wider px-2.5 py-1 rounded-full bg-black/55 border border-white/15 text-stone-300 pointer-events-none">
            Three.js · Drag
          </div>
          <div className="absolute bottom-3 left-3 right-3 z-10 flex flex-wrap gap-1">
            {SCENE_3D_PRESETS.map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => setStagePreset(p.id)}
                className={`px-2 py-0.5 rounded-md text-[10px] font-mono transition cursor-pointer ${
                  stagePreset === p.id
                    ? 'bg-orange-600 text-white'
                    : 'bg-black/55 text-stone-300 border border-white/10 hover:bg-black/75'
                }`}
              >
                {p.id.replace('_', ' ')}
              </button>
            ))}
          </div>
        </div>
      </section>

      {/* Metric Strip */}
      <div className="grid sm:grid-cols-2 lg:grid-cols-4 gap-4">
        {cards.map((c) => {
          const Icon = c.icon;
          return (
            <div key={c.label} className="rounded-2xl fc-surface p-5 space-y-2">
              <div className="flex items-center justify-between text-xs text-stone-500 font-medium">
                <span>{c.label}</span>
                <Icon className="w-4 h-4 text-orange-600 dark:text-orange-400" />
              </div>
              <div className="text-2xl font-bold font-mono tabular-nums tracking-tight">
                {c.value}
              </div>
              <div className="text-xs text-stone-500">{c.sub}</div>
            </div>
          );
        })}
      </div>

      {/* WASM Plugin Dashboard Widgets */}
      {widgets.length > 0 && (
        <section className="space-y-3">
          <h2 className="text-sm font-bold">
            {tr(lang, 'Widget từ Plugin WASM', 'WASM Plugin Widgets')}
          </h2>
          <div className="grid sm:grid-cols-2 lg:grid-cols-3 gap-4">
            {widgets.map((w) => {
              const title = lang === 'en' ? w.titleEn || w.key : w.titleVi || w.key;
              const colSpan = w.size === 'lg' ? 'sm:col-span-2 lg:col-span-3' : '';
              return (
                <div
                  key={`${w.pluginSlug}:${w.key}`}
                  className={`rounded-2xl fc-surface p-4 space-y-2 ${colSpan}`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="text-xs font-bold">{title}</div>
                    <span className="text-[10px] font-mono px-1.5 py-0.5 rounded fc-surface-muted text-stone-500">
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
                        <div className="text-xs text-stone-500 mt-0.5">{w.payload.subtitle}</div>
                      )}
                    </div>
                  ) : (
                    <div className="space-y-1.5">
                      {w.payload.subtitle && (
                        <div className="text-xs text-stone-500">{w.payload.subtitle}</div>
                      )}
                      {w.payload.items.map((it, i) => (
                        <div key={i} className="space-y-1 text-xs">
                          <div className="flex items-center justify-between gap-2">
                            <span className="text-stone-600 dark:text-stone-300 truncate">
                              {it.label}
                            </span>
                            <span className="font-mono font-semibold shrink-0">{it.value}</span>
                          </div>
                          {typeof it.percent === 'number' && (
                            <div className="h-1.5 rounded-full bg-stone-200 dark:bg-stone-800 overflow-hidden">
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

      {/* Modules & Audit Log */}
      <div className="grid lg:grid-cols-2 gap-6">
        <section className="rounded-2xl fc-surface p-5">
          <h2 className="text-sm font-bold mb-3.5">
            {tr(lang, 'Trạng thái Module theo loại site', 'Site Module Status')}
          </h2>
          <div className="space-y-2.5">
            {data.modules.map((m) => (
              <div
                key={m.id}
                className="flex items-start justify-between gap-3 p-3.5 rounded-xl fc-surface-muted"
              >
                <div>
                  <div className="text-sm font-semibold">{tr(lang, m.nameVi, m.nameEn)}</div>
                  <div className="text-xs text-stone-500 mt-0.5">
                    {tr(lang, m.descriptionVi, m.descriptionEn)}
                  </div>
                </div>
                <span
                  className={`shrink-0 px-2.5 py-0.5 rounded-full text-[11px] font-semibold ${
                    m.enabled
                      ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300'
                      : 'bg-stone-200 text-stone-600 dark:bg-stone-800 dark:text-stone-400'
                  }`}
                >
                  {m.enabled ? tr(lang, 'Đang bật', 'Enabled') : tr(lang, 'Tắt', 'Disabled')}
                </span>
              </div>
            ))}
          </div>
        </section>

        <section className="rounded-2xl fc-surface p-5">
          <h2 className="text-sm font-bold mb-3.5">
            {tr(lang, 'Nhật ký bảo mật gần đây', 'Recent Audit Events')}
          </h2>
          {data.recentAudit.length === 0 ? (
            <p className="text-xs text-stone-500">
              {tr(lang, 'Chưa có sự kiện nào.', 'No audit events recorded yet.')}
            </p>
          ) : (
            <div className="divide-y divide-stone-200/80 dark:divide-stone-800">
              {data.recentAudit.map((ev) => (
                <div
                  key={ev.id}
                  className="py-2.5 flex items-center justify-between gap-3 text-xs"
                >
                  <div className="min-w-0 truncate">
                    <span className="font-mono font-semibold text-orange-600 dark:text-orange-400">
                      {ev.action}
                    </span>
                    <span className="mx-1.5 text-stone-400">·</span>
                    <span className="font-medium">{ev.actorLabel}</span>
                    <span className="mx-1.5 text-stone-400">·</span>
                    <span className="font-mono text-stone-500">{ev.ipAddr}</span>
                  </div>
                  <span className="text-stone-500 shrink-0 font-mono text-[11px]">
                    {fmtDateTime(ev.createdAt, lang)}
                  </span>
                </div>
              ))}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
