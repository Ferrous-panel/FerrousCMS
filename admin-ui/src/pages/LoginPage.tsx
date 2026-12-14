import React, { useState } from 'react';
import { apiRequest, AuthStateResponse, PublicUser, setCsrfToken } from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  initialRequires2fa: boolean;
  onLangChange: (lang: UiLang) => void;
  onAuthenticated: (user: PublicUser) => void;
}

export function LoginPage({ lang, initialRequires2fa, onLangChange, onAuthenticated }: Props) {
  const [identifier, setIdentifier] = useState('');
  const [password, setPassword] = useState('');
  const [rememberMe, setRememberMe] = useState(true);
  const [needs2fa, setNeeds2fa] = useState(initialRequires2fa);
  const [totpCode, setTotpCode] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  async function submitLogin(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    setBusy(true);
    try {
      const res = await apiRequest<AuthStateResponse>('POST', '/api/v1/auth/login', {
        identifier,
        password,
        rememberMe,
      });
      setCsrfToken(res.csrfToken);
      if (res.requires2fa) {
        setNeeds2fa(true);
      } else if (res.authenticated && res.user) {
        onAuthenticated(res.user);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function submit2fa(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    setBusy(true);
    try {
      const res = await apiRequest<{
        authenticated: boolean;
        csrfToken: string;
        user: PublicUser;
      }>('POST', '/api/v1/auth/2fa/verify', { code: totpCode });
      setCsrfToken(res.csrfToken);
      onAuthenticated(res.user);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="min-h-screen flex items-center justify-center p-4 bg-slate-50 dark:bg-slate-950">
      <div className="w-full max-w-md bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 rounded-2xl shadow-sm p-6 sm:p-8">
        <div className="flex items-center justify-between mb-6">
          <div>
            <div className="text-xs font-semibold uppercase tracking-wider text-orange-600 dark:text-orange-400">
              FerrousCMS Admin
            </div>
            <h1 className="text-xl font-bold mt-0.5">
              {needs2fa
                ? tr(lang, 'Xác thực 2 lớp (2FA)', 'Two-Factor Verification')
                : tr(lang, 'Đăng nhập quản trị', 'Sign in to Admin')}
            </h1>
          </div>
          <div className="flex gap-1">
            {(['vi', 'en'] as const).map((code) => (
              <button
                key={code}
                type="button"
                onClick={() => onLangChange(code)}
                className={`px-2 py-1 text-xs font-semibold rounded border ${
                  lang === code
                    ? 'bg-orange-600 text-white border-orange-600'
                    : 'border-slate-300 dark:border-slate-700 text-slate-500'
                }`}
              >
                {code.toUpperCase()}
              </button>
            ))}
          </div>
        </div>

        {error && (
          <div className="mb-4 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/50 px-3.5 py-2.5 text-sm text-red-700 dark:text-red-300">
            {error}
          </div>
        )}

        {!needs2fa ? (
          <form onSubmit={submitLogin} className="space-y-4">
            <label className="block">
              <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                {tr(lang, 'Tên đăng nhập hoặc Email', 'Username or Email')}
              </span>
              <input
                required
                autoComplete="username"
                value={identifier}
                onChange={(e) => setIdentifier(e.target.value)}
                className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
              />
            </label>
            <label className="block">
              <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                {tr(lang, 'Mật khẩu', 'Password')}
              </span>
              <input
                required
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm"
              />
            </label>
            <label className="flex items-center gap-2 text-xs text-slate-600 dark:text-slate-400">
              <input
                type="checkbox"
                checked={rememberMe}
                onChange={(e) => setRememberMe(e.target.checked)}
              />
              <span>{tr(lang, 'Ghi nhớ phiên đăng nhập (7 ngày)', 'Keep me signed in (7 days)')}</span>
            </label>
            <button
              type="submit"
              disabled={busy}
              className="w-full py-2.5 rounded-xl text-sm font-semibold text-white bg-orange-600 hover:bg-orange-700 disabled:opacity-60 transition cursor-pointer"
            >
              {busy ? tr(lang, 'Đang xác thực…', 'Signing in…') : tr(lang, 'Đăng nhập', 'Sign In')}
            </button>
          </form>
        ) : (
          <form onSubmit={submit2fa} className="space-y-4">
            <p className="text-sm text-slate-600 dark:text-slate-400">
              {tr(
                lang,
                'Nhập mã TOTP 6 chữ số từ ứng dụng xác thực hoặc một mã khôi phục dự phòng.',
                'Enter the 6-digit TOTP code from your authenticator app or a one-time recovery code.',
              )}
            </p>
            <label className="block">
              <span className="text-xs font-medium text-slate-700 dark:text-slate-300">
                {tr(lang, 'Mã xác thực / Mã khôi phục', 'TOTP / Recovery Code')}
              </span>
              <input
                required
                autoFocus
                value={totpCode}
                onChange={(e) => setTotpCode(e.target.value)}
                placeholder="123456"
                className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-sm font-mono tracking-widest"
              />
            </label>
            <button
              type="submit"
              disabled={busy}
              className="w-full py-2.5 rounded-xl text-sm font-semibold text-white bg-orange-600 hover:bg-orange-700 disabled:opacity-60 transition cursor-pointer"
            >
              {busy ? tr(lang, 'Đang kiểm tra…', 'Verifying…') : tr(lang, 'Xác nhận 2FA', 'Verify 2FA')}
            </button>
          </form>
        )}

        <div className="mt-5 pt-4 border-t border-slate-200 dark:border-slate-800 text-center">
          <a href="/" className="text-xs text-slate-500 hover:text-orange-600">
            ← {tr(lang, 'Quay về trang công khai', 'Back to public website')}
          </a>
        </div>
      </div>
    </div>
  );
}
