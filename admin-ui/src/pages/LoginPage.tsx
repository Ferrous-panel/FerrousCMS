import React, { useState } from 'react';
import { ArrowLeft, ShieldCheck } from 'lucide-react';
import { apiRequest, AuthStateResponse, PublicUser, setCsrfToken } from '../api/client';
import { ThreeSceneCanvas } from '../components/ThreeSceneCanvas';
import { tr, UiLang } from '../i18n';
import { Scene3DPreset } from '../lib/threeEngine';

interface Props {
  lang: UiLang;
  initialRequires2fa: boolean;
  onLangChange: (lang: UiLang) => void;
  onAuthenticated: (user: PublicUser) => void;
}

const LOGIN_PRESETS: { id: Scene3DPreset; label: string }[] = [
  { id: 'metallic_torus', label: 'Knot' },
  { id: 'crystal_icosahedron', label: 'Crystal' },
  { id: 'orbital_rings', label: 'Orbit' },
  { id: 'floating_cubes', label: 'Lattice' },
];

export function LoginPage({ lang, initialRequires2fa, onLangChange, onAuthenticated }: Props) {
  const [identifier, setIdentifier] = useState('');
  const [password, setPassword] = useState('');
  const [rememberMe, setRememberMe] = useState(true);
  const [needs2fa, setNeeds2fa] = useState(initialRequires2fa);
  const [totpCode, setTotpCode] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [preset, setPreset] = useState<Scene3DPreset>('metallic_torus');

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
    <div className="min-h-screen grid lg:grid-cols-[1.15fr_1fr] fc-canvas-bg">
      {/* Left Architectural 3D Stage */}
      <section className="relative hidden lg:flex flex-col justify-between bg-[#101217] text-stone-100 overflow-hidden border-r border-stone-800/80">
        <div className="absolute inset-0">
          <ThreeSceneCanvas
            preset={preset}
            primaryColor="#D94E14"
            accentColor="#F59E0B"
            bgColor="#101217"
            speed={0.55}
            interactive
            height="100%"
          />
        </div>

        <div className="relative z-10 p-10 flex items-center justify-between pointer-events-none">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-orange-600 text-white font-black flex items-center justify-center text-sm tracking-tight">
              FC
            </div>
            <div>
              <div className="text-sm font-bold tracking-tight">FerrousCMS Studio</div>
              <div className="text-[11px] font-mono text-stone-400">
                PURE RUST · THREE.JS · VISUAL BUILDER
              </div>
            </div>
          </div>
          <span className="text-[10px] font-mono uppercase tracking-widest px-2.5 py-1 rounded-full bg-black/50 border border-white/15 text-stone-300">
            WebGL · Drag to Orbit
          </span>
        </div>

        <div className="relative z-10 p-10 bg-gradient-to-t from-[#101217] via-[#101217]/80 to-transparent space-y-5">
          <div className="max-w-lg space-y-2.5 pointer-events-none">
            <p className="text-[11px] font-mono font-semibold uppercase tracking-[0.18em] text-orange-400">
              {tr(lang, 'HỆ QUẢN TRỊ NỘI DUNG THUẦN RUST', 'PURE RUST CONTENT & 3D STUDIO')}
            </p>
            <h2 className="text-3xl font-bold leading-[1.12] text-stone-50">
              {tr(
                lang,
                'Thiết kế kéo thả trực quan. Đồ họa 3D thời gian thực.',
                'Drag-and-drop visual craft. Real-time Three.js 3D.',
              )}
            </h2>
            <p className="text-sm text-stone-400 leading-relaxed">
              {tr(
                lang,
                'Argon2id, phiên HttpOnly SameSite=Strict, sandbox plugin WASM và SSR MiniJinja gói gọn trong một binary duy nhất.',
                'Argon2id authentication, sandboxed WASM plugins, strict CSP, and MiniJinja SSR compiled into a single binary.',
              )}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            {LOGIN_PRESETS.map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => setPreset(p.id)}
                className={`px-2.5 py-1 rounded-lg text-[11px] font-mono transition cursor-pointer ${
                  preset === p.id
                    ? 'bg-orange-600 text-white'
                    : 'bg-white/8 text-stone-300 hover:bg-white/15 border border-white/10'
                }`}
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>
      </section>

      {/* Right Authentication Form */}
      <section className="flex flex-col justify-between p-6 sm:p-10 lg:p-14">
        <div className="flex items-center justify-between">
          <a
            href="/"
            className="inline-flex items-center gap-1.5 text-xs font-medium text-stone-500 hover:text-orange-600 transition"
          >
            <ArrowLeft className="w-3.5 h-3.5" />
            {tr(lang, 'Trang công khai', 'Public Website')}
          </a>
          <div className="inline-flex rounded-lg p-0.5 fc-surface-muted">
            {(['vi', 'en'] as const).map((code) => (
              <button
                key={code}
                type="button"
                onClick={() => onLangChange(code)}
                className={`px-2.5 py-1 text-[11px] font-semibold rounded-md cursor-pointer transition ${
                  lang === code
                    ? 'bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900'
                    : 'text-stone-500'
                }`}
              >
                {code.toUpperCase()}
              </button>
            ))}
          </div>
        </div>

        <div className="w-full max-w-md mx-auto my-8">
          <div className="fc-surface rounded-2xl p-7 sm:p-8 space-y-6 shadow-xs">
            <div className="space-y-1.5">
              <div className="inline-flex items-center gap-1.5 text-[11px] font-mono font-semibold uppercase tracking-widest text-orange-600 dark:text-orange-400">
                <ShieldCheck className="w-3.5 h-3.5" />
                FerrousCMS Admin
              </div>
              <h1 className="text-2xl font-bold">
                {needs2fa
                  ? tr(lang, 'Xác thực 2 lớp (2FA)', 'Two-Factor Verification')
                  : tr(lang, 'Đăng nhập Studio quản trị', 'Sign in to Admin Studio')}
              </h1>
              <p className="text-xs text-stone-500">
                {needs2fa
                  ? tr(
                      lang,
                      'Nhập mã TOTP 6 chữ số hoặc mã khôi phục dự phòng.',
                      'Enter your 6-digit authenticator code or one-time recovery key.',
                    )
                  : tr(
                      lang,
                      'Dùng tài khoản quản trị để quản lý nội dung, cảnh 3D và bố cục kéo thả.',
                      'Access content blocks, 3D WebGL scenes, and the visual drag-and-drop builder.',
                    )}
              </p>
            </div>

            {error && (
              <div className="rounded-xl border border-red-300 dark:border-red-900 bg-red-50 dark:bg-red-950/40 px-3.5 py-2.5 text-xs text-red-700 dark:text-red-300">
                {error}
              </div>
            )}

            {!needs2fa ? (
              <form onSubmit={submitLogin} className="space-y-4">
                <label className="block space-y-1.5">
                  <span className="text-xs font-semibold text-stone-700 dark:text-stone-300">
                    {tr(lang, 'Tên đăng nhập hoặc Email', 'Username or Email')}
                  </span>
                  <input
                    required
                    autoComplete="username"
                    value={identifier}
                    onChange={(e) => setIdentifier(e.target.value)}
                    className="w-full rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent px-3.5 py-2.5 text-sm"
                  />
                </label>
                <label className="block space-y-1.5">
                  <span className="text-xs font-semibold text-stone-700 dark:text-stone-300">
                    {tr(lang, 'Mật khẩu', 'Password')}
                  </span>
                  <input
                    required
                    type="password"
                    autoComplete="current-password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    className="w-full rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent px-3.5 py-2.5 text-sm"
                  />
                </label>
                <label className="flex items-center gap-2 text-xs text-stone-600 dark:text-stone-400 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={rememberMe}
                    onChange={(e) => setRememberMe(e.target.checked)}
                    className="accent-orange-600"
                  />
                  <span>
                    {tr(lang, 'Ghi nhớ phiên đăng nhập (7 ngày)', 'Keep me signed in (7 days)')}
                  </span>
                </label>
                <button
                  type="submit"
                  disabled={busy}
                  className="w-full py-2.5 rounded-xl text-sm font-semibold text-white bg-orange-600 hover:bg-orange-700 disabled:opacity-60 transition cursor-pointer"
                >
                  {busy
                    ? tr(lang, 'Đang xác thực…', 'Signing in…')
                    : tr(lang, 'Đăng nhập vào Studio', 'Sign In to Studio')}
                </button>
              </form>
            ) : (
              <form onSubmit={submit2fa} className="space-y-4">
                <label className="block space-y-1.5">
                  <span className="text-xs font-semibold text-stone-700 dark:text-stone-300">
                    {tr(lang, 'Mã xác thực / Mã khôi phục', 'TOTP / Recovery Code')}
                  </span>
                  <input
                    required
                    autoFocus
                    value={totpCode}
                    onChange={(e) => setTotpCode(e.target.value)}
                    placeholder="123456"
                    className="w-full rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent px-3.5 py-2.5 text-sm font-mono tracking-widest"
                  />
                </label>
                <button
                  type="submit"
                  disabled={busy}
                  className="w-full py-2.5 rounded-xl text-sm font-semibold text-white bg-orange-600 hover:bg-orange-700 disabled:opacity-60 transition cursor-pointer"
                >
                  {busy
                    ? tr(lang, 'Đang kiểm tra…', 'Verifying…')
                    : tr(lang, 'Xác nhận 2FA', 'Verify 2FA')}
                </button>
              </form>
            )}
          </div>
        </div>

        <div className="text-center text-[11px] font-mono text-stone-500">
          FerrousCMS · Rust Axum · Strict CSP · Zero External CDN
        </div>
      </section>
    </div>
  );
}
