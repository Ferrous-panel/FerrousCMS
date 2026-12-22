import { useCallback, useEffect, useState } from 'react';
import {
  Activity,
  Archive,
  ArrowUpCircle,
  Briefcase,
  ExternalLink,
  FileSearch,
  FileText,
  Image as ImageIcon,
  Layers,
  LayoutDashboard,
  LayoutGrid,
  LogOut,
  Mail,
  Menu as MenuIcon,
  Moon,
  Palette,
  PanelLeft,
  Puzzle,
  Settings,
  ShieldCheck,
  ShoppingBag,
  Sun,
  Users,
  Webhook,
  X,
} from 'lucide-react';
import {
  apiRequest,
  AuthStateResponse,
  clearCsrfToken,
  hasPermission,
  PluginAdminPageDef,
  PluginCapabilitiesResponse,
  PublicUser,
  setCsrfToken,
  SetupStatusResponse,
  SystemOverview,
} from './api/client';
import { tr, UiLang } from './i18n';
import { AuditLogPage } from './pages/AuditLogPage';
import { BackupsPage } from './pages/BackupsPage';
import { ContentTypesPage } from './pages/ContentTypesPage';
import { DashboardPage } from './pages/DashboardPage';
import { EntriesPage } from './pages/EntriesPage';
import { LeadsPage } from './pages/LeadsPage';
import { LoginPage } from './pages/LoginPage';
import { MediaPage } from './pages/MediaPage';
import { MenusPage } from './pages/MenusPage';
import { PluginAdminPageView } from './pages/PluginAdminPageView';
import { PluginsPage } from './pages/PluginsPage';
import { PortfolioPage } from './pages/PortfolioPage';
import { SecurityPage } from './pages/SecurityPage';
import { SettingsPage } from './pages/SettingsPage';
import { SetupWizardPage } from './pages/SetupWizardPage';
import { ShopPage } from './pages/ShopPage';
import { ThemesPage } from './pages/ThemesPage';
import { UpdatesPage } from './pages/UpdatesPage';
import { UsersPage } from './pages/UsersPage';
import { VisualBuilderPage } from './pages/VisualBuilderPage';
import { WebhooksPage } from './pages/WebhooksPage';

type NavKey =
  | 'dashboard'
  | 'visual_builder'
  | 'entries'
  | 'content_types'
  | 'shop'
  | 'leads'
  | 'portfolio'
  | 'media'
  | 'menus'
  | 'themes'
  | 'plugins'
  | 'webhooks'
  | 'backups'
  | 'updates'
  | 'users'
  | 'security'
  | 'settings'
  | 'audit'
  | `plugin_page:${string}:${string}`;

type NavGroup = 'studio' | 'content' | 'system';

interface NavEntry {
  key: NavKey;
  label: string;
  icon: typeof LayoutDashboard;
  group: NavGroup;
  visible: boolean;
  badge?: string;
}

