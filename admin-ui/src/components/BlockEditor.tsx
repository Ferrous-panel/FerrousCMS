import { useEffect, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  Box,
  ChevronDown,
  ChevronRight,
  Copy,
  GripVertical,
  Image as ImageIcon,
  Plus,
  Redo2,
  Trash2,
  Undo2,
} from 'lucide-react';
import {
  apiRequest,
  BlockKind,
  ContentBlock,
  MediaItem,
  PluginBlockCapability,
  PluginCapabilitiesResponse,
} from '../api/client';
import { tr, UiLang } from '../i18n';
import { SCENE_3D_PRESETS, Scene3DPreset } from '../lib/threeEngine';
import { ThreeSceneCanvas } from './ThreeSceneCanvas';

interface Props {
  lang: UiLang;
  blocks: ContentBlock[];
  mediaLibrary: MediaItem[];
  onChange: (next: ContentBlock[]) => void;
}

const BLOCK_CATALOG: { kind: BlockKind; labelVi: string; labelEn: string; highlight?: boolean }[] = [
  { kind: 'scene_3d', labelVi: 'Khung 3D (Three.js)', labelEn: '3D Scene (Three.js)', highlight: true },
  { kind: 'heading', labelVi: 'Tiêu đề', labelEn: 'Heading' },
  { kind: 'paragraph', labelVi: 'Đoạn văn', labelEn: 'Paragraph' },
  { kind: 'image', labelVi: 'Hình ảnh', labelEn: 'Image' },
  { kind: 'quote', labelVi: 'Trích dẫn', labelEn: 'Quote' },
  { kind: 'code', labelVi: 'Mã nguồn', labelEn: 'Code' },
  { kind: 'list', labelVi: 'Danh sách', labelEn: 'List' },
  { kind: 'callout', labelVi: 'Hộp ghi chú', labelEn: 'Callout' },
  { kind: 'hero', labelVi: 'Hero Banner', labelEn: 'Hero Banner' },
  { kind: 'cta', labelVi: 'Kêu gọi (CTA)', labelEn: 'Call to Action' },
  { kind: 'services', labelVi: 'Dịch vụ', labelEn: 'Services' },
  { kind: 'pricing', labelVi: 'Bảng giá', labelEn: 'Pricing' },
  { kind: 'faq', labelVi: 'Hỏi đáp (FAQ)', labelEn: 'FAQ' },
  { kind: 'contact_form', labelVi: 'Form liên hệ', labelEn: 'Contact Form' },
  { kind: 'plugin_block', labelVi: 'Plugin Block (WASM)', labelEn: 'Plugin Block (WASM)' },
  { kind: 'html', labelVi: 'HTML an toàn', labelEn: 'Safe HTML' },
];

