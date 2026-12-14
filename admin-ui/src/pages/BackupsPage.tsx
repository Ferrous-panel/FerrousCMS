import { useCallback, useEffect, useState } from 'react';
import { Archive, Download, RotateCcw, Trash2 } from 'lucide-react';
import { apiRequest, BackupManifest, BackupSummary } from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function BackupsPage({ lang }: Props) {
  const [backups, setBackups] = useState<BackupSummary[]>([]);
  const [busy, setBusy] = useState(false);
  const [confirmRestore, setConfirmRestore] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const loadBackups = useCallback(async () => {
    try {
      const list = await apiRequest<BackupSummary[]>('GET', '/api/v1/backups');
      setBackups(list);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load backups');
    }
  }, []);

  useEffect(() => {
    void loadBackups();
  }, [loadBackups]);

  async function handleCreate() {
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const created = await apiRequest<BackupSummary>('POST', '/api/v1/backups');
      setNotice(
        tr(
          lang,
          `Đã tạo bản sao lưu ${created.filename} (${formatBytes(created.sizeBytes)}).`,
          `Created backup ${created.filename} (${formatBytes(created.sizeBytes)}).`,
        ),
      );
      await loadBackups();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Create backup failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleRestore(filename: string) {
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const manifest = await apiRequest<BackupManifest>(
        'POST',
        `/api/v1/backups/${encodeURIComponent(filename)}/restore`,
      );
      setConfirmRestore(null);
      setNotice(
        tr(
          lang,
          `Đã xác minh SHA-256 và khôi phục ${manifest.files.length} tệp từ ${filename}.`,
          `Verified SHA-256 checksums and restored ${manifest.files.length} files from ${filename}.`,
        ),
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Restore failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleDelete(filename: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/backups/${encodeURIComponent(filename)}`);
      await loadBackups();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Delete failed');
    }
  }

  return (
    <div className="max-w-5xl space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">
            {tr(lang, 'Sao lưu & Khôi phục (.tar.zst)', 'Backup & Restore (.tar.zst)')}
          </h1>
          <p className="text-sm text-slate-500">
            {tr(
              lang,
              'Đóng gói bản chụp DB nhất quán + thư mục media + manifest SHA-256 chống giả mạo & zip-slip.',
              'Crash-consistent DB snapshot + media library + SHA-256 verified manifest with anti-zip-slip restore.',
            )}
          </p>
        </div>
        <button
          type="button"
          disabled={busy}
          onClick={() => void handleCreate()}
          className="inline-flex items-center gap-2 px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer disabled:opacity-50"
        >
          <Archive className="w-4 h-4" />
          {busy
            ? tr(lang, 'Đang xử lý…', 'Working…')
            : tr(lang, 'Tạo bản sao lưu ngay', 'Create Backup Now')}
        </button>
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

      <div className="rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 overflow-x-auto">
        <table className="w-full text-sm text-left">
          <thead className="text-xs uppercase text-slate-500 border-b border-slate-200 dark:border-slate-800">
            <tr>
              <th className="px-4 py-3">{tr(lang, 'Tệp sao lưu', 'Archive')}</th>
              <th className="px-4 py-3">{tr(lang, 'Dung lượng', 'Size')}</th>
              <th className="px-4 py-3">SHA-256</th>
              <th className="px-4 py-3">{tr(lang, 'Thời gian', 'Created')}</th>
              <th className="px-4 py-3 text-right">{tr(lang, 'Thao tác', 'Actions')}</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
            {backups.length === 0 ? (
              <tr>
                <td colSpan={5} className="px-4 py-8 text-center text-slate-500">
                  {tr(lang, 'Chưa có bản sao lưu nào.', 'No backup archives yet.')}
                </td>
              </tr>
            ) : (
              backups.map((b) => (
                <tr key={b.filename}>
                  <td className="px-4 py-3 font-mono text-xs font-semibold">{b.filename}</td>
                  <td className="px-4 py-3 text-xs">{formatBytes(b.sizeBytes)}</td>
                  <td className="px-4 py-3 font-mono text-[11px] text-slate-500">
                    {b.sha256.slice(0, 16)}…
                  </td>
                  <td className="px-4 py-3 text-xs text-slate-500">
                    {new Date(b.createdAt).toLocaleString()}
                  </td>
                  <td className="px-4 py-3 text-right space-x-2">
                    <a
                      href={`/api/v1/backups/${encodeURIComponent(b.filename)}/download`}
                      className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 text-xs"
                    >
                      <Download className="w-3.5 h-3.5" />
                      {tr(lang, 'Tải về', 'Download')}
                    </a>
                    {confirmRestore === b.filename ? (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void handleRestore(b.filename)}
                        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-amber-600 text-white text-xs font-semibold cursor-pointer"
                      >
                        {tr(lang, 'Xác nhận khôi phục', 'Confirm Restore')}
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setConfirmRestore(b.filename)}
                        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg border border-amber-300 text-amber-700 dark:text-amber-300 text-xs cursor-pointer"
                      >
                        <RotateCcw className="w-3.5 h-3.5" />
                        {tr(lang, 'Khôi phục', 'Restore')}
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => void handleDelete(b.filename)}
                      className="p-1.5 rounded-lg border border-red-200 text-red-600 cursor-pointer align-middle"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}