export function App() {
  const [bootLoading, setBootLoading] = useState(true);
  const [setupStatus, setSetupStatus] = useState<SetupStatusResponse | null>(null);
  const [user, setUser] = useState<PublicUser | null>(null);
  const [requires2fa, setRequires2fa] = useState(false);
  const [activeModules, setActiveModules] = useState<string[]>(['news']);
  const [pluginAdminPages, setPluginAdminPages] = useState<
    { pluginSlug: string; pluginName: string; page: PluginAdminPageDef }[]
  >([]);
  const [nav, setNav] = useState<NavKey>('dashboard');
  const [builderThemeSlug, setBuilderThemeSlug] = useState<string | undefined>(undefined);
  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
  const [lang, setLang] = useState<UiLang>('vi');
  const [dark, setDark] = useState(() => window.matchMedia('(prefers-color-scheme: dark)').matches);

  useEffect(() => {
    document.documentElement.classList.toggle('dark', dark);
  }, [dark]);

  const refreshActiveModules = useCallback(async () => {
    try {
      const ov = await apiRequest<SystemOverview>('GET', '/api/v1/system/overview');
      setActiveModules(ov.settings.activeModules);
    } catch {
      // keep existing module list if user lacks dashboard.read
    }
    try {
      const caps = await apiRequest<PluginCapabilitiesResponse>('GET', '/api/v1/plugins/capabilities');
      setPluginAdminPages(caps.adminPages ?? []);
    } catch {
      setPluginAdminPages([]);
    }
  }, []);

  const refreshAuth = useCallback(async () => {
    try {
      const me = await apiRequest<AuthStateResponse>('GET', '/api/v1/auth/me');
      setCsrfToken(me.csrfToken);
      setRequires2fa(me.requires2fa);
      setUser(me.authenticated ? me.user : null);
      if (me.user?.locale === 'en' || me.user?.locale === 'vi') {
        setLang(me.user.locale);
      }
      if (me.authenticated && me.user) {
        await refreshActiveModules();
      }
    } catch {
      clearCsrfToken();
      setRequires2fa(false);
      setUser(null);
    }
  }, [refreshActiveModules]);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const st = await apiRequest<SetupStatusResponse>('GET', '/api/v1/setup/status');
        if (!active) return;
        setSetupStatus(st);
        if (st.defaultLocale === 'en' || st.defaultLocale === 'vi') {
          setLang(st.defaultLocale);
        }
        if (st.installed) {
          await refreshAuth();
        }
      } finally {
        if (active) setBootLoading(false);
      }
    })();
    return () => {
      active = false;
    };
  }, [refreshAuth]);

  async function handleLogout() {
    try {
      await apiRequest('POST', '/api/v1/auth/logout');
    } catch {
      // ignore transport errors on logout
    }
    clearCsrfToken();
    setUser(null);
    setRequires2fa(false);
  }

  function selectNav(next: NavKey) {
    setNav(next);
    setMobileMenuOpen(false);
  }

  if (bootLoading) {
    return (
      <div className="min-h-screen flex items-center justify-center fc-canvas-bg text-sm font-mono text-stone-500">
        FerrousCMS Studio…
      </div>
    );
  }

  if (setupStatus && !setupStatus.installed) {
    return (
      <SetupWizardPage
        lang={lang}
        dbDriver={setupStatus.dbDriver}
        version={setupStatus.version}
        onLangChange={setLang}
        onComplete={(createdUser, settings) => {
          setSetupStatus({
            ...setupStatus,
            installed: true,
            defaultLocale: settings.defaultLocale,
          });
          setActiveModules(settings.activeModules);
          setUser(createdUser);
          setRequires2fa(false);
          setNav('dashboard');
        }}
      />
    );
  }

  if (!user) {
    return (
      <LoginPage
        lang={lang}
        initialRequires2fa={requires2fa}
        onLangChange={setLang}
        onAuthenticated={(u) => {
          setUser(u);
          setRequires2fa(false);
          setNav('dashboard');
          void refreshActiveModules();
        }}
      />
    );
  }

  const hasMod = (id: string) => activeModules.includes(id);

  const navItems: NavEntry[] = [
    {
      key: 'dashboard',
      label: tr(lang, 'Tổng quan', 'Dashboard'),
      icon: LayoutDashboard,
      group: 'studio',
      visible: hasPermission(user, 'dashboard.read'),
    },
    {
      key: 'visual_builder',
      label: tr(lang, 'Thiết kế kéo thả', 'Visual Builder'),
      icon: LayoutGrid,
      group: 'studio',
      badge: '3D',
      visible:
        hasPermission(user, 'themes.manage') ||
        hasPermission(user, 'settings.read') ||
        hasPermission(user, 'settings.write'),
    },
    {
      key: 'themes',
      label: tr(lang, 'Giao diện & Theme', 'Themes & Tokens'),
      icon: Palette,
      group: 'studio',
      visible:
        hasPermission(user, 'themes.manage') ||
        hasPermission(user, 'settings.read') ||
        hasPermission(user, 'settings.write'),
    },
    {
      key: 'entries',
      label: tr(lang, 'Nội dung & Block', 'Content & Blocks'),
      icon: FileText,
      group: 'content',
      visible: hasPermission(user, 'content.read'),
    },
    {
      key: 'content_types',
      label: tr(lang, 'Content Types & Tags', 'Content Types & Tags'),
      icon: Layers,
      group: 'content',
      visible:
        hasPermission(user, 'content_types.read') ||
        hasPermission(user, 'content_types.manage') ||
        hasPermission(user, 'content.read'),
    },
    {
      key: 'media',
      label: tr(lang, 'Thư viện Media', 'Media Library'),
      icon: ImageIcon,
      group: 'content',
      visible: hasPermission(user, 'media.read'),
    },
    {
      key: 'menus',
      label: tr(lang, 'Menu điều hướng', 'Navigation Menus'),
      icon: MenuIcon,
      group: 'content',
      visible: hasPermission(user, 'menus.manage') || hasPermission(user, 'content.read'),
    },
    {
      key: 'shop',
      label: tr(lang, 'Cửa hàng (Shop)', 'Shop & Orders'),
      icon: ShoppingBag,
      group: 'content',
      visible:
        hasMod('shop') &&
        (hasPermission(user, 'shop.products.manage') ||
          hasPermission(user, 'shop.orders.manage') ||
          hasPermission(user, 'content.read')),
    },
    {
      key: 'leads',
      label: tr(lang, 'Hộp thư Liên hệ', 'Contact Leads'),
      icon: Mail,
      group: 'content',
      visible:
        hasMod('company') &&
        (hasPermission(user, 'content.read') ||
          hasPermission(user, 'settings.read') ||
          hasPermission(user, 'users.manage')),
    },
    {
      key: 'portfolio',
      label: tr(lang, 'Dự án Portfolio', 'Portfolio Projects'),
      icon: Briefcase,
      group: 'content',
      visible: hasMod('portfolio') && hasPermission(user, 'content.read'),
    },
    {
      key: 'plugins',
      label: tr(lang, 'Plugin WASM', 'WASM Plugins'),
      icon: Puzzle,
      group: 'system',
      visible:
        hasPermission(user, 'plugins.manage') ||
        hasPermission(user, 'settings.read') ||
        hasPermission(user, 'settings.write'),
    },
    {
      key: 'webhooks',
      label: tr(lang, 'Webhooks & API', 'Webhooks & API'),
      icon: Webhook,
      group: 'system',
      visible: hasPermission(user, 'webhooks.manage') || hasPermission(user, 'settings.write'),
    },
    {
      key: 'backups',
      label: tr(lang, 'Sao lưu & Khôi phục', 'Backups & Restore'),
      icon: Archive,
      group: 'system',
      visible: hasPermission(user, 'backups.manage'),
    },
    {
      key: 'updates',
      label: tr(lang, 'Phiên bản & Cập nhật', 'Versions & Updates'),
      icon: ArrowUpCircle,
      group: 'system',
      visible:
        hasPermission(user, 'settings.read') ||
        hasPermission(user, 'settings.write') ||
        hasPermission(user, 'themes.manage'),
    },
    {
      key: 'users',
      label: tr(lang, 'Người dùng & RBAC', 'Users & RBAC'),
      icon: Users,
      group: 'system',
      visible: hasPermission(user, 'users.read') || hasPermission(user, 'users.manage'),
    },
    {
      key: 'security',
      label: tr(lang, 'Bảo mật & 2FA', 'Security & 2FA'),
      icon: ShieldCheck,
      group: 'system',
      visible: true,
    },
    {
      key: 'settings',
      label: tr(lang, 'Cài đặt & Module', 'Settings & Modules'),
      icon: Settings,
      group: 'system',
      visible: hasPermission(user, 'settings.read') || hasPermission(user, 'settings.write'),
    },
    {
      key: 'audit',
      label: tr(lang, 'Nhật ký Audit', 'Audit Log'),
      icon: FileSearch,
      group: 'system',
      visible: hasPermission(user, 'audit.read'),
    },
  ];

  const groups: { id: NavGroup; labelVi: string; labelEn: string }[] = [
    { id: 'studio', labelVi: 'Studio & Thiết kế', labelEn: 'Design Studio' },
    { id: 'content', labelVi: 'Nội dung & Module', labelEn: 'Content & Modules' },
    { id: 'system', labelVi: 'Mở rộng & Hệ thống', labelEn: 'Extensions & System' },
  ];

  const currentNavLabel =
    navItems.find((i) => i.key === nav)?.label ??
    (nav.startsWith('plugin_page:') ? nav.split(':')[2] ?? 'Plugin' : 'FerrousCMS');

  const sidebarContent = (
    <div className="flex flex-col h-full">
      <div className="px-4 py-4 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between">
        <button
          type="button"
          onClick={() => selectNav('dashboard')}
          className="flex items-center gap-2.5 text-left cursor-pointer"
        >
          <div className="w-8 h-8 rounded-xl bg-orange-600 text-white font-black flex items-center justify-center text-xs tracking-tight">
            FC
          </div>
          <div>
            <div className="font-bold text-sm leading-tight tracking-tight">FerrousCMS</div>
            <div className="text-[10px] text-stone-500 font-mono">
              v{setupStatus?.version ?? '0.2.0'} · {setupStatus?.dbDriver ?? 'db'}
            </div>
          </div>
        </button>
        <div className="flex items-center gap-1">
          <a
            href="/healthz"
            target="_blank"
            rel="noopener noreferrer"
            title="Health endpoint"
            className="p-1.5 rounded-lg text-emerald-600 dark:text-emerald-400 hover:bg-emerald-500/10"
          >
            <Activity className="w-4 h-4" />
          </a>
          <button
            type="button"
            onClick={() => setMobileMenuOpen(false)}
            className="md:hidden p-1.5 rounded-lg text-stone-500 cursor-pointer"
            aria-label="Close sidebar"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </div>

      <nav className="p-3 space-y-4 flex-1 overflow-y-auto">
        {groups.map((grp) => {
          const items = navItems.filter((it) => it.group === grp.id && it.visible);
          if (items.length === 0) return null;
          return (
            <div key={grp.id} className="space-y-1">
              <div className="px-2.5 pb-1 text-[10px] font-bold uppercase tracking-[0.12em] text-stone-400">
                {lang === 'en' ? grp.labelEn : grp.labelVi}
              </div>
              {items.map((item) => {
                const Icon = item.icon;
                const active = nav === item.key;
                return (
                  <button
                    key={item.key}
                    type="button"
                    onClick={() => selectNav(item.key)}
                    className={`w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl text-[13px] font-medium transition cursor-pointer ${
                      active
                        ? 'bg-orange-600 text-white shadow-xs'
                        : 'text-stone-700 dark:text-stone-300 hover:bg-stone-200/60 dark:hover:bg-stone-800/70'
                    }`}
                  >
                    <span className="flex items-center gap-2.5 min-w-0">
                      <Icon className="w-4 h-4 shrink-0" />
                      <span className="truncate">{item.label}</span>
                    </span>
                    {item.badge && (
                      <span
                        className={`text-[10px] font-mono font-bold px-1.5 py-0.5 rounded-md ${
                          active
                            ? 'bg-white/20 text-white'
                            : 'bg-orange-500/15 text-orange-600 dark:text-orange-400'
                        }`}
                      >
                        {item.badge}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          );
        })}

        {pluginAdminPages.length > 0 && (
          <div className="pt-3 border-t border-stone-200 dark:border-stone-800 space-y-1">
            <div className="px-2.5 pb-1 text-[10px] font-bold uppercase tracking-[0.12em] text-stone-400">
              {tr(lang, 'Trang mở rộng Plugin', 'Plugin Pages')}
            </div>
            {pluginAdminPages.map((entry) => {
              const key: NavKey = `plugin_page:${entry.pluginSlug}:${entry.page.slug}`;
              const active = nav === key;
              const label =
                lang === 'en'
                  ? entry.page.titleEn || entry.page.slug
                  : entry.page.titleVi || entry.page.slug;
              return (
                <button
                  key={key}
                  type="button"
                  onClick={() => selectNav(key)}
                  className={`w-full flex items-center gap-2.5 px-2.5 py-2 rounded-xl text-[13px] font-medium transition cursor-pointer ${
                    active
                      ? 'bg-orange-600 text-white'
                      : 'text-stone-700 dark:text-stone-300 hover:bg-stone-200/60 dark:hover:bg-stone-800/70'
                  }`}
                >
                  <Puzzle className="w-4 h-4 shrink-0" />
                  <span className="truncate">{label}</span>
                </button>
              );
            })}
          </div>
        )}
      </nav>

      <div className="p-3 border-t border-stone-200 dark:border-stone-800">
        <div className="flex items-center justify-between gap-2 text-xs p-2 rounded-xl fc-surface-muted">
          <div className="min-w-0">
            <div className="font-semibold truncate">{user.displayName}</div>
            <div className="text-stone-500 font-mono text-[11px] truncate">@{user.username}</div>
          </div>
          <button
            type="button"
            onClick={() => void handleLogout()}
            title={tr(lang, 'Đăng xuất', 'Sign Out')}
            className="p-1.5 rounded-lg fc-surface text-stone-500 hover:text-red-600 cursor-pointer"
          >
            <LogOut className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>
    </div>
  );

  return (
    <div className="min-h-screen flex fc-canvas-bg">
      {/* Desktop Sidebar */}
      <aside className="hidden md:flex md:w-64 shrink-0 border-r border-stone-200 dark:border-stone-800 bg-[var(--fc-surface)] flex-col sticky top-0 h-screen">
        {sidebarContent}
      </aside>

      {/* Mobile Drawer */}
      {mobileMenuOpen && (
        <div className="fixed inset-0 z-50 md:hidden flex">
          <div
            className="fixed inset-0 bg-black/50 backdrop-blur-xs"
            onClick={() => setMobileMenuOpen(false)}
          />
          <aside className="relative z-10 w-72 max-w-[85vw] bg-[var(--fc-surface)] h-full shadow-xl">
            {sidebarContent}
          </aside>
        </div>
      )}

      {/* Main Studio Shell */}
      <div className="flex-1 min-w-0 flex flex-col">
        <header className="sticky top-0 z-30 border-b border-stone-200 dark:border-stone-800 bg-[var(--fc-surface)]/90 backdrop-blur-md px-4 sm:px-6 h-14 flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <button
              type="button"
              onClick={() => setMobileMenuOpen(true)}
              className="md:hidden p-1.5 rounded-lg fc-surface-muted cursor-pointer"
              aria-label="Open menu"
            >
              <PanelLeft className="w-4 h-4" />
            </button>
            <span className="text-sm font-bold truncate">{currentNavLabel}</span>
          </div>

          <div className="flex items-center gap-2">
            {nav !== 'visual_builder' &&
              (hasPermission(user, 'themes.manage') || hasPermission(user, 'settings.write')) && (
                <button
                  type="button"
                  onClick={() => selectNav('visual_builder')}
                  className="hidden sm:inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold transition cursor-pointer"
                >
                  <LayoutGrid className="w-3.5 h-3.5" />
                  {tr(lang, 'Thiết kế kéo thả', 'Visual Builder')}
                </button>
              )}
            <a
              href="/"
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg fc-surface-muted hover:border-orange-500 text-xs font-medium"
            >
              <ExternalLink className="w-3.5 h-3.5" />
              <span className="hidden sm:inline">{tr(lang, 'Trang web', 'Site')}</span>
            </a>
            <div className="inline-flex rounded-lg p-0.5 fc-surface-muted">
              {(['vi', 'en'] as const).map((code) => (
                <button
                  key={code}
                  type="button"
                  onClick={() => setLang(code)}
                  className={`px-2 py-0.5 text-[11px] font-semibold rounded-md cursor-pointer ${
                    lang === code
                      ? 'bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900'
                      : 'text-stone-500'
                  }`}
                >
                  {code.toUpperCase()}
                </button>
              ))}
            </div>
            <button
              type="button"
              onClick={() => setDark((d) => !d)}
              className="p-1.5 rounded-lg fc-surface-muted text-stone-600 dark:text-stone-300 cursor-pointer"
              aria-label="Toggle dark mode"
            >
              {dark ? <Sun className="w-3.5 h-3.5" /> : <Moon className="w-3.5 h-3.5" />}
            </button>
          </div>
        </header>

        <main className="flex-1 p-4 sm:p-6 lg:p-8 max-w-[1600px] w-full mx-auto">
          {nav === 'dashboard' && (
            <DashboardPage
              lang={lang}
              onNavigate={(target) => {
                setBuilderThemeSlug(undefined);
                selectNav(target);
              }}
            />
          )}
          {nav === 'visual_builder' && (
            <VisualBuilderPage lang={lang} user={user} initialThemeSlug={builderThemeSlug} />
          )}
          {nav === 'entries' && <EntriesPage lang={lang} user={user} />}
          {nav === 'content_types' && <ContentTypesPage lang={lang} user={user} />}
          {nav === 'shop' && <ShopPage lang={lang} />}
          {nav === 'leads' && <LeadsPage lang={lang} />}
          {nav === 'portfolio' && <PortfolioPage lang={lang} />}
          {nav === 'media' && <MediaPage lang={lang} user={user} />}
          {nav === 'menus' && <MenusPage lang={lang} user={user} />}
          {nav === 'themes' && (
            <ThemesPage
              lang={lang}
              user={user}
              onOpenVisualBuilder={(slug) => {
                setBuilderThemeSlug(slug);
                selectNav('visual_builder');
              }}
            />
          )}
          {nav === 'plugins' && <PluginsPage lang={lang} />}
          {nav === 'webhooks' && <WebhooksPage lang={lang} />}
          {nav === 'backups' && <BackupsPage lang={lang} />}
          {nav === 'updates' && <UpdatesPage lang={lang} user={user} />}
          {nav === 'users' && <UsersPage lang={lang} currentUser={user} />}
          {nav === 'security' && (
            <SecurityPage lang={lang} user={user} onUserChanged={refreshAuth} />
          )}
          {nav === 'settings' && (
            <SettingsPage
              lang={lang}
              user={user}
              onSettingsSaved={(saved) => setActiveModules(saved.activeModules)}
            />
          )}
          {nav === 'audit' && <AuditLogPage lang={lang} />}
          {nav.startsWith('plugin_page:') &&
            (() => {
              const parts = nav.split(':');
              const pSlug = parts[1] ?? '';
              const pageSlug = parts[2] ?? '';
              return <PluginAdminPageView lang={lang} pluginSlug={pSlug} pageSlug={pageSlug} />;
            })()}
        </main>
      </div>
    </div>
  );
}