function nextBlockId(): string {
  return `blk_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;
}

function createDefaultBlock(kind: BlockKind): ContentBlock {
  const id = nextBlockId();
  switch (kind) {
    case 'scene_3d':
      return {
        id,
        kind,
        data: {
          preset: 'metallic_torus',
          primaryColor: '#D94E14',
          accentColor: '#F59E0B',
          bgColor: '#111318',
          height: 380,
          speed: 0.6,
          wireframe: false,
          interactive: true,
          kicker: 'THREE.JS · INTERACTIVE 3D',
          title: 'Khung hiển thị 3D tương tác',
          subtitle: 'Kéo chuột trực tiếp để xoay khối 3D thời gian thực.',
          ctaLabel: '',
          ctaUrl: '',
        },
      };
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
    case 'services':
      return {
        id,
        kind,
        data: {
          heading: 'Dịch vụ của chúng tôi',
          items: [{ title: 'Tư vấn & Kiến trúc', description: 'Thiết kế hệ thống Rust hiệu năng cao.' }],
        },
      };
    case 'pricing':
      return {
        id,
        kind,
        data: {
          heading: 'Bảng giá dịch vụ',
          tiers: [
            {
              name: 'Starter',
              price: '990.000 ₫/tháng',
              features: ['1 Website VPS', 'SSL tự động', 'Hỗ trợ email'],
              ctaLabel: 'Liên hệ ngay',
              ctaUrl: '#contact',
            },
          ],
        },
      };
    case 'faq':
      return {
        id,
        kind,
        data: {
          heading: 'Câu hỏi thường gặp',
          items: [{ question: 'Thời gian triển khai mất bao lâu?', answer: 'Từ 3 đến 7 ngày làm việc.' }],
        },
      };
    case 'contact_form':
      return {
        id,
        kind,
        data: {
          heading: 'Liên hệ với chúng tôi',
          description: 'Để lại thông tin, đội ngũ sẽ phản hồi trong vòng 24 giờ.',
          submitLabel: 'Gửi liên hệ',
        },
      };
    case 'plugin_block':
      return { id, kind, data: { pluginSlug: '', blockKind: '', note: '', prompt: '' } };
    case 'html':
      return { id, kind, data: { html: '<p></p>' } };
  }
}

export function BlockEditor({ lang, blocks, mediaLibrary, onChange }: Props) {
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [dragPaletteKind, setDragPaletteKind] = useState<BlockKind | null>(null);
  const [overIndex, setOverIndex] = useState<number | null>(null);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [past, setPast] = useState<ContentBlock[][]>([]);
  const [future, setFuture] = useState<ContentBlock[][]>([]);
  const [mediaPickerFor, setMediaPickerFor] = useState<number | null>(null);
  const [pluginBlocks, setPluginBlocks] = useState<PluginBlockCapability[]>([]);

  useEffect(() => {
    let mounted = true;
    apiRequest<PluginCapabilitiesResponse>('GET', '/api/v1/plugins/capabilities')
      .then((res) => {
        if (mounted) setPluginBlocks(res.blocks);
      })
      .catch(() => {
        // non-fatal if plugin endpoint unavailable
      });
    return () => {
      mounted = false;
    };
  }, []);

  function commit(next: ContentBlock[]) {
    setPast((prev) => [...prev.slice(-24), blocks]);
    setFuture([]);
    onChange(next);
  }

  function undo() {
    if (past.length === 0) return;
    const prev = past[past.length - 1];
    if (!prev) return;
    setPast((p) => p.slice(0, -1));
    setFuture((f) => [blocks, ...f.slice(0, 24)]);
    onChange(prev);
  }

  function redo() {
    if (future.length === 0) return;
    const next = future[0];
    if (!next) return;
    setFuture((f) => f.slice(1));
    setPast((p) => [...p.slice(-24), blocks]);
    onChange(next);
  }

  function addBlock(kind: BlockKind, insertAt?: number) {
    const created = createDefaultBlock(kind);
    if (typeof insertAt === 'number') {
      const next = [...blocks];
      next.splice(insertAt, 0, created);
      commit(next);
    } else {
      commit([...blocks, created]);
    }
  }

  function duplicateBlock(index: number) {
    const src = blocks[index];
    if (!src) return;
    const clone: ContentBlock = {
      id: nextBlockId(),
      kind: src.kind,
      data: JSON.parse(JSON.stringify(src.data)) as Record<string, unknown>,
    };
    const next = [...blocks];
    next.splice(index + 1, 0, clone);
    commit(next);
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
    commit(next);
  }

  function removeBlock(index: number) {
    commit(blocks.filter((_, i) => i !== index));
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
      <div className="p-3 rounded-xl fc-surface-muted space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-xs font-semibold text-stone-600 dark:text-stone-300">
            {tr(
              lang,
              'Kéo hoặc bấm để thêm block nội dung (hỗ trợ Three.js 3D):',
              'Drag or click to add content blocks (including Three.js 3D):',
            )}
          </span>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={undo}
              disabled={past.length === 0}
              title={tr(lang, 'Hoàn tác', 'Undo')}
              className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-xs fc-surface disabled:opacity-35 cursor-pointer"
            >
              <Undo2 className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              onClick={redo}
              disabled={future.length === 0}
              title={tr(lang, 'Làm lại', 'Redo')}
              className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-xs fc-surface disabled:opacity-35 cursor-pointer"
            >
              <Redo2 className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {BLOCK_CATALOG.map((item) => (
            <button
              key={item.kind}
              type="button"
              draggable
              onDragStart={(e) => {
                setDragPaletteKind(item.kind);
                setDragIndex(null);
                e.dataTransfer.effectAllowed = 'copy';
              }}
              onDragEnd={() => {
                setDragPaletteKind(null);
                setOverIndex(null);
              }}
              onClick={() => addBlock(item.kind)}
              className={`fc-drag-chip inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-xs font-medium cursor-grab active:cursor-grabbing ${
                item.highlight
                  ? 'bg-orange-600 text-white border border-orange-600 hover:bg-orange-700'
                  : 'fc-surface text-stone-800 dark:text-stone-200'
              }`}
            >
              {item.highlight ? (
                <Box className="w-3.5 h-3.5" />
              ) : (
                <Plus className="w-3 h-3 text-orange-600 dark:text-orange-400" />
              )}
              {lang === 'en' ? item.labelEn : item.labelVi}
            </button>
          ))}
        </div>
      </div>

      {blocks.length === 0 && (
        <div
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => {
            e.preventDefault();
            if (dragPaletteKind) {
              addBlock(dragPaletteKind);
              setDragPaletteKind(null);
            }
          }}
          className={`p-8 text-center text-sm text-stone-500 border-2 border-dashed rounded-xl transition ${
            dragPaletteKind
              ? 'border-orange-500 bg-orange-500/5'
              : 'border-stone-300 dark:border-stone-700'
          }`}
        >
          {tr(
            lang,
            'Kéo một block từ thanh trên thả vào đây hoặc bấm trực tiếp để bắt đầu soạn nội dung.',
            'Drag any block from above and drop here, or click to start composing.',
          )}
        </div>
      )}

      <div className="space-y-3">
        {blocks.map((blk, idx) => {
          const isCollapsed = Boolean(collapsed[blk.id]);
          const isDropTarget = overIndex === idx;
          return (
          <div
            key={blk.id}
            draggable
            onDragStart={() => {
              setDragIndex(idx);
              setDragPaletteKind(null);
            }}
            onDragOver={(e) => {
              e.preventDefault();
              if (overIndex !== idx) setOverIndex(idx);
            }}
            onDragLeave={() => {
              if (overIndex === idx) setOverIndex(null);
            }}
            onDrop={(e) => {
              e.preventDefault();
              if (dragPaletteKind) {
                addBlock(dragPaletteKind, idx);
                setDragPaletteKind(null);
              } else if (dragIndex !== null) {
                moveBlock(dragIndex, idx);
              }
              setDragIndex(null);
              setOverIndex(null);
            }}
            onDragEnd={() => {
              setDragIndex(null);
              setOverIndex(null);
            }}
            className={`rounded-xl fc-surface p-3.5 space-y-2.5 transition ${
              isDropTarget ? 'fc-drop-target' : ''
            }`}
          >
            <div className="flex items-center justify-between gap-2 border-b border-stone-200/70 dark:border-stone-800 pb-2">
              <div className="flex items-center gap-2 text-xs font-mono uppercase tracking-wide text-orange-600 dark:text-orange-400">
                <GripVertical className="w-4 h-4 text-stone-400 cursor-grab" />
                <button
                  type="button"
                  onClick={() =>
                    setCollapsed((prev) => ({ ...prev, [blk.id]: !prev[blk.id] }))
                  }
                  className="text-stone-400 hover:text-stone-700 dark:hover:text-stone-200 cursor-pointer"
                  aria-label="Toggle collapse"
                >
                  {isCollapsed ? (
                    <ChevronRight className="w-3.5 h-3.5" />
                  ) : (
                    <ChevronDown className="w-3.5 h-3.5" />
                  )}
                </button>
                <span>
                  #{idx + 1} · {blk.kind}
                </span>
              </div>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => duplicateBlock(idx)}
                  aria-label="Duplicate block"
                  title={tr(lang, 'Nhân bản block', 'Duplicate block')}
                  className="p-1 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500 cursor-pointer"
                >
                  <Copy className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => moveBlock(idx, idx - 1)}
                  disabled={idx === 0}
                  aria-label="Move up"
                  className="p-1 rounded border border-stone-200 dark:border-stone-700 disabled:opacity-30 cursor-pointer"
                >
                  <ArrowUp className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => moveBlock(idx, idx + 1)}
                  disabled={idx === blocks.length - 1}
                  aria-label="Move down"
                  className="p-1 rounded border border-stone-200 dark:border-stone-700 disabled:opacity-30 cursor-pointer"
                >
                  <ArrowDown className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => removeBlock(idx)}
                  aria-label="Delete block"
                  className="p-1 rounded border border-stone-200 dark:border-stone-700 text-red-600 cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>

            {!isCollapsed && (
              <>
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

            {blk.kind === 'services' && (() => {
              const items = Array.isArray(blk.data.items)
                ? (blk.data.items as { title?: string; description?: string }[])
                : [];
              return (
                <div className="space-y-2">
                  <input
                    type="text"
                    value={String(blk.data.heading ?? '')}
                    onChange={(e) => updateBlockData(idx, { heading: e.target.value })}
                    placeholder={tr(lang, 'Tiêu đề mục dịch vụ', 'Services section heading')}
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-semibold"
                  />
                  {items.map((svc, sIdx) => (
                    <div key={sIdx} className="grid sm:grid-cols-2 gap-2 p-2.5 rounded-lg bg-slate-50 dark:bg-slate-800/50 border border-slate-200 dark:border-slate-700">
                      <input
                        type="text"
                        value={svc.title ?? ''}
                        onChange={(e) => {
                          const next = items.map((it, i) => (i === sIdx ? { ...it, title: e.target.value } : it));
                          updateBlockData(idx, { items: next });
                        }}
                        placeholder={tr(lang, 'Tên dịch vụ', 'Service title')}
                        className="px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-medium"
                      />
                      <div className="flex gap-1.5">
                        <input
                          type="text"
                          value={svc.description ?? ''}
                          onChange={(e) => {
                            const next = items.map((it, i) => (i === sIdx ? { ...it, description: e.target.value } : it));
                            updateBlockData(idx, { items: next });
                          }}
                          placeholder={tr(lang, 'Mô tả dịch vụ', 'Service description')}
                          className="flex-1 px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                        />
                        <button
                          type="button"
                          onClick={() => updateBlockData(idx, { items: items.filter((_, i) => i !== sIdx) })}
                          className="p-1.5 rounded border border-slate-300 dark:border-slate-700 text-red-600 cursor-pointer"
                          aria-label="Remove service"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>
                  ))}
                  <button
                    type="button"
                    onClick={() => updateBlockData(idx, { items: [...items, { title: '', description: '' }] })}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-xs font-medium border border-slate-300 dark:border-slate-700 hover:border-orange-500 cursor-pointer"
                  >
                    <Plus className="w-3 h-3" />
                    {tr(lang, 'Thêm dịch vụ', 'Add service')}
                  </button>
                </div>
              );
            })()}

            {blk.kind === 'pricing' && (() => {
              const tiers = Array.isArray(blk.data.tiers)
                ? (blk.data.tiers as {
                    name?: string;
                    price?: string;
                    features?: string[];
                    ctaLabel?: string;
                    ctaUrl?: string;
                  }[])
                : [];
              return (
                <div className="space-y-2">
                  <input
                    type="text"
                    value={String(blk.data.heading ?? '')}
                    onChange={(e) => updateBlockData(idx, { heading: e.target.value })}
                    placeholder={tr(lang, 'Tiêu đề bảng giá', 'Pricing section heading')}
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-semibold"
                  />
                  {tiers.map((tier, tIdx) => (
                    <div key={tIdx} className="space-y-2 p-2.5 rounded-lg bg-slate-50 dark:bg-slate-800/50 border border-slate-200 dark:border-slate-700">
                      <div className="grid sm:grid-cols-2 gap-2">
                        <input
                          type="text"
                          value={tier.name ?? ''}
                          onChange={(e) => {
                            const next = tiers.map((t, i) => (i === tIdx ? { ...t, name: e.target.value } : t));
                            updateBlockData(idx, { tiers: next });
                          }}
                          placeholder={tr(lang, 'Tên gói (vd: Pro)', 'Tier name (e.g. Pro)')}
                          className="px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-semibold"
                        />
                        <div className="flex gap-1.5">
                          <input
                            type="text"
                            value={tier.price ?? ''}
                            onChange={(e) => {
                              const next = tiers.map((t, i) => (i === tIdx ? { ...t, price: e.target.value } : t));
                              updateBlockData(idx, { tiers: next });
                            }}
                            placeholder={tr(lang, 'Giá hiển thị (vd: 1.990.000 ₫/tháng)', 'Display price')}
                            className="flex-1 px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                          />
                          <button
                            type="button"
                            onClick={() => updateBlockData(idx, { tiers: tiers.filter((_, i) => i !== tIdx) })}
                            className="p-1.5 rounded border border-slate-300 dark:border-slate-700 text-red-600 cursor-pointer"
                            aria-label="Remove tier"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </div>
                      <textarea
                        rows={2}
                        value={Array.isArray(tier.features) ? tier.features.join('\n') : ''}
                        onChange={(e) => {
                          const feats = e.target.value.split('\n');
                          const next = tiers.map((t, i) => (i === tIdx ? { ...t, features: feats } : t));
                          updateBlockData(idx, { tiers: next });
                        }}
                        placeholder={tr(lang, 'Tính năng mỗi dòng một mục…', 'One feature per line…')}
                        className="w-full px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                      />
                      <div className="grid sm:grid-cols-2 gap-2">
                        <input
                          type="text"
                          value={tier.ctaLabel ?? ''}
                          onChange={(e) => {
                            const next = tiers.map((t, i) => (i === tIdx ? { ...t, ctaLabel: e.target.value } : t));
                            updateBlockData(idx, { tiers: next });
                          }}
                          placeholder={tr(lang, 'Nhãn nút đăng ký', 'CTA button label')}
                          className="px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                        />
                        <input
                          type="text"
                          value={tier.ctaUrl ?? ''}
                          onChange={(e) => {
                            const next = tiers.map((t, i) => (i === tIdx ? { ...t, ctaUrl: e.target.value } : t));
                            updateBlockData(idx, { tiers: next });
                          }}
                          placeholder="#contact"
                          className="px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                        />
                      </div>
                    </div>
                  ))}
                  <button
                    type="button"
                    onClick={() =>
                      updateBlockData(idx, {
                        tiers: [
                          ...tiers,
                          { name: '', price: '', features: [''], ctaLabel: '', ctaUrl: '#contact' },
                        ],
                      })
                    }
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-xs font-medium border border-slate-300 dark:border-slate-700 hover:border-orange-500 cursor-pointer"
                  >
                    <Plus className="w-3 h-3" />
                    {tr(lang, 'Thêm gói giá', 'Add pricing tier')}
                  </button>
                </div>
              );
            })()}

            {blk.kind === 'faq' && (() => {
              const items = Array.isArray(blk.data.items)
                ? (blk.data.items as { question?: string; answer?: string }[])
                : [];
              return (
                <div className="space-y-2">
                  <input
                    type="text"
                    value={String(blk.data.heading ?? '')}
                    onChange={(e) => updateBlockData(idx, { heading: e.target.value })}
                    placeholder={tr(lang, 'Tiêu đề mục FAQ', 'FAQ section heading')}
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-semibold"
                  />
                  {items.map((qa, qIdx) => (
                    <div key={qIdx} className="space-y-1.5 p-2.5 rounded-lg bg-slate-50 dark:bg-slate-800/50 border border-slate-200 dark:border-slate-700">
                      <div className="flex gap-1.5">
                        <input
                          type="text"
                          value={qa.question ?? ''}
                          onChange={(e) => {
                            const next = items.map((it, i) => (i === qIdx ? { ...it, question: e.target.value } : it));
                            updateBlockData(idx, { items: next });
                          }}
                          placeholder={tr(lang, 'Câu hỏi…', 'Question…')}
                          className="flex-1 px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-medium"
                        />
                        <button
                          type="button"
                          onClick={() => updateBlockData(idx, { items: items.filter((_, i) => i !== qIdx) })}
                          className="p-1.5 rounded border border-slate-300 dark:border-slate-700 text-red-600 cursor-pointer"
                          aria-label="Remove FAQ item"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                      <textarea
                        rows={2}
                        value={qa.answer ?? ''}
                        onChange={(e) => {
                          const next = items.map((it, i) => (i === qIdx ? { ...it, answer: e.target.value } : it));
                          updateBlockData(idx, { items: next });
                        }}
                        placeholder={tr(lang, 'Câu trả lời…', 'Answer…')}
                        className="w-full px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                      />
                    </div>
                  ))}
                  <button
                    type="button"
                    onClick={() => updateBlockData(idx, { items: [...items, { question: '', answer: '' }] })}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-xs font-medium border border-slate-300 dark:border-slate-700 hover:border-orange-500 cursor-pointer"
                  >
                    <Plus className="w-3 h-3" />
                    {tr(lang, 'Thêm câu hỏi', 'Add FAQ item')}
                  </button>
                </div>
              );
            })()}

            {blk.kind === 'contact_form' && (
              <div className="space-y-2">
                <input
                  type="text"
                  value={String(blk.data.heading ?? '')}
                  onChange={(e) => updateBlockData(idx, { heading: e.target.value })}
                  placeholder={tr(lang, 'Tiêu đề form liên hệ', 'Contact form heading')}
                  className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-semibold"
                />
                <input
                  type="text"
                  value={String(blk.data.description ?? '')}
                  onChange={(e) => updateBlockData(idx, { description: e.target.value })}
                  placeholder={tr(lang, 'Mô tả hướng dẫn', 'Intro description')}
                  className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                />
                <input
                  type="text"
                  value={String(blk.data.submitLabel ?? '')}
                  onChange={(e) => updateBlockData(idx, { submitLabel: e.target.value })}
                  placeholder={tr(lang, 'Chữ trên nút gửi', 'Submit button label')}
                  className="w-60 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                />
                <div className="text-[11px] text-slate-500">
                  {tr(
                    lang,
                    'Form này gửi dữ liệu thật về /api/v1/public/contact (chống spam honeypot + rate-limit) và lưu vào hộp thư Liên hệ (module Company).',
                    'Submits live to /api/v1/public/contact (honeypot + rate-limited) and saves into Contact Leads (requires Company module active).',
                  )}
                </div>
              </div>
            )}

            {blk.kind === 'plugin_block' && (() => {
              const selectedDef = pluginBlocks.find(
                (pb) =>
                  pb.pluginSlug === String(blk.data.pluginSlug ?? '') &&
                  pb.blockKind === String(blk.data.blockKind ?? ''),
              );
              const propsSchema = selectedDef?.propsSchema ?? [];
              return (
                <div className="space-y-2">
                  {pluginBlocks.length > 0 ? (
                    <select
                      value={
                        blk.data.pluginSlug && blk.data.blockKind
                          ? `${String(blk.data.pluginSlug)}:${String(blk.data.blockKind)}`
                          : ''
                      }
                      onChange={(e) => {
                        const [pSlug, bKind] = e.target.value.split(':');
                        const nextDef = pluginBlocks.find(
                          (pb) => pb.pluginSlug === pSlug && pb.blockKind === bKind,
                        );
                        const defaults: Record<string, unknown> = {
                          pluginSlug: pSlug ?? '',
                          blockKind: bKind ?? '',
                        };
                        for (const f of nextDef?.propsSchema ?? []) {
                          if (blk.data[f.key] === undefined) {
                            defaults[f.key] =
                              f.kind === 'boolean' ? f.defaultValue === 'true' : f.defaultValue;
                          }
                        }
                        updateBlockData(idx, defaults);
                      }}
                      className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 text-xs font-mono"
                    >
                      <option value="">
                        {tr(
                          lang,
                          '— Chọn Plugin Block đang hoạt động —',
                          '— Select an active Plugin Block —',
                        )}
                      </option>
                      {pluginBlocks.map((pb) => (
                        <option
                          key={`${pb.pluginSlug}:${pb.blockKind}`}
                          value={`${pb.pluginSlug}:${pb.blockKind}`}
                        >
                          {pb.pluginName} — {lang === 'en' ? pb.labelEn || pb.blockKind : pb.labelVi || pb.blockKind} ({pb.pluginSlug}:{pb.blockKind})
                        </option>
                      ))}
                    </select>
                  ) : (
                    <div className="grid sm:grid-cols-2 gap-2">
                      <input
                        type="text"
                        value={String(blk.data.pluginSlug ?? '')}
                        onChange={(e) => updateBlockData(idx, { pluginSlug: e.target.value })}
                        placeholder="pluginSlug (e.g. ferrous-seo)"
                        className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                      />
                      <input
                        type="text"
                        value={String(blk.data.blockKind ?? '')}
                        onChange={(e) => updateBlockData(idx, { blockKind: e.target.value })}
                        placeholder="blockKind (e.g. seo_summary)"
                        className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                      />
                    </div>
                  )}
                  {propsSchema.length > 0 ? (
                    <div className="grid sm:grid-cols-2 gap-2 p-2.5 rounded-lg bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-800">
                      {propsSchema.map((f) => {
                        const fLabel = lang === 'en' ? f.labelEn || f.key : f.labelVi || f.key;
                        const curVal = blk.data[f.key] ?? f.defaultValue ?? '';
                        return (
                          <div key={f.key} className="space-y-1">
                            <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-400">
                              {fLabel}
                            </label>
                            {f.kind === 'boolean' ? (
                              <input
                                type="checkbox"
                                checked={Boolean(curVal)}
                                onChange={(e) => updateBlockData(idx, { [f.key]: e.target.checked })}
                              />
                            ) : f.kind === 'select' ? (
                              <select
                                value={String(curVal)}
                                onChange={(e) => updateBlockData(idx, { [f.key]: e.target.value })}
                                className="w-full px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs"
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
                                value={String(curVal)}
                                onChange={(e) => updateBlockData(idx, { [f.key]: e.target.value })}
                                className="w-full px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                              />
                            ) : (
                              <input
                                type={f.kind === 'number' ? 'number' : f.kind === 'color' ? 'color' : 'text'}
                                value={String(curVal)}
                                onChange={(e) =>
                                  updateBlockData(idx, {
                                    [f.key]: f.kind === 'number' ? Number(e.target.value) : e.target.value,
                                  })
                                }
                                className="w-full px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                              />
                            )}
                          </div>
                        );
                      })}
                    </div>
                  ) : (
                    <input
                      type="text"
                      value={String(blk.data.note ?? blk.data.prompt ?? '')}
                      onChange={(e) =>
                        updateBlockData(idx, { note: e.target.value, prompt: e.target.value })
                      }
                      placeholder={tr(
                        lang,
                        'Nội dung tham số gửi cho plugin block…',
                        'Optional text payload passed to plugin block…',
                      )}
                      className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                    />
                  )}
                  <div className="text-[11px] text-slate-500">
                    {tr(
                      lang,
                      'Block này được thực thi trong Wasmtime sandbox khi render SSR và làm sạch HTML qua ammonia.',
                      'Rendered inside the Wasmtime sandbox during SSR and sanitized with ammonia.',
                    )}
                  </div>
                </div>
              );
            })()}

            {blk.kind === 'scene_3d' && (() => {
              const preset = (String(blk.data.preset ?? 'metallic_torus') as Scene3DPreset);
              const primaryColor = String(blk.data.primaryColor ?? '#D94E14');
              const accentColor = String(blk.data.accentColor ?? '#F59E0B');
              const bgColor = String(blk.data.bgColor ?? '#111318');
              const height = Number(blk.data.height ?? 380);
              const speed = Number(blk.data.speed ?? 0.6);
              const wireframe = Boolean(blk.data.wireframe);
              const interactive = blk.data.interactive !== false;
              return (
                <div className="space-y-3">
                  <div className="relative rounded-xl overflow-hidden border border-stone-200 dark:border-stone-800">
                    <ThreeSceneCanvas
                      preset={preset}
                      primaryColor={primaryColor}
                      accentColor={accentColor}
                      bgColor={bgColor}
                      speed={speed}
                      wireframe={wireframe}
                      interactive={interactive}
                      height={220}
                    />
                    <div className="absolute bottom-2.5 left-3 right-3 pointer-events-none flex items-end justify-between gap-2">
                      <div className="bg-black/55 backdrop-blur-xs text-stone-100 px-3 py-1.5 rounded-lg max-w-md">
                        {String(blk.data.kicker ?? '') && (
                          <div className="text-[10px] font-mono uppercase tracking-widest text-orange-400">
                            {String(blk.data.kicker)}
                          </div>
                        )}
                        <div className="text-xs font-semibold truncate">
                          {String(blk.data.title ?? '') || tr(lang, 'Xem trước Three.js 3D', 'Three.js 3D Preview')}
                        </div>
                      </div>
                      <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded-full bg-black/60 text-stone-200 border border-white/15">
                        WebGL Live
                      </span>
                    </div>
                  </div>
                  <div className="grid sm:grid-cols-2 lg:grid-cols-4 gap-2.5 text-xs">
                    <label className="block space-y-1 sm:col-span-2">
                      <span className="text-stone-500 font-medium">{tr(lang, 'Mẫu cảnh 3D (Preset)', '3D Scene Preset')}</span>
                      <select
                        value={preset}
                        onChange={(e) => updateBlockData(idx, { preset: e.target.value })}
                        className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900 text-xs"
                      >
                        {SCENE_3D_PRESETS.map((p) => (
                          <option key={p.id} value={p.id}>
                            {lang === 'en' ? p.labelEn : p.labelVi}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="block space-y-1">
                      <span className="text-stone-500 font-medium">{tr(lang, 'Chiều cao (px)', 'Height (px)')}</span>
                      <input
                        type="number"
                        min={180}
                        max={760}
                        step={20}
                        value={height}
                        onChange={(e) => updateBlockData(idx, { height: Number(e.target.value) })}
                        className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent text-xs font-mono"
                      />
                    </label>
                    <label className="block space-y-1">
                      <span className="text-stone-500 font-medium">{tr(lang, 'Tốc độ xoay', 'Rotation Speed')} ({speed.toFixed(1)}x)</span>
                      <input
                        type="range"
                        min={0}
                        max={2.5}
                        step={0.1}
                        value={speed}
                        onChange={(e) => updateBlockData(idx, { speed: Number(e.target.value) })}
                        className="w-full accent-orange-600"
                      />
                    </label>
                  </div>
                  <div className="grid sm:grid-cols-3 gap-2.5 text-xs">
                    <label className="flex items-center gap-2 p-2 rounded-lg border border-stone-200 dark:border-stone-800">
                      <input
                        type="color"
                        value={primaryColor}
                        onChange={(e) => updateBlockData(idx, { primaryColor: e.target.value })}
                        className="w-7 h-7 rounded cursor-pointer border-0 bg-transparent"
                      />
                      <div className="min-w-0">
                        <div className="text-[11px] text-stone-500">{tr(lang, 'Màu vật liệu chính', 'Primary Material')}</div>
                        <div className="font-mono text-[11px]">{primaryColor}</div>
                      </div>
                    </label>
                    <label className="flex items-center gap-2 p-2 rounded-lg border border-stone-200 dark:border-stone-800">
                      <input
                        type="color"
                        value={accentColor}
                        onChange={(e) => updateBlockData(idx, { accentColor: e.target.value })}
                        className="w-7 h-7 rounded cursor-pointer border-0 bg-transparent"
                      />
                      <div className="min-w-0">
                        <div className="text-[11px] text-stone-500">{tr(lang, 'Màu viền / hạt sáng', 'Accent / Rim')}</div>
                        <div className="font-mono text-[11px]">{accentColor}</div>
                      </div>
                    </label>
                    <label className="flex items-center gap-2 p-2 rounded-lg border border-stone-200 dark:border-stone-800">
                      <input
                        type="color"
                        value={bgColor}
                        onChange={(e) => updateBlockData(idx, { bgColor: e.target.value })}
                        className="w-7 h-7 rounded cursor-pointer border-0 bg-transparent"
                      />
                      <div className="min-w-0">
                        <div className="text-[11px] text-stone-500">{tr(lang, 'Màu nền sân khấu', 'Stage Background')}</div>
                        <div className="font-mono text-[11px]">{bgColor}</div>
                      </div>
                    </label>
                  </div>
                  <div className="flex flex-wrap gap-4 text-xs">
                    <label className="inline-flex items-center gap-2 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={wireframe}
                        onChange={(e) => updateBlockData(idx, { wireframe: e.target.checked })}
                      />
                      <span>{tr(lang, 'Hiển thị khung dây (Wireframe)', 'Wireframe mode')}</span>
                    </label>
                    <label className="inline-flex items-center gap-2 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={interactive}
                        onChange={(e) => updateBlockData(idx, { interactive: e.target.checked })}
                      />
                      <span>{tr(lang, 'Cho phép kéo chuột xoay 3D', 'Allow pointer-drag orbit')}</span>
                    </label>
                  </div>
                  <div className="grid sm:grid-cols-2 gap-2 text-xs">
                    <input
                      type="text"
                      value={String(blk.data.kicker ?? '')}
                      onChange={(e) => updateBlockData(idx, { kicker: e.target.value })}
                      placeholder={tr(lang, 'Nhãn nhỏ phía trên (Kicker)', 'Eyebrow / Kicker')}
                      className="px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                    />
                    <input
                      type="text"
                      value={String(blk.data.title ?? '')}
                      onChange={(e) => updateBlockData(idx, { title: e.target.value })}
                      placeholder={tr(lang, 'Tiêu đề phủ lên cảnh 3D', 'Overlay title')}
                      className="px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                    />
                    <input
                      type="text"
                      value={String(blk.data.subtitle ?? '')}
                      onChange={(e) => updateBlockData(idx, { subtitle: e.target.value })}
                      placeholder={tr(lang, 'Mô tả ngắn', 'Overlay subtitle')}
                      className="sm:col-span-2 px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                    />
                    <input
                      type="text"
                      value={String(blk.data.ctaLabel ?? '')}
                      onChange={(e) => updateBlockData(idx, { ctaLabel: e.target.value })}
                      placeholder={tr(lang, 'Nhãn nút CTA (tùy chọn)', 'CTA label (optional)')}
                      className="px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                    />
                    <input
                      type="text"
                      value={String(blk.data.ctaUrl ?? '')}
                      onChange={(e) => updateBlockData(idx, { ctaUrl: e.target.value })}
                      placeholder={tr(lang, 'Đường dẫn CTA (/news, /shop…)', 'CTA URL (/news, /shop…)')}
                      className="px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                    />
                  </div>
                </div>
              );
            })()}

            {blk.kind === 'html' && (
              <div className="space-y-1.5">
                <textarea
                  rows={4}
                  value={String(blk.data.html ?? '')}
                  onChange={(e) => updateBlockData(idx, { html: e.target.value })}
                  className="w-full px-3 py-2 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent text-xs font-mono"
                />
                <div className="text-[11px] text-stone-500">
                  {tr(
                    lang,
                    'HTML sẽ được làm sạch qua ammonia ở server để loại bỏ thẻ script/event XSS.',
                    'HTML is sanitized server-side via ammonia to strip scripts and unsafe attributes.',
                  )}
                </div>
              </div>
            )}
              </>
            )}
          </div>
          );
        })}
      </div>
    </div>
  );
}
