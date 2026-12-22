import { ChangeEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  BookmarkPlus,
  Box,
  Check,
  Code2,
  Columns2,
  Copy,
  Download,
  ExternalLink,
  EyeOff,
  GripVertical,
  Layers,
  LayoutGrid,
  Monitor,
  Palette,
  Plus,
  Redo2,
  RotateCcw,
  Save,
  Smartphone,
  Sparkles,
  Tablet,
  Trash2,
  Undo2,
  Upload,
} from 'lucide-react';
import {
  apiRequest,
  CustomizerResponse,
  FooterColumnConfig,
  hasPermission,
  HeaderBuilderConfig,
  ImportLayoutResponse,
  LayoutItem,
  LayoutItemKind,
  LayoutPatternRecord,
  LayoutRow,
  PublicUser,
  ThemeLayoutExportBundle,
  ThemeLayoutResponse,
  ThemesListResponse,
  ThemeWithState,
  VisualLayoutDoc,
} from '../api/client';
import { ThreeSceneCanvas } from '../components/ThreeSceneCanvas';
import { tr, UiLang } from '../i18n';
import { SCENE_3D_PRESETS, Scene3DPreset } from '../lib/threeEngine';

interface Props {
  lang: UiLang;
  user: PublicUser;
  initialThemeSlug?: string;
}

type BuilderTarget = 'home' | 'header' | 'footer';
type ViewportMode = 'desktop' | 'tablet' | 'mobile';
type LeftTab = 'blocks' | 'patterns';
type RightTab = 'inspector' | 'tokens' | 'css';

type DragPayload =
  | { type: 'palette_block'; kind: LayoutItemKind }
  | { type: 'pattern_row'; row: LayoutRow }
  | { type: 'move_row'; rowIdx: number }
  | { type: 'move_item'; fromRowIdx: number; fromItemIdx: number }
  | { type: 'header_widget'; widget: string; fromZone?: 'left' | 'center' | 'right' };

