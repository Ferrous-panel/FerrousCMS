import { useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  GripVertical,
  Image as ImageIcon,
  Plus,
  Trash2,
} from 'lucide-react';
import { BlockKind, ContentBlock, MediaItem } from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  blocks: ContentBlock[];
  mediaLibrary: MediaItem[];
  onChange: (next: ContentBlock[]) => void;
}

const BLOCK_CATALOG: { kind: BlockKind; labelVi: string; labelEn: string }[] = [
  { kind: 'heading', labelVi: 'Tiêu đề', labelEn: 'Heading' },
  { kind: 'paragraph', labelVi: 'Đoạn văn', labelEn: 'Paragraph' },
  { kind: 'image', labelVi: 'Hình ảnh', labelEn: 'Image' },
  { kind: 'quote', labelVi: 'Trích dẫn', labelEn: 'Quote' },
  { kind: 'code', labelVi: 'Mã nguồn', labelEn: 'Code' },
  { kind: 'list', labelVi: 'Danh sách', labelEn: 'List' },
  { kind: 'callout', labelVi: 'Hộp ghi chú', labelEn: 'Callout' },
  { kind: 'hero', labelVi: 'Hero Banner', labelEn: 'Hero Banner' },
  { kind: 'cta', labelVi: 'Kêu gọi (CTA)', labelEn: 'Call to Action' },
  { kind: 'html', labelVi: 'HTML an toàn', labelEn: 'Safe HTML' },
];

