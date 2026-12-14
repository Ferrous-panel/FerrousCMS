import React, { useEffect, useState } from 'react';
import { apiRequest, PublicSession, PublicUser, setCsrfToken } from '../api/client';
import { fmtDateTime, tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  user: PublicUser;
  onUserChanged: () => Promise<void>;
}

export function SecurityPage({ lang, user, onUserChanged }: Props) {
  const [sessions, setSessions] = useState<PublicSession[]>([]);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  // Password change
  const [currentPassword, setCurrentPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [pwBusy, setPwBusy] = useState(false);

  // 2FA setup / enable / disable
  const [setupData, setSetupData] = useState<{
    secret: string;
    otpauthUri: string;
    qrSvg: string;
  } | null>(null);
  const [enableCode, setEnableCode] = useState('');
  const [recoveryCodes, setRecoveryCodes] = useState<string[] | null>(null);
  const [disablePw, setDisablePw] = useState('');
  const [disableCode, setDisableCode] = useState('');
  const [mfaBusy, setMfaBusy] = useState(false);

  async function loadSessions() {
    try {
      const list = await apiRequest<PublicSession[]>('GET', '/api/v1/auth/sessions');
      setSessions(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  useEffect(() => {
    void loadSessions();
  }, []);

  async function handleChangePassword(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    setPwBusy(true);
    try {
      const res = await apiRequest<{ ok: boolean; csrfToken?: string }>(
        'POST',
        '/api/v1/auth/change-password',
        { currentPassword, newPassword },
      );
      if (res.csrfToken) setCsrfToken(res.csrfToken);
      setCurrentPassword('');
      setNewPassword('');
      setNotice(tr(lang, 'Đã đổi mật khẩu và thu hồi các phiên khác.', 'Password changed and other sessions revoked.'));
      await loadSessions();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setPwBusy(false);
    }
  }

  async function handleStart2fa() {
    setError('');
    setNotice('');
    setMfaBusy(true);
    try {
      const res = await apiRequest<{ secret: string; otpauthUri: string; qrSvg: string }>(
        'POST',
        '/api/v1/auth/2fa/setup',
      );
      setSetupData(res);
      setRecoveryCodes(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setMfaBusy(false);
    }
  }

  async function handleEnable2fa(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    setMfaBusy(true);
    try {
      const res = await apiRequest<{ enabled: boolean; recoveryCodes: string[] }>(
        'POST',
        '/api/v1/auth/2fa/enable',
        { code: enableCode },
      );
      setSetupData(null);
      setEnableCode('');
      setRecoveryCodes(res.recoveryCodes);
      setNotice(tr(lang, 'Đã bật xác thực 2FA! Hãy lưu lại 8 mã khôi phục bên dưới ngay.', '2FA enabled! Save these 8 one-time recovery codes immediately.'));
      await onUserChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setMfaBusy(false);
    }
  }

  async function handleDisable2fa(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    setMfaBusy(true);
    try {
      await apiRequest('POST', '/api/v1/auth/2fa/disable', {
        currentPassword: disablePw,
        code: disableCode,
      });
      setDisablePw('');
      setDisableCode('');
      setRecoveryCodes(null);
      setNotice(tr(lang, 'Đã tắt xác thực 2FA cho tài khoản.', '2FA disabled for your account.'));
      await onUserChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setMfaBusy(false);
    }
  }

  async function revokeSession(id: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/auth/sessions/${encodeURIComponent(id)}`);
      await loadSessions();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold">{tr(lang, 'Bảo mật tài khoản & 2FA', 'Account Security & 2FA')}</h1>
        <p className="text-sm text-slate-600 dark:text-slate-400">
          {tr(lang, 'Quản lý mật khẩu Argon2id, xác thực 2 lớp TOTP và các phiên đăng nhập đang mở.', 'Manage Argon2id password, TOTP two-factor authentication, and active sessions.')}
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

      <div className="grid lg:grid-cols-2 gap-6">
        <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-4">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-semibold">{tr(lang, 'Xác thực 2 lớp (TOTP 2FA)', 'Two-Factor Authentication (TOTP)')}</h2>
            <span className={`px-2 py-0.5 rounded-full text-xs font-semibold ${user.totpEnabled ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300' : 'bg-slate-200 text-slate-700 dark:bg-slate-800 dark:text-slate-300'}`}>
              {user.totpEnabled ? tr(lang, 'Đang bật', 'Enabled') : tr(lang, 'Chưa bật', 'Disabled')}
            </span>
          </div>

          {recoveryCodes && (
            <div className="p-4 rounded-lg border border-amber-400 bg-amber-50 dark:bg-amber-950/40 space-y-2">
              <div className="text-xs font-bold text-amber-800 dark:text-amber-200">
                {tr(lang, 'Mã khôi phục dự phòng (chỉ hiển thị 1 lần):', 'One-time Recovery Codes (shown once):')}
              </div>
              <div className="grid grid-cols-2 gap-1.5 font-mono text-xs">
                {recoveryCodes.map((c) => (
                  <code key={c} className="px-2 py-1 rounded bg-white dark:bg-slate-900 border border-amber-300 dark:border-amber-800">
                    {c}
                  </code>
                ))}
              </div>
            </div>
          )}

          {!user.totpEnabled ? (
            !setupData ? (
              <div className="space-y-3">
                <p className="text-xs text-slate-600 dark:text-slate-400">
                  {tr(
                    lang,
                    'Bảo vệ tài khoản bằng Google Authenticator, Authy, 1Password hoặc Bitwarden (RFC 6238 TOTP + 8 mã khôi phục).',
                    'Protect your account with Google Authenticator, Authy, 1Password, or Bitwarden (RFC 6238 TOTP + 8 recovery codes).',
                  )}
                </p>
                <button
                  type="button"
                  disabled={mfaBusy}
                  onClick={() => void handleStart2fa()}
                  className="px-4 py-2 text-xs font-semibold rounded-lg bg-orange-600 text-white hover:bg-orange-700 cursor-pointer"
                >
                  {tr(lang, 'Thiết lập TOTP 2FA', 'Set up TOTP 2FA')}
                </button>
              </div>
            ) : (
              <form onSubmit={handleEnable2fa} className="space-y-3">
                <div className="flex flex-col sm:flex-row gap-4 items-center">
                  <img
                    src={`data:image/svg+xml;utf8,${encodeURIComponent(setupData.qrSvg)}`}
                    alt="TOTP QR Code"
                    className="w-44 h-44 rounded-lg border border-slate-200 bg-white p-1"
                  />
                  <div className="space-y-2 text-xs">
                    <p className="text-slate-600 dark:text-slate-400">
                      {tr(lang, 'Quét mã QR bằng ứng dụng Authenticator hoặc nhập khóa bí mật:', 'Scan the QR code with your authenticator app or enter this secret:')}
                    </p>
                    <code className="block p-2 rounded bg-slate-100 dark:bg-slate-950 font-mono break-all select-all">
                      {setupData.secret}
                    </code>
                  </div>
                </div>
                <label className="block">
                  <span className="text-xs font-medium">{tr(lang, 'Nhập mã 6 số để kích hoạt', 'Enter 6-digit code to enable')}</span>
                  <input
                    required
                    value={enableCode}
                    onChange={(e) => setEnableCode(e.target.value)}
                    placeholder="123456"
                    className="mt-1 w-48 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm font-mono tracking-widest"
                  />
                </label>
                <div className="flex gap-2">
                  <button type="submit" disabled={mfaBusy} className="px-4 py-2 text-xs font-semibold rounded-lg bg-orange-600 text-white cursor-pointer">
                    {tr(lang, 'Xác nhận & Bật 2FA', 'Verify & Enable 2FA')}
                  </button>
                  <button type="button" onClick={() => setSetupData(null)} className="px-3 py-2 text-xs rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer">
                    {tr(lang, 'Hủy', 'Cancel')}
                  </button>
                </div>
              </form>
            )
          ) : (
            <form onSubmit={handleDisable2fa} className="space-y-3">
              <p className="text-xs text-slate-600 dark:text-slate-400">
                {tr(lang, 'Để tắt 2FA, vui lòng xác nhận mật khẩu hiện tại và một mã TOTP/khôi phục hợp lệ.', 'To disable 2FA, confirm your current password and a valid TOTP or recovery code.')}
              </p>
              <input required type="password" value={disablePw} onChange={(e) => setDisablePw(e.target.value)} placeholder={tr(lang, 'Mật khẩu hiện tại', 'Current password')} className="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm" />
              <input required value={disableCode} onChange={(e) => setDisableCode(e.target.value)} placeholder={tr(lang, 'Mã TOTP 6 số hoặc mã khôi phục', '6-digit TOTP or recovery code')} className="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm font-mono" />
              <button type="submit" disabled={mfaBusy} className="px-4 py-2 text-xs font-semibold rounded-lg border border-red-400 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 cursor-pointer">
                {tr(lang, 'Tắt 2FA', 'Disable 2FA')}
              </button>
            </form>
          )}
        </section>

        <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-4">
          <h2 className="text-sm font-semibold">{tr(lang, 'Đổi mật khẩu đăng nhập', 'Change Password')}</h2>
          <form onSubmit={handleChangePassword} className="space-y-3">
            <label className="block">
              <span className="text-xs font-medium">{tr(lang, 'Mật khẩu hiện tại', 'Current Password')}</span>
              <input required type="password" value={currentPassword} onChange={(e) => setCurrentPassword(e.target.value)} className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm" />
            </label>
            <label className="block">
              <span className="text-xs font-medium">{tr(lang, 'Mật khẩu mới (tối thiểu 10 ký tự)', 'New Password (min 10 chars)')}</span>
              <input required minLength={10} type="password" value={newPassword} onChange={(e) => setNewPassword(e.target.value)} className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm" />
            </label>
            <button type="submit" disabled={pwBusy} className="px-4 py-2 text-xs font-semibold rounded-lg bg-orange-600 text-white hover:bg-orange-700 cursor-pointer">
              {tr(lang, 'Cập nhật mật khẩu', 'Update Password')}
            </button>
          </form>
        </section>
      </div>

      <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5">
        <h2 className="text-sm font-semibold mb-3">{tr(lang, 'Phiên đăng nhập đang hoạt động', 'Active Sessions')}</h2>
        <div className="divide-y divide-slate-200 dark:divide-slate-800">
          {sessions.map((s) => (
            <div key={s.id} className="py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs">
              <div>
                <span className="font-mono font-semibold">{s.ipAddr}</span>
                {s.isCurrent && (
                  <span className="ml-2 px-1.5 py-0.5 rounded bg-orange-100 text-orange-700 dark:bg-orange-950 dark:text-orange-300 font-semibold">
                    {tr(lang, 'Phiên hiện tại', 'Current')}
                  </span>
                )}
                <div className="text-slate-500 mt-0.5 break-all">{s.userAgent || '—'}</div>
                <div className="text-slate-400 mt-0.5">
                  {tr(lang, 'Tạo lúc', 'Created')}: {fmtDateTime(s.createdAt, lang)} · {tr(lang, 'Hết hạn', 'Expires')}: {fmtDateTime(s.expiresAt, lang)}
                </div>
              </div>
              {!s.isCurrent && (
                <button type="button" onClick={() => void revokeSession(s.id)} className="px-2.5 py-1 rounded border border-red-300 dark:border-red-800 text-red-600 dark:text-red-400 cursor-pointer">
                  {tr(lang, 'Thu hồi', 'Revoke')}
                </button>
              )}
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
