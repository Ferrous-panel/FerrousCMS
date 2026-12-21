import { FormEvent, useCallback, useEffect, useState } from 'react';
import { Layers, Plus, Tags, Trash2 } from 'lucide-react';
import {
  apiRequest,
  ContentType,
  FieldSchema,
  FieldType,
  hasPermission,
  PublicUser,
  TaxonomyRecord,
  TermRecord,
} from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  user: PublicUser;
}

const FIELD_TYPES: FieldType[] = [
  'text',
  'textarea',
  'number',
  'boolean',
  'select',
  'date',
  'media',
  'relation',
];

export function ContentTypesPage({ lang, user }: Props) {
  const [tab, setTab] = useState<'types' | 'taxonomies'>('types');
  const [types, setTypes] = useState<ContentType[]>([]);
  const [taxonomies, setTaxonomies] = useState<TaxonomyRecord[]>([]);
  const [terms, setTerms] = useState<TermRecord[]>([]);
  const [selectedTaxId, setSelectedTaxId] = useState<string>('');
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  // Content Type form state
  const [editingId, setEditingId] = useState<string | null>(null);
  const [slug, setSlug] = useState('');
  const [nameVi, setNameVi] = useState('');
  const [nameEn, setNameEn] = useState('');
  const [description, setDescription] = useState('');
  const [urlPrefix, setUrlPrefix] = useState('');
  const [hasArchive, setHasArchive] = useState(true);
  const [schema, setSchema] = useState<FieldSchema[]>([]);

  // Taxonomy form state
  const [taxSlug, setTaxSlug] = useState('');
  const [taxNameVi, setTaxNameVi] = useState('');
  const [taxNameEn, setTaxNameEn] = useState('');
  const [taxHier, setTaxHier] = useState(false);

  // Term form state
  const [termLocale, setTermLocale] = useState<'vi' | 'en'>('vi');
  const [termSlug, setTermSlug] = useState('');
  const [termName, setTermName] = useState('');

  const [pluginFieldTypes, setPluginFieldTypes] = useState<
    { pluginSlug: string; pluginName: string; key: string; labelVi: string; labelEn: string }[]
  >([]);

  const canManageTypes =
    hasPermission(user, 'content_types.manage') || hasPermission(user, 'settings.write');
  const canWriteTerms = hasPermission(user, 'content.write');
  const canDeleteTerms =
    hasPermission(user, 'content.publish') || hasPermission(user, 'content_types.manage');

  const loadAll = useCallback(async () => {
    try {
      const [ctList, taxList, caps] = await Promise.all([
        apiRequest<ContentType[]>('GET', '/api/v1/content-types'),
        apiRequest<TaxonomyRecord[]>('GET', '/api/v1/taxonomies'),
        apiRequest<{
          fieldTypes?: {
            pluginSlug: string;
            pluginName: string;
            def: { key: string; labelVi: string; labelEn: string };
          }[];
        }>('GET', '/api/v1/plugins/capabilities').catch(() => ({ fieldTypes: [] })),
      ]);
      setTypes(ctList);
      setTaxonomies(taxList);
      setPluginFieldTypes(
        (caps.fieldTypes ?? []).map((ft) => ({
          pluginSlug: ft.pluginSlug,
          pluginName: ft.pluginName,
          key: ft.def.key,
          labelVi: ft.def.labelVi,
          labelEn: ft.def.labelEn,
        })),
      );
      if (taxList.length > 0 && !selectedTaxId) {
        const first = taxList[0];
        if (first) setSelectedTaxId(first.id);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load schema');
    }
  }, [selectedTaxId]);

  const loadTerms = useCallback(async (taxId: string) => {
    if (!taxId) return;
    try {
      const list = await apiRequest<TermRecord[]>('GET', `/api/v1/taxonomies/${taxId}/terms`);
      setTerms(list);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load terms');
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  useEffect(() => {
    if (selectedTaxId) void loadTerms(selectedTaxId);
  }, [selectedTaxId, loadTerms]);

  function resetTypeForm() {
    setEditingId(null);
    setSlug('');
    setNameVi('');
    setNameEn('');
    setDescription('');
    setUrlPrefix('');
    setHasArchive(true);
    setSchema([]);
  }

  function startEditType(ct: ContentType) {
    setEditingId(ct.id);
    setSlug(ct.slug);
    setNameVi(ct.name.vi ?? '');
    setNameEn(ct.name.en ?? '');
    setDescription(ct.description);
    setUrlPrefix(ct.urlPrefix);
    setHasArchive(ct.hasArchive);
    setSchema(ct.schema);
    setError('');
    setNotice('');
  }

  function addField() {
    setSchema((prev) => [
      ...prev,
      {
        key: `field_${prev.length + 1}`,
        labelVi: 'Trường mới',
        labelEn: 'New field',
        fieldType: 'text',
        required: false,
        options: [],
      },
    ]);
  }

  function updateField(index: number, patch: Partial<FieldSchema>) {
    setSchema((prev) => prev.map((f, i) => (i === index ? { ...f, ...patch } : f)));
  }

  async function saveContentType(e: FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    try {
      const payload = {
        slug,
        name: { vi: nameVi || slug, en: nameEn || slug },
        description,
        urlPrefix: urlPrefix || slug,
        hasArchive,
        schema,
      };
      if (editingId) {
        await apiRequest<ContentType>('PUT', `/api/v1/content-types/${editingId}`, payload);
        setNotice(tr(lang, 'Đã cập nhật Content Type.', 'Content Type updated.'));
      } else {
        await apiRequest<ContentType>('POST', '/api/v1/content-types', payload);
        setNotice(tr(lang, 'Đã tạo Content Type mới.', 'Content Type created.'));
      }
      resetTypeForm();
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Save failed');
    }
  }

  async function handleDeleteType(id: string) {
    setError('');
    setNotice('');
    try {
      await apiRequest('DELETE', `/api/v1/content-types/${id}`);
      setNotice(tr(lang, 'Đã xóa Content Type.', 'Content Type deleted.'));
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete failed');
    }
  }

  async function handleCreateTaxonomy(e: FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    try {
      const created = await apiRequest<TaxonomyRecord>('POST', '/api/v1/taxonomies', {
        slug: taxSlug,
        name: { vi: taxNameVi || taxSlug, en: taxNameEn || taxSlug },
        hierarchical: taxHier,
        contentTypeSlugs: types.map((t) => t.slug),
      });
      setTaxSlug('');
      setTaxNameVi('');
      setTaxNameEn('');
      setSelectedTaxId(created.id);
      setNotice(tr(lang, 'Đã tạo Taxonomy mới.', 'Taxonomy created.'));
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Create taxonomy failed');
    }
  }

  async function handleCreateTerm(e: FormEvent) {
    e.preventDefault();
    if (!selectedTaxId) return;
    setError('');
    setNotice('');
    try {
      await apiRequest<TermRecord>('POST', `/api/v1/taxonomies/${selectedTaxId}/terms`, {
        locale: termLocale,
        slug: termSlug,
        name: termName,
      });
      setTermSlug('');
      setTermName('');
      setNotice(tr(lang, 'Đã thêm Term mới.', 'Term created.'));
      await loadTerms(selectedTaxId);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Create term failed');
    }
  }

  async function handleDeleteTerm(termId: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/terms/${termId}`);
      await loadTerms(selectedTaxId);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete term failed');
    }
  }

  return (
    <div className="max-w-6xl space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">
            {tr(lang, 'Content Types & Phân loại', 'Content Types & Taxonomies')}
          </h1>
          <p className="text-sm text-slate-500">
            {tr(
              lang,
              'Định nghĩa loại nội dung tùy chỉnh (trường động, quan hệ) và danh mục/thẻ đa ngôn ngữ.',
              'Define dynamic content types (custom fields, relations) and multilingual taxonomies.',
            )}
          </p>
        </div>
        <div className="flex gap-2">
          <button
            type="button"
            onClick={() => setTab('types')}
            className={`inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg text-sm font-medium cursor-pointer ${
              tab === 'types'
                ? 'bg-orange-600 text-white'
                : 'border border-slate-300 dark:border-slate-700'
            }`}
          >
            <Layers className="w-4 h-4" />
            {tr(lang, 'Content Types', 'Content Types')}
          </button>
          <button
            type="button"
            onClick={() => setTab('taxonomies')}
            className={`inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg text-sm font-medium cursor-pointer ${
              tab === 'taxonomies'
                ? 'bg-orange-600 text-white'
                : 'border border-slate-300 dark:border-slate-700'
            }`}
          >
            <Tags className="w-4 h-4" />
            {tr(lang, 'Taxonomies & Terms', 'Taxonomies & Terms')}
          </button>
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

      {tab === 'types' ? (
        <div className="grid lg:grid-cols-5 gap-6">
          <div className="lg:col-span-2 space-y-3">
            {types.map((ct) => (
              <div
                key={ct.id}
                className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2"
              >
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <div className="font-semibold flex items-center gap-2">
                      <span>{ct.name[lang] ?? ct.name.vi ?? ct.slug}</span>
                      {ct.isSystem && (
                        <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800 text-slate-500">
                          system
                        </span>
                      )}
                    </div>
                    <div className="text-xs font-mono text-slate-500">
                      /p/{ct.urlPrefix}/:slug · {ct.schema.length}{' '}
                      {tr(lang, 'trường động', 'custom fields')}
                    </div>
                  </div>
                  {canManageTypes && (
                    <div className="flex gap-1.5">
                      <button
                        type="button"
                        onClick={() => startEditType(ct)}
                        className="px-2.5 py-1 text-xs rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer"
                      >
                        {tr(lang, 'Sửa', 'Edit')}
                      </button>
                      {!ct.isSystem && (
                        <button
                          type="button"
                          onClick={() => void handleDeleteType(ct.id)}
                          className="p-1.5 rounded-lg border border-red-200 text-red-600 cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                  )}
                </div>
                {ct.description && <p className="text-xs text-slate-500">{ct.description}</p>}
              </div>
            ))}
          </div>

          {canManageTypes && (
            <form
              onSubmit={(e) => void saveContentType(e)}
              className="lg:col-span-3 p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-4"
            >
              <div className="flex items-center justify-between">
                <h2 className="font-semibold">
                  {editingId
                    ? tr(lang, 'Cập nhật Content Type', 'Update Content Type')
                    : tr(lang, 'Tạo Content Type mới', 'Create New Content Type')}
                </h2>
                {editingId && (
                  <button
                    type="button"
                    onClick={resetTypeForm}
                    className="text-xs text-slate-500 underline cursor-pointer"
                  >
                    {tr(lang, 'Hủy sửa', 'Cancel edit')}
                  </button>
                )}
              </div>

              <div className="grid sm:grid-cols-2 gap-3">
                <div>
                  <label className="block text-xs font-medium mb-1">Slug</label>
                  <input
                    required
                    disabled={Boolean(editingId)}
                    value={slug}
                    onChange={(e) => setSlug(e.target.value)}
                    placeholder="case-study"
                    className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono disabled:opacity-60"
                  />
                </div>
                <div>
                  <label className="block text-xs font-medium mb-1">
                    {tr(lang, 'Tiền tố URL', 'URL Prefix')}
                  </label>
                  <input
                    value={urlPrefix}
                    onChange={(e) => setUrlPrefix(e.target.value)}
                    placeholder="case-studies"
                    className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
                  />
                </div>
                <div>
                  <label className="block text-xs font-medium mb-1">
                    {tr(lang, 'Tên (Tiếng Việt)', 'Name (Vietnamese)')}
                  </label>
                  <input
                    required
                    value={nameVi}
                    onChange={(e) => setNameVi(e.target.value)}
                    placeholder="Dự án tiêu biểu"
                    className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                  />
                </div>
                <div>
                  <label className="block text-xs font-medium mb-1">
                    {tr(lang, 'Tên (Tiếng Anh)', 'Name (English)')}
                  </label>
                  <input
                    required
                    value={nameEn}
                    onChange={(e) => setNameEn(e.target.value)}
                    placeholder="Case Study"
                    className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
                  />
                </div>
              </div>

              <input
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder={tr(lang, 'Mô tả ngắn…', 'Short description…')}
                className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              />

              <label className="inline-flex items-center gap-2 text-xs">
                <input
                  type="checkbox"
                  checked={hasArchive}
                  onChange={(e) => setHasArchive(e.target.checked)}
                />
                {tr(lang, 'Có trang danh sách (archive)', 'Enable public archive listing')}
              </label>

              <div className="space-y-2.5 pt-2 border-t border-slate-200 dark:border-slate-800">
                <div className="flex items-center justify-between">
                  <span className="text-sm font-semibold">
                    {tr(lang, 'Trường dữ liệu tùy chỉnh (Schema)', 'Custom Field Schema')}
                  </span>
                  <button
                    type="button"
                    onClick={addField}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-xs font-medium bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 cursor-pointer"
                  >
                    <Plus className="w-3.5 h-3.5" />
                    {tr(lang, 'Thêm trường', 'Add field')}
                  </button>
                </div>

                {schema.map((f, idx) => (
                  <div
                    key={idx}
                    className="p-3 rounded-lg border border-slate-200 dark:border-slate-800 space-y-2 bg-slate-50 dark:bg-slate-950/50"
                  >
                    <div className="grid sm:grid-cols-3 gap-2">
                      <input
                        value={f.key}
                        onChange={(e) => updateField(idx, { key: e.target.value })}
                        placeholder="field_key"
                        className="px-2.5 py-1.5 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                      />
                      <input
                        value={f.labelVi}
                        onChange={(e) => updateField(idx, { labelVi: e.target.value })}
                        placeholder="Nhãn VI"
                        className="px-2.5 py-1.5 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                      />
                      <input
                        value={f.labelEn}
                        onChange={(e) => updateField(idx, { labelEn: e.target.value })}
                        placeholder="Label EN"
                        className="px-2.5 py-1.5 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                      />
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                      <select
                        value={f.fieldType}
                        onChange={(e) =>
                          updateField(idx, { fieldType: e.target.value as FieldType })
                        }
                        className="px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                      >
                        {FIELD_TYPES.map((ft) => (
                          <option key={ft} value={ft}>
                            {ft}
                          </option>
                        ))}
                        {pluginFieldTypes.length > 0 && (
                          <optgroup label={tr(lang, 'Trường từ Plugin WASM', 'WASM Plugin Field Types')}>
                            {pluginFieldTypes.map((pft) => {
                              const val = `custom:${pft.pluginSlug}:${pft.key}`;
                              return (
                                <option key={val} value={val}>
                                  {pft.pluginName}: {lang === 'en' ? pft.labelEn : pft.labelVi} ({val})
                                </option>
                              );
                            })}
                          </optgroup>
                        )}
                      </select>
                      <label className="inline-flex items-center gap-1.5 text-xs">
                        <input
                          type="checkbox"
                          checked={f.required}
                          onChange={(e) => updateField(idx, { required: e.target.checked })}
                        />
                        {tr(lang, 'Bắt buộc', 'Required')}
                      </label>
                      {f.fieldType === 'select' && (
                        <input
                          value={f.options.join(', ')}
                          onChange={(e) =>
                            updateField(idx, {
                              options: e.target.value
                                .split(',')
                                .map((s) => s.trim())
                                .filter(Boolean),
                            })
                          }
                          placeholder="opt1, opt2, opt3"
                          className="flex-1 px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                        />
                      )}
                      {f.fieldType === 'relation' && (
                        <input
                          value={f.targetContentType ?? ''}
                          onChange={(e) =>
                            updateField(idx, { targetContentType: e.target.value || undefined })
                          }
                          placeholder="target slug (e.g. post)"
                          className="flex-1 px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                        />
                      )}
                      <button
                        type="button"
                        onClick={() => setSchema((prev) => prev.filter((_, i) => i !== idx))}
                        className="ml-auto text-xs text-red-600 cursor-pointer"
                      >
                        {tr(lang, 'Xóa', 'Remove')}
                      </button>
                    </div>
                  </div>
                ))}
              </div>

              <button
                type="submit"
                className="px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer"
              >
                {editingId
                  ? tr(lang, 'Lưu thay đổi', 'Save Changes')
                  : tr(lang, 'Tạo Content Type', 'Create Content Type')}
              </button>
            </form>
          )}
        </div>
      ) : (
        <div className="grid lg:grid-cols-5 gap-6">
          <div className="lg:col-span-2 space-y-4">
            <div className="space-y-2">
              {taxonomies.map((tax) => (
                <button
                  key={tax.id}
                  type="button"
                  onClick={() => setSelectedTaxId(tax.id)}
                  className={`w-full text-left p-3.5 rounded-xl border transition cursor-pointer ${
                    selectedTaxId === tax.id
                      ? 'border-orange-500 bg-orange-50/50 dark:bg-orange-950/20'
                      : 'border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900'
                  }`}
                >
                  <div className="font-semibold text-sm">
                    {tax.name[lang] ?? tax.name.vi ?? tax.slug}
                  </div>
                  <div className="text-xs font-mono text-slate-500">
                    {tax.slug} · {tax.hierarchical ? 'hierarchical' : 'flat'}
                  </div>
                </button>
              ))}
            </div>

            {canManageTypes && (
              <form
                onSubmit={(e) => void handleCreateTaxonomy(e)}
                className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2.5"
              >
                <h3 className="text-sm font-semibold">
                  {tr(lang, 'Tạo Taxonomy mới', 'Create Taxonomy')}
                </h3>
                <input
                  required
                  value={taxSlug}
                  onChange={(e) => setTaxSlug(e.target.value)}
                  placeholder="topic"
                  className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                />
                <div className="grid grid-cols-2 gap-2">
                  <input
                    required
                    value={taxNameVi}
                    onChange={(e) => setTaxNameVi(e.target.value)}
                    placeholder="Tên VI"
                    className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  />
                  <input
                    required
                    value={taxNameEn}
                    onChange={(e) => setTaxNameEn(e.target.value)}
                    placeholder="Name EN"
                    className="px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  />
                </div>
                <label className="inline-flex items-center gap-2 text-xs">
                  <input
                    type="checkbox"
                    checked={taxHier}
                    onChange={(e) => setTaxHier(e.target.checked)}
                  />
                  {tr(lang, 'Phân cấp cha/con', 'Hierarchical')}
                </label>
                <button
                  type="submit"
                  className="w-full py-1.5 rounded-lg bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 text-xs font-semibold cursor-pointer"
                >
                  {tr(lang, 'Thêm Taxonomy', 'Add Taxonomy')}
                </button>
              </form>
            )}
          </div>

          <div className="lg:col-span-3 space-y-4">
            {canWriteTerms && selectedTaxId && (
              <form
                onSubmit={(e) => void handleCreateTerm(e)}
                className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 flex flex-wrap gap-2 items-end"
              >
                <div>
                  <label className="block text-[11px] text-slate-500 mb-1">Locale</label>
                  <select
                    value={termLocale}
                    onChange={(e) => setTermLocale(e.target.value as 'vi' | 'en')}
                    className="px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  >
                    <option value="vi">VI</option>
                    <option value="en">EN</option>
                  </select>
                </div>
                <div className="flex-1 min-w-[140px]">
                  <label className="block text-[11px] text-slate-500 mb-1">
                    {tr(lang, 'Tên mục', 'Term Name')}
                  </label>
                  <input
                    required
                    value={termName}
                    onChange={(e) => setTermName(e.target.value)}
                    placeholder={tr(lang, 'Công nghệ Rust', 'Rust Tech')}
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  />
                </div>
                <div className="flex-1 min-w-[120px]">
                  <label className="block text-[11px] text-slate-500 mb-1">Slug</label>
                  <input
                    required
                    value={termSlug}
                    onChange={(e) => setTermSlug(e.target.value)}
                    placeholder="rust-tech"
                    className="w-full px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                  />
                </div>
                <button
                  type="submit"
                  className="px-3.5 py-1.5 rounded-lg bg-orange-600 text-white text-xs font-semibold cursor-pointer"
                >
                  {tr(lang, 'Thêm Term', 'Add Term')}
                </button>
              </form>
            )}

            <div className="rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 divide-y divide-slate-100 dark:divide-slate-800">
              {terms.length === 0 ? (
                <div className="p-6 text-center text-sm text-slate-500">
                  {tr(lang, 'Chưa có term nào trong taxonomy này.', 'No terms in this taxonomy yet.')}
                </div>
              ) : (
                terms.map((tm) => (
                  <div key={tm.id} className="p-3.5 flex items-center justify-between gap-2">
                    <div>
                      <div className="font-medium text-sm">
                        {tm.name}{' '}
                        <span className="text-[11px] font-mono px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800 text-slate-500">
                          {tm.locale}
                        </span>
                      </div>
                      <div className="text-xs font-mono text-slate-500">{tm.slug}</div>
                    </div>
                    {canDeleteTerms && (
                      <button
                        type="button"
                        onClick={() => void handleDeleteTerm(tm.id)}
                        className="p-1.5 rounded-lg text-red-600 hover:bg-red-50 dark:hover:bg-red-950/30 cursor-pointer"
                      >
                        <Trash2 className="w-4 h-4" />
                      </button>
                    )}
                  </div>
                ))
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
