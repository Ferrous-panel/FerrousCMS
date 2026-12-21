import { FormEvent, useCallback, useEffect, useState } from 'react';
import { Package, Plus, Receipt, Settings2, Tag, Trash2 } from 'lucide-react';
import {
  apiRequest,
  CouponRecord,
  OrderRecord,
  ProductRecord,
  ShopConfig,
} from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
}

interface VariantDraft {
  id?: string;
  sku: string;
  title: string;
  priceAmount: number;
  stockQty: number;
  isActive: boolean;
}

function fmtMoney(amount: number, currency: string): string {
  const s = Math.trunc(amount).toLocaleString('vi-VN');
  return currency === 'VND' ? `${s} ₫` : `${s} ${currency}`;
}

export function ShopPage({ lang }: Props) {
  const [tab, setTab] = useState<'products' | 'orders' | 'coupons' | 'config'>('products');
  const [products, setProducts] = useState<ProductRecord[]>([]);
  const [orders, setOrders] = useState<OrderRecord[]>([]);
  const [coupons, setCoupons] = useState<CouponRecord[]>([]);
  const [config, setConfig] = useState<ShopConfig | null>(null);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  // Product form
  const [editingProdId, setEditingProdId] = useState<string | null>(null);
  const [pTitle, setPTitle] = useState('');
  const [pSlug, setPSlug] = useState('');
  const [pSummary, setPSummary] = useState('');
  const [pStatus, setPStatus] = useState<'active' | 'draft' | 'archived'>('active');
  const [pImage, setPImage] = useState('');
  const [pVariants, setPVariants] = useState<VariantDraft[]>([
    { sku: 'SKU-001', title: 'Standard', priceAmount: 250000, stockQty: 20, isActive: true },
  ]);

  // Coupon form
  const [cCode, setCCode] = useState('');
  const [cType, setCType] = useState<'fixed' | 'percent'>('percent');
  const [cVal, setCVal] = useState(10);
  const [cMin, setCMin] = useState(0);
  const [cMax, setCMax] = useState('');
  const [cLimit, setCLimit] = useState('');

  const loadAll = useCallback(async () => {
    try {
      const [prods, ords, coups, cfg] = await Promise.all([
        apiRequest<ProductRecord[]>('GET', '/api/v1/shop/products'),
        apiRequest<OrderRecord[]>('GET', '/api/v1/shop/orders'),
        apiRequest<CouponRecord[]>('GET', '/api/v1/shop/coupons'),
        apiRequest<ShopConfig>('GET', '/api/v1/shop/config'),
      ]);
      setProducts(prods);
      setOrders(ords);
      setCoupons(coups);
      setConfig(cfg);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to load shop data');
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  function resetProductForm() {
    setEditingProdId(null);
    setPTitle('');
    setPSlug('');
    setPSummary('');
    setPStatus('active');
    setPImage('');
    setPVariants([
      { sku: `SKU-${Date.now().toString(36).toUpperCase().slice(-4)}`, title: 'Standard', priceAmount: 250000, stockQty: 10, isActive: true },
    ]);
  }

  function editProduct(p: ProductRecord) {
    setEditingProdId(p.id);
    setPTitle(p.title);
    setPSlug(p.slug);
    setPSummary(p.summary);
    setPStatus(p.status === 'draft' ? 'draft' : p.status === 'archived' ? 'archived' : 'active');
    setPImage(p.featuredImageUrl);
    setPVariants(
      p.variants.map((v) => ({
        id: v.id,
        sku: v.sku,
        title: v.title,
        priceAmount: v.priceAmount,
        stockQty: v.stockQty,
        isActive: v.isActive,
      })),
    );
  }

  async function saveProduct(e: FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    try {
      const payload = {
        slug: pSlug,
        locale: lang,
        title: pTitle,
        summary: pSummary,
        status: pStatus,
        featuredImageUrl: pImage,
        variants: pVariants.map((v) => ({
          id: v.id,
          sku: v.sku,
          title: v.title,
          priceAmount: Math.trunc(v.priceAmount),
          stockQty: Math.trunc(v.stockQty),
          isActive: v.isActive,
        })),
      };
      if (editingProdId) {
        await apiRequest('PUT', `/api/v1/shop/products/${editingProdId}`, payload);
        setNotice(tr(lang, 'Đã cập nhật sản phẩm.', 'Product updated.'));
      } else {
        await apiRequest('POST', '/api/v1/shop/products', payload);
        setNotice(tr(lang, 'Đã tạo sản phẩm mới.', 'Product created.'));
      }
      resetProductForm();
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Save product failed');
    }
  }

  async function deleteProduct(id: string) {
    setError('');
    try {
      await apiRequest('DELETE', `/api/v1/shop/products/${id}`);
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete product failed');
    }
  }

  async function saveCoupon(e: FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    try {
      await apiRequest('POST', '/api/v1/shop/coupons', {
        code: cCode,
        discountType: cType,
        discountValue: Math.trunc(cVal),
        minOrderAmount: Math.trunc(cMin),
        maxDiscountAmount: cMax ? Math.trunc(Number(cMax)) : null,
        usageLimit: cLimit ? Math.trunc(Number(cLimit)) : null,
      });
      setCCode('');
      setNotice(tr(lang, 'Đã tạo mã giảm giá.', 'Coupon created.'));
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Create coupon failed');
    }
  }

  async function updateOrder(orderId: string, orderStatus: string, paymentStatus: string) {
    setError('');
    try {
      await apiRequest('PUT', `/api/v1/shop/orders/${orderId}/status`, {
        orderStatus,
        paymentStatus,
      });
      setNotice(tr(lang, 'Đã cập nhật trạng thái đơn hàng.', 'Order status updated.'));
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Order update failed');
    }
  }

  async function saveConfig(e: FormEvent) {
    e.preventDefault();
    if (!config) return;
    setError('');
    setNotice('');
    try {
      const saved = await apiRequest<ShopConfig>('PUT', '/api/v1/shop/config', config);
      setConfig(saved);
      setNotice(tr(lang, 'Đã lưu cấu hình Shop & VietQR.', 'Shop & VietQR settings saved.'));
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Save shop config failed');
    }
  }

  const currency = config?.currency ?? 'VND';

  return (
    <div className="max-w-6xl space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">
            {tr(lang, 'Cửa hàng Online (Shop)', 'Online Shop')}
          </h1>
          <p className="text-sm text-slate-500">
            {tr(
              lang,
              'Sản phẩm, biến thể, tồn kho, mã giảm giá, đơn hàng, COD & VietQR (tính tiền số nguyên ở server).',
              'Products, variants, inventory, coupons, orders, COD & VietQR (strict server-side integer pricing).',
            )}
          </p>
        </div>
        <div className="flex flex-wrap gap-1.5">
          {(
            [
              ['products', tr(lang, 'Sản phẩm', 'Products'), Package],
              ['orders', `${tr(lang, 'Đơn hàng', 'Orders')} (${orders.length})`, Receipt],
              ['coupons', tr(lang, 'Mã giảm giá', 'Coupons'), Tag],
              ['config', tr(lang, 'Cấu hình VietQR', 'VietQR & Shipping'), Settings2],
            ] as const
          ).map(([key, label, Icon]) => (
            <button
              key={key}
              type="button"
              onClick={() => setTab(key)}
              className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-semibold cursor-pointer ${
                tab === key
                  ? 'bg-orange-600 text-white'
                  : 'border border-slate-300 dark:border-slate-700'
              }`}
            >
              <Icon className="w-3.5 h-3.5" />
              {label}
            </button>
          ))}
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

      {tab === 'products' && (
        <div className="grid lg:grid-cols-5 gap-6">
          <div className="lg:col-span-2 space-y-3">
            {products.map((p) => (
              <div
                key={p.id}
                className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2"
              >
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <div className="font-semibold text-sm">{p.title}</div>
                    <div className="text-xs font-mono text-slate-500">
                      /shop/{p.slug} · {p.status} · {fmtMoney(p.minPrice, currency)} · stock:{' '}
                      {p.totalStock}
                    </div>
                  </div>
                  <div className="flex gap-1">
                    <button
                      type="button"
                      onClick={() => editProduct(p)}
                      className="px-2 py-1 rounded border border-slate-300 dark:border-slate-700 text-xs cursor-pointer"
                    >
                      {tr(lang, 'Sửa', 'Edit')}
                    </button>
                    <button
                      type="button"
                      onClick={() => void deleteProduct(p.id)}
                      className="p-1.5 rounded border border-red-200 text-red-600 cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
                <div className="text-[11px] text-slate-500">
                  {p.variants.map((v) => `${v.sku}: ${fmtMoney(v.priceAmount, currency)} (${v.stockQty})`).join(' · ')}
                </div>
              </div>
            ))}
          </div>

          <form
            onSubmit={(e) => void saveProduct(e)}
            className="lg:col-span-3 p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-4"
          >
            <div className="flex items-center justify-between">
              <h2 className="font-semibold text-sm">
                {editingProdId
                  ? tr(lang, 'Cập nhật sản phẩm', 'Update Product')
                  : tr(lang, 'Thêm sản phẩm mới', 'Create Product')}
              </h2>
              {editingProdId && (
                <button
                  type="button"
                  onClick={resetProductForm}
                  className="text-xs text-slate-500 underline cursor-pointer"
                >
                  {tr(lang, 'Hủy sửa', 'Cancel')}
                </button>
              )}
            </div>
            <div className="grid sm:grid-cols-2 gap-3">
              <input
                required
                value={pTitle}
                onChange={(e) => setPTitle(e.target.value)}
                placeholder={tr(lang, 'Tên sản phẩm', 'Product title')}
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              />
              <input
                required
                value={pSlug}
                onChange={(e) => setPSlug(e.target.value)}
                placeholder="mechanical-keyboard"
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
              <select
                value={pStatus}
                onChange={(e) => setPStatus(e.target.value as 'active' | 'draft' | 'archived')}
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              >
                <option value="active">Active</option>
                <option value="draft">Draft</option>
                <option value="archived">Archived</option>
              </select>
              <input
                value={pImage}
                onChange={(e) => setPImage(e.target.value)}
                placeholder="Image URL (/media/...)"
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
            </div>
            <textarea
              rows={2}
              value={pSummary}
              onChange={(e) => setPSummary(e.target.value)}
              placeholder={tr(lang, 'Mô tả ngắn sản phẩm…', 'Short product summary…')}
              className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
            />

            <div className="space-y-2 border-t border-slate-200 dark:border-slate-800 pt-3">
              <div className="flex items-center justify-between">
                <span className="text-xs font-semibold uppercase text-slate-500">
                  {tr(lang, 'Biến thể & Tồn kho (giá số nguyên)', 'Variants & Inventory (Integer Price)')}
                </span>
                <button
                  type="button"
                  onClick={() =>
                    setPVariants((prev) => [
                      ...prev,
                      {
                        sku: `SKU-${prev.length + 1}`,
                        title: `Option ${prev.length + 1}`,
                        priceAmount: 100000,
                        stockQty: 10,
                        isActive: true,
                      },
                    ])
                  }
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 text-xs font-semibold cursor-pointer"
                >
                  <Plus className="w-3.5 h-3.5" />
                  {tr(lang, 'Thêm biến thể', 'Add Variant')}
                </button>
              </div>
              {pVariants.map((v, idx) => (
                <div
                  key={idx}
                  className="grid sm:grid-cols-5 gap-2 p-2.5 rounded-lg border border-slate-200 dark:border-slate-800 items-center"
                >
                  <input
                    required
                    value={v.sku}
                    onChange={(e) =>
                      setPVariants((prev) =>
                        prev.map((x, i) => (i === idx ? { ...x, sku: e.target.value } : x)),
                      )
                    }
                    placeholder="SKU"
                    className="px-2 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                  />
                  <input
                    required
                    value={v.title}
                    onChange={(e) =>
                      setPVariants((prev) =>
                        prev.map((x, i) => (i === idx ? { ...x, title: e.target.value } : x)),
                      )
                    }
                    placeholder="Size L / Black"
                    className="px-2 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
                  />
                  <input
                    required
                    type="number"
                    min={0}
                    step={1}
                    value={v.priceAmount}
                    onChange={(e) =>
                      setPVariants((prev) =>
                        prev.map((x, i) =>
                          i === idx ? { ...x, priceAmount: Number(e.target.value) } : x,
                        ),
                      )
                    }
                    placeholder="Price (VND)"
                    className="px-2 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                  />
                  <input
                    required
                    type="number"
                    min={0}
                    step={1}
                    value={v.stockQty}
                    onChange={(e) =>
                      setPVariants((prev) =>
                        prev.map((x, i) =>
                          i === idx ? { ...x, stockQty: Number(e.target.value) } : x,
                        ),
                      )
                    }
                    placeholder="Stock"
                    className="px-2 py-1 rounded border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
                  />
                  <button
                    type="button"
                    disabled={pVariants.length <= 1}
                    onClick={() => setPVariants((prev) => prev.filter((_, i) => i !== idx))}
                    className="text-xs text-red-600 disabled:opacity-30 cursor-pointer"
                  >
                    {tr(lang, 'Xóa', 'Remove')}
                  </button>
                </div>
              ))}
            </div>

            <button
              type="submit"
              className="px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer"
            >
              {editingProdId ? tr(lang, 'Lưu sản phẩm', 'Save Product') : tr(lang, 'Tạo sản phẩm', 'Create Product')}
            </button>
          </form>
        </div>
      )}

      {tab === 'orders' && (
        <div className="space-y-3">
          {orders.length === 0 ? (
            <div className="p-8 text-center text-sm text-slate-500 rounded-xl border border-dashed border-slate-300 dark:border-slate-700">
              {tr(lang, 'Chưa có đơn hàng nào.', 'No orders yet.')}
            </div>
          ) : (
            orders.map((o) => (
              <div
                key={o.id}
                className="p-4 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-2.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <span className="font-mono font-bold text-orange-600">{o.orderNumber}</span>{' '}
                    <span className="text-sm font-semibold">{o.customerName}</span> ·{' '}
                    <span className="text-xs text-slate-500">{o.customerPhone}</span>
                    <div className="text-xs text-slate-500">{o.shippingAddress}</div>
                    {(o.shippingProvider && o.shippingProvider !== 'builtin') || o.shippingTrackingCode ? (
                      <div className="text-[11px] font-mono text-sky-700 dark:text-sky-400 mt-0.5">
                        {tr(lang, 'Vận chuyển', 'Shipping')}: {o.shippingProvider}
                        {o.shippingService ? ` (${o.shippingService})` : ''}
                        {o.shippingTrackingCode ? ` · Tracking: ${o.shippingTrackingCode}` : ''}
                      </div>
                    ) : null}
                  </div>
                  <div className="text-right">
                    <div className="font-bold text-sm">{fmtMoney(o.totalAmount, o.currency)}</div>
                    <div className="text-[11px] font-mono text-slate-500">
                      {o.paymentMethod.toUpperCase()} · {o.paymentStatus} · {o.orderStatus}
                    </div>
                  </div>
                </div>
                <div className="text-xs text-slate-600 dark:text-slate-400">
                  {o.items
                    .map((it) => `${it.productTitle} (${it.variantTitle}) × ${it.quantity}`)
                    .join(', ')}
                  {o.vietqrReference ? ` · Ref: ${o.vietqrReference}` : ''}
                </div>
                <div className="flex flex-wrap gap-2 pt-2 border-t border-slate-100 dark:border-slate-800">
                  <button
                    type="button"
                    onClick={() => void updateOrder(o.id, 'confirmed', 'paid')}
                    className="px-2.5 py-1 rounded-lg bg-emerald-600 text-white text-xs font-semibold cursor-pointer"
                  >
                    {tr(lang, 'Xác nhận đã thanh toán', 'Mark Paid & Confirmed')}
                  </button>
                  <button
                    type="button"
                    onClick={() => void updateOrder(o.id, 'completed', 'paid')}
                    className="px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 text-xs cursor-pointer"
                  >
                    {tr(lang, 'Hoàn thành', 'Complete')}
                  </button>
                  {o.paymentMethod.startsWith('plugin:') && (
                    <>
                      <button
                        type="button"
                        onClick={async () => {
                          try {
                            setError('');
                            await apiRequest('POST', `/api/v1/shop/orders/${o.id}/payment-verify`);
                            await loadAll();
                          } catch (err) {
                            setError(err instanceof Error ? err.message : 'Payment verify failed');
                          }
                        }}
                        className="px-2.5 py-1 rounded-lg border border-sky-300 dark:border-sky-800 text-sky-700 dark:text-sky-300 text-xs cursor-pointer"
                      >
                        {tr(lang, 'Xác minh thanh toán (Plugin)', 'Verify Payment (Plugin)')}
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          try {
                            setError('');
                            await apiRequest('POST', `/api/v1/shop/orders/${o.id}/payment-refund`, {
                              reason: 'Admin initiated refund',
                            });
                            await loadAll();
                          } catch (err) {
                            setError(err instanceof Error ? err.message : 'Payment refund failed');
                          }
                        }}
                        className="px-2.5 py-1 rounded-lg border border-amber-300 dark:border-amber-800 text-amber-700 dark:text-amber-300 text-xs cursor-pointer"
                      >
                        {tr(lang, 'Hoàn tiền (Plugin)', 'Refund (Plugin)')}
                      </button>
                    </>
                  )}
                  <button
                    type="button"
                    onClick={() => void updateOrder(o.id, 'cancelled', o.paymentStatus)}
                    className="px-2.5 py-1 rounded-lg border border-red-200 text-red-600 text-xs cursor-pointer"
                  >
                    {tr(lang, 'Hủy & hoàn tồn kho', 'Cancel & Restock')}
                  </button>
                </div>
              </div>
            ))
          )}
        </div>
      )}

      {tab === 'coupons' && (
        <div className="grid lg:grid-cols-5 gap-6">
          <div className="lg:col-span-2 space-y-2.5">
            {coupons.map((c) => (
              <div
                key={c.id}
                className="p-3.5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 flex items-center justify-between gap-2"
              >
                <div>
                  <div className="font-mono font-bold text-sm">{c.code}</div>
                  <div className="text-xs text-slate-500">
                    {c.discountType === 'percent'
                      ? `${c.discountValue}%`
                      : fmtMoney(c.discountValue, currency)}{' '}
                    · used {c.usedCount}
                    {c.usageLimit ? `/${c.usageLimit}` : ''}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => void apiRequest('DELETE', `/api/v1/shop/coupons/${c.id}`).then(loadAll)}
                  className="p-1.5 rounded border border-red-200 text-red-600 cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            ))}
          </div>

          <form
            onSubmit={(e) => void saveCoupon(e)}
            className="lg:col-span-3 p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-3"
          >
            <h2 className="font-semibold text-sm">
              {tr(lang, 'Tạo mã giảm giá', 'Create Coupon')}
            </h2>
            <div className="grid sm:grid-cols-2 gap-3">
              <input
                required
                value={cCode}
                onChange={(e) => setCCode(e.target.value.toUpperCase())}
                placeholder="FERROUS20"
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
              <select
                value={cType}
                onChange={(e) => setCType(e.target.value as 'fixed' | 'percent')}
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              >
                <option value="percent">Percent (%)</option>
                <option value="fixed">Fixed Amount ({currency})</option>
              </select>
              <input
                required
                type="number"
                min={1}
                value={cVal}
                onChange={(e) => setCVal(Number(e.target.value))}
                placeholder="Discount value"
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
              <input
                type="number"
                min={0}
                value={cMin}
                onChange={(e) => setCMin(Number(e.target.value))}
                placeholder="Min order amount"
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
              <input
                type="number"
                min={0}
                value={cMax}
                onChange={(e) => setCMax(e.target.value)}
                placeholder="Max discount cap (optional)"
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
              <input
                type="number"
                min={1}
                value={cLimit}
                onChange={(e) => setCLimit(e.target.value)}
                placeholder="Usage limit (optional)"
                className="px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
            </div>
            <button
              type="submit"
              className="px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer"
            >
              {tr(lang, 'Tạo mã', 'Create Coupon')}
            </button>
          </form>
        </div>
      )}

      {tab === 'config' && config && (
        <form
          onSubmit={(e) => void saveConfig(e)}
          className="p-5 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 space-y-4 max-w-2xl"
        >
          <h2 className="font-semibold text-sm">
            {tr(lang, 'Cấu hình Vận chuyển, COD & Chuyển khoản VietQR', 'Shipping, COD & VietQR Config')}
          </h2>
          <div className="grid sm:grid-cols-2 gap-3">
            <div>
              <label className="block text-xs text-slate-500 mb-1">Currency</label>
              <input
                value={config.currency}
                onChange={(e) => setConfig({ ...config, currency: e.target.value })}
                className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
            </div>
            <div>
              <label className="block text-xs text-slate-500 mb-1">Default Shipping Fee</label>
              <input
                type="number"
                min={0}
                value={config.defaultShippingFee}
                onChange={(e) =>
                  setConfig({ ...config, defaultShippingFee: Number(e.target.value) })
                }
                className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
            </div>
            <div>
              <label className="block text-xs text-slate-500 mb-1">Free Shipping Threshold</label>
              <input
                type="number"
                min={0}
                value={config.freeShippingThreshold}
                onChange={(e) =>
                  setConfig({ ...config, freeShippingThreshold: Number(e.target.value) })
                }
                className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
            </div>
            <div>
              <label className="block text-xs text-slate-500 mb-1">NAPAS Bank BIN (6 digits)</label>
              <input
                value={config.bankBin}
                onChange={(e) => setConfig({ ...config, bankBin: e.target.value })}
                placeholder="970422"
                className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
            </div>
            <div>
              <label className="block text-xs text-slate-500 mb-1">Bank Account Number</label>
              <input
                value={config.bankAccount}
                onChange={(e) => setConfig({ ...config, bankAccount: e.target.value })}
                placeholder="0123456789"
                className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm font-mono"
              />
            </div>
            <div>
              <label className="block text-xs text-slate-500 mb-1">Account Holder Name</label>
              <input
                value={config.bankAccountName}
                onChange={(e) => setConfig({ ...config, bankAccountName: e.target.value })}
                placeholder="NGUYEN VAN A"
                className="w-full px-3 py-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-sm"
              />
            </div>
          </div>
          <div className="flex gap-5 text-xs">
            <label className="inline-flex items-center gap-2">
              <input
                type="checkbox"
                checked={config.codEnabled}
                onChange={(e) => setConfig({ ...config, codEnabled: e.target.checked })}
              />
              COD Enabled
            </label>
            <label className="inline-flex items-center gap-2">
              <input
                type="checkbox"
                checked={config.vietqrEnabled}
                onChange={(e) => setConfig({ ...config, vietqrEnabled: e.target.checked })}
              />
              VietQR Enabled
            </label>
          </div>
          <button
            type="submit"
            className="px-4 py-2 rounded-lg bg-orange-600 text-white text-sm font-semibold cursor-pointer"
          >
            {tr(lang, 'Lưu cấu hình', 'Save Settings')}
          </button>
        </form>
      )}
    </div>
  );
}
