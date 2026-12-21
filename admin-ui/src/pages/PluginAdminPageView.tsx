import { FormEvent, useCallback, useEffect, useRef, useState } from 'react';
import { RefreshCw, ShieldAlert, ShieldCheck } from 'lucide-react';
import {
  AdminUiDocument,
  apiRequest,
  PluginAdminPageResponse,
  PluginSettingField,
} from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  pluginSlug: string;
  pageSlug: string;
}

interface SchemaComponent {
  type?: string;
  title?: string;
  tone?: string;
  text?: string;
  items?: { label?: string; value?: string; subtitle?: string }[];
  columns?: string[];
  rows?: (string | number | boolean | null)[][];
  entries?: Record<string, unknown>;
  action?: string;
  submitLabel?: string;
  fields?: PluginSettingField[];
}

function generateCryptoNonce(): string {
  const bytes = new Uint8Array(24);
  window.crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

function safeEqual(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i += 1) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}

export function PluginAdminPageView({ lang, pluginSlug, pageSlug }: Props) {
  const [data, setData] = useState<PluginAdminPageResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [formValues, setFormValues] = useState<Record<string, unknown>>({});

  // Sandboxed iframe bridge state (`sandbox="allow-scripts"`, NO `allow-same-origin`)
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const nonceRef = useRef<string>(generateCryptoNonce());

  const loadPage = useCallback(async () => {
    setLoading(true);
    setError('');
    try {
      const res = await apiRequest<PluginAdminPageResponse>(
        'GET',
        `/api/v1/plugins/${encodeURIComponent(pluginSlug)}/admin-pages/${encodeURIComponent(pageSlug)}?lang=${encodeURIComponent(lang)}`,
      );
      setData(res);
      if (res.document) {
        const defaults: Record<string, unknown> = {};
        for (const rawComp of res.document.components) {
          const comp = rawComp as SchemaComponent;
          if (comp.type === 'form' && Array.isArray(comp.fields)) {
            for (const f of comp.fields) {
              defaults[f.key] = f.kind === 'boolean' ? f.defaultValue === 'true' : f.defaultValue;
            }
          }
        }
        setFormValues(defaults);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load plugin admin page');
    } finally {
      setLoading(false);
    }
  }, [pluginSlug, pageSlug, lang]);

  useEffect(() => {
    nonceRef.current = generateCryptoNonce();
    void loadPage();
  }, [loadPage]);

  // Nonce-authenticated postMessage proxy strictly scoped to `/api/v1/ext/<pluginSlug>/*`.
  // Cookies and CSRF tokens NEVER leave the trusted Admin shell!
  useEffect(() => {
    if (!data?.iframeUrl) return;
    const expectedPrefix = `/api/v1/ext/${pluginSlug}/`;

    async function onMessage(ev: MessageEvent) {
      const win = iframeRef.current?.contentWindow;
      if (!win || ev.source !== win) return;
      const msg = ev.data as {
        type?: string;
        nonce?: string;
        requestId?: string;
        method?: string;
        path?: string;
        body?: unknown;
      };
      if (!msg || msg.type !== 'fcms:api') return;
      if (typeof msg.nonce !== 'string' || !safeEqual(msg.nonce, nonceRef.current)) return;

      const reqId = typeof msg.requestId === 'string' ? msg.requestId : '';
      const method = (typeof msg.method === 'string' ? msg.method : 'GET').toUpperCase();
      const rawPath = typeof msg.path === 'string' ? msg.path.trim() : '';

      const allowedMethod = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE'].includes(method);
      const safePath =
        rawPath.startsWith(expectedPrefix) &&
        !rawPath.includes('..') &&
        !rawPath.includes('//') &&
        !rawPath.includes('\\');

      if (!allowedMethod || !safePath) {
        win.postMessage(
          {
            type: 'fcms:api_response',
            nonce: nonceRef.current,
            requestId: reqId,
            ok: false,
            error: `Blocked by sandbox bridge: only ${expectedPrefix}* allowed`,
          },
          '*',
        );
        return;
      }

      try {
        const result = await apiRequest<unknown>(
          method as 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE',
          rawPath,
          method === 'GET' ? undefined : msg.body,
        );
        win.postMessage(
          {
            type: 'fcms:api_response',
            nonce: nonceRef.current,
            requestId: reqId,
            ok: true,
            data: result,
          },
          '*',
        );
      } catch (err) {
        win.postMessage(
          {
            type: 'fcms:api_response',
            nonce: nonceRef.current,
            requestId: reqId,
            ok: false,
            error: err instanceof Error ? err.message : String(err),
          },
          '*',
        );
      }
    }

    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, [data?.iframeUrl, pluginSlug]);

  async function handleSchemaFormSubmit(e: FormEvent, action?: string) {
    e.preventDefault();
    setSubmitting(true);
    setError('');
    setNotice('');
    try {
      const res = await apiRequest<PluginAdminPageResponse>(
        'POST',
        `/api/v1/plugins/${encodeURIComponent(pluginSlug)}/admin-pages/${encodeURIComponent(pageSlug)}?lang=${encodeURIComponent(lang)}`,
        {
          action: action ?? 'submit',
          values: formValues,
        },
      );
      setData(res);
      setNotice(
        res.document?.notice ||
          tr(lang, 'Đã gửi thao tác plugin thành công.', 'Plugin action completed.'),
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Action failed');
    } finally {
      setSubmitting(false);
    }
  }

  function renderSchemaDoc(doc: AdminUiDocument) {
    return (
      <div className="space-y-4">
        {doc.notice && (
          <div className="p-3 rounded-lg bg-emerald-50 dark:bg-emerald-950/30 border border-emerald-200 dark:border-emerald-900 text-xs text-emerald-800 dark:text-emerald-300">
            {doc.notice}
          </div>
        )}
        {doc.components.map((rawComp, idx) => {
          const comp = rawComp as SchemaComponent;
          if (comp.type === 'stats' || comp.type === 'metrics') {
            return (
              <div key={idx} className="grid sm:grid-cols-2 lg:grid-cols-4 gap-3">
                {(comp.items ?? []).map((it, i) => (
                  <div
                    key={i}
                    className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800"
                  >
                    <div className="text-xs text-slate-500">{it.label ?? ''}</div>
                    <div className="text-xl font-bold font-mono mt-1">{it.value ?? ''}</div>
                    {it.subtitle && <div className="text-xs text-slate-500 mt-0.5">{it.subtitle}</div>}
                  </div>
                ))}
              </div>
            );
          }
          if (comp.type === 'alert' || comp.type === 'notice') {
            const warn = comp.tone === 'warning' || comp.tone === 'danger';
            return (
              <div
                key={idx}
                className={`p-3.5 rounded-xl border text-xs ${
                  warn
                    ? 'border-amber-300 dark:border-amber-800 bg-amber-50 dark:bg-amber-950/30 text-amber-800 dark:text-amber-300'
                    : 'border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 text-slate-700 dark:text-slate-300'
                }`}
              >
                {comp.title && <div className="font-semibold mb-1">{comp.title}</div>}
                <div>{comp.text ?? ''}</div>
              </div>
            );
          }
          if (comp.type === 'table') {
            return (
              <div
                key={idx}
                className="rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 overflow-hidden"
              >
                {comp.title && (
                  <div className="px-4 py-2.5 border-b border-slate-200 dark:border-slate-800 text-xs font-semibold">
                    {comp.title}
                  </div>
                )}
                <div className="overflow-x-auto">
                  <table className="w-full text-xs">
                    <thead className="bg-slate-50 dark:bg-slate-950 text-left">
                      <tr>
                        {(comp.columns ?? []).map((col, ci) => (
                          <th key={ci} className="px-3 py-2 font-semibold text-slate-600 dark:text-slate-400">
                            {col}
                          </th>
                        ))}
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
                      {(comp.rows ?? []).map((row, ri) => (
                        <tr key={ri}>
                          {row.map((cell, ci) => (
                            <td key={ci} className="px-3 py-2 font-mono">
                              {cell === null || cell === undefined ? '' : String(cell)}
                            </td>
                          ))}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            );
          }
          if (comp.type === 'keyValue' && comp.entries) {
            return (
              <div
                key={idx}
                className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2"
              >
                {comp.title && <div className="text-xs font-semibold">{comp.title}</div>}
                <dl className="grid sm:grid-cols-2 gap-2 text-xs">
                  {Object.entries(comp.entries).map(([k, v]) => (
                    <div key={k} className="p-2 rounded bg-slate-50 dark:bg-slate-950">
                      <dt className="text-slate-500">{k}</dt>
                      <dd className="font-mono font-semibold mt-0.5 break-all">
                        {typeof v === 'object' ? JSON.stringify(v) : String(v ?? '')}
                      </dd>
                    </div>
                  ))}
                </dl>
              </div>
            );
          }
          if (comp.type === 'form' && Array.isArray(comp.fields)) {
            return (
              <form
                key={idx}
                onSubmit={(e) => void handleSchemaFormSubmit(e, comp.action)}
                className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-3"
              >
                {comp.title && <h2 className="text-sm font-semibold">{comp.title}</h2>}
                <div className="grid sm:grid-cols-2 gap-3">
                  {comp.fields.map((f) => {
                    const label = lang === 'en' ? f.labelEn || f.key : f.labelVi || f.key;
                    const val = formValues[f.key];
                    return (
                      <div key={f.key} className="space-y-1">
                        <label className="block text-xs font-medium">
                          {label} {f.required && <span className="text-red-500">*</span>}
                        </label>
                        {f.kind === 'boolean' ? (
                          <input
                            type="checkbox"
                            checked={Boolean(val)}
                            onChange={(e) =>
                              setFormValues((prev) => ({ ...prev, [f.key]: e.target.checked }))
                            }
                          />
                        ) : f.kind === 'select' ? (
                          <select
                            required={f.required}
                            value={String(val ?? '')}
                            onChange={(e) =>
                              setFormValues((prev) => ({ ...prev, [f.key]: e.target.value }))
                            }
                            className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          >
                            {f.options.map((opt) => (
                              <option key={opt} value={opt}>
                                {opt}
                              </option>
                            ))}
                          </select>
                        ) : f.kind === 'textarea' ? (
                          <textarea
                            rows={2}
                            required={f.required}
                            value={String(val ?? '')}
                            onChange={(e) =>
                              setFormValues((prev) => ({ ...prev, [f.key]: e.target.value }))
                            }
                            className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          />
                        ) : (
                          <input
                            type={
                              f.kind === 'number'
                                ? 'number'
                                : f.kind === 'secret'
                                  ? 'password'
                                  : f.kind === 'color'
                                    ? 'color'
                                    : 'text'
                            }
                            required={f.required}
                            value={String(val ?? '')}
                            onChange={(e) =>
                              setFormValues((prev) => ({
                                ...prev,
                                [f.key]: f.kind === 'number' ? Number(e.target.value) : e.target.value,
                              }))
                            }
                            className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          />
                        )}
                      </div>
                    );
                  })}
                </div>
                <button
                  type="submit"
                  disabled={submitting}
                  className="px-4 py-1.5 rounded-lg bg-orange-600 text-white text-xs font-semibold hover:bg-orange-700 cursor-pointer disabled:opacity-60"
                >
                  {comp.submitLabel || tr(lang, 'Thực hiện', 'Submit')}
                </button>
              </form>
            );
          }
          return null;
        })}
      </div>
    );
  }

  if (loading) {
    return (
      <div className="p-6 text-sm text-slate-500">
        {tr(lang, 'Đang tải trang quản trị plugin…', 'Loading plugin admin page…')}
      </div>
    );
  }

  const pageTitle =
    data?.document?.title ||
    (data ? (lang === 'en' ? data.page.titleEn : data.page.titleVi) : pageSlug);

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="text-2xl font-bold">{pageTitle}</h1>
            <span className="px-2 py-0.5 rounded-full text-[11px] font-mono bg-slate-200 dark:bg-slate-800 text-slate-700 dark:text-slate-300">
              {pluginSlug}
            </span>
            {data?.page.uiMode === 'sandbox_iframe' ? (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] font-semibold bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300">
                <ShieldAlert className="w-3 h-3" />
                sandbox=&quot;allow-scripts&quot;
              </span>
            ) : (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] font-semibold bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300">
                <ShieldCheck className="w-3 h-3" />
                Zero-JS Schema UI
              </span>
            )}
          </div>
          {data?.document?.subtitle && (
            <p className="text-sm text-slate-500 mt-0.5">{data.document.subtitle}</p>
          )}
        </div>
        <button
          type="button"
          onClick={() => void loadPage()}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
        >
          <RefreshCw className="w-3.5 h-3.5" />
          {tr(lang, 'Làm mới', 'Refresh')}
        </button>
      </div>

      {error && (
        <div className="p-3 rounded-lg bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-xs text-red-700 dark:text-red-300">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3 rounded-lg bg-emerald-50 dark:bg-emerald-950/30 border border-emerald-200 dark:border-emerald-900 text-xs text-emerald-800 dark:text-emerald-300">
          {notice}
        </div>
      )}

      {data?.document && renderSchemaDoc(data.document)}

      {data?.iframeUrl && (
        <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden">
          <div className="px-3.5 py-2 border-b border-slate-200 dark:border-slate-800 text-[11px] text-slate-500 flex items-center justify-between">
            <span>
              {tr(
                lang,
                `Iframe cô lập (không có allow-same-origin, không truy cập cookie/CSRF). Proxy chỉ cho phép /api/v1/ext/${pluginSlug}/*`,
                `Isolated iframe (no allow-same-origin, no cookie/CSRF access). Bridge proxies strictly /api/v1/ext/${pluginSlug}/*`,
              )}
            </span>
          </div>
          <iframe
            ref={iframeRef}
            title={`${pluginSlug}:${pageSlug}`}
            src={data.iframeUrl}
            sandbox="allow-scripts"
            onLoad={() => {
              iframeRef.current?.contentWindow?.postMessage(
                {
                  type: 'fcms:init',
                  nonce: nonceRef.current,
                  pluginSlug,
                  pageSlug,
                  lang,
                },
                '*',
              );
            }}
            className="w-full min-h-[540px] bg-white"
          />
        </div>
      )}
    </div>
  );
}
