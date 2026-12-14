import { FormEvent, useCallback, useEffect, useState } from 'react';
import {
  ArrowLeft,
  Eye,
  ExternalLink,
  History,
  Plus,
  RotateCcw,
  Save,
  Search,
  Trash2,
} from 'lucide-react';
import {
  apiRequest,
  ContentBlock,
  ContentType,
  EntriesListResponse,
  EntryRecord,
  EntryRevision,
  EntrySeo,
  EntryStatus,
  hasPermission,
  MediaItem,
  PreviewTokenResponse,
  PublicUser,
  TermRecord,
} from '../api/client';
import { BlockEditor } from '../components/BlockEditor';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  user: PublicUser;
}

const EMPTY_SEO: EntrySeo = {
  metaTitle: '',
  metaDescription: '',
  ogImageUrl: '',
  canonicalUrl: '',
  noIndex: false,
};

function slugify(raw: string): string {
  return raw
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/đ/g, 'd')
    .replace(/Đ/g, 'd')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 80);
}

export function EntriesPage({ lang, user }: Props) {
  const [contentTypes, setContentTypes] = useState<ContentType[]>([]);
  const [entries, setEntries] = useState<EntryRecord[]>([]);
  const [total, setTotal] = useState(0);
  const [mediaLibrary, setMediaLibrary] = useState<MediaItem[]>([]);
  const [allTerms, setAllTerms] = useState<TermRecord[]>([]);

  // Filters
  const [filterType, setFilterType] = useState('');
  const [filterLocale, setFilterLocale] = useState('');
  const [filterStatus, setFilterStatus] = useState('');
  const [searchQ, setSearchQ] = useState('');

  // Editor state
  const [editing, setEditing] = useState<boolean>(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [contentTypeId, setContentTypeId] = useState('');
  const [locale, setLocale] = useState<'vi' | 'en'>('vi');
  const [title, setTitle] = useState('');
  const [slug, setSlug] = useState('');
  const [excerpt, setExcerpt] = useState('');
  const [status, setStatus] = useState<EntryStatus>('draft');
  const [scheduledAt, setScheduledAt] = useState('');
  const [isFeatured, setIsFeatured] = useState(false);
  const [blocks, setBlocks] = useState<ContentBlock[]>([]);
  const [fields, setFields] = useState<Record<string, unknown>>({});
  const [seo, setSeo] = useState<EntrySeo>(EMPTY_SEO);
  const [termIds, setTermIds] = useState<string[]>([]);
  const [changeNote, setChangeNote] = useState('');
  const [revisions, setRevisions] = useState<EntryRevision[]>([]);
  const [showRevisions, setShowRevisions] = useState(false);

  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const canWrite = hasPermission(user, 'content.write');
  const canPublish = hasPermission(user, 'content.publish');

  const loadMetadata = useCallback(async () => {
    try {
      const [cts, terms, media] = await Promise.all([
        apiRequest<ContentType[]>('GET', '/api/v1/content-types'),
        apiRequest<TermRecord[]>('GET', '/api/v1/terms'),
        hasPermission(user, 'media.read')
          ? apiRequest<MediaItem[]>('GET', '/api/v1/media?limit=100')
          : Promise.resolve([]),
      ]);
      setContentTypes(cts);
      setAllTerms(terms);
      setMediaLibrary(media);
      if (cts.length > 0 && !contentTypeId) {
        const first = cts[0];
        if (first) setContentTypeId(first.id);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load content metadata');
    }
  }, [contentTypeId, user]);

  const loadEntries = useCallback(async () => {
    try {
      const params = new URLSearchParams();
      if (filterType) params.set('contentType', filterType);
      if (filterLocale) params.set('locale', filterLocale);
      if (filterStatus) params.set('status', filterStatus);
      if (searchQ.trim()) params.set('q', searchQ.trim());
      params.set('limit', '100');
      const res = await apiRequest<EntriesListResponse>(
        'GET',
        `/api/v1/entries?${params.toString()}`,
      );
      setEntries(res.items);
      setTotal(res.total);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load entries');
    }
  }, [filterType, filterLocale, filterStatus, searchQ]);

  useEffect(() => {
    void loadMetadata();
  }, [loadMetadata]);

  useEffect(() => {
    void loadEntries();
  }, [loadEntries]);

  function openNew() {
    setEditing(true);
    setEditingId(null);
    setContentTypeId(contentTypes[0]?.id ?? '');
    setLocale(lang);
    setTitle('');
    setSlug('');
    setExcerpt('');
    setStatus('draft');
    setScheduledAt('');
    setIsFeatured(false);
    setBlocks([{ id: 'blk_1', kind: 'paragraph', data: { text: '' } }]);
    setFields({});
    setSeo(EMPTY_SEO);
    setTermIds([]);
    setChangeNote('');
    setRevisions([]);
    setShowRevisions(false);
    setError('');
    setNotice('');
  }

  async function openEdit(entry: EntryRecord) {
    setEditing(true);
    setEditingId(entry.id);
    setContentTypeId(entry.contentTypeId);
    setLocale(entry.locale === 'en' ? 'en' : 'vi');
    setTitle(entry.title);
    setSlug(entry.slug);
    setExcerpt(entry.excerpt);
    setStatus(entry.status);
    setScheduledAt(entry.scheduledAt ? entry.scheduledAt.slice(0, 16) : '');
    setIsFeatured(entry.isFeatured);
    setBlocks(entry.blocks);
    setFields(entry.fields ?? {});
    setSeo(entry.seo ?? EMPTY_SEO);
    setTermIds(entry.termIds ?? []);
    setChangeNote('');
    setShowRevisions(false);
    setError('');
    setNotice('');
    try {
      const revs = await apiRequest<EntryRevision[]>(
        'GET',
        `/api/v1/entries/${entry.id}/revisions`,
      );
      setRevisions(revs);
    } catch {
      setRevisions([]);
    }
  }

  async function handleSave(e: FormEvent) {
    e.preventDefault();
    setSaving(true);
    setError('');
    setNotice('');
    try {
      const isoScheduled =
        status === 'scheduled' && scheduledAt
          ? new Date(scheduledAt).toISOString()
          : null;
      const payload = {
        contentTypeId,
        locale,
        slug,
        title,
        excerpt,
        status,
        blocks,
        fields,
        seo,
        isFeatured,
        scheduledAt: isoScheduled,
        termIds,
        relations: [],
        changeNote,
      };
      let saved: EntryRecord;
      if (editingId) {
        saved = await apiRequest<EntryRecord>('PUT', `/api/v1/entries/${editingId}`, payload);
      } else {
        saved = await apiRequest<EntryRecord>('POST', '/api/v1/entries', payload);
      }
      setEditingId(saved.id);
      setChangeNote('');
      setNotice(tr(lang, 'Đã lưu nội dung & ghi nhận phiên bản mới.', 'Saved entry & recorded revision.'));
      const revs = await apiRequest<EntryRevision[]>('GET', `/api/v1/entries/${saved.id}/revisions`);
      setRevisions(revs);
      await loadEntries();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Save failed');
    } finally {
      setSaving(false);
    }
  }

  async function handlePreview() {
    if (!editingId) return;
    setError('');
    try {
      const res = await apiRequest<PreviewTokenResponse>(
        'POST',
        `/api/v1/entries/${editingId}/preview-token`,
        { ttlMinutes: 60 },
      );
      window.open(res.previewUrl, '_blank', 'noopener,noreferrer');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Preview failed');
    }
  }

  async function handleRestoreRevision(revId: string) {
    if (!editingId) return;
    setError('');
    try {
      const restored = await apiRequest<EntryRecord>(
        'POST',
        `/api/v1/entries/${editingId}/revisions/${revId}/restore`,
      );
      await openEdit(restored);
      setNotice(tr(lang, 'Đã khôi phục phiên bản thành công.', 'Revision restored successfully.'));
      await loadEntries();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Restore failed');
    }
  }

  async function handleDelete(id: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/entries/${id}`);
      if (editingId === id) setEditing(false);
      await loadEntries();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete failed');
    }
  }

  const activeCt = contentTypes.find((c) => c.id === contentTypeId);

  if (editing) {
    return (
      <div className="max-w-6xl space-y-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <button
            type="button"
            onClick={() => setEditing(false)}
            className="inline-flex items-center gap-1.5 text-sm text-slate-600 dark:text-slate-300 hover:text-orange-600 cursor-pointer"
          >
            <ArrowLeft className="w-4 h-4" />
            {tr(lang, 'Quay lại danh sách', 'Back to Entries')}
          </button>
          <div className="flex flex-wrap items-center gap-2">
            {editingId && (
              <>
                <button
                  type="button"
                  onClick={() => void handlePreview()}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-xs font-medium cursor-pointer"
                >
                  <Eye className="w-3.5 h-3.5" />
                  {tr(lang, 'Xem trước (Preview)', 'Live Preview')}
                </button>
                <button
                  type="button"
                  onClick={() => setShowRevisions((v) => !v)}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-xs font-medium cursor-pointer"
                >
                  <History className="w-3.5 h-3.5" />
                  {tr(lang, 'Lịch sử', 'Revisions')} ({revisions.length})
                </button>
                {status === 'published' && activeCt && (
                  <a
                    href={`/p/${activeCt.slug}/${slug}?lang=${locale}`}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="inline-flex items-center gap-1 px-3 py-1.5 rounded-lg border border-emerald-300 text-emerald-700 dark:text-emerald-400 text-xs font-medium"
                  >
                    <ExternalLink className="w-3.5 h-3.5" />
                    {tr(lang, 'Mở trang công khai', 'View Live')}
                  </a>
                )}
              </>
            )}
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

        {showRevisions && (
          <div className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2">
            <h3 className="text-sm font-semibold">
              {tr(lang, 'Lịch sử phiên bản', 'Revision History')}
            </h3>
            {revisions.map((rev) => (
              <div
                key={rev.id}
                className="flex items-center justify-between gap-2 text-xs py-2 border-t border-slate-100 dark:border-slate-800"
              >
                <div>
                  <span className="font-mono font-bold text-orange-600">v{rev.versionNum}</span>{' '}
                  <span className="font-medium">{rev.title}</span> —{' '}
                  <span className="text-slate-500">{rev.changeNote}</span>
                  <div className="text-[11px] text-slate-400">
                    {new Date(rev.createdAt).toLocaleString()}
                  </div>
                </div>
                {canWrite && (
                  <button
                    type="button"
                    onClick={() => void handleRestoreRevision(rev.id)}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 cursor-pointer"
                  >
                    <RotateCcw className="w-3 h-3" />
                    {tr(lang, 'Khôi phục', 'Restore')}
                  </button>
                )}
              </div>
            ))}
          </div>
        )}

        <form onSubmit={(e) => void handleSave(e)} className="grid lg:grid-cols-3 gap-6">
          <div className="lg:col-span-2 space-y-4">
            <div className="p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-3">
              <input
                required
                value={title}
                onChange={(e) => {
                  setTitle(e.target.value);
                  if (!editingId) setSlug(slugify(e.target.value));
                }}
                placeholder={tr(lang, 'Tiêu đề bài viết / trang…', 'Entry title…')}
                className="w-full px-3 py-2.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-lg font-bold"
              />
              <div className="grid sm:grid-cols-2 gap-3">
                <div>
                  <label className="block text-xs text-slate-500 mb-1">Slug</label>
                  <input
                    required
                    value={slug}
                    onChange={(e) => setSlug(e.target.value)}
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                  />
                </div>
                <div>
                  <label className="block text-xs text-slate-500 mb-1">
                    {tr(lang, 'Ghi chú phiên bản', 'Revision Note')}
                  </label>
                  <input
                    value={changeNote}
                    onChange={(e) => setChangeNote(e.target.value)}
                    placeholder={tr(lang, 'Mô tả thay đổi…', 'Describe changes…')}
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  />
                </div>
              </div>
              <textarea
                rows={2}
                value={excerpt}
                onChange={(e) => setExcerpt(e.target.value)}
                placeholder={tr(lang, 'Tóm tắt ngắn (excerpt)…', 'Short excerpt…')}
                className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              />
            </div>

            <div className="p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-3">
              <h2 className="text-sm font-semibold">
                {tr(lang, 'Trình soạn thảo theo Block (kéo thả)', 'Drag-and-Drop Block Editor')}
              </h2>
              <BlockEditor
                lang={lang}
                blocks={blocks}
                mediaLibrary={mediaLibrary}
                onChange={setBlocks}
              />
            </div>

            {activeCt && activeCt.schema.length > 0 && (
              <div className="p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-3">
                <h2 className="text-sm font-semibold">
                  {tr(lang, 'Trường dữ liệu tùy chỉnh', 'Custom Schema Fields')} ({activeCt.slug})
                </h2>
                <div className="grid sm:grid-cols-2 gap-3">
                  {activeCt.schema.map((f) => {
                    const label = lang === 'en' ? f.labelEn : f.labelVi;
                    const val = fields[f.key];
                    return (
                      <div key={f.key} className="space-y-1">
                        <label className="block text-xs font-medium">
                          {label} {f.required && <span className="text-red-500">*</span>}
                        </label>
                        {f.fieldType === 'textarea' ? (
                          <textarea
                            rows={2}
                            required={f.required}
                            value={String(val ?? '')}
                            onChange={(e) => setFields({ ...fields, [f.key]: e.target.value })}
                            className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          />
                        ) : f.fieldType === 'number' ? (
                          <input
                            type="number"
                            required={f.required}
                            value={val === undefined ? '' : String(val)}
                            onChange={(e) =>
                              setFields({
                                ...fields,
                                [f.key]: e.target.value === '' ? null : Number(e.target.value),
                              })
                            }
                            className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          />
                        ) : f.fieldType === 'boolean' ? (
                          <input
                            type="checkbox"
                            checked={Boolean(val)}
                            onChange={(e) => setFields({ ...fields, [f.key]: e.target.checked })}
                          />
                        ) : f.fieldType === 'select' ? (
                          <select
                            required={f.required}
                            value={String(val ?? '')}
                            onChange={(e) => setFields({ ...fields, [f.key]: e.target.value })}
                            className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          >
                            <option value="">--</option>
                            {f.options.map((opt) => (
                              <option key={opt} value={opt}>
                                {opt}
                              </option>
                            ))}
                          </select>
                        ) : (
                          <input
                            type={f.fieldType === 'date' ? 'date' : 'text'}
                            required={f.required}
                            value={String(val ?? '')}
                            onChange={(e) => setFields({ ...fields, [f.key]: e.target.value })}
                            className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          />
                        )}
                      </div>
                    );
                  })}
                </div>
              </div>
            )}
          </div>

          <div className="space-y-4">
            <div className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-3">
              <h3 className="text-sm font-semibold">
                {tr(lang, 'Xuất bản & Ngôn ngữ', 'Publishing & Locale')}
              </h3>
              <div>
                <label className="block text-xs text-slate-500 mb-1">Content Type</label>
                <select
                  disabled={Boolean(editingId)}
                  value={contentTypeId}
                  onChange={(e) => setContentTypeId(e.target.value)}
                  className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                >
                  {contentTypes.map((ct) => (
                    <option key={ct.id} value={ct.id}>
                      {ct.name[lang] ?? ct.name.vi ?? ct.slug}
                    </option>
                  ))}
                </select>
              </div>
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="block text-xs text-slate-500 mb-1">Locale</label>
                  <select
                    value={locale}
                    onChange={(e) => setLocale(e.target.value as 'vi' | 'en')}
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  >
                    <option value="vi">Tiếng Việt (vi)</option>
                    <option value="en">English (en)</option>
                  </select>
                </div>
                <div>
                  <label className="block text-xs text-slate-500 mb-1">
                    {tr(lang, 'Trạng thái', 'Status')}
                  </label>
                  <select
                    value={status}
                    onChange={(e) => setStatus(e.target.value as EntryStatus)}
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  >
                    <option value="draft">Draft</option>
                    {canPublish && <option value="scheduled">Scheduled</option>}
                    {canPublish && <option value="published">Published</option>}
                    <option value="archived">Archived</option>
                  </select>
                </div>
              </div>
              {status === 'scheduled' && (
                <div>
                  <label className="block text-xs text-slate-500 mb-1">
                    {tr(lang, 'Lịch xuất bản', 'Scheduled At')}
                  </label>
                  <input
                    required
                    type="datetime-local"
                    value={scheduledAt}
                    onChange={(e) => setScheduledAt(e.target.value)}
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  />
                </div>
              )}
              <label className="inline-flex items-center gap-2 text-xs">
                <input
                  type="checkbox"
                  checked={isFeatured}
                  onChange={(e) => setIsFeatured(e.target.checked)}
                />
                {tr(lang, 'Đánh dấu nổi bật', 'Mark as featured')}
              </label>

              {canWrite && (
                <button
                  type="submit"
                  disabled={saving}
                  className="w-full inline-flex items-center justify-center gap-1.5 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer disabled:opacity-50"
                >
                  <Save className="w-4 h-4" />
                  {saving ? tr(lang, 'Đang lưu…', 'Saving…') : tr(lang, 'Lưu nội dung', 'Save Entry')}
                </button>
              )}
            </div>

            {allTerms.filter((t) => t.locale === locale).length > 0 && (
              <div className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2">
                <h3 className="text-sm font-semibold">
                  {tr(lang, 'Chuyên mục & Thẻ', 'Categories & Tags')}
                </h3>
                <div className="max-h-40 overflow-y-auto space-y-1">
                  {allTerms
                    .filter((t) => t.locale === locale)
                    .map((tm) => (
                      <label key={tm.id} className="flex items-center gap-2 text-xs">
                        <input
                          type="checkbox"
                          checked={termIds.includes(tm.id)}
                          onChange={(e) =>
                            setTermIds((prev) =>
                              e.target.checked ? [...prev, tm.id] : prev.filter((x) => x !== tm.id),
                            )
                          }
                        />
                        <span>{tm.name}</span>
                      </label>
                    ))}
                </div>
              </div>
            )}

            <div className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2.5">
              <h3 className="text-sm font-semibold">SEO & OpenGraph</h3>
              <input
                value={seo.metaTitle}
                onChange={(e) => setSeo({ ...seo, metaTitle: e.target.value })}
                placeholder="Meta Title"
                className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
              />
              <textarea
                rows={2}
                value={seo.metaDescription}
                onChange={(e) => setSeo({ ...seo, metaDescription: e.target.value })}
                placeholder="Meta Description"
                className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
              />
              <input
                value={seo.ogImageUrl}
                onChange={(e) => setSeo({ ...seo, ogImageUrl: e.target.value })}
                placeholder="OG Image URL (/media/...)"
                className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
              />
              <label className="inline-flex items-center gap-2 text-xs">
                <input
                  type="checkbox"
                  checked={seo.noIndex}
                  onChange={(e) => setSeo({ ...seo, noIndex: e.target.checked })}
                />
                noindex, nofollow
              </label>
            </div>
          </div>
        </form>
      </div>
    );
  }

  return (
    <div className="max-w-6xl space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">
            {tr(lang, 'Quản lý Nội dung', 'Content Entries')} ({total})
          </h1>
          <p className="text-sm text-slate-500">
            {tr(
              lang,
              'Soạn thảo theo block, nháp, lên lịch xuất bản tự động, lịch sử phiên bản và xem trước.',
              'Block-based authoring, drafts, scheduled publishing, revision history, and live previews.',
            )}
          </p>
        </div>
        {canWrite && (
          <button
            type="button"
            onClick={openNew}
            className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer"
          >
            <Plus className="w-4 h-4" />
            {tr(lang, 'Tạo nội dung mới', 'New Entry')}
          </button>
        )}
      </div>

      {error && (
        <div className="p-3 rounded-xl bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-red-700 dark:text-red-300 text-sm">
          {error}
        </div>
      )}

      <div className="flex flex-wrap gap-2">
        <div className="relative flex-1 min-w-[200px]">
          <Search className="w-4 h-4 text-slate-400 absolute left-3 top-2.5" />
          <input
            value={searchQ}
            onChange={(e) => setSearchQ(e.target.value)}
            placeholder={tr(lang, 'Tìm kiếm tiêu đề, nội dung…', 'Search title or body…')}
            className="w-full pl-9 pr-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-sm"
          />
        </div>
        <select
          value={filterType}
          onChange={(e) => setFilterType(e.target.value)}
          className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-sm"
        >
          <option value="">{tr(lang, 'Mọi Content Type', 'All Types')}</option>
          {contentTypes.map((ct) => (
            <option key={ct.id} value={ct.slug}>
              {ct.name[lang] ?? ct.slug}
            </option>
          ))}
        </select>
        <select
          value={filterLocale}
          onChange={(e) => setFilterLocale(e.target.value)}
          className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-sm"
        >
          <option value="">{tr(lang, 'Mọi ngôn ngữ', 'All Locales')}</option>
          <option value="vi">VI</option>
          <option value="en">EN</option>
        </select>
        <select
          value={filterStatus}
          onChange={(e) => setFilterStatus(e.target.value)}
          className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-sm"
        >
          <option value="">{tr(lang, 'Mọi trạng thái', 'All Statuses')}</option>
          <option value="draft">Draft</option>
          <option value="scheduled">Scheduled</option>
          <option value="published">Published</option>
          <option value="archived">Archived</option>
        </select>
      </div>

      <div className="rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 overflow-x-auto">
        <table className="w-full text-sm text-left">
          <thead className="text-xs uppercase text-slate-500 border-b border-slate-200 dark:border-slate-800">
            <tr>
              <th className="px-4 py-3">{tr(lang, 'Tiêu đề', 'Title')}</th>
              <th className="px-4 py-3">Type</th>
              <th className="px-4 py-3">Locale</th>
              <th className="px-4 py-3">{tr(lang, 'Trạng thái', 'Status')}</th>
              <th className="px-4 py-3">{tr(lang, 'Cập nhật', 'Updated')}</th>
              <th className="px-4 py-3 text-right">{tr(lang, 'Thao tác', 'Actions')}</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
            {entries.length === 0 ? (
              <tr>
                <td colSpan={6} className="px-4 py-8 text-center text-slate-500">
                  {tr(lang, 'Chưa có nội dung nào.', 'No entries found.')}
                </td>
              </tr>
            ) : (
              entries.map((entry) => (
                <tr key={entry.id} className="hover:bg-slate-50 dark:hover:bg-slate-800/40">
                  <td className="px-4 py-3">
                    <div className="font-semibold">{entry.title}</div>
                    <div className="text-xs font-mono text-slate-500">/{entry.slug}</div>
                  </td>
                  <td className="px-4 py-3 font-mono text-xs">{entry.contentTypeSlug}</td>
                  <td className="px-4 py-3 font-mono text-xs uppercase">{entry.locale}</td>
                  <td className="px-4 py-3">
                    <span
                      className={`inline-block text-xs font-medium px-2 py-0.5 rounded-full ${
                        entry.status === 'published'
                          ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300'
                          : entry.status === 'scheduled'
                            ? 'bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300'
                            : 'bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300'
                      }`}
                    >
                      {entry.status}
                    </span>
                  </td>
                  <td className="px-4 py-3 text-xs text-slate-500">
                    {new Date(entry.updatedAt).toLocaleString()}
                  </td>
                  <td className="px-4 py-3 text-right space-x-2">
                    <button
                      type="button"
                      onClick={() => void openEdit(entry)}
                      className="px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 text-xs font-medium cursor-pointer"
                    >
                      {tr(lang, 'Mở / Sửa', 'Edit')}
                    </button>
                    {canWrite && (
                      <button
                        type="button"
                        onClick={() => void handleDelete(entry.id)}
                        className="p-1.5 rounded-lg border border-red-200 text-red-600 cursor-pointer align-middle"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    )}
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
