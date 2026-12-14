import React, { useState } from 'react';
import { apiRequest, PublicUser, setCsrfToken, SiteSettings } from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  dbDriver: string;
  version: string;
  onLangChange: (lang: UiLang) => void;
  onComplete: (user: PublicUser, settings: SiteSettings) => void;
}

const PROFILES = [
  {
    id: 'news',
    vi: 'Tin tức / Blog',
    en: 'News / Blog',
    descVi: 'Chuyên mục, tag, tác giả, tìm kiếm FTS, RSS & sitemap.',
    descEn: 'Categories, tags, authors, FTS search, RSS & sitemap.',
  },
  {
    id: 'shop',
    vi: 'Cửa hàng Online',
    en: 'Online Shop',
    descVi: 'Sản phẩm, biến thể, tồn kho, giỏ hàng, đơn hàng, COD & VietQR.',
    descEn: 'Products, variants, inventory, cart, orders, COD & VietQR.',
  },
  {
    id: 'company',
    vi: 'Doanh nghiệp / Landing Page',
    en: 'Company / Landing Page',
    descVi: 'Hero, dịch vụ, bảng giá, FAQ, biểu mẫu liên hệ.',
    descEn: 'Hero, services, pricing tiers, FAQ, contact form.',
  },
  {
    id: 'portfolio',
    vi: 'Portfolio / Case Study',
    en: 'Portfolio / Case Study',
    descVi: 'Dự án, thư viện ảnh gallery, case study chuyên sâu.',
    descEn: 'Projects, media galleries, structured case studies.',
  },
] as const;

