import { useEffect, useState } from 'react';
import { apiRequest, AuditLogItem } from '../api/client';
import { fmtDateTime, tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
}

const KNOWN_ACTIONS = [
  '',
  'setup.completed',
  'auth.login',
  'auth.login_failed',
  'auth.logout',
  'auth.password_changed',
  'auth.2fa_enabled',
  'auth.2fa_disabled',
  'auth.2fa_failed',
  'auth.session_revoked',
  'user.created',
  'user.updated',
  'user.password_reset',
  'user.deleted',
  'settings.updated',
];

export function AuditLogPage({ lang }: Props) {
  const [items, setItems] = useState<AuditLogItem[]>([]);
  const [total, setTotal] = useState(0);
  const [actionFilter, setActionFilter] = useState('');
  const [offset, setOffset] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');
  const limit = 25;

  async function load(nextOffset = offset, nextAction = actionFilter) {
    setLoading(true);
    setError('');
    try {
      const qs = new URLSearchParams({
        limit: String(limit),
        offset: String(nextOffset),
      });
      if (nextAction) qs.set('action', nextAction);
      const res = await apiRequest<{
        items: AuditLogItem[];
        total: number;
      }>('GET', `/api/v1/audit-logs?${qs.toString()}`);
      setItems(res.items);
      setTotal(res.total);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void load(offset, actionFilter);
  }, [offset, actionFilter]);

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">{tr(lang, 'Nhật ký kiểm toán (Audit Log)', 'Security Audit Log')}</h1>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            {tr(lang, `Tổng cộng ${total} sự kiện được ghi nhận bất biến.`, `Total ${total} immutable security events recorded.`)}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <select
            value={actionFilter}
            onChange={(e) => {
              setOffset(0);
              setActionFilter(e.target.value);
            }}
            className="rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-3 py-1.5 text-xs font-mono"
          >
            <option value="">{tr(lang, 'Tất cả hành động', 'All actions')}</option>
            {KNOWN_ACTIONS.filter(Boolean).map((a) => (
              <option key={a} value={a}>{a}</option>
            ))}
          </select>
          <button
            type="button"
            onClick={() => void load(offset, actionFilter)}
            className="px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
          >
            ↻
          </button>
        </div>
      </div>

      {error && (
        <div className="p-3.5 rounded-xl border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 text-sm text-red-700 dark:text-red-300">
          {error}
        </div>
      )}

      <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-x-auto">
        <table className="w-full text-left text-xs">
          <thead className="border-b border-slate-200 dark:border-slate-800 uppercase text-slate-500">
            <tr>
              <th className="p-3">{tr(lang, 'Thời gian', 'Time')}</th>
              <th className="p-3">{tr(lang, 'Hành động', 'Action')}</th>
              <th className="p-3">{tr(lang, 'Người thực hiện', 'Actor')}</th>
              <th className="p-3">IP</th>
              <th className="p-3">{tr(lang, 'Chi tiết', 'Details')}</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
            {loading ? (
              <tr><td colSpan={5} className="p-4 text-slate-500">{tr(lang, 'Đang tải…', 'Loading…')}</td></tr>
            ) : items.length === 0 ? (
              <tr><td colSpan={5} className="p-4 text-slate-500">{tr(lang, 'Không có bản ghi phù hợp.', 'No matching audit records.')}</td></tr>
            ) : (
              items.map((ev) => (
                <tr key={ev.id}>
                  <td className="p-3 whitespace-nowrap text-slate-500">{fmtDateTime(ev.createdAt, lang)}</td>
                  <td className="p-3 font-mono font-semibold text-orange-600 dark:text-orange-400">{ev.action}</td>
                  <td className="p-3 font-medium">{ev.actorLabel}</td>
                  <td className="p-3 font-mono text-slate-500">{ev.ipAddr}</td>
                  <td className="p-3 font-mono text-[11px] text-slate-600 dark:text-slate-400 max-w-md truncate">
                    {JSON.stringify(ev.details)}
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </section>

      {total > limit && (
        <div className="flex items-center justify-between text-xs text-slate-500">
          <span>
            {offset + 1}–{Math.min(offset + limit, total)} / {total}
          </span>
          <div className="flex gap-2">
            <button
              type="button"
              disabled={offset === 0}
              onClick={() => setOffset((o) => Math.max(0, o - limit))}
              className="px-3 py-1 rounded border border-slate-300 dark:border-slate-700 disabled:opacity-40 cursor-pointer"
            >
              ← {tr(lang, 'Trước', 'Prev')}
            </button>
            <button
              type="button"
              disabled={offset + limit >= total}
              onClick={() => setOffset((o) => o + limit)}
              className="px-3 py-1 rounded border border-slate-300 dark:border-slate-700 disabled:opacity-40 cursor-pointer"
            >
              {tr(lang, 'Sau', 'Next')} →
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
