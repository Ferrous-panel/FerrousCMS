import { useCallback, useEffect, useState } from 'react';
import {
  Activity,
  Archive,
  Briefcase,
  FileSearch,
  FileText,
  Image as ImageIcon,
  Layers,
  LayoutDashboard,
  LogOut,
  Mail,
  Menu as MenuIcon,
  Moon,
  Palette,
  Puzzle,
  Settings,
  ShieldCheck,
  ShoppingBag,
  Sun,
  Users,
  Webhook,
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
import { UsersPage } from './pages/UsersPage';
import { WebhooksPage } from './pages/WebhooksPage';

type NavKey =
  | 'dashboard'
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
  | 'users'
  | 'security'
  | 'settings'
  | 'audit'
  | `plugin_page:${string}:${string}`;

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

  if (bootLoading) {
    return (
      <div className="min-h-screen flex items-center justify-center text-sm text-slate-500">
        FerrousCMS…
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

  const navItems: { key: NavKey; label: string; icon: typeof LayoutDashboard; visible: boolean }[] = [
    {
      key: 'dashboard',
      label: tr(lang, 'Tổng quan', 'Dashboard'),
      icon: LayoutDashboard,
      visible: hasPermission(user, 'dashboard.read'),
    },
    {
      key: 'entries',
      label: tr(lang, 'Nội dung & Block', 'Content & Blocks'),
      icon: FileText,
      visible: hasPermission(user, 'content.read'),
    },
    {
      key: 'content_types',
      label: tr(lang, 'Content Types & Tags', 'Content Types & Tags'),
      icon: Layers,
      visible:
        hasPermission(user, 'content_types.read') ||
        hasPermission(user, 'content_types.manage') ||
        hasPermission(user, 'content.read'),
    },
    {
      key: 'shop',
      label: tr(lang, 'Cửa hàng (Shop)', 'Shop & Orders'),
      icon: ShoppingBag,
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
      visible: hasMod('portfolio') && hasPermission(user, 'content.read'),
    },
    {
      key: 'media',
      label: tr(lang, 'Thư viện Media', 'Media Library'),
      icon: ImageIcon,
      visible: hasPermission(user, 'media.read'),
    },
    {
      key: 'menus',
      label: tr(lang, 'Menu điều hướng', 'Navigation Menus'),
      icon: MenuIcon,
      visible: hasPermission(user, 'menus.manage') || hasPermission(user, 'content.read'),
    },
    {
      key: 'themes',
      label: tr(lang, 'Giao diện & Theme', 'Themes & Customizer'),
      icon: Palette,
      visible:
        hasPermission(user, 'themes.manage') ||
        hasPermission(user, 'settings.read') ||
        hasPermission(user, 'settings.write'),
    },
    {
      key: 'plugins',
      label: tr(lang, 'Plugin WASM', 'WASM Plugins'),
      icon: Puzzle,
      visible:
        hasPermission(user, 'plugins.manage') ||
        hasPermission(user, 'settings.read') ||
        hasPermission(user, 'settings.write'),
    },
    {
      key: 'webhooks',
      label: tr(lang, 'Webhooks & API', 'Webhooks & API'),
      icon: Webhook,
      visible: hasPermission(user, 'webhooks.manage') || hasPermission(user, 'settings.write'),
    },
    {
      key: 'backups',
      label: tr(lang, 'Sao lưu & Khôi phục', 'Backups & Restore'),
      icon: Archive,
      visible: hasPermission(user, 'backups.manage'),
    },
    {
      key: 'users',
      label: tr(lang, 'Người dùng & RBAC', 'Users & RBAC'),
      icon: Users,
      visible: hasPermission(user, 'users.read') || hasPermission(user, 'users.manage'),
    },
    {
      key: 'security',
      label: tr(lang, 'Bảo mật & 2FA', 'Security & 2FA'),
      icon: ShieldCheck,
      visible: true,
    },
    {
      key: 'settings',
      label: tr(lang, 'Cài đặt & Module', 'Settings & Modules'),
      icon: Settings,
      visible: hasPermission(user, 'settings.read') || hasPermission(user, 'settings.write'),
    },
    {
      key: 'audit',
      label: tr(lang, 'Nhật ký Audit', 'Audit Log'),
      icon: FileSearch,
      visible: hasPermission(user, 'audit.read'),
    },
  ];

  return (
    <div className="min-h-screen flex flex-col md:flex-row bg-slate-50 dark:bg-slate-950">
      <aside className="w-full md:w-64 shrink-0 border-b md:border-b-0 md:border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 flex flex-col">
        <div className="p-4 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between">
          <div className="flex items-center gap-2">
            <div className="w-8 h-8 rounded-lg bg-orange-600 text-white font-bold flex items-center justify-center text-sm">
              FC
            </div>
            <div>
              <div className="font-bold text-sm leading-tight">FerrousCMS</div>
              <div className="text-[11px] text-slate-500 font-mono">
                v{setupStatus?.version ?? '0.1.0'} · {setupStatus?.dbDriver ?? 'db'}
              </div>
            </div>
          </div>
          <a
            href="/healthz"
            target="_blank"
            rel="noopener noreferrer"
            title="Health endpoint"
            className="text-emerald-600 dark:text-emerald-400"
          >
            <Activity className="w-4 h-4" />
          </a>
        </div>

        <nav className="p-3 space-y-1 flex-1 overflow-y-auto">
          {navItems
            .filter((item) => item.visible)
            .map((item) => {
              const Icon = item.icon;
              const active = nav === item.key;
              return (
                <button
                  key={item.key}
                  type="button"
                  onClick={() => setNav(item.key)}
                  className={`w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-sm font-medium transition cursor-pointer ${
                    active
                      ? 'bg-orange-600 text-white'
                      : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
                  }`}
                >
                  <Icon className="w-4 h-4 shrink-0" />
                  <span>{item.label}</span>
                </button>
              );
            })}
          {pluginAdminPages.length > 0 && (
            <div className="pt-3 mt-3 border-t border-slate-200 dark:border-slate-800 space-y-1">
              <div className="px-3 pb-1 text-[10px] font-bold uppercase tracking-wider text-slate-400">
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
                    onClick={() => setNav(key)}
                    className={`w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-sm font-medium transition cursor-pointer ${
                      active
                        ? 'bg-orange-600 text-white'
                        : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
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

        <div className="p-3 border-t border-slate-200 dark:border-slate-800 space-y-3">
          <div className="flex items-center justify-between gap-2">
            <div className="flex gap-1">
              {(['vi', 'en'] as const).map((code) => (
                <button
                  key={code}
                  type="button"
                  onClick={() => setLang(code)}
                  className={`px-2 py-0.5 text-[11px] font-semibold rounded border cursor-pointer ${
                    lang === code
                      ? 'bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 border-transparent'
                      : 'border-slate-300 dark:border-slate-700 text-slate-500'
                  }`}
                >
                  {code.toUpperCase()}
                </button>
              ))}
            </div>
            <button
              type="button"
              onClick={() => setDark((d) => !d)}
              className="p-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-slate-600 dark:text-slate-300 cursor-pointer"
              aria-label="Toggle dark mode"
            >
              {dark ? <Sun className="w-3.5 h-3.5" /> : <Moon className="w-3.5 h-3.5" />}
            </button>
          </div>
          <div className="flex items-center justify-between gap-2 text-xs">
            <div className="min-w-0">
              <div className="font-semibold truncate">{user.displayName}</div>
              <div className="text-slate-500 font-mono truncate">@{user.username}</div>
            </div>
            <button
              type="button"
              onClick={() => void handleLogout()}
              title={tr(lang, 'Đăng xuất', 'Sign Out')}
              className="p-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-slate-600 hover:text-red-600 cursor-pointer"
            >
              <LogOut className="w-4 h-4" />
            </button>
          </div>
        </div>
      </aside>

      <main className="flex-1 p-5 sm:p-8 overflow-y-auto">
        {nav === 'dashboard' && <DashboardPage lang={lang} />}
        {nav === 'entries' && <EntriesPage lang={lang} user={user} />}
        {nav === 'content_types' && <ContentTypesPage lang={lang} user={user} />}
        {nav === 'shop' && <ShopPage lang={lang} />}
        {nav === 'leads' && <LeadsPage lang={lang} />}
        {nav === 'portfolio' && <PortfolioPage lang={lang} />}
        {nav === 'media' && <MediaPage lang={lang} user={user} />}
        {nav === 'menus' && <MenusPage lang={lang} user={user} />}
        {nav === 'themes' && <ThemesPage lang={lang} user={user} />}
        {nav === 'plugins' && <PluginsPage lang={lang} />}
        {nav === 'webhooks' && <WebhooksPage lang={lang} />}
        {nav === 'backups' && <BackupsPage lang={lang} />}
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
        {nav.startsWith('plugin_page:') && (() => {
          const parts = nav.split(':');
          const pSlug = parts[1] ?? '';
          const pageSlug = parts[2] ?? '';
          return <PluginAdminPageView lang={lang} pluginSlug={pSlug} pageSlug={pageSlug} />;
        })()}
      </main>
    </div>
  );
}
