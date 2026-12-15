import { FormEvent, useCallback, useEffect, useState } from 'react';
import { ExternalLink, Plus, Trash2 } from 'lucide-react';
import {
  apiRequest,
  ContentBlock,
  MediaItem,
  PortfolioGalleryItem,
  PortfolioMetric,
  PortfolioProjectRecord,
} from '../api/client';
import { BlockEditor } from '../components/BlockEditor';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
}

export function PortfolioPage({ lang }: Props) {
  const [projects, setProjects] = useState<PortfolioProjectRecord[]>([]);
  const [media, setMedia] = useState<MediaItem[]>([]);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [title, setTitle] = useState('');
  const [slug, setSlug] = useState('');
  const [locale, setLocale] = useState<'vi' | 'en'>(lang);
  const [clientName, setClientName] = useState('');
  const [projectYear, setProjectYear] = useState('2026');
  const [roleSummary, setRoleSummary] = useState('');
  const [summary, setSummary] = useState('');
  const [coverImageUrl, setCoverImageUrl] = useState('');
  const [liveUrl, setLiveUrl] = useState('');
  const [tagsRaw, setTagsRaw] = useState('');
  const [status, setStatus] = useState<'published' | 'draft'>('published');
  const [metrics, setMetrics] = useState<PortfolioMetric[]>([
    { label: 'Lighthouse', value: '99/100' },
  ]);
  const [gallery, setGallery] = useState<PortfolioGalleryItem[]>([]);
  const [blocks, setBlocks] = useState<ContentBlock[]>([]);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const loadAll = useCallback(async () => {
    try {
      const [projs, med] = await Promise.all([
        apiRequest<PortfolioProjectRecord[]>('GET', '/api/v1/portfolio/projects'),
        apiRequest<MediaItem[]>('GET', '/api/v1/media?limit=100').catch(() => []),
      ]);
      setProjects(projs);
      setMedia(med);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load portfolio');
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  function resetForm() {
    setEditingId(null);
    setTitle('');
    setSlug('');
    setLocale(lang);
    setClientName('');
    setProjectYear('2026');
    setRoleSummary('');
    setSummary('');
    setCoverImageUrl('');
    setLiveUrl('');
    setTagsRaw('');
    setStatus('published');
    setMetrics([{ label: 'Impact', value: '+40%' }]);
    setGallery([]);
    setBlocks([]);
  }

  function startEdit(p: PortfolioProjectRecord) {
    setEditingId(p.id);
    setTitle(p.title);
    setSlug(p.slug);
    setLocale(p.locale === 'en' ? 'en' : 'vi');
    setClientName(p.clientName);
    setProjectYear(p.projectYear);
    setRoleSummary(p.roleSummary);
    setSummary(p.summary);
    setCoverImageUrl(p.coverImageUrl);
    setLiveUrl(p.liveUrl);
    setTagsRaw(p.tags.join(', '));
    setStatus(p.status === 'draft' ? 'draft' : 'published');
    setMetrics(p.metrics);
    setGallery(p.gallery);
    setBlocks(p.blocks);
  }

  async function handleSave(e: FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    try {
      const payload = {
        slug,
        locale,
        title,
        clientName,
        projectYear,
        roleSummary,
        summary,
        coverImageUrl,
        gallery,
        tags: tagsRaw
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean),
        metrics,
        blocks,
        liveUrl,
        status,
      };
      if (editingId) {
        await apiRequest('PUT', `/api/v1/portfolio/projects/${editingId}`, payload);
        setNotice(tr(lang, 'Đã cập nhật dự án.', 'Project updated.'));
      } else {
        await apiRequest('POST', '/api/v1/portfolio/projects', payload);
        setNotice(tr(lang, 'Đã tạo dự án mới.', 'Project created.'));
      }
      resetForm();
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Save project failed');
    }
  }

  async function handleDelete(id: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/portfolio/projects/${id}`);
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete failed');
    }
  }

  return (
    <div className="max-w-6xl space-y-6">
      <div>
        <h1 className="text-2xl font-bold">
          {tr(lang, 'Portfolio & Case Studies', 'Portfolio & Case Studies')} ({projects.length})
        </h1>
        <p className="text-sm text-slate-500">
          {tr(
            lang,
            'Quản lý dự án, thư viện ảnh gallery (AVIF/WebP), chỉ số kết quả và nội dung case study hiển thị tại /portfolio.',
            'Manage projects, AVIF/WebP galleries, impact metrics, and case studies published at /portfolio.',
          )}
        </p>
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

      <div className="grid lg:grid-cols-5 gap-6">
        <div className="lg:col-span-2 space-y-3">
          {projects.map((p) => (
            <div
              key={p.id}
              className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-1.5"
            >
              <div className="flex items-start justify-between gap-2">
                <div>
                  <div className="font-semibold text-sm">{p.title}</div>
                  <div className="text-xs font-mono text-slate-500">
                    /portfolio/{p.slug} · {p.locale.toUpperCase()} · {p.status}
                  </div>
                </div>
                <div className="flex gap-1">
                  {p.status === 'published' && (
                    <a
                      href={`/portfolio/${p.slug}?lang=${p.locale}`}
                      target="_blank"
                      rel="noopener noreferrer"
                      className="p-1.5 rounded border border-slate-300 dark:border-slate-700"
                    >
                      <ExternalLink className="w-3.5 h-3.5" />
                    </a>
                  )}
                  <button
                    type="button"
                    onClick={() => startEdit(p)}
                    className="px-2 py-1 rounded border border-slate-300 dark:border-slate-700 text-xs cursor-pointer"
                  >
                    {tr(lang, 'Sửa', 'Edit')}
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleDelete(p.id)}
                    className="p-1.5 rounded border border-red-200 text-red-600 cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
              {p.clientName && (
                <div className="text-xs text-slate-500">
                  {p.clientName} · {p.projectYear}
                </div>
              )}
            </div>
          ))}
        </div>

        <form
          onSubmit={(e) => void handleSave(e)}
          className="lg:col-span-3 p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-4"
        >
          <div className="flex items-center justify-between">
            <h2 className="font-semibold text-sm">
              {editingId ? tr(lang, 'Cập nhật dự án', 'Edit Project') : tr(lang, 'Dự án mới', 'New Project')}
            </h2>
            {editingId && (
              <button
                type="button"
                onClick={resetForm}
                className="text-xs text-slate-500 underline cursor-pointer"
              >
                {tr(lang, 'Hủy sửa', 'Cancel')}
              </button>
            )}
          </div>

          <div className="grid sm:grid-cols-2 gap-3">
            <input
              required
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              placeholder={tr(lang, 'Tên dự án', 'Project title')}
              className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
            />
            <input
              required
              value={slug}
              onChange={(e) => setSlug(e.target.value)}
              placeholder="ferrous-cloud-redesign"
              className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
            />
            <input
              value={clientName}
              onChange={(e) => setClientName(e.target.value)}
              placeholder={tr(lang, 'Khách hàng', 'Client name')}
              className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
            />
            <input
              value={projectYear}
              onChange={(e) => setProjectYear(e.target.value)}
              placeholder="2026"
              className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
            />
            <input
              value={roleSummary}
              onChange={(e) => setRoleSummary(e.target.value)}
              placeholder={tr(lang, 'Vai trò (vd: Rust + UI Design)', 'Role summary')}
              className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
            />
            <input
              value={liveUrl}
              onChange={(e) => setLiveUrl(e.target.value)}
              placeholder="https://project.example.com"
              className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
            />
            <select
              value={locale}
              onChange={(e) => setLocale(e.target.value as 'vi' | 'en')}
              className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
            >
              <option value="vi">VI</option>
              <option value="en">EN</option>
            </select>
            <select
              value={status}
              onChange={(e) => setStatus(e.target.value as 'published' | 'draft')}
              className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
            >
              <option value="published">Published</option>
              <option value="draft">Draft</option>
            </select>
          </div>

          <input
            value={tagsRaw}
            onChange={(e) => setTagsRaw(e.target.value)}
            placeholder="Tags: rust, branding, e-commerce"
            className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
          />
          <input
            value={coverImageUrl}
            onChange={(e) => setCoverImageUrl(e.target.value)}
            placeholder="Cover Image URL (/media/...)"
            className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
          />
          <textarea
            rows={2}
            value={summary}
            onChange={(e) => setSummary(e.target.value)}
            placeholder={tr(lang, 'Tóm tắt case study…', 'Case study summary…')}
            className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
          />

          <div className="space-y-2 border-t border-slate-200 dark:border-slate-800 pt-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold uppercase text-slate-500">
                {tr(lang, 'Chỉ số kết quả (Metrics)', 'Impact Metrics')}
              </span>
              <button
                type="button"
                onClick={() => setMetrics((prev) => [...prev, { label: '', value: '' }])}
                className="inline-flex items-center gap-1 px-2 py-1 rounded bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 text-xs cursor-pointer"
              >
                <Plus className="w-3 h-3" /> Add
              </button>
            </div>
            {metrics.map((m, idx) => (
              <div key={idx} className="grid grid-cols-5 gap-2">
                <input
                  value={m.value}
                  onChange={(e) =>
                    setMetrics((prev) =>
                      prev.map((x, i) => (i === idx ? { ...x, value: e.target.value } : x)),
                    )
                  }
                  placeholder="99/100"
                  className="col-span-2 px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                />
                <input
                  value={m.label}
                  onChange={(e) =>
                    setMetrics((prev) =>
                      prev.map((x, i) => (i === idx ? { ...x, label: e.target.value } : x)),
                    )
                  }
                  placeholder="Lighthouse Score"
                  className="col-span-2 px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                />
                <button
                  type="button"
                  onClick={() => setMetrics((prev) => prev.filter((_, i) => i !== idx))}
                  className="text-xs text-red-600 cursor-pointer"
                >
                  ×
                </button>
              </div>
            ))}
          </div>

          <div className="space-y-2 border-t border-slate-200 dark:border-slate-800 pt-3">
            <span className="text-xs font-semibold uppercase text-slate-500">
              {tr(lang, 'Nội dung Case Study (Block Editor)', 'Case Study Narrative (Blocks)')}
            </span>
            <BlockEditor lang={lang} blocks={blocks} mediaLibrary={media} onChange={setBlocks} />
          </div>

          <button
            type="submit"
            className="px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer"
          >
            {editingId ? tr(lang, 'Lưu dự án', 'Save Project') : tr(lang, 'Xuất bản dự án', 'Create Project')}
          </button>
        </form>
      </div>
    </div>
  );
}
