import { ChangeEvent, FormEvent, useCallback, useEffect, useState } from 'react';
import { Copy, Trash2, Upload } from 'lucide-react';
import {
  apiRequest,
  apiUpload,
  hasPermission,
  MediaItem,
  PublicUser,
} from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  user: PublicUser;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function MediaPage({ lang, user }: Props) {
  const [items, setItems] = useState<MediaItem[]>([]);
  const [uploading, setUploading] = useState(false);
  const [editing, setEditing] = useState<MediaItem | null>(null);
  const [altVi, setAltVi] = useState('');
  const [altEn, setAltEn] = useState('');
  const [captionVi, setCaptionVi] = useState('');
  const [captionEn, setCaptionEn] = useState('');
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const canUpload = hasPermission(user, 'media.upload');
  const canDelete = hasPermission(user, 'media.delete');

  const loadMedia = useCallback(async () => {
    try {
      const list = await apiRequest<MediaItem[]>('GET', '/api/v1/media?limit=100');
      setItems(list);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load media');
    }
  }, []);

  useEffect(() => {
    void loadMedia();
  }, [loadMedia]);

  async function handleFiles(files: FileList | null) {
    if (!files || files.length === 0) return;
    setUploading(true);
    setError('');
    setNotice('');
    try {
      let uploadedCount = 0;
      for (const file of Array.from(files)) {
        const fd = new FormData();
        fd.append('file', file);
        await apiUpload<MediaItem>('/api/v1/media', fd);
        uploadedCount += 1;
      }
      setNotice(
        tr(
          lang,
          `Đã tải lên ${uploadedCount} ảnh và tạo biến thể WebP/AVIF tự động.`,
          `Uploaded ${uploadedCount} image(s) with automatic WebP/AVIF variants.`,
        ),
      );
      await loadMedia();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Upload failed');
    } finally {
      setUploading(false);
    }
  }

  function onFileInput(e: ChangeEvent<HTMLInputElement>) {
    void handleFiles(e.target.files);
    e.target.value = '';
  }

  function startEdit(item: MediaItem) {
    setEditing(item);
    setAltVi(item.alt.vi ?? '');
    setAltEn(item.alt.en ?? '');
    setCaptionVi(item.caption.vi ?? '');
    setCaptionEn(item.caption.en ?? '');
  }

  async function saveMeta(e: FormEvent) {
    e.preventDefault();
    if (!editing) return;
    setError('');
    try {
      await apiRequest<MediaItem>('PUT', `/api/v1/media/${editing.id}`, {
        alt: { vi: altVi, en: altEn },
        caption: { vi: captionVi, en: captionEn },
      });
      setEditing(null);
      setNotice(tr(lang, 'Đã lưu thông tin ảnh.', 'Media metadata updated.'));
      await loadMedia();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Update failed');
    }
  }

  async function handleDelete(id: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/media/${id}`);
      if (editing?.id === id) setEditing(null);
      await loadMedia();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete failed');
    }
  }

  async function copyUrl(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      setNotice(tr(lang, `Đã sao chép: ${url}`, `Copied: ${url}`));
    } catch {
      setNotice(url);
    }
  }

  return (
    <div className="max-w-6xl space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">
            {tr(lang, 'Thư viện Media', 'Media Library')} ({items.length})
          </h1>
          <p className="text-sm text-slate-500">
            {tr(
              lang,
              'Kiểm tra magic-byte (PNG/JPEG/WebP/GIF, chặn SVG XSS), tự động resize và xuất WebP + AVIF.',
              'Magic-byte verified (PNG/JPEG/WebP/GIF, blocks SVG XSS), auto-resized with WebP + AVIF variants.',
            )}
          </p>
        </div>
        {canUpload && (
          <label className="inline-flex items-center gap-2 px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer">
            <Upload className="w-4 h-4" />
            {uploading
              ? tr(lang, 'Đang xử lý WebP/AVIF…', 'Processing WebP/AVIF…')
              : tr(lang, 'Tải ảnh lên', 'Upload Images')}
            <input
              type="file"
              accept="image/png,image/jpeg,image/webp,image/gif"
              multiple
              disabled={uploading}
              onChange={onFileInput}
              className="hidden"
            />
          </label>
        )}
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

      {editing && (
        <form
          onSubmit={(e) => void saveMeta(e)}
          className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-orange-300 dark:border-orange-800 space-y-3"
        >
          <div className="flex items-center justify-between">
            <h2 className="font-semibold text-sm">
              {tr(lang, 'Chỉnh sửa Alt & Chú thích:', 'Edit Alt & Caption:')} {editing.filename}
            </h2>
            <button
              type="button"
              onClick={() => setEditing(null)}
              className="text-xs text-slate-500 underline cursor-pointer"
            >
              {tr(lang, 'Đóng', 'Close')}
            </button>
          </div>
          <div className="grid sm:grid-cols-2 gap-3">
            <input
              value={altVi}
              onChange={(e) => setAltVi(e.target.value)}
              placeholder="Alt text (VI)"
              className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
            />
            <input
              value={altEn}
              onChange={(e) => setAltEn(e.target.value)}
              placeholder="Alt text (EN)"
              className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
            />
            <input
              value={captionVi}
              onChange={(e) => setCaptionVi(e.target.value)}
              placeholder="Caption (VI)"
              className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
            />
            <input
              value={captionEn}
              onChange={(e) => setCaptionEn(e.target.value)}
              placeholder="Caption (EN)"
              className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
            />
          </div>
          <button
            type="submit"
            className="px-4 py-1.5 rounded-lg bg-orange-600 text-white text-xs font-semibold cursor-pointer"
          >
            {tr(lang, 'Lưu metadata', 'Save Metadata')}
          </button>
        </form>
      )}

      {items.length === 0 ? (
        <div className="p-10 text-center text-sm text-slate-500 rounded-xl border border-dashed border-slate-300 dark:border-slate-700">
          {tr(lang, 'Chưa có tệp media nào.', 'No media uploaded yet.')}
        </div>
      ) : (
        <div className="grid sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">
          {items.map((item) => (
            <div
              key={item.id}
              className="rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 overflow-hidden flex flex-col"
            >
              <div className="aspect-video bg-slate-100 dark:bg-slate-950 overflow-hidden">
                <img
                  src={item.variants.thumbWebp?.url ?? item.variants.webp?.url ?? item.url}
                  alt={item.alt[lang] ?? item.filename}
                  className="w-full h-full object-cover"
                  loading="lazy"
                />
              </div>
              <div className="p-3 space-y-2 flex-1 flex flex-col">
                <div className="font-medium text-xs truncate" title={item.filename}>
                  {item.filename}
                </div>
                <div className="text-[11px] font-mono text-slate-500">
                  {item.width}×{item.height} · {formatBytes(item.sizeBytes)}
                </div>
                <div className="flex flex-wrap gap-1">
                  {item.variants.webp && (
                    <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300">
                      WebP
                    </span>
                  )}
                  {item.variants.avif && (
                    <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-300">
                      AVIF
                    </span>
                  )}
                  {item.variants.thumbWebp && (
                    <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800">
                      320w
                    </span>
                  )}
                  {item.variants.mediumWebp && (
                    <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800">
                      800w
                    </span>
                  )}
                  {item.variants.largeWebp && (
                    <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800">
                      1600w
                    </span>
                  )}
                </div>
                <div className="pt-2 mt-auto flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => void copyUrl(item.variants.webp?.url ?? item.url)}
                    className="inline-flex items-center gap-1 px-2 py-1 rounded border border-slate-300 dark:border-slate-700 text-[11px] cursor-pointer"
                  >
                    <Copy className="w-3 h-3" />
                    URL
                  </button>
                  {canUpload && (
                    <button
                      type="button"
                      onClick={() => startEdit(item)}
                      className="px-2 py-1 rounded border border-slate-300 dark:border-slate-700 text-[11px] cursor-pointer"
                    >
                      Alt
                    </button>
                  )}
                  {canDelete && (
                    <button
                      type="button"
                      onClick={() => void handleDelete(item.id)}
                      className="ml-auto p-1 rounded border border-red-200 text-red-600 cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  )}
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