export function SetupWizardPage({ lang, dbDriver, version, onLangChange, onComplete }: Props) {
  const [siteTitle, setSiteTitle] = useState('FerrousCMS');
  const [siteTagline, setSiteTagline] = useState('');
  const [publicUrl, setPublicUrl] = useState(() => window.location.origin);
  const [defaultLocale, setDefaultLocale] = useState<UiLang>(lang);
  const [profile, setProfile] = useState<string>('news');
  const [adminUsername, setAdminUsername] = useState('admin');
  const [adminEmail, setAdminEmail] = useState('');
  const [adminDisplayName, setAdminDisplayName] = useState('Administrator');
  const [adminPassword, setAdminPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState('');

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    if (adminPassword !== confirmPassword) {
      setError(tr(lang, 'Mật khẩu xác nhận không khớp.', 'Password confirmation does not match.'));
      return;
    }
    if (adminPassword.length < 10) {
      setError(tr(lang, 'Mật khẩu quản trị phải có tối thiểu 10 ký tự.', 'Admin password must be at least 10 characters.'));
      return;
    }

    setSubmitting(true);
    try {
      const res = await apiRequest<{
        installed: boolean;
        csrfToken: string;
        user: PublicUser;
        settings: SiteSettings;
      }>('POST', '/api/v1/setup/install', {
        siteTitle,
        siteTagline,
        publicUrl,
        defaultLocale,
        profile,
        adminUsername,
        adminEmail,
        adminDisplayName,
        adminPassword,
      });
      setCsrfToken(res.csrfToken);
      onLangChange(defaultLocale);
      onComplete(res.user, res.settings);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="min-h-screen flex items-center justify-center p-4 bg-slate-50 dark:bg-slate-950">
      <div className="w-full max-w-2xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 rounded-2xl shadow-sm p-6 sm:p-8">
        <div className="flex items-start justify-between gap-4 mb-6">
          <div>
            <span className="inline-flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wider text-orange-600 dark:text-orange-400">
              FerrousCMS v{version} · {dbDriver.toUpperCase()}
            </span>
            <h1 className="text-2xl font-bold mt-1">
              {tr(lang, 'Trình cài đặt lần đầu', 'First-Run Setup Wizard')}
            </h1>
            <p className="text-sm text-slate-600 dark:text-slate-400 mt-1">
              {tr(
                lang,
                'Khởi tạo thông tin website, chọn mô hình module và tạo tài khoản Super Admin (Argon2id).',
                'Initialize site metadata, select your starter site profile, and create the Super Admin account (Argon2id).',
              )}
            </p>
          </div>
          <div className="flex gap-1">
            {(['vi', 'en'] as const).map((code) => (
              <button
                key={code}
                type="button"
                onClick={() => {
                  onLangChange(code);
                  setDefaultLocale(code);
                }}
                className={`px-2.5 py-1 text-xs font-semibold rounded-md border ${
                  lang === code
                    ? 'bg-orange-600 text-white border-orange-600'
                    : 'border-slate-300 dark:border-slate-700 text-slate-600 dark:text-slate-300'
                }`}
              >
                {code.toUpperCase()}
              </button>
            ))}
          </div>
        </div>

        {error && (
          <div className="mb-4 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/50 px-4 py-3 text-sm text-red-700 dark:text-red-300">
            {error}
          </div>
        )}

        <form onSubmit={handleSubmit} className="space-y-6">
          <section className="space-y-3">
            <h2 className="text-sm font-semibold uppercase tracking-wider text-slate-500">
              1. {tr(lang, 'Thông tin Website & Mô hình', 'Site Info & Profile')}
            </h2>
            <div className="grid sm:grid-cols-2 gap-3">
              <label className="block">
                <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                  {tr(lang, 'Tên Website', 'Site Title')}
                </span>
                <input
                  required
                  value={siteTitle}
                  onChange={(e) => setSiteTitle(e.target.value)}
                  className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
                />
              </label>
              <label className="block">
                <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                  {tr(lang, 'URL Công khai', 'Public URL')}
                </span>
                <input
                  required
                  value={publicUrl}
                  onChange={(e) => setPublicUrl(e.target.value)}
                  placeholder="https://example.com"
                  className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm font-mono"
                />
              </label>
            </div>
            <label className="block">
              <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                {tr(lang, 'Khẩu hiệu / Mô tả ngắn (tùy chọn)', 'Tagline / Short Description (optional)')}
              </span>
              <input
                value={siteTagline}
                onChange={(e) => setSiteTagline(e.target.value)}
                placeholder={tr(lang, 'Nền tảng xuất bản & thương mại thuần Rust', 'Pure-Rust publishing & commerce platform')}
                className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
              />
            </label>

            <div>
              <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                {tr(lang, 'Chọn mô hình site khởi đầu (có thể bật thêm module sau)', 'Starter Site Profile (more modules can be toggled later)')}
              </span>
              <div className="grid sm:grid-cols-2 gap-2.5 mt-1.5">
                {PROFILES.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => setProfile(p.id)}
                    className={`text-left p-3 rounded-xl border transition ${
                      profile === p.id
                        ? 'border-orange-600 bg-orange-50/70 dark:bg-orange-950/30 ring-1 ring-orange-600'
                        : 'border-slate-200 dark:border-slate-800 hover:border-slate-400'
                    }`}
                  >
                    <div className="font-semibold text-sm">{tr(lang, p.vi, p.en)}</div>
                    <div className="text-xs text-slate-600 dark:text-slate-400 mt-0.5">
                      {tr(lang, p.descVi, p.descEn)}
                    </div>
                  </button>
                ))}
              </div>
            </div>
          </section>

          <section className="space-y-3 pt-4 border-t border-slate-200 dark:border-slate-800">
            <h2 className="text-sm font-semibold uppercase tracking-wider text-slate-500">
              2. {tr(lang, 'Tài khoản Super Admin', 'Super Admin Account')}
            </h2>
            <div className="grid sm:grid-cols-3 gap-3">
              <label className="block">
                <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                  {tr(lang, 'Tên đăng nhập', 'Username')}
                </span>
                <input
                  required
                  value={adminUsername}
                  onChange={(e) => setAdminUsername(e.target.value)}
                  className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm font-mono"
                />
              </label>
              <label className="block">
                <span className="text-xs font-medium text-slate-700 dark:text-slate-300">Email</span>
                <input
                  required
                  type="email"
                  value={adminEmail}
                  onChange={(e) => setAdminEmail(e.target.value)}
                  placeholder="admin@example.com"
                  className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
                />
              </label>
              <label className="block">
                <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                  {tr(lang, 'Tên hiển thị', 'Display Name')}
                </span>
                <input
                  required
                  value={adminDisplayName}
                  onChange={(e) => setAdminDisplayName(e.target.value)}
                  className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
                />
              </label>
            </div>
            <div className="grid sm:grid-cols-2 gap-3">
              <label className="block">
                <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                  {tr(lang, 'Mật khẩu (tối thiểu 10 ký tự)', 'Password (min 10 chars)')}
                </span>
                <input
                  required
                  minLength={10}
                  type="password"
                  value={adminPassword}
                  onChange={(e) => setAdminPassword(e.target.value)}
                  className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
                />
              </label>
              <label className="block">
                <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                  {tr(lang, 'Xác nhận mật khẩu', 'Confirm Password')}
                </span>
                <input
                  required
                  minLength={10}
                  type="password"
                  value={confirmPassword}
                  onChange={(e) => setConfirmPassword(e.target.value)}
                  className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
                />
              </label>
            </div>
          </section>

          <button
            type="submit"
            disabled={submitting}
            className="w-full py-2.5 px-4 rounded-xl font-semibold text-sm text-white bg-orange-600 hover:bg-orange-700 disabled:opacity-60 transition cursor-pointer"
          >
            {submitting
              ? tr(lang, 'Đang khởi tạo hệ thống…', 'Initializing FerrousCMS…')
              : tr(lang, 'Hoàn tất cài đặt & Đăng nhập', 'Complete Setup & Sign In')}
          </button>
        </form>
      </div>
    </div>
  );
}