function createDefaultBlock(kind: BlockKind): ContentBlock {
  const id = `blk_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;
  switch (kind) {
    case 'heading':
      return { id, kind, data: { level: 2, text: '' } };
    case 'paragraph':
      return { id, kind, data: { text: '' } };
    case 'image':
      return { id, kind, data: { mediaId: '', url: '', webpUrl: '', avifUrl: '', alt: '', caption: '' } };
    case 'quote':
      return { id, kind, data: { text: '', author: '' } };
    case 'code':
      return { id, kind, data: { language: 'rust', code: '' } };
    case 'list':
      return { id, kind, data: { ordered: false, items: [''] } };
    case 'callout':
      return { id, kind, data: { title: '', text: '' } };
    case 'hero':
      return { id, kind, data: { headline: '', subheadline: '', ctaLabel: '', ctaUrl: '/' } };
    case 'cta':
      return { id, kind, data: { title: '', description: '', buttonLabel: '', buttonUrl: '/' } };
    case 'html':
      return { id, kind, data: { html: '<p></p>' } };
  }
}

export function BlockEditor({ lang, blocks, mediaLibrary, onChange }: Props) {
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [mediaPickerFor, setMediaPickerFor] = useState<number | null>(null);

  function addBlock(kind: BlockKind) {
    onChange([...blocks, createDefaultBlock(kind)]);
  }

  function updateBlockData(index: number, patch: Record<string, unknown>) {
    onChange(
      blocks.map((b, i) => (i === index ? { ...b, data: { ...b.data, ...patch } } : b)),
    );
  }

  function moveBlock(from: number, to: number) {
    if (to < 0 || to >= blocks.length || from === to) return;
    const next = [...blocks];
    const [item] = next.splice(from, 1);
    if (!item) return;
    next.splice(to, 0, item);
    onChange(next);
  }

  function removeBlock(index: number) {
    onChange(blocks.filter((_, i) => i !== index));
  }

  function applyMedia(index: number, m: MediaItem) {
    updateBlockData(index, {
      mediaId: m.id,
      url: m.url,
      webpUrl: m.variants.mediumWebp?.url ?? m.variants.webp?.url ?? '',
      avifUrl: m.variants.mediumAvif?.url ?? m.variants.avif?.url ?? '',
      alt: m.alt[lang] ?? m.alt.vi ?? m.alt.en ?? m.filename,
      caption: m.caption[lang] ?? m.caption.vi ?? m.caption.en ?? '',
    });
    setMediaPickerFor(null);
  }

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-1.5 p-2.5 rounded-xl bg-slate-100 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700">
        <span className="text-xs font-semibold text-slate-500 mr-1">
          {tr(lang, 'Thêm block:', 'Add block:')}
        </span>
        {BLOCK_CATALOG.map((item) => (
          <button
            key={item.kind}
            type="button"
            onClick={() => addBlock(item.kind)}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-xs font-medium bg-white dark:bg-slate-900 border border-slate-300 dark:border-slate-700 hover:border-orange-500 cursor-pointer"
          >
            <Plus className="w-3 h-3 text-orange-600" />
            {lang === 'en' ? item.labelEn : item.labelVi}
          </button>
        ))}
      </div>

      {blocks.length === 0 && (
        <div className="p-6 text-center text-sm text-slate-500 border border-dashed border-slate-300 dark:border-slate-700 rounded-xl">
          {tr(
            lang,
            'Chưa có block nào. Bấm các nút phía trên để bắt đầu soạn nội dung và kéo thả để sắp xếp.',
            'No blocks yet. Click any block button above to start composing and drag to reorder.',
          )}
        </div>
      )}

      <div className="space-y-3">
        {blocks.map((blk, idx) => (
          <div
            key={blk.id}
            draggable
            onDragStart={() => setDragIndex(idx)}
            onDragOver={(e) => e.preventDefault()}
            onDrop={() => {
              if (dragIndex !== null) moveBlock(dragIndex, idx);
              setDragIndex(null);
            }}
            className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-3.5 space-y-2.5"
          >
            <div className="flex items-center justify-between gap-2 border-b border-slate-100 dark:border-slate-800 pb-2">
              <div className="flex items-center gap-2 text-xs font-mono uppercase tracking-wide text-orange-600">
                <GripVertical className="w-4 h-4 text-slate-400 cursor-grab" />
                <span>
                  #{idx + 1} · {blk.kind}
                </span>
              </div>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => moveBlock(idx, idx - 1)}
                  disabled={idx === 0}
                  aria-label="Move up"
                  className="p-1 rounded border border-slate-200 dark:border-slate-700 disabled:opacity-30 cursor-pointer"
                >
                  <ArrowUp className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => moveBlock(idx, idx + 1)}
                  disabled={idx === blocks.length - 1}
                  aria-label="Move down"
                  className="p-1 rounded border border-slate-200 dark:border-slate-700 disabled:opacity-30 cursor-pointer"
                >
                  <ArrowDown className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => removeBlock(idx)}
                  aria-label="Delete block"
                  className="p-1 rounded border border-slate-200 dark:border-slate-700 text-red-600 cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>

            {blk.kind === 'heading' && (
              <div className="flex gap-2">
                <select
                  value={Number(blk.data.level ?? 2)}
                  onChange={(e) => updateBlockData(idx, { level: Number(e.target.value) })}
                  className="px-2.5 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                >
                  <option value={1}>H1</option>
                  <option value={2}>H2</option>
                  <option value={3}>H3</option>
                  <option value={4}>H4</option>
                </select>
                <input
                  type="text"
                  value={String(blk.data.text ?? '')}
                  onChange={(e) => updateBlockData(idx, { text: e.target.value })}
                  placeholder={tr(lang, 'Nhập tiêu đề…', 'Enter heading…')}
                  className="flex-1 px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-semibold"
                />
              </div>
            )}

            {blk.kind === 'paragraph' && (
              <textarea
                rows={3}
                value={String(blk.data.text ?? '')}
                onChange={(e) => updateBlockData(idx, { text: e.target.value })}
                placeholder={tr(lang, 'Nội dung đoạn văn…', 'Write paragraph text…')}
                className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              />
            )}

            {blk.kind === 'quote' && (
              <div className="space-y-2">
                <textarea
                  rows={2}
                  value={String(blk.data.text ?? '')}
                  onChange={(e) => updateBlockData(idx, { text: e.target.value })}
                  placeholder={tr(lang, 'Nội dung trích dẫn…', 'Quote text…')}
                  className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                />
                <input
                  type="text"
                  value={String(blk.data.author ?? '')}
                  onChange={(e) => updateBlockData(idx, { author: e.target.value })}
                  placeholder={tr(lang, 'Tác giả trích dẫn', 'Quote author')}
                  className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                />
              </div>
            )}

            {blk.kind === 'code' && (
              <div className="space-y-2">
                <input
                  type="text"
                  value={String(blk.data.language ?? 'rust')}
                  onChange={(e) => updateBlockData(idx, { language: e.target.value })}
                  placeholder="rust / typescript / bash"
                  className="w-48 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                />
                <textarea
                  rows={4}
                  value={String(blk.data.code ?? '')}
                  onChange={(e) => updateBlockData(idx, { code: e.target.value })}
                  placeholder="fn main() {}"
                  className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-950 text-slate-100 text-xs font-mono"
                />
              </div>
            )}

            {blk.kind === 'list' && (
              <div className="space-y-2">
                <label className="inline-flex items-center gap-2 text-xs">
                  <input
                    type="checkbox"
                    checked={Boolean(blk.data.ordered)}
                    onChange={(e) => updateBlockData(idx, { ordered: e.target.checked })}
                  />
                  {tr(lang, 'Danh sách đánh số (OL)', 'Ordered list (OL)')}
                </label>
                <textarea
                  rows={3}
                  value={
                    Array.isArray(blk.data.items)
                      ? (blk.data.items as string[]).join('\n')
                      : ''
                  }
                  onChange={(e) =>
                    updateBlockData(idx, { items: e.target.value.split('\n') })
                  }
                  placeholder={tr(lang, 'Mỗi dòng là một mục…', 'One item per line…')}
                  className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                />
              </div>
            )}

            {blk.kind === 'callout' && (
              <div className="space-y-2">
                <input
                  type="text"
                  value={String(blk.data.title ?? '')}
                  onChange={(e) => updateBlockData(idx, { title: e.target.value })}
                  placeholder={tr(lang, 'Tiêu đề ghi chú', 'Callout title')}
                  className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-medium"
                />
                <textarea
                  rows={2}
                  value={String(blk.data.text ?? '')}
                  onChange={(e) => updateBlockData(idx, { text: e.target.value })}
                  placeholder={tr(lang, 'Nội dung ghi chú', 'Callout body')}
                  className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                />
              </div>
            )}

            {blk.kind === 'hero' && (
              <div className="grid sm:grid-cols-2 gap-2">
                <input
                  type="text"
                  value={String(blk.data.headline ?? '')}
                  onChange={(e) => updateBlockData(idx, { headline: e.target.value })}
                  placeholder={tr(lang, 'Headline lớn', 'Hero headline')}
                  className="sm:col-span-2 px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-semibold"
                />
                <textarea
                  rows={2}
                  value={String(blk.data.subheadline ?? '')}
                  onChange={(e) => updateBlockData(idx, { subheadline: e.target.value })}
                  placeholder={tr(lang, 'Mô tả phụ', 'Subheadline')}
                  className="sm:col-span-2 px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                />
                <input
                  type="text"
                  value={String(blk.data.ctaLabel ?? '')}
                  onChange={(e) => updateBlockData(idx, { ctaLabel: e.target.value })}
                  placeholder={tr(lang, 'Nhãn nút CTA', 'CTA button label')}
                  className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                />
                <input
                  type="text"
                  value={String(blk.data.ctaUrl ?? '')}
                  onChange={(e) => updateBlockData(idx, { ctaUrl: e.target.value })}
                  placeholder="/contact"
                  className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
                />
              </div>
            )}

            {blk.kind === 'cta' && (
              <div className="grid sm:grid-cols-2 gap-2">
                <input
                  type="text"
                  value={String(blk.data.title ?? '')}
                  onChange={(e) => updateBlockData(idx, { title: e.target.value })}
                  placeholder={tr(lang, 'Tiêu đề CTA', 'CTA title')}
                  className="sm:col-span-2 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-semibold"
                />
                <input
                  type="text"
                  value={String(blk.data.description ?? '')}
                  onChange={(e) => updateBlockData(idx, { description: e.target.value })}
                  placeholder={tr(lang, 'Mô tả ngắn', 'Short description')}
                  className="sm:col-span-2 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                />
                <input
                  type="text"
                  value={String(blk.data.buttonLabel ?? '')}
                  onChange={(e) => updateBlockData(idx, { buttonLabel: e.target.value })}
                  placeholder={tr(lang, 'Chữ trên nút', 'Button label')}
                  className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                />
                <input
                  type="text"
                  value={String(blk.data.buttonUrl ?? '')}
                  onChange={(e) => updateBlockData(idx, { buttonUrl: e.target.value })}
                  placeholder="/pricing"
                  className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
                />
              </div>
            )}

            {blk.kind === 'image' && (
              <div className="space-y-2">
                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setMediaPickerFor(mediaPickerFor === idx ? null : idx)}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-semibold bg-orange-600 text-white cursor-pointer"
                  >
                    <ImageIcon className="w-3.5 h-3.5" />
                    {tr(lang, 'Chọn từ Thư viện Media', 'Pick from Media Library')}
                  </button>
                  <input
                    type="text"
                    value={String(blk.data.url ?? '')}
                    onChange={(e) => updateBlockData(idx, { url: e.target.value })}
                    placeholder="/media/2026/12/..."
                    className="flex-1 min-w-[200px] px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                  />
                </div>
                {Boolean(blk.data.url) && (
                  <img
                    src={String(blk.data.webpUrl || blk.data.url)}
                    alt={String(blk.data.alt ?? '')}
                    className="max-h-44 rounded-lg border border-slate-200 dark:border-slate-800"
                  />
                )}
                <div className="grid sm:grid-cols-2 gap-2">
                  <input
                    type="text"
                    value={String(blk.data.alt ?? '')}
                    onChange={(e) => updateBlockData(idx, { alt: e.target.value })}
                    placeholder={tr(lang, 'Văn bản thay thế (alt)', 'Alt text')}
                    className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  />
                  <input
                    type="text"
                    value={String(blk.data.caption ?? '')}
                    onChange={(e) => updateBlockData(idx, { caption: e.target.value })}
                    placeholder={tr(lang, 'Chú thích ảnh', 'Caption')}
                    className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  />
                </div>
                {mediaPickerFor === idx && (
                  <div className="p-3 rounded-lg border border-orange-300 dark:border-orange-800 bg-slate-50 dark:bg-slate-950">
                    {mediaLibrary.length === 0 ? (
                      <div className="text-xs text-slate-500">
                        {tr(
                          lang,
                          'Thư viện Media đang trống. Hãy tải ảnh lên ở mục Media trước.',
                          'Media library is empty. Upload an image in the Media page first.',
                        )}
                      </div>
                    ) : (
                      <div className="grid grid-cols-3 sm:grid-cols-5 gap-2 max-h-48 overflow-y-auto">
                        {mediaLibrary.map((m) => (
                          <button
                            key={m.id}
                            type="button"
                            onClick={() => applyMedia(idx, m)}
                            className="group border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden text-left hover:border-orange-500 cursor-pointer"
                          >
                            <img
                              src={m.variants.thumbWebp?.url ?? m.variants.webp?.url ?? m.url}
                              alt={m.filename}
                              className="w-full h-16 object-cover"
                            />
                            <div className="px-1.5 py-1 text-[10px] truncate">{m.filename}</div>
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                )}
              </div>
            )}

            {blk.kind === 'html' && (
              <div className="space-y-1.5">
                <textarea
                  rows={4}
                  value={String(blk.data.html ?? '')}
                  onChange={(e) => updateBlockData(idx, { html: e.target.value })}
                  className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                />
                <div className="text-[11px] text-slate-500">
                  {tr(
                    lang,
                    'HTML sẽ được làm sạch qua ammonia ở server để loại bỏ thẻ script/event XSS.',
                    'HTML is sanitized server-side via ammonia to strip scripts and unsafe attributes.',
                  )}
                </div>
              </div>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}
