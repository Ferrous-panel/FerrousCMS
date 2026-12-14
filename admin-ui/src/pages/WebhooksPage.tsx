import { FormEvent, useCallback, useEffect, useState } from 'react';
import { BookOpen, ExternalLink, History, Send, Trash2 } from 'lucide-react';
import {
  apiRequest,
  CreatedWebhookResponse,
  PublicWebhook,
  WebhookDeliveryRecord,
} from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
}

const WEBHOOK_EVENTS = [
  'entry.created',
  'entry.updated',
  'entry.published',
  'entry.deleted',
  'media.uploaded',
  'content_type.created',
  'menu.updated',
];

export function WebhooksPage({ lang }: Props) {
  const [hooks, setHooks] = useState<PublicWebhook[]>([]);
  const [name, setName] = useState('');
  const [targetUrl, setTargetUrl] = useState('');
  const [events, setEvents] = useState<string[]>(['entry.published']);
  const [newSecret, setNewSecret] = useState<string | null>(null);
  const [deliveries, setDeliveries] = useState<WebhookDeliveryRecord[]>([]);
  const [inspectId, setInspectId] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const loadHooks = useCallback(async () => {
    try {
      const list = await apiRequest<PublicWebhook[]>('GET', '/api/v1/webhooks');
      setHooks(list);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load webhooks');
    }
  }, []);

  useEffect(() => {
    void loadHooks();
  }, [loadHooks]);

  async function handleCreate(e: FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    setNewSecret(null);
    try {
      const created = await apiRequest<CreatedWebhookResponse>('POST', '/api/v1/webhooks', {
        name,
        targetUrl,
        events,
        isActive: true,
      });
      setNewSecret(created.signingSecret);
      setName('');
      setTargetUrl('');
      setNotice(
        tr(
          lang,
          'Đã tạo Webhook. Hãy sao chép Signing Secret ngay — khóa này chỉ hiển thị một lần.',
          'Webhook created. Copy the Signing Secret now — it is shown only once.',
        ),
      );
      await loadHooks();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Create webhook failed');
    }
  }

  async function toggleActive(h: PublicWebhook) {
    setError('');
    try {
      await apiRequest<PublicWebhook>('PUT', `/api/v1/webhooks/${h.id}`, {
        name: h.name,
        targetUrl: h.targetUrl,
        events: h.events,
        isActive: !h.isActive,
      });
      await loadHooks();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Update failed');
    }
  }

  async function handleTest(id: string) {
    setError('');
    setNotice('');
    try {
      const res = await apiRequest<{ statusCode: number | null; responseSnippet: string }>(
        'POST',
        `/api/v1/webhooks/${id}/test`,
      );
      setNotice(
        `Test delivery result: HTTP ${res.statusCode ?? 'N/A'} — ${res.responseSnippet || 'done'}`,
      );
      await loadDeliveries(id);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Test failed');
    }
  }

  async function loadDeliveries(id: string) {
    setInspectId(id);
    try {
      const list = await apiRequest<WebhookDeliveryRecord[]>(
        'GET',
        `/api/v1/webhooks/${id}/deliveries`,
      );
      setDeliveries(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to load deliveries');
    }
  }

  async function handleDelete(id: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/webhooks/${id}`);
      if (inspectId === id) {
        setInspectId(null);
        setDeliveries([]);
      }
      await loadHooks();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete failed');
    }
  }

  return (
    <div className="max-w-6xl space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">
            {tr(lang, 'Webhooks & REST OpenAPI 3.1', 'Webhooks & REST OpenAPI 3.1')}
          </h1>
          <p className="text-sm text-slate-500">
            {tr(
              lang,
              'Gửi sự kiện ký HMAC-SHA256 kèm tường lửa chống SSRF (chặn localhost, RFC1918, metadata IP).',
              'HMAC-SHA256 signed event webhooks with DNS-pinned SSRF guard (blocks private/loopback/metadata IPs).',
            )}
          </p>
        </div>
        <div className="flex gap-2">
          <a
            href="/api/v1/docs"
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 text-xs font-semibold"
          >
            <BookOpen className="w-4 h-4" />
            OpenAPI Docs
          </a>
          <a
            href="/api/v1/openapi.json"
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg border border-slate-300 dark:border-slate-700 text-xs font-semibold"
          >
            <ExternalLink className="w-3.5 h-3.5" />
            openapi.json
          </a>
        </div>
      </div>

      {error && (
        <div className="p-3 rounded-xl bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-red-700 dark:text-red-300 text-sm">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3 rounded-xl bg-emerald-50 dark:bg-emerald-950/40 border border-emerald-200 dark:border-emerald-900 text-emerald-700 dark:text-emerald-300 text-sm">
          {notice}
        </div>
      )}
      {newSecret && (
        <div className="p-4 rounded-xl bg-amber-50 dark:bg-amber-950/40 border border-amber-300 dark:border-amber-800 space-y-1">
          <div className="text-xs font-semibold text-amber-900 dark:text-amber-200">
            HMAC-SHA256 Signing Secret (X-FerrousCMS-Signature):
          </div>
          <code className="block font-mono text-xs break-all select-all">{newSecret}</code>
        </div>
      )}

      <form
        onSubmit={(e) => void handleCreate(e)}
        className="p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-4"
      >
        <h2 className="font-semibold text-sm">
          {tr(lang, 'Thêm Webhook mới', 'Create New Webhook')}
        </h2>
        <div className="grid sm:grid-cols-2 gap-3">
          <input
            required
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={tr(lang, 'Tên webhook (vd: Rebuild CDN)', 'Webhook name')}
            className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
          />
          <input
            required
            type="url"
            value={targetUrl}
            onChange={(e) => setTargetUrl(e.target.value)}
            placeholder="https://hooks.example.com/ferrous-cms"
            className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
          />
        </div>
        <div className="flex flex-wrap gap-3">
          {WEBHOOK_EVENTS.map((ev) => (
            <label key={ev} className="inline-flex items-center gap-1.5 text-xs font-mono">
              <input
                type="checkbox"
                checked={events.includes(ev)}
                onChange={(e) =>
                  setEvents((prev) =>
                    e.target.checked ? [...prev, ev] : prev.filter((x) => x !== ev),
                  )
                }
              />
              {ev}
            </label>
          ))}
        </div>
        <button
          type="submit"
          className="px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer"
        >
          {tr(lang, 'Tạo Webhook', 'Create Webhook')}
        </button>
      </form>

      <div className="space-y-3">
        {hooks.map((h) => (
          <div
            key={h.id}
            className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-3"
          >
            <div className="space-y-1">
              <div className="font-semibold text-sm flex items-center gap-2">
                <span>{h.name}</span>
                <span
                  className={`text-[11px] px-2 py-0.5 rounded-full ${
                    h.isActive
                      ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300'
                      : 'bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-400'
                  }`}
                >
                  {h.isActive ? 'active' : 'paused'}
                </span>
              </div>
              <div className="text-xs font-mono text-slate-500 break-all">{h.targetUrl}</div>
              <div className="flex flex-wrap gap-1">
                {h.events.map((ev) => (
                  <span
                    key={ev}
                    className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800"
                  >
                    {ev}
                  </span>
                ))}
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={() => void toggleActive(h)}
                className="px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-xs cursor-pointer"
              >
                {h.isActive ? tr(lang, 'Tạm dừng', 'Pause') : tr(lang, 'Bật', 'Enable')}
              </button>
              <button
                type="button"
                onClick={() => void handleTest(h.id)}
                className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-xs cursor-pointer"
              >
                <Send className="w-3.5 h-3.5" />
                Test
              </button>
              <button
                type="button"
                onClick={() => void loadDeliveries(h.id)}
                className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-xs cursor-pointer"
              >
                <History className="w-3.5 h-3.5" />
                {tr(lang, 'Lịch sử gửi', 'Deliveries')}
              </button>
              <button
                type="button"
                onClick={() => void handleDelete(h.id)}
                className="p-1.5 rounded-lg border border-red-200 text-red-600 cursor-pointer"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        ))}
      </div>

      {inspectId && (
        <div className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2">
          <h3 className="font-semibold text-sm">
            {tr(lang, 'Nhật ký gửi gần nhất', 'Recent Deliveries')}
          </h3>
          {deliveries.length === 0 ? (
            <div className="text-xs text-slate-500">
              {tr(lang, 'Chưa có lần gửi nào.', 'No delivery attempts recorded yet.')}
            </div>
          ) : (
            <div className="divide-y divide-slate-100 dark:divide-slate-800 text-xs">
              {deliveries.map((d) => (
                <div key={d.id} className="py-2 flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <span className="font-mono font-semibold">{d.eventName}</span> · attempt #
                    {d.attempt} · HTTP {d.statusCode ?? 'ERR'}
                    <div className="text-slate-500 font-mono truncate max-w-xl">
                      {d.responseSnippet}
                    </div>
                  </div>
                  <div className="text-slate-400">{new Date(d.createdAt).toLocaleString()}</div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