const uid = (prefix: string) =>
  `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;

const PALETTE_BLOCKS: {
  kind: LayoutItemKind;
  labelVi: string;
  labelEn: string;
  group: '3d' | 'layout' | 'content' | 'dynamic';
}[] = [
  { kind: 'scene_3d', labelVi: 'Khung 3D Three.js', labelEn: 'Three.js 3D Stage', group: '3d' },
  { kind: 'hero', labelVi: 'Hero Banner', labelEn: 'Hero Banner', group: 'layout' },
  { kind: 'cta', labelVi: 'Kêu gọi hành động', labelEn: 'Call to Action', group: 'layout' },
  { kind: 'stats', labelVi: 'Số liệu nổi bật', labelEn: 'KPI Metrics', group: 'layout' },
  { kind: 'services', labelVi: 'Lưới dịch vụ', labelEn: 'Services Grid', group: 'layout' },
  { kind: 'pricing', labelVi: 'Bảng giá', labelEn: 'Pricing Tiers', group: 'layout' },
  { kind: 'faq', labelVi: 'Hỏi đáp (FAQ)', labelEn: 'FAQ Accordion', group: 'layout' },
  { kind: 'contact_form', labelVi: 'Form liên hệ', labelEn: 'Contact Form', group: 'layout' },
  { kind: 'heading', labelVi: 'Tiêu đề', labelEn: 'Heading', group: 'content' },
  { kind: 'paragraph', labelVi: 'Đoạn văn', labelEn: 'Paragraph', group: 'content' },
  { kind: 'image', labelVi: 'Hình ảnh', labelEn: 'Image', group: 'content' },
  { kind: 'quote', labelVi: 'Trích dẫn', labelEn: 'Quote', group: 'content' },
  { kind: 'callout', labelVi: 'Hộp ghi chú', labelEn: 'Callout Box', group: 'content' },
  { kind: 'code', labelVi: 'Khối mã nguồn', labelEn: 'Code Block', group: 'content' },
  { kind: 'divider', labelVi: 'Đường phân cách', labelEn: 'Divider', group: 'content' },
  { kind: 'spacer', labelVi: 'Khoảng trống', labelEn: 'Spacer', group: 'content' },
  { kind: 'html', labelVi: 'HTML an toàn', labelEn: 'Safe HTML', group: 'content' },
  { kind: 'recent_entries', labelVi: 'Bài viết mới nhất', labelEn: 'Recent Entries', group: 'dynamic' },
  { kind: 'active_modules', labelVi: 'Module đang bật', labelEn: 'Active Modules', group: 'dynamic' },
];

const HEADER_WIDGET_META: Record<string, { labelVi: string; labelEn: string }> = {
  brand: { labelVi: 'Logo / Tên site', labelEn: 'Site Brand' },
  tagline: { labelVi: 'Khẩu hiệu', labelEn: 'Tagline' },
  nav: { labelVi: 'Menu điều hướng', labelEn: 'Navigation Menu' },
  lang: { labelVi: 'Chuyển ngôn ngữ VI/EN', labelEn: 'Language VI/EN' },
  theme_toggle: { labelVi: 'Nút Sáng / Tối', labelEn: 'Light / Dark Toggle' },
  cta: { labelVi: 'Nút CTA nổi bật', labelEn: 'Header CTA Button' },
  admin: { labelVi: 'Liên kết Quản trị', labelEn: 'Admin Link' },
};

function createDefaultItem(kind: LayoutItemKind): LayoutItem {
  const id = uid('item');
  switch (kind) {
    case 'scene_3d':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: {
          preset: 'metallic_torus',
          primaryColor: '#D94E14',
          accentColor: '#F59E0B',
          bgColor: '#111318',
          height: 400,
          speed: 0.6,
          wireframe: false,
          interactive: true,
          kicker: 'FERROUSCMS · THREE.JS 3D',
          title: 'Trải nghiệm 3D tương tác ngay trên trang chủ',
          subtitle: 'Kéo chuột trực tiếp để xoay vật thể. Không phụ thuộc CDN bên ngoài.',
          ctaLabel: 'Khám phá ngay',
          ctaUrl: '/news',
        },
      };
    case 'hero':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: {
          kicker: 'PURE RUST CMS',
          headline: 'Nền tảng xuất bản tốc độ cao',
          subheadline: 'Thiết kế bằng kéo thả, render siêu tốc phía server bằng Rust & MiniJinja.',
          ctaLabel: 'Bắt đầu ngay',
          ctaUrl: '/news',
        },
      };
    case 'heading':
      return { id, kind, colSpan: 1, align: 'left', data: { level: 2, text: 'Tiêu đề mục mới' } };
    case 'paragraph':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: { text: 'Nhập nội dung mô tả chi tiết cho phần này...' },
      };
    case 'image':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'center',
        data: { url: '', alt: 'Illustration', caption: '' },
      };
    case 'cta':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: {
          title: 'Sẵn sàng triển khai dự án của bạn?',
          description: 'Liên hệ đội ngũ để nhận tư vấn kiến trúc Rust & hạ tầng VPS.',
          buttonLabel: 'Liên hệ ngay',
          buttonUrl: '#contact',
        },
      };
    case 'stats':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: {
          heading: 'Hiệu năng thực tế',
          items: [
            { value: '< 8ms', label: 'SSR Response' },
            { value: '100%', label: 'Memory-Safe Rust' },
            { value: '60 FPS', label: 'WebGL Three.js' },
          ],
        },
      };
    case 'services':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: {
          heading: 'Giải pháp nổi bật',
          items: [
            { title: 'Kiến trúc Rust', description: 'Binary gọn nhẹ, bảo mật cấp hệ thống.' },
            { title: 'Đồ họa 3D WebGL', description: 'Tích hợp Three.js chạy trực tiếp trên trình duyệt.' },
            { title: 'Kéo thả không cần code', description: 'Tuỳ biến toàn bộ bố cục trực quan.' },
          ],
        },
      };
    case 'pricing':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: {
          heading: 'Bảng giá dịch vụ',
          tiers: [
            {
              name: 'Studio',
              price: '1.490.000 ₫/tháng',
              features: ['Website không giới hạn block', 'Cảnh 3D Three.js', 'SSL & Sao lưu tự động'],
              ctaLabel: 'Đăng ký',
              ctaUrl: '#contact',
            },
          ],
        },
      };
    case 'faq':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: {
          heading: 'Câu hỏi thường gặp',
          items: [
            {
              question: 'Cảnh 3D có làm chậm tải trang không?',
              answer: 'Không. Three.js tự động tạm dừng khi cuộn ra khỏi khung nhìn và tuân thủ Strict CSP.',
            },
          ],
        },
      };
    case 'contact_form':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: {
          heading: 'Gửi yêu cầu tư vấn',
          description: 'Chúng tôi sẽ phản hồi trong vòng 24 giờ.',
          submitLabel: 'Gửi tin nhắn',
        },
      };
    case 'quote':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: { text: 'Thiết kế tốt là thiết kế vừa nhanh vừa bền vững.', author: 'Ferrous Studio' },
      };
    case 'code':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: { language: 'rust', code: 'fn main() {\n    println!("FerrousCMS + Three.js");\n}' },
      };
    case 'list':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: { ordered: false, items: ['Tốc độ Rust SSR', 'Three.js 3D WebGL', 'Kéo thả đa cột'] },
      };
    case 'callout':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: { title: 'Lưu ý', text: 'Nội dung nhấn mạnh hiển thị nổi bật cho người đọc.' },
      };
    case 'spacer':
      return { id, kind, colSpan: 1, align: 'left', data: { height: 40 } };
    case 'divider':
      return { id, kind, colSpan: 1, align: 'left', data: {} };
    case 'recent_entries':
      return {
        id,
        kind,
        colSpan: 1,
        align: 'left',
        data: { heading: 'Bài viết mới xuất bản', limit: 6 },
      };
    case 'active_modules':
      return { id, kind, colSpan: 1, align: 'left', data: { heading: 'Module đang kích hoạt' } };
    case 'html':
      return { id, kind, colSpan: 1, align: 'left', data: { html: '<p>Nội dung HTML an toàn</p>' } };
  }
}

function createEmptyRow(columns: 1 | 2 | 3 | 4 = 1, items: LayoutItem[] = []): LayoutRow {
  return {
    id: uid('row'),
    label: `Section (${columns} col)`,
    columns,
    gap: 'md',
    paddingY: 'md',
    background: 'transparent',
    customBg: '',
    customText: '',
    radius: 'md',
    maxWidth: 'container',
    hideOnDesktop: false,
    hideOnTablet: false,
    hideOnMobile: false,
    items,
  };
}

function cloneRowWithFreshIds(row: LayoutRow): LayoutRow {
  const copy = JSON.parse(JSON.stringify(row)) as LayoutRow;
  copy.id = uid('row');
  copy.items = copy.items.map((it) => ({ ...it, id: uid('item') }));
  return copy;
}

const BUILTIN_PATTERNS: { nameVi: string; nameEn: string; category: string; row: LayoutRow }[] = [
  {
    nameVi: 'Hero 3D + Giới thiệu 2 cột',
    nameEn: '2-Col 3D Stage + Editorial Hero',
    category: '3d',
    row: {
      ...createEmptyRow(2, [
        createDefaultItem('hero'),
        {
          ...createDefaultItem('scene_3d'),
          data: {
            preset: 'crystal_icosahedron',
            primaryColor: '#D94E14',
            accentColor: '#F59E0B',
            bgColor: '#12151C',
            height: 360,
            speed: 0.7,
            wireframe: false,
            interactive: true,
            kicker: '3D INTERACTIVE',
            title: '',
            subtitle: '',
            ctaLabel: '',
            ctaUrl: '',
          },
        },
      ]),
      label: 'Hero + 3D Split',
      background: 'surface',
      paddingY: 'lg',
      radius: 'lg',
    },
  },
  {
    nameVi: 'Sân khấu 3D Địa hình Sóng (Full)',
    nameEn: 'Full-Width 3D Terrain Showcase',
    category: '3d',
    row: {
      ...createEmptyRow(1, [
        {
          ...createDefaultItem('scene_3d'),
          data: {
            preset: 'wireframe_terrain',
            primaryColor: '#D94E14',
            accentColor: '#FB923C',
            bgColor: '#0E1015',
            height: 440,
            speed: 0.65,
            wireframe: true,
            interactive: true,
            kicker: 'DIGITAL ARCHITECTURE',
            title: 'Hạ tầng Web thế hệ mới viết bằng Rust',
            subtitle: 'Độ trễ thấp, bảo mật mặc định và đồ họa WebGL chạy mượt trên mọi thiết bị.',
            ctaLabel: 'Xem dự án',
            ctaUrl: '/portfolio',
          },
        },
      ]),
      label: '3D Terrain Banner',
      paddingY: 'sm',
    },
  },
  {
    nameVi: 'Chỉ số Hiệu năng + Nút CTA',
    nameEn: 'KPI Strip + CTA Banner',
    category: 'marketing',
    row: {
      ...createEmptyRow(2, [createDefaultItem('stats'), createDefaultItem('cta')]),
      label: 'Metrics & CTA',
      background: 'muted',
      paddingY: 'md',
      radius: 'lg',
    },
  },
  {
    nameVi: 'Tin mới xuất bản (Động từ DB)',
    nameEn: 'Live Published Entries Grid',
    category: 'dynamic',
    row: {
      ...createEmptyRow(1, [createDefaultItem('recent_entries')]),
      label: 'Recent Entries',
      paddingY: 'md',
    },
  },
];

export function VisualBuilderPage({ lang, user, initialThemeSlug }: Props) {
  const [themes, setThemes] = useState<ThemeWithState[]>([]);
  const [selectedSlug, setSelectedSlug] = useState<string>(initialThemeSlug ?? '');
  const [target, setTarget] = useState<BuilderTarget>('home');
  const [viewport, setViewport] = useState<ViewportMode>('desktop');
  const [leftTab, setLeftTab] = useState<LeftTab>('blocks');
  const [rightTab, setRightTab] = useState<RightTab>('inspector');

  const [doc, setDoc] = useState<VisualLayoutDoc | null>(null);
  const [past, setPast] = useState<VisualLayoutDoc[]>([]);
  const [future, setFuture] = useState<VisualLayoutDoc[]>([]);
  const [tokenValues, setTokenValues] = useState<Record<string, string>>({});
  const [tokensDirty, setTokensDirty] = useState(false);

  const [selectedRowId, setSelectedRowId] = useState<string | null>(null);
  const [selectedItemId, setSelectedItemId] = useState<string | null>(null);

  const [savedPatterns, setSavedPatterns] = useState<LayoutPatternRecord[]>([]);
  const [savingPatternRow, setSavingPatternRow] = useState<LayoutRow | null>(null);
  const [patternName, setPatternName] = useState('');

  const [dragPayload, setDragPayload] = useState<DragPayload | null>(null);
  const [dropZoneKey, setDropZoneKey] = useState<string | null>(null);

  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const importInputRef = useRef<HTMLInputElement | null>(null);

  const canManage =
    hasPermission(user, 'themes.manage') || hasPermission(user, 'settings.write');

  const activeThemeObj = useMemo(
    () => themes.find((t) => t.slug === selectedSlug) ?? null,
    [themes, selectedSlug],
  );

  const loadThemesAndPatterns = useCallback(async () => {
    try {
      const [tRes, pRes] = await Promise.all([
        apiRequest<ThemesListResponse>('GET', '/api/v1/themes'),
        apiRequest<{ items: LayoutPatternRecord[] }>('GET', '/api/v1/patterns').catch(() => ({
          items: [],
        })),
      ]);
      setThemes(tRes.themes);
      setSavedPatterns(pRes.items);
      setSelectedSlug((prev) => prev || initialThemeSlug || tRes.activeTheme || tRes.themes[0]?.slug || 'ferrous-press');
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load themes');
    }
  }, [initialThemeSlug]);

  useEffect(() => {
    void loadThemesAndPatterns();
  }, [loadThemesAndPatterns]);

  const loadTargetLayout = useCallback(async (slug: string, tgt: BuilderTarget) => {
    if (!slug) return;
    setLoading(true);
    setError('');
    try {
      const [layoutRes, custRes] = await Promise.all([
        apiRequest<ThemeLayoutResponse>(
          'GET',
          `/api/v1/themes/${encodeURIComponent(slug)}/layout/${encodeURIComponent(tgt)}`,
        ),
        apiRequest<CustomizerResponse>(
          'GET',
          `/api/v1/themes/${encodeURIComponent(slug)}/customize`,
        ),
      ]);
      const loadedDoc = layoutRes.layout;
      if (tgt === 'header' && !loadedDoc.header) {
        loadedDoc.header = {
          sticky: true,
          showTagline: false,
          showLangSwitch: true,
          showThemeToggle: true,
          ctaLabel: '',
          ctaUrl: '/admin',
          leftWidgets: ['brand'],
          centerWidgets: ['nav'],
          rightWidgets: ['lang', 'theme_toggle', 'admin'],
        };
      }
      if (tgt === 'footer' && !loadedDoc.footer) {
        loadedDoc.footer = {
          layoutStyle: 'columns',
          copyright: '',
          showApiLinks: true,
          columns: [
            {
              id: uid('fcol'),
              title: 'About',
              text: 'FerrousCMS — Pure Rust SSR + Three.js Studio.',
              links: [],
            },
          ],
        };
      }
      setDoc(loadedDoc);
      setPast([]);
      setFuture([]);
      setTokenValues(custRes.values);
      setTokensDirty(false);
      setSelectedRowId(loadedDoc.rows[0]?.id ?? null);
      setSelectedItemId(loadedDoc.rows[0]?.items[0]?.id ?? null);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load visual layout');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (selectedSlug) {
      void loadTargetLayout(selectedSlug, target);
    }
  }, [selectedSlug, target, loadTargetLayout]);

  const updateDoc = useCallback((updater: (prev: VisualLayoutDoc) => VisualLayoutDoc, recordHistory = true) => {
    setDoc((prev) => {
      if (!prev) return prev;
      const next = updater(prev);
      if (recordHistory) {
        setPast((p) => [...p.slice(-29), prev]);
        setFuture([]);
      }
      return next;
    });
  }, []);

  const handleUndo = useCallback(() => {
    setPast((p) => {
      if (p.length === 0) return p;
      const prev = p[p.length - 1];
      if (!prev) return p;
      setDoc((cur) => {
        if (cur) setFuture((f) => [cur, ...f.slice(0, 29)]);
        return prev;
      });
      return p.slice(0, -1);
    });
  }, []);

  const handleRedo = useCallback(() => {
    setFuture((f) => {
      if (f.length === 0) return f;
      const next = f[0];
      if (!next) return f;
      setDoc((cur) => {
        if (cur) setPast((p) => [...p.slice(-29), cur]);
        return next;
      });
      return f.slice(1);
    });
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'z') {
        const tag = (e.target as HTMLElement | null)?.tagName;
        if (tag === 'INPUT' || tag === 'TEXTAREA') return;
        e.preventDefault();
        if (e.shiftKey) handleRedo();
        else handleUndo();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handleUndo, handleRedo]);

  // Row & Block mutations
  function addRow(columns: 1 | 2 | 3 | 4 = 1, initialItems: LayoutItem[] = [], insertAt?: number) {
    const row = createEmptyRow(columns, initialItems);
    updateDoc((prev) => {
      const rows = [...prev.rows];
      if (typeof insertAt === 'number') rows.splice(insertAt, 0, row);
      else rows.push(row);
      return { ...prev, enabled: true, rows };
    });
    setSelectedRowId(row.id);
    setSelectedItemId(initialItems[0]?.id ?? null);
  }

  function insertPatternRow(patternRow: LayoutRow, insertAt?: number) {
    const fresh = cloneRowWithFreshIds(patternRow);
    updateDoc((prev) => {
      const rows = [...prev.rows];
      if (typeof insertAt === 'number') rows.splice(insertAt, 0, fresh);
      else rows.push(fresh);
      return { ...prev, enabled: true, rows };
    });
    setSelectedRowId(fresh.id);
    setSelectedItemId(fresh.items[0]?.id ?? null);
  }

  function addBlockToRow(kind: LayoutItemKind, rowIdx?: number, itemInsertAt?: number) {
    const newItem = createDefaultItem(kind);
    updateDoc((prev) => {
      if (prev.rows.length === 0 || rowIdx === undefined) {
        const targetIdx = prev.rows.findIndex((r) => r.id === selectedRowId);
        if (targetIdx >= 0) {
          const rows = prev.rows.map((r, i) =>
            i === targetIdx ? { ...r, items: [...r.items, newItem] } : r,
          );
          return { ...prev, enabled: true, rows };
        }
        const row = createEmptyRow(1, [newItem]);
        setSelectedRowId(row.id);
        return { ...prev, enabled: true, rows: [...prev.rows, row] };
      }
      const rows = prev.rows.map((r, i) => {
        if (i !== rowIdx) return r;
        const items = [...r.items];
        if (typeof itemInsertAt === 'number') items.splice(itemInsertAt, 0, newItem);
        else items.push(newItem);
        return { ...r, items };
      });
      return { ...prev, enabled: true, rows };
    });
    setSelectedItemId(newItem.id);
  }

  function moveRow(fromIdx: number, toIdx: number) {
    if (fromIdx === toIdx) return;
    updateDoc((prev) => {
      if (toIdx < 0 || toIdx >= prev.rows.length) return prev;
      const rows = [...prev.rows];
      const [moved] = rows.splice(fromIdx, 1);
      if (!moved) return prev;
      rows.splice(toIdx, 0, moved);
      return { ...prev, rows };
    });
  }

  function moveItemAcrossRows(
    fromRowIdx: number,
    fromItemIdx: number,
    toRowIdx: number,
    toItemIdx?: number,
  ) {
    updateDoc((prev) => {
      const rows = prev.rows.map((r) => ({ ...r, items: [...r.items] }));
      const srcRow = rows[fromRowIdx];
      const dstRow = rows[toRowIdx];
      if (!srcRow || !dstRow) return prev;
      const [moved] = srcRow.items.splice(fromItemIdx, 1);
      if (!moved) return prev;
      const clampedSpan = Math.min(moved.colSpan, dstRow.columns);
      const updatedItem = { ...moved, colSpan: clampedSpan };
      if (typeof toItemIdx === 'number') {
        const adj = fromRowIdx === toRowIdx && fromItemIdx < toItemIdx ? toItemIdx - 1 : toItemIdx;
        dstRow.items.splice(Math.max(0, Math.min(adj, dstRow.items.length)), 0, updatedItem);
      } else {
        dstRow.items.push(updatedItem);
      }
      return { ...prev, rows };
    });
  }

  function duplicateRow(rowIdx: number) {
    updateDoc((prev) => {
      const src = prev.rows[rowIdx];
      if (!src) return prev;
      const rows = [...prev.rows];
      const copy = cloneRowWithFreshIds(src);
      rows.splice(rowIdx + 1, 0, copy);
      setSelectedRowId(copy.id);
      return { ...prev, rows };
    });
  }

  function deleteRow(rowIdx: number) {
    updateDoc((prev) => ({
      ...prev,
      rows: prev.rows.filter((_, i) => i !== rowIdx),
    }));
  }

  function updateRow(rowId: string, patch: Partial<LayoutRow>) {
    updateDoc((prev) => ({
      ...prev,
      rows: prev.rows.map((r) => (r.id === rowId ? { ...r, ...patch } : r)),
    }));
  }

  function updateItem(rowId: string, itemId: string, patch: Partial<LayoutItem>) {
    updateDoc(
      (prev) => ({
        ...prev,
        rows: prev.rows.map((r) =>
          r.id === rowId
            ? {
                ...r,
                items: r.items.map((it) => (it.id === itemId ? { ...it, ...patch } : it)),
              }
            : r,
        ),
      }),
      false,
    );
  }

  function updateItemData(rowId: string, itemId: string, dataPatch: Record<string, unknown>) {
    updateDoc(
      (prev) => ({
        ...prev,
        rows: prev.rows.map((r) =>
          r.id === rowId
            ? {
                ...r,
                items: r.items.map((it) =>
                  it.id === itemId ? { ...it, data: { ...it.data, ...dataPatch } } : it,
                ),
              }
            : r,
        ),
      }),
      false,
    );
  }

  function duplicateItem(rowId: string, itemIdx: number) {
    updateDoc((prev) => ({
      ...prev,
      rows: prev.rows.map((r) => {
        if (r.id !== rowId) return r;
        const src = r.items[itemIdx];
        if (!src) return r;
        const clone: LayoutItem = {
          ...(JSON.parse(JSON.stringify(src)) as LayoutItem),
          id: uid('item'),
        };
        const items = [...r.items];
        items.splice(itemIdx + 1, 0, clone);
        return { ...r, items };
      }),
    }));
  }

  function deleteItem(rowId: string, itemId: string) {
    updateDoc((prev) => ({
      ...prev,
      rows: prev.rows.map((r) =>
        r.id === rowId ? { ...r, items: r.items.filter((it) => it.id !== itemId) } : r,
      ),
    }));
    if (selectedItemId === itemId) setSelectedItemId(null);
  }

  // Header Builder drag-and-drop widget zone handlers
  function updateHeader(patch: Partial<HeaderBuilderConfig>) {
    updateDoc((prev) => ({
      ...prev,
      enabled: true,
      header: {
        sticky: true,
        showTagline: false,
        showLangSwitch: true,
        showThemeToggle: true,
        ctaLabel: '',
        ctaUrl: '/admin',
        leftWidgets: ['brand'],
        centerWidgets: ['nav'],
        rightWidgets: ['lang', 'theme_toggle', 'admin'],
        ...(prev.header ?? {}),
        ...patch,
      },
    }));
  }

  function dropHeaderWidget(zone: 'left' | 'center' | 'right', widget: string) {
    updateDoc((prev) => {
      const h: HeaderBuilderConfig = {
        sticky: true,
        showTagline: false,
        showLangSwitch: true,
        showThemeToggle: true,
        ctaLabel: '',
        ctaUrl: '/admin',
        leftWidgets: ['brand'],
        centerWidgets: ['nav'],
        rightWidgets: ['lang', 'theme_toggle', 'admin'],
        ...(prev.header ?? {}),
      };
      const left = h.leftWidgets.filter((w) => w !== widget);
      const center = h.centerWidgets.filter((w) => w !== widget);
      const right = h.rightWidgets.filter((w) => w !== widget);
      if (zone === 'left') left.push(widget);
      else if (zone === 'center') center.push(widget);
      else right.push(widget);
      return {
        ...prev,
        enabled: true,
        header: { ...h, leftWidgets: left, centerWidgets: center, rightWidgets: right },
      };
    });
  }

  function removeHeaderWidget(zone: 'left' | 'center' | 'right', widget: string) {
    updateDoc((prev) => {
      if (!prev.header) return prev;
      const key =
        zone === 'left'
          ? 'leftWidgets'
          : zone === 'center'
            ? 'centerWidgets'
            : 'rightWidgets';
      return {
        ...prev,
        header: {
          ...prev.header,
          [key]: prev.header[key].filter((w) => w !== widget),
        },
      };
    });
  }

  // Save, Reset, Export, Import, Patterns API actions
  async function handleSaveAll() {
    if (!doc || !selectedSlug) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const saved = await apiRequest<ThemeLayoutResponse>(
        'PUT',
        `/api/v1/themes/${encodeURIComponent(selectedSlug)}/layout/${encodeURIComponent(target)}`,
        doc,
      );
      setDoc(saved.layout);
      if (tokensDirty) {
        const savedCust = await apiRequest<CustomizerResponse>(
          'PUT',
          `/api/v1/themes/${encodeURIComponent(selectedSlug)}/customize`,
          { values: tokenValues },
        );
        setTokenValues(savedCust.values);
        setTokensDirty(false);
      }
      setNotice(
        saved.layout.enabled
          ? tr(
              lang,
              `Đã lưu & xuất bản bố cục "${target}" cho theme ${selectedSlug}. Mở trang công khai để xem ngay.`,
              `Saved & published "${target}" layout for ${selectedSlug}. Open the public site to view it live.`,
            )
          : tr(
              lang,
              `Đã lưu bản nháp bố cục "${target}" (hiện đang tắt — trang công khai dùng giao diện mặc định của theme).`,
              `Saved draft "${target}" layout (currently disabled — public site uses classic theme template).`,
            ),
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Save failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleResetTarget() {
    if (!selectedSlug) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const res = await apiRequest<ThemeLayoutResponse>(
        'DELETE',
        `/api/v1/themes/${encodeURIComponent(selectedSlug)}/layout/${encodeURIComponent(target)}`,
      );
      setDoc(res.layout);
      setPast([]);
      setFuture([]);
      setNotice(
        tr(
          lang,
          `Đã khôi phục "${target}" về giao diện mặc định của theme.`,
          `Reset "${target}" back to classic theme default.`,
        ),
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Reset failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleExportBundle() {
    if (!selectedSlug) return;
    try {
      const bundle = await apiRequest<ThemeLayoutExportBundle>(
        'GET',
        `/api/v1/themes/${encodeURIComponent(selectedSlug)}/layout-export`,
      );
      const blob = new Blob([JSON.stringify(bundle, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `ferrous-layout-${selectedSlug}.json`;
      a.click();
      URL.revokeObjectURL(url);
      setNotice(tr(lang, 'Đã xuất tệp cấu hình JSON.', 'Exported layout JSON bundle.'));
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Export failed');
    }
  }

  async function handleImportBundle(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file || !selectedSlug) return;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const raw = await file.text();
      const parsed = JSON.parse(raw) as ThemeLayoutExportBundle;
      const res = await apiRequest<ImportLayoutResponse>(
        'POST',
        `/api/v1/themes/${encodeURIComponent(selectedSlug)}/layout-import`,
        parsed,
      );
      setNotice(
        tr(
          lang,
          `Đã nhập ${res.importedTargets.length} bố cục và ${res.importedCustomizerKeys} design token.`,
          `Imported ${res.importedTargets.length} layouts and ${res.importedCustomizerKeys} design tokens.`,
        ),
      );
      await loadTargetLayout(selectedSlug, target);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Import failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleSavePattern() {
    if (!savingPatternRow || !patternName.trim()) return;
    setBusy(true);
    setError('');
    try {
      const created = await apiRequest<LayoutPatternRecord>('POST', '/api/v1/patterns', {
        name: patternName.trim(),
        category: 'custom',
        description: `${savingPatternRow.columns} col · ${savingPatternRow.items.length} blocks`,
        row: savingPatternRow,
      });
      setSavedPatterns((prev) => [created, ...prev]);
      setSavingPatternRow(null);
      setPatternName('');
      setLeftTab('patterns');
      setNotice(
        tr(
          lang,
          `Đã lưu Pattern "${created.name}" vào thư viện tái sử dụng.`,
          `Saved reusable pattern "${created.name}".`,
        ),
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Save pattern failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleDeletePattern(id: string) {
    try {
      await apiRequest('DELETE', `/api/v1/patterns/${encodeURIComponent(id)}`);
      setSavedPatterns((prev) => prev.filter((p) => p.id !== id));
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Delete pattern failed');
    }
  }

  const selectedRow = useMemo(
    () => doc?.rows.find((r) => r.id === selectedRowId) ?? null,
    [doc, selectedRowId],
  );

  const selectedItem = useMemo(
    () => selectedRow?.items.find((it) => it.id === selectedItemId) ?? null,
    [selectedRow, selectedItemId],
  );

  const canvasMaxW =
    viewport === 'mobile' ? 'max-w-[390px]' : viewport === 'tablet' ? 'max-w-[768px]' : 'max-w-full';

  return (
    <div className="space-y-4">
      {/* Studio Top Command Bar */}
      <div className="fc-surface rounded-2xl p-3.5 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2.5">
          <div className="flex items-center gap-2 pr-2 border-r border-stone-200 dark:border-stone-800">
            <div className="w-8 h-8 rounded-lg bg-orange-600 text-white flex items-center justify-center">
              <LayoutGrid className="w-4 h-4" />
            </div>
            <div>
              <div className="text-sm font-bold leading-tight">
                {tr(lang, 'Thiết kế kéo thả', 'Visual Drag & Drop Studio')}
              </div>
              <div className="text-[11px] text-stone-500">
                {tr(lang, 'Three.js 3D · Bố cục · Header/Footer', 'Three.js 3D · Grids · Header/Footer')}
              </div>
            </div>
          </div>

          <select
            value={selectedSlug}
            onChange={(e) => setSelectedSlug(e.target.value)}
            aria-label="Theme"
            className="px-2.5 py-1.5 rounded-lg fc-surface text-xs font-semibold"
          >
            {themes.map((t) => (
              <option key={t.slug} value={t.slug}>
                {t.name} {t.isActive ? '★' : ''}
              </option>
            ))}
          </select>

          <div className="inline-flex rounded-lg p-0.5 fc-surface-muted text-xs">
            {(
              [
                { key: 'home', vi: 'Trang chủ', en: 'Home' },
                { key: 'header', vi: 'Header', en: 'Header' },
                { key: 'footer', vi: 'Footer', en: 'Footer' },
              ] as const
            ).map((t) => (
              <button
                key={t.key}
                type="button"
                onClick={() => setTarget(t.key)}
                className={`px-2.5 py-1 rounded-md font-medium transition cursor-pointer ${
                  target === t.key
                    ? 'bg-orange-600 text-white'
                    : 'text-stone-600 dark:text-stone-300 hover:text-stone-900 dark:hover:text-white'
                }`}
              >
                {lang === 'en' ? t.en : t.vi}
              </button>
            ))}
          </div>

          <div className="inline-flex rounded-lg p-0.5 fc-surface-muted">
            {(
              [
                { k: 'desktop', icon: Monitor },
                { k: 'tablet', icon: Tablet },
                { k: 'mobile', icon: Smartphone },
              ] as const
            ).map(({ k, icon: Icon }) => (
              <button
                key={k}
                type="button"
                onClick={() => setViewport(k)}
                title={k}
                className={`p-1.5 rounded-md cursor-pointer ${
                  viewport === k
                    ? 'bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900'
                    : 'text-stone-500'
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
              </button>
            ))}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {doc && (
            <label className="inline-flex items-center gap-2 px-2.5 py-1.5 rounded-lg fc-surface-muted text-xs font-medium cursor-pointer">
              <input
                type="checkbox"
                checked={doc.enabled}
                onChange={(e) => updateDoc((prev) => ({ ...prev, enabled: e.target.checked }))}
                className="accent-orange-600"
              />
              <span>
                {doc.enabled
                  ? tr(lang, 'Đang bật trên Web', 'Live on Site')
                  : tr(lang, 'Đang tắt (Dùng mặc định)', 'Disabled (Theme Default)')}
              </span>
            </label>
          )}

          <button
            type="button"
            onClick={handleUndo}
            disabled={past.length === 0}
            title={tr(lang, 'Hoàn tác (Ctrl+Z)', 'Undo (Ctrl+Z)')}
            className="p-1.5 rounded-lg fc-surface disabled:opacity-35 cursor-pointer"
          >
            <Undo2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={handleRedo}
            disabled={future.length === 0}
            title={tr(lang, 'Làm lại (Ctrl+Shift+Z)', 'Redo (Ctrl+Shift+Z)')}
            className="p-1.5 rounded-lg fc-surface disabled:opacity-35 cursor-pointer"
          >
            <Redo2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => void handleExportBundle()}
            title={tr(lang, 'Xuất cấu hình JSON', 'Export JSON')}
            className="p-1.5 rounded-lg fc-surface cursor-pointer"
          >
            <Download className="w-3.5 h-3.5" />
          </button>
          {canManage && (
            <>
              <input
                ref={importInputRef}
                type="file"
                accept="application/json,.json"
                onChange={(e) => void handleImportBundle(e)}
                className="hidden"
              />
              <button
                type="button"
                onClick={() => importInputRef.current?.click()}
                title={tr(lang, 'Nhập cấu hình JSON', 'Import JSON')}
                className="p-1.5 rounded-lg fc-surface cursor-pointer"
              >
                <Upload className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleResetTarget()}
                title={tr(lang, 'Khôi phục mặc định', 'Reset to default')}
                className="p-1.5 rounded-lg fc-surface text-stone-600 hover:text-red-600 cursor-pointer"
              >
                <RotateCcw className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                disabled={busy || !doc}
                onClick={() => void handleSaveAll()}
                className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold disabled:opacity-50 cursor-pointer"
              >
                <Save className="w-3.5 h-3.5" />
                {busy ? tr(lang, 'Đang lưu…', 'Saving…') : tr(lang, 'Lưu & Xuất bản', 'Save & Publish')}
              </button>
            </>
          )}
          <a
            href="/"
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg fc-surface text-xs font-medium hover:border-orange-500"
          >
            <ExternalLink className="w-3.5 h-3.5" />
            {tr(lang, 'Xem Web', 'View')}
          </a>
        </div>
      </div>

      {error && (
        <div className="p-3 rounded-xl border border-red-300 dark:border-red-900 bg-red-50 dark:bg-red-950/40 text-xs text-red-700 dark:text-red-300">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3 rounded-xl border border-emerald-300 dark:border-emerald-900 bg-emerald-50 dark:bg-emerald-950/40 text-xs text-emerald-700 dark:text-emerald-300 flex items-center gap-2">
          <Check className="w-4 h-4 shrink-0" />
          <span>{notice}</span>
        </div>
      )}

      {savingPatternRow && (
        <div className="fc-surface rounded-xl p-3.5 flex flex-wrap items-center gap-2.5 border-orange-500">
          <BookmarkPlus className="w-4 h-4 text-orange-600" />
          <span className="text-xs font-semibold">
            {tr(lang, 'Lưu hàng này làm Pattern tái sử dụng:', 'Save row as reusable pattern:')}
          </span>
          <input
            type="text"
            value={patternName}
            onChange={(e) => setPatternName(e.target.value)}
            placeholder={tr(lang, 'VD: Hero 3D Trang chủ…', 'e.g. Homepage 3D Hero…')}
            className="flex-1 min-w-48 px-2.5 py-1 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent text-xs"
          />
          <button
            type="button"
            disabled={busy || !patternName.trim()}
            onClick={() => void handleSavePattern()}
            className="px-3 py-1 rounded-lg bg-orange-600 text-white text-xs font-semibold cursor-pointer"
          >
            {tr(lang, 'Lưu Pattern', 'Save Pattern')}
          </button>
          <button
            type="button"
            onClick={() => {
              setSavingPatternRow(null);
              setPatternName('');
            }}
            className="px-2.5 py-1 rounded-lg fc-surface text-xs cursor-pointer"
          >
            {tr(lang, 'Hủy', 'Cancel')}
          </button>
        </div>
      )}

      {loading || !doc ? (
        <div className="fc-surface rounded-2xl p-12 text-center text-sm text-stone-500">
          {tr(lang, 'Đang khởi tạo Visual Builder Studio…', 'Loading Visual Builder Studio…')}
        </div>
      ) : (
        <div className="grid xl:grid-cols-[260px_minmax(0,1fr)_310px] gap-4 items-start">
          {/* LEFT PANE: Draggable Block Palette / Patterns / Header Widgets */}
          <aside className="fc-surface rounded-2xl p-3 space-y-3 xl:sticky xl:top-4 max-h-[calc(100vh-7rem)] overflow-y-auto">
            {target === 'home' && (
              <>
                <div className="grid grid-cols-2 gap-1 p-0.5 rounded-lg fc-surface-muted text-xs">
                  <button
                    type="button"
                    onClick={() => setLeftTab('blocks')}
                    className={`py-1.5 rounded-md font-semibold cursor-pointer ${
                      leftTab === 'blocks' ? 'bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900' : 'text-stone-500'
                    }`}
                  >
                    {tr(lang, 'Khối (Blocks)', 'Blocks')}
                  </button>
                  <button
                    type="button"
                    onClick={() => setLeftTab('patterns')}
                    className={`py-1.5 rounded-md font-semibold cursor-pointer ${
                      leftTab === 'patterns' ? 'bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900' : 'text-stone-500'
                    }`}
                  >
                    {tr(lang, 'Mẫu (Patterns)', 'Patterns')}
                  </button>
                </div>

                {leftTab === 'blocks' ? (
                  <div className="space-y-3">
                    <div className="space-y-1.5">
                      <div className="text-[10px] font-bold uppercase tracking-wider text-stone-500">
                        {tr(lang, 'Thêm nhanh hàng mới', 'Quick Add Row')}
                      </div>
                      <div className="grid grid-cols-4 gap-1">
                        {([1, 2, 3, 4] as const).map((cols) => (
                          <button
                            key={cols}
                            type="button"
                            onClick={() => addRow(cols)}
                            className="py-1.5 rounded-lg fc-surface-muted hover:border-orange-500 text-[11px] font-mono font-semibold cursor-pointer"
                          >
                            {cols}C
                          </button>
                        ))}
                      </div>
                    </div>

                    {(
                      [
                        { id: '3d', titleVi: 'Đồ họa 3D (Three.js)', titleEn: 'Three.js 3D WebGL' },
                        { id: 'layout', titleVi: 'Thành phần Trang', titleEn: 'Page Sections' },
                        { id: 'dynamic', titleVi: 'Dữ liệu động CMS', titleEn: 'Dynamic CMS' },
                        { id: 'content', titleVi: 'Nội dung cơ bản', titleEn: 'Basic Content' },
                      ] as const
                    ).map((grp) => (
                      <div key={grp.id} className="space-y-1.5">
                        <div className="text-[10px] font-bold uppercase tracking-wider text-stone-500">
                          {lang === 'en' ? grp.titleEn : grp.titleVi}
                        </div>
                        <div className="grid grid-cols-1 gap-1.5">
                          {PALETTE_BLOCKS.filter((b) => b.group === grp.id).map((blk) => (
                            <button
                              key={blk.kind}
                              type="button"
                              draggable
                              onDragStart={(e) => {
                                setDragPayload({ type: 'palette_block', kind: blk.kind });
                                e.dataTransfer.effectAllowed = 'copy';
                              }}
                              onDragEnd={() => {
                                setDragPayload(null);
                                setDropZoneKey(null);
                              }}
                              onClick={() => addBlockToRow(blk.kind)}
                              className={`fc-drag-chip w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl text-xs font-medium text-left cursor-grab active:cursor-grabbing ${
                                blk.kind === 'scene_3d'
                                  ? 'bg-orange-600 text-white border border-orange-600'
                                  : 'fc-surface-muted text-stone-800 dark:text-stone-200'
                              }`}
                            >
                              <span className="flex items-center gap-2 min-w-0 truncate">
                                {blk.kind === 'scene_3d' ? (
                                  <Box className="w-3.5 h-3.5 shrink-0" />
                                ) : (
                                  <GripVertical className="w-3.5 h-3.5 shrink-0 opacity-50" />
                                )}
                                <span className="truncate">
                                  {lang === 'en' ? blk.labelEn : blk.labelVi}
                                </span>
                              </span>
                              <Plus className="w-3.5 h-3.5 shrink-0 opacity-75" />
                            </button>
                          ))}
                        </div>
                      </div>
                    ))}
                  </div>
                ) : (
                  <div className="space-y-3">
                    <div className="text-[10px] font-bold uppercase tracking-wider text-stone-500">
                      {tr(lang, 'Mẫu dựng sẵn (Kéo hoặc bấm)', 'Starter Patterns')}
                    </div>
                    <div className="space-y-1.5">
                      {BUILTIN_PATTERNS.map((pat, i) => (
                        <button
                          key={i}
                          type="button"
                          draggable
                          onDragStart={(e) => {
                            setDragPayload({ type: 'pattern_row', row: pat.row });
                            e.dataTransfer.effectAllowed = 'copy';
                          }}
                          onDragEnd={() => {
                            setDragPayload(null);
                            setDropZoneKey(null);
                          }}
                          onClick={() => insertPatternRow(pat.row)}
                          className="fc-drag-chip w-full p-2.5 rounded-xl fc-surface-muted text-left space-y-1 cursor-grab"
                        >
                          <div className="flex items-center justify-between gap-2">
                            <span className="text-xs font-semibold">
                              {lang === 'en' ? pat.nameEn : pat.nameVi}
                            </span>
                            <Sparkles className="w-3.5 h-3.5 text-orange-600 shrink-0" />
                          </div>
                          <div className="text-[10px] font-mono text-stone-500 uppercase">
                            {pat.row.columns} col · {pat.row.items.map((it) => it.kind).join(' + ')}
                          </div>
                        </button>
                      ))}
                    </div>

                    <div className="pt-2 border-t border-stone-200 dark:border-stone-800 space-y-1.5">
                      <div className="text-[10px] font-bold uppercase tracking-wider text-stone-500">
                        {tr(lang, 'Pattern đã lưu của bạn', 'Your Saved Patterns')} ({savedPatterns.length})
                      </div>
                      {savedPatterns.length === 0 ? (
                        <p className="text-[11px] text-stone-500">
                          {tr(
                            lang,
                            'Bấm biểu tượng lưu trên bất kỳ hàng nào để tái sử dụng nhiều lần.',
                            'Click the bookmark icon on any row to save it here.',
                          )}
                        </p>
                      ) : (
                        savedPatterns.map((pat) => (
                          <div
                            key={pat.id}
                            draggable
                            onDragStart={(e) => {
                              setDragPayload({ type: 'pattern_row', row: pat.row });
                              e.dataTransfer.effectAllowed = 'copy';
                            }}
                            onDragEnd={() => {
                              setDragPayload(null);
                              setDropZoneKey(null);
                            }}
                            className="fc-drag-chip p-2.5 rounded-xl fc-surface-muted flex items-center justify-between gap-2 cursor-grab"
                          >
                            <button
                              type="button"
                              onClick={() => insertPatternRow(pat.row)}
                              className="text-left min-w-0 flex-1 cursor-pointer"
                            >
                              <div className="text-xs font-semibold truncate">{pat.name}</div>
                              <div className="text-[10px] font-mono text-stone-500 truncate">
                                {pat.description}
                              </div>
                            </button>
                            {canManage && (
                              <button
                                type="button"
                                onClick={() => void handleDeletePattern(pat.id)}
                                className="p-1 rounded text-stone-400 hover:text-red-600 cursor-pointer"
                                title={tr(lang, 'Xóa pattern', 'Delete pattern')}
                              >
                                <Trash2 className="w-3.5 h-3.5" />
                              </button>
                            )}
                          </div>
                        ))
                      )}
                    </div>
                  </div>
                )}
              </>
            )}

            {target === 'header' && (
              <div className="space-y-2.5">
                <div className="text-[10px] font-bold uppercase tracking-wider text-stone-500">
                  {tr(lang, 'Kéo thành phần vào Header', 'Drag Widgets into Header')}
                </div>
                {Object.entries(HEADER_WIDGET_META).map(([wKey, meta]) => (
                  <div
                    key={wKey}
                    draggable
                    onDragStart={(e) => {
                      setDragPayload({ type: 'header_widget', widget: wKey });
                      e.dataTransfer.effectAllowed = 'move';
                    }}
                    onDragEnd={() => {
                      setDragPayload(null);
                      setDropZoneKey(null);
                    }}
                    className="fc-drag-chip flex items-center justify-between gap-2 px-3 py-2 rounded-xl fc-surface-muted text-xs font-medium cursor-grab"
                  >
                    <span className="flex items-center gap-2">
                      <GripVertical className="w-3.5 h-3.5 opacity-50" />
                      {lang === 'en' ? meta.labelEn : meta.labelVi}
                    </span>
                    <span className="font-mono text-[10px] text-stone-500">{wKey}</span>
                  </div>
                ))}
              </div>
            )}

            {target === 'footer' && (
              <div className="space-y-3">
                <div className="text-[10px] font-bold uppercase tracking-wider text-stone-500">
                  {tr(lang, 'Bố cục Footer', 'Footer Layout Style')}
                </div>
                <div className="space-y-1.5">
                  {(['columns', 'minimal', 'centered'] as const).map((style) => (
                    <button
                      key={style}
                      type="button"
                      onClick={() =>
                        updateDoc((prev) => ({
                          ...prev,
                          enabled: true,
                          footer: {
                            layoutStyle: style,
                            copyright: prev.footer?.copyright ?? '',
                            showApiLinks: prev.footer?.showApiLinks ?? true,
                            columns: prev.footer?.columns ?? [],
                          },
                        }))
                      }
                      className={`w-full px-3 py-2 rounded-xl text-xs font-semibold text-left capitalize cursor-pointer ${
                        doc.footer?.layoutStyle === style
                          ? 'bg-orange-600 text-white'
                          : 'fc-surface-muted'
                      }`}
                    >
                      {style}
                    </button>
                  ))}
                </div>
                <button
                  type="button"
                  onClick={() =>
                    updateDoc((prev) => {
                      const cols = prev.footer?.columns ?? [];
                      if (cols.length >= 4) return prev;
                      const nextCol: FooterColumnConfig = {
                        id: uid('fcol'),
                        title: tr(lang, `Cột ${cols.length + 1}`, `Column ${cols.length + 1}`),
                        text: '',
                        links: [{ label: tr(lang, 'Trang chủ', 'Home'), url: '/' }],
                      };
                      return {
                        ...prev,
                        enabled: true,
                        footer: {
                          layoutStyle: prev.footer?.layoutStyle ?? 'columns',
                          copyright: prev.footer?.copyright ?? '',
                          showApiLinks: prev.footer?.showApiLinks ?? true,
                          columns: [...cols, nextCol],
                        },
                      };
                    })
                  }
                  className="w-full inline-flex items-center justify-center gap-1.5 px-3 py-2 rounded-xl bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900 text-xs font-semibold cursor-pointer"
                >
                  <Plus className="w-3.5 h-3.5" />
                  {tr(lang, 'Thêm cột Footer (tối đa 4)', 'Add Footer Column (max 4)')}
                </button>
              </div>
            )}
          </aside>

          {/* CENTER PANE: Interactive Drag-and-Drop Canvas */}
          <section className="min-w-0">
            <div className={`mx-auto transition-all duration-200 ${canvasMaxW} space-y-3`}>
              {target === 'home' && (
                <>
                  {doc.rows.map((row, rowIdx) => {
                    const isRowSelected = selectedRowId === row.id && !selectedItemId;
                    const rowBgClass =
                      row.background === 'dark'
                        ? 'bg-[#111318] text-stone-100 border-stone-800'
                        : row.background === 'accent'
                          ? 'bg-orange-600 text-white border-orange-700'
                          : row.background === 'muted'
                            ? 'fc-surface-muted'
                            : row.background === 'surface'
                              ? 'fc-surface'
                              : 'bg-white/55 dark:bg-stone-900/40 border-stone-200/80 dark:border-stone-800';
                    const gridColsClass =
                      row.columns === 4
                        ? 'grid-cols-1 md:grid-cols-4'
                        : row.columns === 3
                          ? 'grid-cols-1 md:grid-cols-3'
                          : row.columns === 2
                            ? 'grid-cols-1 md:grid-cols-2'
                            : 'grid-cols-1';
                    const rowDropKey = `row:${rowIdx}`;

                    return (
                      <div
                        key={row.id}
                        draggable
                        onDragStart={(e) => {
                          if ((e.target as HTMLElement).closest('[data-item-card="1"]')) return;
                          setDragPayload({ type: 'move_row', rowIdx });
                          e.dataTransfer.effectAllowed = 'move';
                        }}
                        onDragOver={(e) => {
                          e.preventDefault();
                          if (dropZoneKey !== rowDropKey) setDropZoneKey(rowDropKey);
                        }}
                        onDrop={(e) => {
                          e.preventDefault();
                          if (!dragPayload) return;
                          if (dragPayload.type === 'move_row') {
                            moveRow(dragPayload.rowIdx, rowIdx);
                          } else if (dragPayload.type === 'palette_block') {
                            addBlockToRow(dragPayload.kind, rowIdx);
                          } else if (dragPayload.type === 'pattern_row') {
                            insertPatternRow(dragPayload.row, rowIdx);
                          } else if (dragPayload.type === 'move_item') {
                            moveItemAcrossRows(dragPayload.fromRowIdx, dragPayload.fromItemIdx, rowIdx);
                          }
                          setDragPayload(null);
                          setDropZoneKey(null);
                        }}
                        onClick={() => {
                          setSelectedRowId(row.id);
                          setSelectedItemId(null);
                          setRightTab('inspector');
                        }}
                        style={
                          row.background === 'custom' && row.customBg
                            ? {
                                backgroundColor: row.customBg,
                                color: row.customText || undefined,
                              }
                            : undefined
                        }
                        className={`rounded-2xl border p-3.5 transition ${rowBgClass} ${
                          isRowSelected ? 'ring-2 ring-orange-500' : ''
                        } ${dropZoneKey === rowDropKey ? 'fc-drop-target' : ''}`}
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2 pb-2.5 mb-3 border-b border-current/10 text-[11px]">
                          <div className="flex items-center gap-2 font-mono">
                            <GripVertical className="w-3.5 h-3.5 opacity-60 cursor-grab" />
                            <span className="font-semibold">
                              {row.label || `Row #${rowIdx + 1}`}
                            </span>
                            <span className="px-1.5 py-0.5 rounded bg-black/10 dark:bg-white/10 text-[10px]">
                              {row.columns} col
                            </span>
                            {(row.hideOnDesktop || row.hideOnTablet || row.hideOnMobile) && (
                              <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-amber-500/20 text-amber-600 dark:text-amber-300 text-[10px]">
                                <EyeOff className="w-3 h-3" />
                                {[
                                  row.hideOnDesktop ? 'D' : '',
                                  row.hideOnTablet ? 'T' : '',
                                  row.hideOnMobile ? 'M' : '',
                                ]
                                  .filter(Boolean)
                                  .join('/')}
                              </span>
                            )}
                          </div>
                          <div
                            className="flex items-center gap-1"
                            onClick={(e) => e.stopPropagation()}
                          >
                            <button
                              type="button"
                              onClick={() => {
                                setSavingPatternRow(row);
                                setPatternName(row.label || `Pattern ${rowIdx + 1}`);
                              }}
                              title={tr(lang, 'Lưu làm Pattern', 'Save as Pattern')}
                              className="p-1 rounded hover:bg-black/10 dark:hover:bg-white/10 cursor-pointer"
                            >
                              <BookmarkPlus className="w-3.5 h-3.5" />
                            </button>
                            <button
                              type="button"
                              onClick={() => duplicateRow(rowIdx)}
                              title={tr(lang, 'Nhân bản hàng', 'Duplicate row')}
                              className="p-1 rounded hover:bg-black/10 dark:hover:bg-white/10 cursor-pointer"
                            >
                              <Copy className="w-3.5 h-3.5" />
                            </button>
                            <button
                              type="button"
                              disabled={rowIdx === 0}
                              onClick={() => moveRow(rowIdx, rowIdx - 1)}
                              className="p-1 rounded hover:bg-black/10 dark:hover:bg-white/10 disabled:opacity-30 cursor-pointer"
                            >
                              <ArrowUp className="w-3.5 h-3.5" />
                            </button>
                            <button
                              type="button"
                              disabled={rowIdx === doc.rows.length - 1}
                              onClick={() => moveRow(rowIdx, rowIdx + 1)}
                              className="p-1 rounded hover:bg-black/10 dark:hover:bg-white/10 disabled:opacity-30 cursor-pointer"
                            >
                              <ArrowDown className="w-3.5 h-3.5" />
                            </button>
                            <button
                              type="button"
                              onClick={() => deleteRow(rowIdx)}
                              className="p-1 rounded text-red-500 hover:bg-red-500/15 cursor-pointer"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          </div>
                        </div>

                        {row.items.length === 0 ? (
                          <div className="py-8 text-center text-xs opacity-60 border border-dashed border-current/25 rounded-xl">
                            {tr(
                              lang,
                              'Kéo thả block từ cột bên trái vào hàng này',
                              'Drag & drop any block from the left palette into this row',
                            )}
                          </div>
                        ) : (
                          <div className={`grid ${gridColsClass} gap-3`}>
                            {row.items.map((item, itemIdx) => {
                              const isSelected = selectedItemId === item.id;
                              const itemDropKey = `item:${rowIdx}:${itemIdx}`;
                              const colSpanClass =
                                item.colSpan === 4
                                  ? 'md:col-span-4'
                                  : item.colSpan === 3
                                    ? 'md:col-span-3'
                                    : item.colSpan === 2
                                      ? 'md:col-span-2'
                                      : 'md:col-span-1';

                              return (
                                <div
                                  key={item.id}
                                  data-item-card="1"
                                  draggable
                                  onDragStart={(e) => {
                                    e.stopPropagation();
                                    setDragPayload({
                                      type: 'move_item',
                                      fromRowIdx: rowIdx,
                                      fromItemIdx: itemIdx,
                                    });
                                    e.dataTransfer.effectAllowed = 'move';
                                  }}
                                  onDragOver={(e) => {
                                    e.preventDefault();
                                    e.stopPropagation();
                                    if (dropZoneKey !== itemDropKey) setDropZoneKey(itemDropKey);
                                  }}
                                  onDrop={(e) => {
                                    e.preventDefault();
                                    e.stopPropagation();
                                    if (!dragPayload) return;
                                    if (dragPayload.type === 'palette_block') {
                                      addBlockToRow(dragPayload.kind, rowIdx, itemIdx);
                                    } else if (dragPayload.type === 'move_item') {
                                      moveItemAcrossRows(
                                        dragPayload.fromRowIdx,
                                        dragPayload.fromItemIdx,
                                        rowIdx,
                                        itemIdx,
                                      );
                                    }
                                    setDragPayload(null);
                                    setDropZoneKey(null);
                                  }}
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    setSelectedRowId(row.id);
                                    setSelectedItemId(item.id);
                                    setRightTab('inspector');
                                  }}
                                  className={`${colSpanClass} rounded-xl border p-3 transition cursor-pointer relative group ${
                                    isSelected
                                      ? 'border-orange-500 ring-2 ring-orange-500/35 bg-white/95 dark:bg-stone-900/95 text-stone-900 dark:text-stone-100'
                                      : 'border-current/15 hover:border-orange-500/60 bg-white/75 dark:bg-stone-950/60 text-stone-900 dark:text-stone-100'
                                  } ${dropZoneKey === itemDropKey ? 'fc-drop-target' : ''}`}
                                >
                                  <div className="flex items-center justify-between gap-2 mb-2 text-[10px] font-mono uppercase tracking-wider text-stone-500">
                                    <span className="inline-flex items-center gap-1 text-orange-600 dark:text-orange-400 font-semibold">
                                      <GripVertical className="w-3 h-3 cursor-grab" />
                                      {item.kind}
                                      {item.colSpan > 1 ? ` · span ${item.colSpan}` : ''}
                                    </span>
                                    <span
                                      className="inline-flex items-center gap-0.5 opacity-80 group-hover:opacity-100"
                                      onClick={(e) => e.stopPropagation()}
                                    >
                                      <button
                                        type="button"
                                        onClick={() => duplicateItem(row.id, itemIdx)}
                                        className="p-1 rounded hover:bg-stone-200 dark:hover:bg-stone-800 cursor-pointer"
                                      >
                                        <Copy className="w-3 h-3" />
                                      </button>
                                      <button
                                        type="button"
                                        onClick={() => deleteItem(row.id, item.id)}
                                        className="p-1 rounded text-red-500 hover:bg-red-500/15 cursor-pointer"
                                      >
                                        <Trash2 className="w-3 h-3" />
                                      </button>
                                    </span>
                                  </div>

                                  {/* Live Visual Preview per Block Type */}
                                  {item.kind === 'scene_3d' ? (
                                    <div className="relative rounded-lg overflow-hidden border border-stone-800">
                                      <ThreeSceneCanvas
                                        preset={(String(item.data.preset ?? 'metallic_torus') as Scene3DPreset)}
                                        primaryColor={String(item.data.primaryColor ?? '#D94E14')}
                                        accentColor={String(item.data.accentColor ?? '#F59E0B')}
                                        bgColor={String(item.data.bgColor ?? '#111318')}
                                        speed={Number(item.data.speed ?? 0.6)}
                                        wireframe={Boolean(item.data.wireframe)}
                                        interactive={item.data.interactive !== false}
                                        height={Math.min(Number(item.data.height ?? 380), 260)}
                                      />
                                      {(String(item.data.title ?? '') || String(item.data.kicker ?? '')) && (
                                        <div className="absolute inset-x-0 bottom-0 p-3 bg-gradient-to-t from-black/85 via-black/45 to-transparent text-white pointer-events-none">
                                          {String(item.data.kicker ?? '') && (
                                            <div className="text-[10px] font-mono uppercase tracking-widest text-orange-400">
                                              {String(item.data.kicker)}
                                            </div>
                                          )}
                                          {String(item.data.title ?? '') && (
                                            <div className="text-sm font-bold leading-snug">
                                              {String(item.data.title)}
                                            </div>
                                          )}
                                        </div>
                                      )}
                                    </div>
                                  ) : item.kind === 'hero' ? (
                                    <div className={`space-y-1.5 text-${item.align}`}>
                                      {String(item.data.kicker ?? '') && (
                                        <div className="text-[10px] font-mono font-bold uppercase tracking-widest text-orange-600">
                                          {String(item.data.kicker)}
                                        </div>
                                      )}
                                      <div className="text-xl font-bold leading-tight">
                                        {String(item.data.headline ?? 'Hero Headline')}
                                      </div>
                                      <p className="text-xs text-stone-500">
                                        {String(item.data.subheadline ?? '')}
                                      </p>
                                      {String(item.data.ctaLabel ?? '') && (
                                        <span className="inline-block mt-1 px-3 py-1 rounded-lg bg-orange-600 text-white text-xs font-semibold">
                                          {String(item.data.ctaLabel)} →
                                        </span>
                                      )}
                                    </div>
                                  ) : item.kind === 'stats' ? (
                                    <div className="grid grid-cols-3 gap-2">
                                      {(
                                        (item.data.items as { value: string; label: string }[] | undefined) ?? []
                                      ).map((st, si) => (
                                        <div
                                          key={si}
                                          className="p-2 rounded-lg fc-surface-muted text-center"
                                        >
                                          <div className="text-sm font-bold font-mono text-orange-600">
                                            {st.value}
                                          </div>
                                          <div className="text-[10px] text-stone-500">{st.label}</div>
                                        </div>
                                      ))}
                                    </div>
                                  ) : item.kind === 'heading' ? (
                                    <div className="text-lg font-bold">
                                      {String(item.data.text ?? 'Heading')}
                                    </div>
                                  ) : item.kind === 'paragraph' ? (
                                    <p className="text-xs text-stone-600 dark:text-stone-300 leading-relaxed">
                                      {String(item.data.text ?? '')}
                                    </p>
                                  ) : item.kind === 'cta' ? (
                                    <div className="p-3 rounded-lg fc-surface-muted space-y-1">
                                      <div className="text-sm font-bold">
                                        {String(item.data.title ?? 'CTA')}
                                      </div>
                                      <p className="text-xs text-stone-500">
                                        {String(item.data.description ?? '')}
                                      </p>
                                    </div>
                                  ) : item.kind === 'divider' ? (
                                    <hr className="border-stone-300 dark:border-stone-700 my-2" />
                                  ) : item.kind === 'spacer' ? (
                                    <div
                                      className="border border-dashed border-stone-300 dark:border-stone-700 rounded flex items-center justify-center text-[10px] font-mono text-stone-400"
                                      style={{ height: `${Math.min(Number(item.data.height ?? 32), 80)}px` }}
                                    >
                                      {Number(item.data.height ?? 32)}px
                                    </div>
                                  ) : (
                                    <div className="text-xs text-stone-600 dark:text-stone-300">
                                      <span className="font-semibold">
                                        {String(
                                          item.data.heading ??
                                            item.data.title ??
                                            item.data.text ??
                                            item.kind,
                                        )}
                                      </span>
                                    </div>
                                  )}
                                </div>
                              );
                            })}
                          </div>
                        )}
                      </div>
                    );
                  })}

                  {/* Bottom Canvas Dropzone to create a new Row */}
                  <div
                    onDragOver={(e) => {
                      e.preventDefault();
                      if (dropZoneKey !== 'new-row') setDropZoneKey('new-row');
                    }}
                    onDragLeave={() => {
                      if (dropZoneKey === 'new-row') setDropZoneKey(null);
                    }}
                    onDrop={(e) => {
                      e.preventDefault();
                      if (!dragPayload) return;
                      if (dragPayload.type === 'palette_block') {
                        addRow(1, [createDefaultItem(dragPayload.kind)]);
                      } else if (dragPayload.type === 'pattern_row') {
                        insertPatternRow(dragPayload.row);
                      } else if (dragPayload.type === 'move_item') {
                        const srcRow = doc.rows[dragPayload.fromRowIdx];
                        const srcItem = srcRow?.items[dragPayload.fromItemIdx];
                        if (srcItem) {
                          updateDoc((prev) => {
                            const rows = prev.rows.map((r) => ({ ...r, items: [...r.items] }));
                            const [moved] = rows[dragPayload.fromRowIdx]?.items.splice(
                              dragPayload.fromItemIdx,
                              1,
                            ) ?? [];
                            if (!moved) return prev;
                            rows.push(createEmptyRow(1, [{ ...moved, colSpan: 1 }]));
                            return { ...prev, rows };
                          });
                        }
                      }
                      setDragPayload(null);
                      setDropZoneKey(null);
                    }}
                    className={`rounded-2xl border-2 border-dashed p-6 text-center transition ${
                      dropZoneKey === 'new-row'
                        ? 'border-orange-500 bg-orange-500/10'
                        : 'border-stone-300 dark:border-stone-700'
                    }`}
                  >
                    <p className="text-xs text-stone-500 mb-3">
                      {tr(
                        lang,
                        'Kéo thả block hoặc Pattern vào đây để tạo hàng mới, hoặc chọn số cột:',
                        'Drop a block or pattern here to create a new row, or choose column count:',
                      )}
                    </p>
                    <div className="inline-flex flex-wrap gap-2 justify-center">
                      {([1, 2, 3, 4] as const).map((cols) => (
                        <button
                          key={cols}
                          type="button"
                          onClick={() => addRow(cols)}
                          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg fc-surface text-xs font-semibold hover:border-orange-500 cursor-pointer"
                        >
                          <Columns2 className="w-3.5 h-3.5 text-orange-600" />
                          {cols} {tr(lang, 'cột', 'col')}
                        </button>
                      ))}
                    </div>
                  </div>
                </>
              )}

              {/* HEADER BUILDER CANVAS */}
              {target === 'header' && doc.header && (
                <div className="fc-surface rounded-2xl p-5 space-y-4">
                  <div className="flex items-center justify-between">
                    <h2 className="text-sm font-bold">
                      {tr(lang, 'Bố cục Header kéo thả (3 vùng)', 'Drag-and-Drop Header Builder (3 Slots)')}
                    </h2>
                    <span className="text-xs font-mono text-stone-500">
                      {doc.header.sticky ? 'sticky' : 'static'}
                    </span>
                  </div>
                  <div className="grid md:grid-cols-3 gap-3">
                    {(
                      [
                        { zone: 'left', labelVi: 'Vùng Trái', labelEn: 'Left Slot', list: doc.header.leftWidgets },
                        { zone: 'center', labelVi: 'Vùng Giữa', labelEn: 'Center Slot', list: doc.header.centerWidgets },
                        { zone: 'right', labelVi: 'Vùng Phải', labelEn: 'Right Slot', list: doc.header.rightWidgets },
                      ] as const
                    ).map((slot) => {
                      const zKey = `hslot:${slot.zone}`;
                      return (
                        <div
                          key={slot.zone}
                          onDragOver={(e) => {
                            e.preventDefault();
                            if (dropZoneKey !== zKey) setDropZoneKey(zKey);
                          }}
                          onDragLeave={() => {
                            if (dropZoneKey === zKey) setDropZoneKey(null);
                          }}
                          onDrop={(e) => {
                            e.preventDefault();
                            if (dragPayload?.type === 'header_widget') {
                              dropHeaderWidget(slot.zone, dragPayload.widget);
                            }
                            setDragPayload(null);
                            setDropZoneKey(null);
                          }}
                          className={`rounded-xl border-2 border-dashed p-3 min-h-28 space-y-2 transition ${
                            dropZoneKey === zKey
                              ? 'border-orange-500 bg-orange-500/10'
                              : 'border-stone-300 dark:border-stone-700'
                          }`}
                        >
                          <div className="text-[11px] font-bold uppercase tracking-wider text-stone-500">
                            {lang === 'en' ? slot.labelEn : slot.labelVi}
                          </div>
                          {slot.list.length === 0 ? (
                            <div className="text-xs text-stone-400 py-3 text-center">
                              {tr(lang, 'Thả widget vào đây', 'Drop widget here')}
                            </div>
                          ) : (
                            <div className="flex flex-wrap gap-1.5">
                              {slot.list.map((w) => (
                                <span
                                  key={w}
                                  draggable
                                  onDragStart={() =>
                                    setDragPayload({
                                      type: 'header_widget',
                                      widget: w,
                                      fromZone: slot.zone,
                                    })
                                  }
                                  className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900 text-xs font-medium cursor-grab"
                                >
                                  {lang === 'en'
                                    ? HEADER_WIDGET_META[w]?.labelEn ?? w
                                    : HEADER_WIDGET_META[w]?.labelVi ?? w}
                                  <button
                                    type="button"
                                    onClick={() => removeHeaderWidget(slot.zone, w)}
                                    className="opacity-70 hover:opacity-100 cursor-pointer"
                                    aria-label={`Remove ${w}`}
                                  >
                                    ×
                                  </button>
                                </span>
                              ))}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                </div>
              )}

              {/* FOOTER BUILDER CANVAS */}
              {target === 'footer' && doc.footer && (
                <div className="fc-surface rounded-2xl p-5 space-y-4">
                  <div className="flex items-center justify-between">
                    <h2 className="text-sm font-bold">
                      {tr(lang, 'Bố cục Footer đa cột', 'Multi-Column Footer Builder')}
                    </h2>
                    <span className="text-xs font-mono uppercase text-orange-600">
                      {doc.footer.layoutStyle}
                    </span>
                  </div>
                  <div className="grid md:grid-cols-2 gap-3">
                    {doc.footer.columns.map((col, colIdx) => (
                      <div key={col.id} className="rounded-xl fc-surface-muted p-3.5 space-y-2.5">
                        <div className="flex items-center justify-between gap-2">
                          <input
                            type="text"
                            value={col.title}
                            onChange={(e) =>
                              updateDoc((prev) => {
                                if (!prev.footer) return prev;
                                const columns = prev.footer.columns.map((c, i) =>
                                  i === colIdx ? { ...c, title: e.target.value } : c,
                                );
                                return { ...prev, footer: { ...prev.footer, columns } };
                              }, false)
                            }
                            className="flex-1 px-2.5 py-1 rounded-lg fc-surface text-xs font-bold"
                          />
                          <button
                            type="button"
                            onClick={() =>
                              updateDoc((prev) => {
                                if (!prev.footer) return prev;
                                return {
                                  ...prev,
                                  footer: {
                                    ...prev.footer,
                                    columns: prev.footer.columns.filter((_, i) => i !== colIdx),
                                  },
                                };
                              })
                            }
                            className="p-1 rounded text-red-500 hover:bg-red-500/15 cursor-pointer"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                        <textarea
                          rows={2}
                          value={col.text}
                          onChange={(e) =>
                            updateDoc((prev) => {
                              if (!prev.footer) return prev;
                              const columns = prev.footer.columns.map((c, i) =>
                                i === colIdx ? { ...c, text: e.target.value } : c,
                              );
                              return { ...prev, footer: { ...prev.footer, columns } };
                            }, false)
                          }
                          placeholder={tr(lang, 'Mô tả ngắn cho cột…', 'Column description…')}
                          className="w-full px-2.5 py-1.5 rounded-lg fc-surface text-xs"
                        />
                        <div className="space-y-1.5">
                          {col.links.map((lk, lkIdx) => (
                            <div key={lkIdx} className="flex gap-1.5">
                              <input
                                type="text"
                                value={lk.label}
                                onChange={(e) =>
                                  updateDoc((prev) => {
                                    if (!prev.footer) return prev;
                                    const columns = prev.footer.columns.map((c, i) =>
                                      i === colIdx
                                        ? {
                                            ...c,
                                            links: c.links.map((l, j) =>
                                              j === lkIdx ? { ...l, label: e.target.value } : l,
                                            ),
                                          }
                                        : c,
                                    );
                                    return { ...prev, footer: { ...prev.footer, columns } };
                                  }, false)
                                }
                                placeholder="Label"
                                className="flex-1 px-2 py-1 rounded fc-surface text-xs"
                              />
                              <input
                                type="text"
                                value={lk.url}
                                onChange={(e) =>
                                  updateDoc((prev) => {
                                    if (!prev.footer) return prev;
                                    const columns = prev.footer.columns.map((c, i) =>
                                      i === colIdx
                                        ? {
                                            ...c,
                                            links: c.links.map((l, j) =>
                                              j === lkIdx ? { ...l, url: e.target.value } : l,
                                            ),
                                          }
                                        : c,
                                    );
                                    return { ...prev, footer: { ...prev.footer, columns } };
                                  }, false)
                                }
                                placeholder="/path"
                                className="flex-1 px-2 py-1 rounded fc-surface text-xs font-mono"
                              />
                              <button
                                type="button"
                                onClick={() =>
                                  updateDoc((prev) => {
                                    if (!prev.footer) return prev;
                                    const columns = prev.footer.columns.map((c, i) =>
                                      i === colIdx
                                        ? { ...c, links: c.links.filter((_, j) => j !== lkIdx) }
                                        : c,
                                    );
                                    return { ...prev, footer: { ...prev.footer, columns } };
                                  })
                                }
                                className="px-1.5 text-red-500 cursor-pointer"
                              >
                                ×
                              </button>
                            </div>
                          ))}
                          <button
                            type="button"
                            onClick={() =>
                              updateDoc((prev) => {
                                if (!prev.footer) return prev;
                                const columns = prev.footer.columns.map((c, i) =>
                                  i === colIdx
                                    ? { ...c, links: [...c.links, { label: 'Link', url: '/' }] }
                                    : c,
                                );
                                return { ...prev, footer: { ...prev.footer, columns } };
                              })
                            }
                            className="text-[11px] font-semibold text-orange-600 hover:underline cursor-pointer"
                          >
                            + {tr(lang, 'Thêm liên kết', 'Add link')}
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </section>

          {/* RIGHT PANE: Properties Inspector / Design Tokens / Custom CSS */}
          <aside className="fc-surface rounded-2xl p-3.5 space-y-3 xl:sticky xl:top-4 max-h-[calc(100vh-7rem)] overflow-y-auto">
            <div className="grid grid-cols-3 gap-1 p-0.5 rounded-lg fc-surface-muted text-[11px]">
              {(
                [
                  { k: 'inspector', icon: Layers, vi: 'Thuộc tính', en: 'Props' },
                  { k: 'tokens', icon: Palette, vi: 'Tokens', en: 'Tokens' },
                  { k: 'css', icon: Code2, vi: 'CSS', en: 'CSS' },
                ] as const
              ).map(({ k, icon: Icon, vi, en }) => (
                <button
                  key={k}
                  type="button"
                  onClick={() => setRightTab(k)}
                  className={`inline-flex items-center justify-center gap-1 py-1.5 rounded-md font-semibold cursor-pointer ${
                    rightTab === k
                      ? 'bg-stone-900 text-white dark:bg-stone-100 dark:text-stone-900'
                      : 'text-stone-500'
                  }`}
                >
                  <Icon className="w-3 h-3" />
                  {lang === 'en' ? en : vi}
                </button>
              ))}
            </div>

            {rightTab === 'inspector' && (
              <div className="space-y-3 text-xs">
                {target === 'header' && doc.header && (
                  <div className="space-y-2.5">
                    <div className="font-bold text-stone-700 dark:text-stone-200">
                      {tr(lang, 'Tùy chọn Header', 'Header Options')}
                    </div>
                    <label className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={doc.header.sticky}
                        onChange={(e) => updateHeader({ sticky: e.target.checked })}
                      />
                      <span>{tr(lang, 'Cố định khi cuộn (Sticky)', 'Sticky on scroll')}</span>
                    </label>
                    <label className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={doc.header.showTagline}
                        onChange={(e) => updateHeader({ showTagline: e.target.checked })}
                      />
                      <span>{tr(lang, 'Hiển thị khẩu hiệu cạnh Logo', 'Show tagline beside brand')}</span>
                    </label>
                    <label className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={doc.header.showLangSwitch}
                        onChange={(e) => updateHeader({ showLangSwitch: e.target.checked })}
                      />
                      <span>{tr(lang, 'Hiện chuyển đổi VI/EN', 'Show VI/EN switcher')}</span>
                    </label>
                    <label className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={doc.header.showThemeToggle}
                        onChange={(e) => updateHeader({ showThemeToggle: e.target.checked })}
                      />
                      <span>{tr(lang, 'Hiện nút Dark Mode', 'Show Dark Mode toggle')}</span>
                    </label>
                    <label className="block space-y-1">
                      <span className="text-stone-500">{tr(lang, 'Nhãn nút CTA', 'CTA Button Label')}</span>
                      <input
                        type="text"
                        value={doc.header.ctaLabel}
                        onChange={(e) => updateHeader({ ctaLabel: e.target.value })}
                        className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                      />
                    </label>
                    <label className="block space-y-1">
                      <span className="text-stone-500">{tr(lang, 'Đường dẫn CTA', 'CTA Button URL')}</span>
                      <input
                        type="text"
                        value={doc.header.ctaUrl}
                        onChange={(e) => updateHeader({ ctaUrl: e.target.value })}
                        className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                      />
                    </label>
                  </div>
                )}

                {target === 'footer' && doc.footer && (
                  <div className="space-y-2.5">
                    <div className="font-bold text-stone-700 dark:text-stone-200">
                      {tr(lang, 'Tùy chọn Footer', 'Footer Options')}
                    </div>
                    <label className="block space-y-1">
                      <span className="text-stone-500">{tr(lang, 'Bản quyền (Copyright)', 'Copyright Notice')}</span>
                      <input
                        type="text"
                        value={doc.footer.copyright}
                        onChange={(e) =>
                          updateDoc((prev) => ({
                            ...prev,
                            footer: prev.footer
                              ? { ...prev.footer, copyright: e.target.value }
                              : prev.footer,
                          }), false)
                        }
                        className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                      />
                    </label>
                    <label className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={doc.footer.showApiLinks}
                        onChange={(e) =>
                          updateDoc((prev) => ({
                            ...prev,
                            footer: prev.footer
                              ? { ...prev.footer, showApiLinks: e.target.checked }
                              : prev.footer,
                          }))
                        }
                      />
                      <span>{tr(lang, 'Hiển thị liên kết OpenAPI & healthz', 'Show OpenAPI & healthz links')}</span>
                    </label>
                  </div>
                )}

                {target === 'home' && selectedRow && selectedItem && (
                  <div className="space-y-3">
                    <div className="flex items-center justify-between pb-2 border-b border-stone-200 dark:border-stone-800">
                      <span className="font-mono font-bold uppercase text-orange-600">
                        {selectedItem.kind}
                      </span>
                      <button
                        type="button"
                        onClick={() => setSelectedItemId(null)}
                        className="text-[11px] text-stone-500 hover:text-orange-600 cursor-pointer"
                      >
                        {tr(lang, '← Sửa Hàng', '← Edit Row')}
                      </button>
                    </div>

                    <div className="grid grid-cols-2 gap-2">
                      <label className="block space-y-1">
                        <span className="text-stone-500">{tr(lang, 'Chiếm số cột', 'Col Span')}</span>
                        <select
                          value={selectedItem.colSpan}
                          onChange={(e) =>
                            updateItem(selectedRow.id, selectedItem.id, {
                              colSpan: Number(e.target.value),
                            })
                          }
                          className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                        >
                          {Array.from({ length: selectedRow.columns }, (_, i) => i + 1).map((n) => (
                            <option key={n} value={n}>
                              {n} / {selectedRow.columns}
                            </option>
                          ))}
                        </select>
                      </label>
                      <label className="block space-y-1">
                        <span className="text-stone-500">{tr(lang, 'Căn lề', 'Align')}</span>
                        <select
                          value={selectedItem.align}
                          onChange={(e) =>
                            updateItem(selectedRow.id, selectedItem.id, {
                              align: e.target.value as 'left' | 'center' | 'right',
                            })
                          }
                          className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                        >
                          <option value="left">Left</option>
                          <option value="center">Center</option>
                          <option value="right">Right</option>
                        </select>
                      </label>
                    </div>

                    {selectedItem.kind === 'scene_3d' && (
                      <div className="space-y-2.5 pt-1">
                        <label className="block space-y-1">
                          <span className="text-stone-500">{tr(lang, 'Mẫu cảnh 3D', '3D Preset')}</span>
                          <select
                            value={String(selectedItem.data.preset ?? 'metallic_torus')}
                            onChange={(e) =>
                              updateItemData(selectedRow.id, selectedItem.id, {
                                preset: e.target.value,
                              })
                            }
                            className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                          >
                            {SCENE_3D_PRESETS.map((p) => (
                              <option key={p.id} value={p.id}>
                                {lang === 'en' ? p.labelEn : p.labelVi}
                              </option>
                            ))}
                          </select>
                        </label>
                        <div className="grid grid-cols-3 gap-1.5">
                          {(
                            [
                              { k: 'primaryColor', lbl: 'Main' },
                              { k: 'accentColor', lbl: 'Rim' },
                              { k: 'bgColor', lbl: 'Stage' },
                            ] as const
                          ).map((c) => (
                            <label key={c.k} className="block space-y-1 text-center">
                              <span className="text-[10px] text-stone-500">{c.lbl}</span>
                              <input
                                type="color"
                                value={String(selectedItem.data[c.k] ?? '#D94E14')}
                                onChange={(e) =>
                                  updateItemData(selectedRow.id, selectedItem.id, {
                                    [c.k]: e.target.value,
                                  })
                                }
                                className="w-full h-8 rounded cursor-pointer border border-stone-300 dark:border-stone-700"
                              />
                            </label>
                          ))}
                        </div>
                        <div className="grid grid-cols-2 gap-2">
                          <label className="block space-y-1">
                            <span className="text-stone-500">{tr(lang, 'Chiều cao (px)', 'Height')}</span>
                            <input
                              type="number"
                              min={180}
                              max={760}
                              step={20}
                              value={Number(selectedItem.data.height ?? 400)}
                              onChange={(e) =>
                                updateItemData(selectedRow.id, selectedItem.id, {
                                  height: Number(e.target.value),
                                })
                              }
                              className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                            />
                          </label>
                          <label className="block space-y-1">
                            <span className="text-stone-500">
                              {tr(lang, 'Tốc độ', 'Speed')} ({Number(selectedItem.data.speed ?? 0.6).toFixed(1)}x)
                            </span>
                            <input
                              type="range"
                              min={0}
                              max={2.5}
                              step={0.1}
                              value={Number(selectedItem.data.speed ?? 0.6)}
                              onChange={(e) =>
                                updateItemData(selectedRow.id, selectedItem.id, {
                                  speed: Number(e.target.value),
                                })
                              }
                              className="w-full accent-orange-600 mt-1.5"
                            />
                          </label>
                        </div>
                        <label className="flex items-center gap-2">
                          <input
                            type="checkbox"
                            checked={Boolean(selectedItem.data.wireframe)}
                            onChange={(e) =>
                              updateItemData(selectedRow.id, selectedItem.id, {
                                wireframe: e.target.checked,
                              })
                            }
                          />
                          <span>Wireframe</span>
                        </label>
                        <label className="flex items-center gap-2">
                          <input
                            type="checkbox"
                            checked={selectedItem.data.interactive !== false}
                            onChange={(e) =>
                              updateItemData(selectedRow.id, selectedItem.id, {
                                interactive: e.target.checked,
                              })
                            }
                          />
                          <span>{tr(lang, 'Kéo chuột xoay 3D', 'Drag to orbit')}</span>
                        </label>
                        {(
                          [
                            ['kicker', 'Kicker'],
                            ['title', tr(lang, 'Tiêu đề phủ', 'Overlay Title')],
                            ['subtitle', tr(lang, 'Mô tả', 'Subtitle')],
                            ['ctaLabel', 'CTA Label'],
                            ['ctaUrl', 'CTA URL'],
                          ] as const
                        ).map(([k, lbl]) => (
                          <label key={k} className="block space-y-1">
                            <span className="text-stone-500">{lbl}</span>
                            <input
                              type="text"
                              value={String(selectedItem.data[k] ?? '')}
                              onChange={(e) =>
                                updateItemData(selectedRow.id, selectedItem.id, {
                                  [k]: e.target.value,
                                })
                              }
                              className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                            />
                          </label>
                        ))}
                      </div>
                    )}

                    {selectedItem.kind === 'hero' && (
                      <div className="space-y-2">
                        {(
                          [
                            ['kicker', 'Kicker'],
                            ['headline', tr(lang, 'Tiêu đề chính', 'Headline')],
                            ['subheadline', tr(lang, 'Mô tả ngắn', 'Subheadline')],
                            ['ctaLabel', 'CTA Label'],
                            ['ctaUrl', 'CTA URL'],
                          ] as const
                        ).map(([k, lbl]) => (
                          <label key={k} className="block space-y-1">
                            <span className="text-stone-500">{lbl}</span>
                            <input
                              type="text"
                              value={String(selectedItem.data[k] ?? '')}
                              onChange={(e) =>
                                updateItemData(selectedRow.id, selectedItem.id, {
                                  [k]: e.target.value,
                                })
                              }
                              className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                            />
                          </label>
                        ))}
                      </div>
                    )}

                    {(selectedItem.kind === 'heading' ||
                      selectedItem.kind === 'paragraph' ||
                      selectedItem.kind === 'quote' ||
                      selectedItem.kind === 'callout') && (
                      <div className="space-y-2">
                        {selectedItem.kind === 'heading' && (
                          <select
                            value={Number(selectedItem.data.level ?? 2)}
                            onChange={(e) =>
                              updateItemData(selectedRow.id, selectedItem.id, {
                                level: Number(e.target.value),
                              })
                            }
                            className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                          >
                            <option value={1}>H1</option>
                            <option value={2}>H2</option>
                            <option value={3}>H3</option>
                            <option value={4}>H4</option>
                          </select>
                        )}
                        {selectedItem.kind === 'callout' && (
                          <input
                            type="text"
                            value={String(selectedItem.data.title ?? '')}
                            onChange={(e) =>
                              updateItemData(selectedRow.id, selectedItem.id, {
                                title: e.target.value,
                              })
                            }
                            placeholder="Title"
                            className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                          />
                        )}
                        <textarea
                          rows={4}
                          value={String(selectedItem.data.text ?? '')}
                          onChange={(e) =>
                            updateItemData(selectedRow.id, selectedItem.id, {
                              text: e.target.value,
                            })
                          }
                          className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                        />
                        {selectedItem.kind === 'quote' && (
                          <input
                            type="text"
                            value={String(selectedItem.data.author ?? '')}
                            onChange={(e) =>
                              updateItemData(selectedRow.id, selectedItem.id, {
                                author: e.target.value,
                              })
                            }
                            placeholder="Author"
                            className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                          />
                        )}
                      </div>
                    )}

                    {selectedItem.kind === 'cta' && (
                      <div className="space-y-2">
                        {(
                          [
                            ['title', 'Title'],
                            ['description', 'Description'],
                            ['buttonLabel', 'Button Label'],
                            ['buttonUrl', 'Button URL'],
                          ] as const
                        ).map(([k, lbl]) => (
                          <label key={k} className="block space-y-1">
                            <span className="text-stone-500">{lbl}</span>
                            <input
                              type="text"
                              value={String(selectedItem.data[k] ?? '')}
                              onChange={(e) =>
                                updateItemData(selectedRow.id, selectedItem.id, {
                                  [k]: e.target.value,
                                })
                              }
                              className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                            />
                          </label>
                        ))}
                      </div>
                    )}

                    {selectedItem.kind === 'image' && (
                      <div className="space-y-2">
                        {(
                          [
                            ['url', 'Image URL (/media/...)'],
                            ['alt', 'Alt Text'],
                            ['caption', 'Caption'],
                          ] as const
                        ).map(([k, lbl]) => (
                          <label key={k} className="block space-y-1">
                            <span className="text-stone-500">{lbl}</span>
                            <input
                              type="text"
                              value={String(selectedItem.data[k] ?? '')}
                              onChange={(e) =>
                                updateItemData(selectedRow.id, selectedItem.id, {
                                  [k]: e.target.value,
                                })
                              }
                              className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                            />
                          </label>
                        ))}
                      </div>
                    )}

                    {selectedItem.kind === 'recent_entries' && (
                      <div className="space-y-2">
                        <label className="block space-y-1">
                          <span className="text-stone-500">{tr(lang, 'Tiêu đề mục', 'Section Heading')}</span>
                          <input
                            type="text"
                            value={String(selectedItem.data.heading ?? '')}
                            onChange={(e) =>
                              updateItemData(selectedRow.id, selectedItem.id, {
                                heading: e.target.value,
                              })
                            }
                            className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                          />
                        </label>
                        <label className="block space-y-1">
                          <span className="text-stone-500">{tr(lang, 'Số bài hiển thị', 'Max Entries')}</span>
                          <input
                            type="number"
                            min={1}
                            max={12}
                            value={Number(selectedItem.data.limit ?? 6)}
                            onChange={(e) =>
                              updateItemData(selectedRow.id, selectedItem.id, {
                                limit: Number(e.target.value),
                              })
                            }
                            className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                          />
                        </label>
                      </div>
                    )}

                    {selectedItem.kind === 'active_modules' && (
                      <label className="block space-y-1">
                        <span className="text-stone-500">{tr(lang, 'Tiêu đề mục', 'Section Heading')}</span>
                        <input
                          type="text"
                          value={String(selectedItem.data.heading ?? '')}
                          onChange={(e) =>
                            updateItemData(selectedRow.id, selectedItem.id, {
                              heading: e.target.value,
                            })
                          }
                          className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                        />
                      </label>
                    )}

                    {selectedItem.kind === 'spacer' && (
                      <label className="block space-y-1">
                        <span className="text-stone-500">Height (px)</span>
                        <input
                          type="number"
                          min={8}
                          max={240}
                          value={Number(selectedItem.data.height ?? 40)}
                          onChange={(e) =>
                            updateItemData(selectedRow.id, selectedItem.id, {
                              height: Number(e.target.value),
                            })
                          }
                          className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                        />
                      </label>
                    )}

                    {selectedItem.kind === 'html' && (
                      <textarea
                        rows={5}
                        value={String(selectedItem.data.html ?? '')}
                        onChange={(e) =>
                          updateItemData(selectedRow.id, selectedItem.id, { html: e.target.value })
                        }
                        className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                      />
                    )}

                    {selectedItem.kind === 'code' && (
                      <textarea
                        rows={5}
                        value={String(selectedItem.data.code ?? '')}
                        onChange={(e) =>
                          updateItemData(selectedRow.id, selectedItem.id, { code: e.target.value })
                        }
                        className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                      />
                    )}

                    {(selectedItem.kind === 'services' ||
                      selectedItem.kind === 'pricing' ||
                      selectedItem.kind === 'faq' ||
                      selectedItem.kind === 'stats' ||
                      selectedItem.kind === 'contact_form') && (
                      <div className="space-y-2">
                        <label className="block space-y-1">
                          <span className="text-stone-500">{tr(lang, 'Tiêu đề mục', 'Heading')}</span>
                          <input
                            type="text"
                            value={String(selectedItem.data.heading ?? '')}
                            onChange={(e) =>
                              updateItemData(selectedRow.id, selectedItem.id, {
                                heading: e.target.value,
                              })
                            }
                            className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                          />
                        </label>
                        <label className="block space-y-1">
                          <span className="text-stone-500">
                            {tr(lang, 'Dữ liệu JSON block', 'Block Data JSON')}
                          </span>
                          <textarea
                            rows={6}
                            defaultValue={JSON.stringify(selectedItem.data, null, 2)}
                            key={selectedItem.id}
                            onBlur={(e) => {
                              try {
                                const parsed = JSON.parse(e.target.value) as Record<string, unknown>;
                                updateItem(selectedRow.id, selectedItem.id, { data: parsed });
                              } catch {
                                // ignore invalid intermediate JSON
                              }
                            }}
                            className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono text-[11px]"
                          />
                        </label>
                      </div>
                    )}
                  </div>
                )}

                {target === 'home' && selectedRow && !selectedItem && (
                  <div className="space-y-2.5">
                    <div className="font-bold text-stone-700 dark:text-stone-200 pb-1.5 border-b border-stone-200 dark:border-stone-800">
                      {tr(lang, 'Thuộc tính Hàng (Row)', 'Row Layout Settings')}
                    </div>
                    <label className="block space-y-1">
                      <span className="text-stone-500">{tr(lang, 'Tên phần', 'Section Label')}</span>
                      <input
                        type="text"
                        value={selectedRow.label}
                        onChange={(e) => updateRow(selectedRow.id, { label: e.target.value })}
                        className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                      />
                    </label>
                    <div className="grid grid-cols-2 gap-2">
                      <label className="block space-y-1">
                        <span className="text-stone-500">{tr(lang, 'Số cột', 'Columns')}</span>
                        <select
                          value={selectedRow.columns}
                          onChange={(e) =>
                            updateRow(selectedRow.id, {
                              columns: Number(e.target.value) as 1 | 2 | 3 | 4,
                            })
                          }
                          className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                        >
                          <option value={1}>1</option>
                          <option value={2}>2</option>
                          <option value={3}>3</option>
                          <option value={4}>4</option>
                        </select>
                      </label>
                      <label className="block space-y-1">
                        <span className="text-stone-500">{tr(lang, 'Khoảng cách', 'Gap')}</span>
                        <select
                          value={selectedRow.gap}
                          onChange={(e) =>
                            updateRow(selectedRow.id, {
                              gap: e.target.value as LayoutRow['gap'],
                            })
                          }
                          className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                        >
                          <option value="none">None</option>
                          <option value="sm">Small</option>
                          <option value="md">Medium</option>
                          <option value="lg">Large</option>
                        </select>
                      </label>
                    </div>
                    <div className="grid grid-cols-2 gap-2">
                      <label className="block space-y-1">
                        <span className="text-stone-500">{tr(lang, 'Đệm dọc', 'Padding Y')}</span>
                        <select
                          value={selectedRow.paddingY}
                          onChange={(e) =>
                            updateRow(selectedRow.id, {
                              paddingY: e.target.value as LayoutRow['paddingY'],
                            })
                          }
                          className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                        >
                          <option value="none">None</option>
                          <option value="sm">Small</option>
                          <option value="md">Medium</option>
                          <option value="lg">Large</option>
                          <option value="xl">XL</option>
                        </select>
                      </label>
                      <label className="block space-y-1">
                        <span className="text-stone-500">{tr(lang, 'Bo góc', 'Radius')}</span>
                        <select
                          value={selectedRow.radius}
                          onChange={(e) =>
                            updateRow(selectedRow.id, {
                              radius: e.target.value as LayoutRow['radius'],
                            })
                          }
                          className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                        >
                          <option value="none">None</option>
                          <option value="sm">Small</option>
                          <option value="md">Medium</option>
                          <option value="lg">Large</option>
                        </select>
                      </label>
                    </div>
                    <label className="block space-y-1">
                      <span className="text-stone-500">{tr(lang, 'Nền hàng', 'Row Background')}</span>
                      <select
                        value={selectedRow.background}
                        onChange={(e) =>
                          updateRow(selectedRow.id, {
                            background: e.target.value as LayoutRow['background'],
                          })
                        }
                        className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                      >
                        <option value="transparent">Transparent</option>
                        <option value="surface">Surface</option>
                        <option value="muted">Muted</option>
                        <option value="dark">Obsidian Dark</option>
                        <option value="accent">Brand Accent</option>
                        <option value="custom">Custom HEX</option>
                      </select>
                    </label>
                    {selectedRow.background === 'custom' && (
                      <div className="grid grid-cols-2 gap-2">
                        <label className="block space-y-1">
                          <span className="text-stone-500">BG Color</span>
                          <input
                            type="color"
                            value={selectedRow.customBg || '#ffffff'}
                            onChange={(e) =>
                              updateRow(selectedRow.id, { customBg: e.target.value })
                            }
                            className="w-full h-8 rounded cursor-pointer"
                          />
                        </label>
                        <label className="block space-y-1">
                          <span className="text-stone-500">Text Color</span>
                          <input
                            type="color"
                            value={selectedRow.customText || '#161513'}
                            onChange={(e) =>
                              updateRow(selectedRow.id, { customText: e.target.value })
                            }
                            className="w-full h-8 rounded cursor-pointer"
                          />
                        </label>
                      </div>
                    )}
                    <div className="pt-2 border-t border-stone-200 dark:border-stone-800 space-y-1.5">
                      <div className="text-[10px] font-bold uppercase tracking-wider text-stone-500">
                        {tr(lang, 'Hiển thị theo thiết bị', 'Responsive Visibility')}
                      </div>
                      <label className="flex items-center gap-2">
                        <input
                          type="checkbox"
                          checked={selectedRow.hideOnDesktop}
                          onChange={(e) =>
                            updateRow(selectedRow.id, { hideOnDesktop: e.target.checked })
                          }
                        />
                        <span>{tr(lang, 'Ẩn trên Desktop', 'Hide on Desktop')}</span>
                      </label>
                      <label className="flex items-center gap-2">
                        <input
                          type="checkbox"
                          checked={selectedRow.hideOnTablet}
                          onChange={(e) =>
                            updateRow(selectedRow.id, { hideOnTablet: e.target.checked })
                          }
                        />
                        <span>{tr(lang, 'Ẩn trên Tablet', 'Hide on Tablet')}</span>
                      </label>
                      <label className="flex items-center gap-2">
                        <input
                          type="checkbox"
                          checked={selectedRow.hideOnMobile}
                          onChange={(e) =>
                            updateRow(selectedRow.id, { hideOnMobile: e.target.checked })
                          }
                        />
                        <span>{tr(lang, 'Ẩn trên Mobile', 'Hide on Mobile')}</span>
                      </label>
                    </div>
                  </div>
                )}

                {target === 'home' && !selectedRow && (
                  <p className="text-stone-500 py-6 text-center">
                    {tr(
                      lang,
                      'Chọn một hàng hoặc block trên khung giữa để chỉnh thuộc tính.',
                      'Click any row or block on the canvas to inspect its properties.',
                    )}
                  </p>
                )}
              </div>
            )}

            {rightTab === 'tokens' && (
              <div className="space-y-2.5 text-xs">
                <div className="font-bold text-stone-700 dark:text-stone-200">
                  {tr(lang, 'Design Tokens của Theme', 'Theme Design Tokens')}
                </div>
                {!activeThemeObj || activeThemeObj.customizer.length === 0 ? (
                  <p className="text-stone-500">
                    {tr(lang, 'Theme này chưa khai báo token tùy chỉnh.', 'No customizer tokens declared.')}
                  </p>
                ) : (
                  activeThemeObj.customizer.map((f) => {
                    const val = tokenValues[f.key] ?? f.default;
                    return (
                      <label key={f.key} className="block space-y-1">
                        <span className="text-stone-500">
                          {lang === 'en' ? f.labelEn || f.key : f.labelVi || f.key}
                        </span>
                        {f.fieldType === 'color' ? (
                          <div className="flex items-center gap-2">
                            <input
                              type="color"
                              value={val}
                              onChange={(e) => {
                                setTokenValues((prev) => ({ ...prev, [f.key]: e.target.value }));
                                setTokensDirty(true);
                              }}
                              className="w-8 h-8 rounded cursor-pointer border border-stone-300 dark:border-stone-700"
                            />
                            <input
                              type="text"
                              value={val}
                              onChange={(e) => {
                                setTokenValues((prev) => ({ ...prev, [f.key]: e.target.value }));
                                setTokensDirty(true);
                              }}
                              className="flex-1 px-2 py-1 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent font-mono"
                            />
                          </div>
                        ) : f.fieldType === 'select' ? (
                          <select
                            value={val}
                            onChange={(e) => {
                              setTokenValues((prev) => ({ ...prev, [f.key]: e.target.value }));
                              setTokensDirty(true);
                            }}
                            className="w-full px-2 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
                          >
                            {f.options.map((opt) => (
                              <option key={opt} value={opt}>
                                {opt}
                              </option>
                            ))}
                          </select>
                        ) : f.fieldType === 'range' ? (
                          <div className="flex items-center gap-2">
                            <input
                              type="range"
                              min={f.min ?? 0}
                              max={f.max ?? 100}
                              value={val}
                              onChange={(e) => {
                                setTokenValues((prev) => ({ ...prev, [f.key]: e.target.value }));
                                setTokensDirty(true);
                              }}
                              className="flex-1 accent-orange-600"
                            />
                            <span className="font-mono text-[11px] w-12 text-right">
                              {val}
                              {f.cssUnit ?? ''}
                            </span>
                          </div>
                        ) : f.fieldType === 'boolean' ? (
                          <label className="inline-flex items-center gap-2 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={val === 'true' || val === '1'}
                              onChange={(e) => {
                                setTokenValues((prev) => ({
                                  ...prev,
                                  [f.key]: e.target.checked ? 'true' : 'false',
                                }));
                                setTokensDirty(true);
                              }}
                              className="accent-orange-600"
                            />
                            <span className="font-mono text-[11px]">{val}</span>
                          </label>
                        ) : (
                          <input
                            type="text"
                            value={val}
                            onChange={(e) => {
                              setTokenValues((prev) => ({ ...prev, [f.key]: e.target.value }));
                              setTokensDirty(true);
                            }}
                            className="w-full px-2.5 py-1.5 rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
                          />
                        )}
                      </label>
                    );
                  })
                )}
              </div>
            )}

            {rightTab === 'css' && (
              <div className="space-y-2 text-xs">
                <div className="font-bold text-stone-700 dark:text-stone-200">
                  {tr(lang, 'CSS Tùy chỉnh (Đã lọc bảo mật)', 'Custom CSS (Server-Sanitized)')}
                </div>
                <textarea
                  rows={12}
                  value={doc.customCss}
                  onChange={(e) =>
                    updateDoc((prev) => ({ ...prev, customCss: e.target.value }), false)
                  }
                  placeholder=".fc-vb-hero h1 { letter-spacing: -0.04em; }"
                  className="w-full px-2.5 py-2 rounded-xl border border-stone-300 dark:border-stone-700 bg-stone-950 text-stone-100 font-mono text-[11px]"
                />
                <p className="text-[11px] text-stone-500 leading-relaxed">
                  {tr(
                    lang,
                    'Tối đa 32 KiB. Server Rust chặn tự động @import, javascript:, url(http...) và đóng thẻ </style>.',
                    'Max 32 KiB. The Rust server blocks @import, javascript:, remote url(...), and </style> breakouts.',
                  )}
                </p>
              </div>
            )}
          </aside>
        </div>
      )}
    </div>
  );
}
