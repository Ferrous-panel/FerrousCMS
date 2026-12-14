import { FormEvent, useCallback, useEffect, useState } from 'react';
import { ArrowDown, ArrowUp, Plus, Save, Trash2 } from 'lucide-react';
import {
  apiRequest,
  hasPermission,
  MenuItemNode,
  MenuRecord,
  PublicUser,
} from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  user: PublicUser;
}

export function MenusPage({ lang, user }: Props) {
  const [menus, setMenus] = useState<MenuRecord[]>([]);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [slug, setSlug] = useState('main-header');
  const [name, setName] = useState('Main Header');
  const [location, setLocation] = useState('header');
  const [locale, setLocale] = useState<'vi' | 'en'>('vi');
  const [items, setItems] = useState<MenuItemNode[]>([]);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const canManage = hasPermission(user, 'menus.manage');

  const loadMenus = useCallback(async () => {
    try {
      const list = await apiRequest<MenuRecord[]>('GET', '/api/v1/menus');
      setMenus(list);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load menus');
    }
  }, []);

  useEffect(() => {
    void loadMenus();
  }, [loadMenus]);

  function startNew() {
    setEditingId(null);
    setSlug('');
    setName('');
    setLocation('header');
    setLocale(lang);
    setItems([
      {
        id: `mi_${Date.now().toString(36)}`,
        label: tr(lang, 'Trang chủ', 'Home'),
        url: '/',
        openInNewTab: false,
        children: [],
      },
    ]);
    setError('');
    setNotice('');
  }

  function startEdit(m: MenuRecord) {
    setEditingId(m.id);
    setSlug(m.slug);
    setName(m.name);
    setLocation(m.location);
    setLocale(m.locale === 'en' ? 'en' : 'vi');
    setItems(m.items);
    setError('');
    setNotice('');
  }

  function addItem() {
    setItems((prev) => [
      ...prev,
      {
        id: `mi_${Date.now().toString(36)}_${prev.length}`,
        label: '',
        url: '/',
        openInNewTab: false,
        children: [],
      },
    ]);
  }

  function moveItem(from: number, to: number) {
    if (to < 0 || to >= items.length) return;
    const next = [...items];
    const [picked] = next.splice(from, 1);
    if (!picked) return;
    next.splice(to, 0, picked);
    setItems(next);
  }

  async function saveMenu(e: FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    try {
      const payload = { slug, name, location, locale, items };
      if (editingId) {
        await apiRequest<MenuRecord>('PUT', `/api/v1/menus/${editingId}`, payload);
        setNotice(tr(lang, 'Đã cập nhật menu.', 'Menu updated.'));
      } else {
        const created = await apiRequest<MenuRecord>('POST', '/api/v1/menus', payload);
        setEditingId(created.id);
        setNotice(tr(lang, 'Đã tạo menu mới.', 'Menu created.'));
      }
      await loadMenus();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Save failed');
    }
  }

  async function handleDelete(id: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/menus/${id}`);
      if (editingId === id) startNew();
      await loadMenus();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete failed');
    }
  }

  return (
    <div className="max-w-6xl space-y-6">
      <div className="flex items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">
            {tr(lang, 'Quản lý Menu điều hướng', 'Navigation Menus')}
          </h1>
          <p className="text-sm text-slate-500">
            {tr(
              lang,
              'Tạo menu header, footer, mobile hoặc sidebar theo từng ngôn ngữ (tự hiển thị trên website SSR).',
              'Manage header, footer, mobile, and sidebar menus per locale (rendered live on public SSR pages).',
            )}
          </p>
        </div>
        {canManage && (
          <button
            type="button"
            onClick={startNew}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer"
          >
            <Plus className="w-4 h-4" />
            {tr(lang, 'Tạo menu mới', 'New Menu')}
          </button>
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

      <div className="grid lg:grid-cols-5 gap-6">
        <div className="lg:col-span-2 space-y-2.5">
          {menus.length === 0 ? (
            <div className="p-6 text-center text-sm text-slate-500 rounded-xl border border-dashed border-slate-300 dark:border-slate-700">
              {tr(lang, 'Chưa có menu nào.', 'No menus created yet.')}
            </div>
          ) : (
            menus.map((m) => (
              <div
                key={m.id}
                className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 flex items-center justify-between gap-2"
              >
                <div>
                  <div className="font-semibold text-sm">{m.name}</div>
                  <div className="text-xs font-mono text-slate-500">
                    {m.location} · {m.locale.toUpperCase()} · {m.items.length} items
                  </div>
                </div>
                {canManage && (
                  <div className="flex gap-1.5">
                    <button
                      type="button"
                      onClick={() => startEdit(m)}
                      className="px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 text-xs cursor-pointer"
                    >
                      {tr(lang, 'Sửa', 'Edit')}
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleDelete(m.id)}
                      className="p-1.5 rounded-lg border border-red-200 text-red-600 cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                )}
              </div>
            ))
          )}
        </div>

        {canManage && (
          <form
            onSubmit={(e) => void saveMenu(e)}
            className="lg:col-span-3 p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-4"
          >
            <h2 className="font-semibold text-sm">
              {editingId ? tr(lang, 'Chỉnh sửa Menu', 'Edit Menu') : tr(lang, 'Menu mới', 'New Menu')}
            </h2>
            <div className="grid sm:grid-cols-2 gap-3">
              <input
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder={tr(lang, 'Tên menu (vd: Menu chính)', 'Menu name')}
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              />
              <input
                required
                value={slug}
                onChange={(e) => setSlug(e.target.value)}
                placeholder="main-header-vi"
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
              <select
                value={location}
                onChange={(e) => setLocation(e.target.value)}
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              >
                <option value="header">header</option>
                <option value="footer">footer</option>
                <option value="mobile">mobile</option>
                <option value="sidebar">sidebar</option>
              </select>
              <select
                value={locale}
                onChange={(e) => setLocale(e.target.value as 'vi' | 'en')}
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              >
                <option value="vi">Tiếng Việt (vi)</option>
                <option value="en">English (en)</option>
              </select>
            </div>

            <div className="space-y-2.5 pt-2 border-t border-slate-200 dark:border-slate-800">
              <div className="flex items-center justify-between">
                <span className="text-xs font-semibold uppercase text-slate-500">
                  {tr(lang, 'Liên kết trong menu', 'Menu Links')}
                </span>
                <button
                  type="button"
                  onClick={addItem}
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 text-xs font-semibold cursor-pointer"
                >
                  <Plus className="w-3.5 h-3.5" />
                  {tr(lang, 'Thêm liên kết', 'Add Link')}
                </button>
              </div>
              {items.map((item, idx) => (
                <div
                  key={item.id}
                  className="p-3 rounded-lg border border-slate-200 dark:border-slate-800 space-y-2"
                >
                  <div className="grid sm:grid-cols-2 gap-2">
                    <input
                      required
                      value={item.label}
                      onChange={(e) =>
                        setItems((prev) =>
                          prev.map((x, i) => (i === idx ? { ...x, label: e.target.value } : x)),
                        )
                      }
                      placeholder={tr(lang, 'Nhãn hiển thị', 'Label')}
                      className="px-2.5 py-1.5 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                    />
                    <input
                      required
                      value={item.url}
                      onChange={(e) =>
                        setItems((prev) =>
                          prev.map((x, i) => (i === idx ? { ...x, url: e.target.value } : x)),
                        )
                      }
                      placeholder="/p/page/about"
                      className="px-2.5 py-1.5 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                    />
                  </div>
                  <div className="flex items-center justify-between text-xs">
                    <label className="inline-flex items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={item.openInNewTab}
                        onChange={(e) =>
                          setItems((prev) =>
                            prev.map((x, i) =>
                              i === idx ? { ...x, openInNewTab: e.target.checked } : x,
                            ),
                          )
                        }
                      />
                      {tr(lang, 'Mở tab mới', 'Open in new tab')}
                    </label>
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        onClick={() => moveItem(idx, idx - 1)}
                        disabled={idx === 0}
                        className="p-1 rounded border border-slate-200 dark:border-slate-700 disabled:opacity-30 cursor-pointer"
                      >
                        <ArrowUp className="w-3 h-3" />
                      </button>
                      <button
                        type="button"
                        onClick={() => moveItem(idx, idx + 1)}
                        disabled={idx === items.length - 1}
                        className="p-1 rounded border border-slate-200 dark:border-slate-700 disabled:opacity-30 cursor-pointer"
                      >
                        <ArrowDown className="w-3 h-3" />
                      </button>
                      <button
                        type="button"
                        onClick={() => setItems((prev) => prev.filter((_, i) => i !== idx))}
                        className="p-1 rounded border border-red-200 text-red-600 cursor-pointer"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                  </div>
                </div>
              ))}
            </div>

            <button
              type="submit"
              className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer"
            >
              <Save className="w-4 h-4" />
              {tr(lang, 'Lưu Menu', 'Save Menu')}
            </button>
          </form>
        )}
      </div>
    </div>
  );
}
