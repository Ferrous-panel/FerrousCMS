import { useCallback, useEffect, useState } from 'react';
import { Trash2 } from 'lucide-react';
import { apiRequest, ContactLeadRecord } from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
}

export function LeadsPage({ lang }: Props) {
  const [leads, setLeads] = useState<ContactLeadRecord[]>([]);
  const [filter, setFilter] = useState('');
  const [error, setError] = useState('');

  const loadLeads = useCallback(async () => {
    try {
      const qs = filter ? `?status=${encodeURIComponent(filter)}` : '';
      const list = await apiRequest<ContactLeadRecord[]>('GET', `/api/v1/company/leads${qs}`);
      setLeads(list);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load leads');
    }
  }, [filter]);

  useEffect(() => {
    void loadLeads();
  }, [loadLeads]);

  async function setStatus(id: string, status: string) {
    setError('');
    try {
      await apiRequest('PUT', `/api/v1/company/leads/${id}/status`, { status });
      await loadLeads();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Status update failed');
    }
  }

  async function removeLead(id: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/company/leads/${id}`);
      await loadLeads();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Delete failed');
    }
  }

  return (
    <div className="max-w-5xl space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">
            {tr(lang, 'Hộp thư Liên hệ (Company Leads)', 'Contact Leads Inbox')} ({leads.length})
          </h1>
          <p className="text-sm text-slate-500">
            {tr(
              lang,
              'Tin nhắn gửi từ block form liên hệ trên landing page (có chống spam honeypot & rate-limit).',
              'Incoming submissions from landing page contact_form blocks (honeypot & IP rate-limit protected).',
            )}
          </p>
        </div>
        <select
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-sm"
        >
          <option value="">{tr(lang, 'Tất cả trạng thái', 'All Statuses')}</option>
          <option value="new">New</option>
          <option value="read">Read</option>
          <option value="replied">Replied</option>
          <option value="archived">Archived</option>
        </select>
      </div>

      {error && (
        <div className="p-3 rounded-xl bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-red-700 dark:text-red-300 text-sm">
          {error}
        </div>
      )}

      <div className="space-y-3">
        {leads.length === 0 ? (
          <div className="p-8 text-center text-sm text-slate-500 rounded-xl border border-dashed border-slate-300 dark:border-slate-700">
            {tr(lang, 'Chưa có yêu cầu liên hệ nào.', 'No contact submissions yet.')}
          </div>
        ) : (
          leads.map((l) => (
            <div
              key={l.id}
              className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2"
            >
              <div className="flex flex-wrap items-start justify-between gap-2">
                <div>
                  <div className="font-semibold text-sm">
                    {l.name}{' '}
                    <span className="font-mono text-xs text-slate-500">&lt;{l.email}&gt;</span>
                    {l.company ? ` · ${l.company}` : ''}
                    {l.phone ? ` · ${l.phone}` : ''}
                  </div>
                  {l.subject && <div className="text-xs font-medium text-orange-600">{l.subject}</div>}
                </div>
                <div className="flex items-center gap-1.5">
                  <select
                    value={l.status}
                    onChange={(e) => void setStatus(l.id, e.target.value)}
                    className="px-2 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  >
                    <option value="new">new</option>
                    <option value="read">read</option>
                    <option value="replied">replied</option>
                    <option value="archived">archived</option>
                  </select>
                  <button
                    type="button"
                    onClick={() => void removeLead(l.id)}
                    className="p-1.5 rounded border border-red-200 text-red-600 cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
              <p className="text-sm text-slate-700 dark:text-slate-300 whitespace-pre-wrap">
                {l.message}
              </p>
              <div className="text-[11px] font-mono text-slate-400">
                {l.sourcePage} · {l.ipAddr} · {new Date(l.createdAt).toLocaleString()}
              </div>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
