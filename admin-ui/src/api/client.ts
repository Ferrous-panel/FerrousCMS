export interface PublicUser {
  id: string;
  email: string;
  username: string;
  displayName: string;
  bio: string;
  locale: string;
  isActive: boolean;
  totpEnabled: boolean;
  roles: string[];
  permissions: string[];
  lastLoginAt: string | null;
  createdAt: string;
}

export interface RoleWithPermissions {
  id: string;
  slug: string;
  name: string;
  description: string;
  isSystem: boolean;
  permissions: string[];
}

export interface SiteSettings {
  siteTitle: string;
  siteTagline: string;
  publicUrl: string;
  defaultLocale: string;
  enabledLocales: string[];
  activeModules: string[];
  activeTheme: string;
  installedAt: string | null;
}

export interface ModuleDescriptor {
  id: string;
  nameVi: string;
  nameEn: string;
  descriptionVi: string;
  descriptionEn: string;
  defaultTheme: string;
  enabled: boolean;
}

export interface AuditLogItem {
  id: string;
  actorUserId: string | null;
  actorLabel: string;
  ipAddr: string;
  action: string;
  resourceType: string;
  resourceId: string;
  details: Record<string, unknown>;
  createdAt: string;
}

export interface SystemOverview {
  version: string;
  dbDriver: string;
  uptimeSeconds: number;
  totalUsers: number;
  activeUsers: number;
  totalRoles: number;
  activeSessions: number;
  auditEventsCount: number;
  settings: SiteSettings;
  modules: ModuleDescriptor[];
  recentAudit: AuditLogItem[];
}

export interface SetupStatusResponse {
  installed: boolean;
  version: string;
  dbDriver: string;
  defaultLocale: string;
}

export interface AuthStateResponse {
  authenticated: boolean;
  requires2fa: boolean;
  csrfToken: string;
  user: PublicUser | null;
}

export interface PublicSession {
  id: string;
  ipAddr: string;
  userAgent: string;
  totpVerified: boolean;
  isCurrent: boolean;
  createdAt: string;
  expiresAt: string;
}

// ============================================================================
// Phase 2: CMS Content Types, Entries, Blocks, Media, Menus, Webhooks, Backups
// ============================================================================

export type FieldType =
  | 'text'
  | 'textarea'
  | 'number'
  | 'boolean'
  | 'select'
  | 'date'
  | 'media'
  | 'relation';

export interface FieldSchema {
  key: string;
  labelVi: string;
  labelEn: string;
  fieldType: FieldType;
  required: boolean;
  options: string[];
  targetContentType?: string;
}

export interface ContentType {
  id: string;
  slug: string;
  name: Record<string, string>;
  description: string;
  moduleOwner: string;
  hasArchive: boolean;
  urlPrefix: string;
  schema: FieldSchema[];
  icon: string;
  isSystem: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface TaxonomyRecord {
  id: string;
  slug: string;
  name: Record<string, string>;
  hierarchical: boolean;
  contentTypeSlugs: string[];
  createdAt: string;
}

export interface TermRecord {
  id: string;
  taxonomyId: string;
  locale: string;
  slug: string;
  name: string;
  description: string;
  parentId: string | null;
  sortOrder: number;
  createdAt: string;
}

export type BlockKind =
  | 'heading'
  | 'paragraph'
  | 'image'
  | 'quote'
  | 'code'
  | 'list'
  | 'callout'
  | 'hero'
  | 'cta'
  | 'services'
  | 'pricing'
  | 'faq'
  | 'contact_form'
  | 'plugin_block'
  | 'html';

export interface ContentBlock {
  id: string;
  kind: BlockKind;
  data: Record<string, unknown>;
}

export interface EntrySeo {
  metaTitle: string;
  metaDescription: string;
  ogImageUrl: string;
  canonicalUrl: string;
  noIndex: boolean;
}

export interface EntryRelationItem {
  fieldKey: string;
  targetEntryId: string;
  sortOrder: number;
}

export type EntryStatus = 'draft' | 'scheduled' | 'published' | 'archived';

export interface EntryRecord {
  id: string;
  contentTypeId: string;
  contentTypeSlug: string;
  translationGroupId: string;
  locale: string;
  slug: string;
  title: string;
  excerpt: string;
  status: EntryStatus;
  blocks: ContentBlock[];
  fields: Record<string, unknown>;
  seo: EntrySeo;
  featuredMediaId: string | null;
  authorId: string | null;
  isFeatured: boolean;
  termIds: string[];
  relations: EntryRelationItem[];
  publishedAt: string | null;
  scheduledAt: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface EntriesListResponse {
  items: EntryRecord[];
  total: number;
}

export interface EntryRevision {
  id: string;
  entryId: string;
  versionNum: number;
  title: string;
  excerpt: string;
  blocks: ContentBlock[];
  fields: Record<string, unknown>;
  seo: EntrySeo;
  changeNote: string;
  createdBy: string | null;
  createdAt: string;
}

export interface PreviewTokenResponse {
  previewUrl: string;
  token: string;
  expiresAt: string;
}

export interface MediaVariantFile {
  path: string;
  url: string;
  width: number;
  height: number;
  sizeBytes: number;
  mimeType: string;
}

export interface MediaVariants {
  webp?: MediaVariantFile;
  avif?: MediaVariantFile;
  thumbWebp?: MediaVariantFile;
  thumbAvif?: MediaVariantFile;
  mediumWebp?: MediaVariantFile;
  mediumAvif?: MediaVariantFile;
  largeWebp?: MediaVariantFile;
  largeAvif?: MediaVariantFile;
}

export interface MediaItem {
  id: string;
  filename: string;
  storagePath: string;
  url: string;
  mimeType: string;
  sizeBytes: number;
  width: number;
  height: number;
  sha256: string;
  alt: Record<string, string>;
  caption: Record<string, string>;
  variants: MediaVariants;
  uploadedBy: string | null;
  createdAt: string;
}

export interface MenuItemNode {
  id: string;
  label: string;
  url: string;
  openInNewTab: boolean;
  children: MenuItemNode[];
}

export interface MenuRecord {
  id: string;
  slug: string;
  name: string;
  location: string;
  locale: string;
  items: MenuItemNode[];
  updatedAt: string;
}

export interface PublicWebhook {
  id: string;
  name: string;
  targetUrl: string;
  events: string[];
  isActive: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface CreatedWebhookResponse {
  webhook: PublicWebhook;
  signingSecret: string;
}

export interface WebhookDeliveryRecord {
  id: string;
  webhookId: string;
  eventName: string;
  payload: Record<string, unknown>;
  attempt: number;
  statusCode: number | null;
  responseSnippet: string;
  deliveredAt: string | null;
  createdAt: string;
}

export interface BackupSummary {
  filename: string;
  sizeBytes: number;
  sha256: string;
  dbDriver: string;
  createdAt: string;
}

export interface BackupManifest {
  formatVersion: number;
  cmsVersion: string;
  dbDriver: string;
  createdAt: string;
  files: { path: string; sizeBytes: number; sha256: string }[];
}

// ============================================================================
// Phase 3: Themes, Child Themes & Live Customizer
// ============================================================================

export type CustomizerFieldType = 'color' | 'select' | 'range' | 'text' | 'boolean';

export interface CustomizerFieldDto {
  key: string;
  labelVi: string;
  labelEn: string;
  fieldType: CustomizerFieldType;
  default: string;
  options: string[];
  min: number | null;
  max: number | null;
  cssVar: string | null;
  cssUnit: string | null;
  section: string;
}

export interface ThemeWithState {
  slug: string;
  name: string;
  version: string;
  category: string;
  parent: string;
  author: string;
  license: string;
  descriptionVi: string;
  descriptionEn: string;
  previewPalette: string[];
  supports: {
    darkMode: boolean;
    modules: string[];
  };
  isBuiltin: boolean;
  inheritanceChain: string[];
  customizer: CustomizerFieldDto[];
  isActive: boolean;
  values: Record<string, string>;
}

export interface ThemesListResponse {
  activeTheme: string;
  themes: ThemeWithState[];
}

export interface CustomizerResponse {
  theme: Omit<ThemeWithState, 'isActive' | 'values'>;
  isActive: boolean;
  values: Record<string, string>;
}

// ============================================================================
// Phase 4: Toggleable Modules (Shop, Company Leads, Portfolio)
// ============================================================================

export interface ShopConfig {
  currency: string;
  defaultShippingFee: number;
  freeShippingThreshold: number;
  codEnabled: boolean;
  vietqrEnabled: boolean;
  bankBin: string;
  bankAccount: string;
  bankAccountName: string;
  bankName: string;
}

export interface ProductVariantRecord {
  id: string;
  productId: string;
  sku: string;
  title: string;
  attributes: Record<string, string>;
  priceAmount: number;
  compareAtAmount: number | null;
  stockQty: number;
  isActive: boolean;
}

export interface ProductRecord {
  id: string;
  slug: string;
  locale: string;
  title: string;
  summary: string;
  blocks: ContentBlock[];
  status: string;
  featuredImageUrl: string;
  galleryUrls: string[];
  isFeatured: boolean;
  variants: ProductVariantRecord[];
  minPrice: number;
  totalStock: number;
}

export interface CouponRecord {
  id: string;
  code: string;
  discountType: 'fixed' | 'percent';
  discountValue: number;
  minOrderAmount: number;
  maxDiscountAmount: number | null;
  usageLimit: number | null;
  usedCount: number;
  expiresAt: string | null;
  isActive: boolean;
}

export interface OrderItemRecord {
  id: string;
  productTitle: string;
  variantTitle: string;
  sku: string;
  unitPrice: number;
  quantity: number;
  lineTotal: number;
}

export interface OrderRecord {
  id: string;
  orderNumber: string;
  customerName: string;
  customerEmail: string;
  customerPhone: string;
  shippingAddress: string;
  note: string;
  paymentMethod: string;
  paymentStatus: string;
  orderStatus: string;
  currency: string;
  subtotalAmount: number;
  discountAmount: number;
  shippingAmount: number;
  totalAmount: number;
  couponCode: string | null;
  vietqrPayload: string;
  vietqrReference: string;
  vietqrSvg?: string;
  items: OrderItemRecord[];
  createdAt: string;
}

export interface ContactLeadRecord {
  id: string;
  name: string;
  email: string;
  phone: string;
  company: string;
  subject: string;
  message: string;
  sourcePage: string;
  status: string;
  ipAddr: string;
  createdAt: string;
}

export interface PortfolioGalleryItem {
  url: string;
  webpUrl: string;
  avifUrl: string;
  caption: string;
}

export interface PortfolioMetric {
  label: string;
  value: string;
}

export interface PortfolioProjectRecord {
  id: string;
  slug: string;
  locale: string;
  title: string;
  clientName: string;
  projectYear: string;
  roleSummary: string;
  summary: string;
  coverImageUrl: string;
  gallery: PortfolioGalleryItem[];
  tags: string[];
  metrics: PortfolioMetric[];
  blocks: ContentBlock[];
  liveUrl: string;
  status: string;
  isFeatured: boolean;
  sortOrder: number;
}

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly requestId: string;

  constructor(message: string, status: number, code: string, requestId: string) {
    super(message);
    this.status = status;
    this.code = code;
    this.requestId = requestId;
  }
}

// Keep CSRF token strictly in memory (never in localStorage).
let currentCsrfToken = '';

export function setCsrfToken(token: string): void {
  currentCsrfToken = token;
}

export function clearCsrfToken(): void {
  currentCsrfToken = '';
}

export function hasPermission(user: PublicUser | null, perm: string): boolean {
  if (!user) return false;
  return user.permissions.includes('*') || user.permissions.includes(perm);
}

async function parseJsonOrThrow<T>(res: Response): Promise<T> {
  const text = await res.text();
  let parsed: Record<string, unknown> = {};
  if (text) {
    try {
      parsed = JSON.parse(text) as Record<string, unknown>;
    } catch {
      parsed = { error: text };
    }
  }

  if (!res.ok) {
    const message =
      typeof parsed.error === 'string' && parsed.error.length > 0
        ? parsed.error
        : `HTTP ${res.status}`;
    const code = typeof parsed.code === 'string' ? parsed.code : 'http_error';
    const requestId =
      typeof parsed.requestId === 'string'
        ? parsed.requestId
        : res.headers.get('x-request-id') ?? '';
    throw new ApiError(message, res.status, code, requestId);
  }

  return parsed as unknown as T;
}

export async function apiRequest<T>(
  method: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE',
  path: string,
  body?: unknown,
): Promise<T> {
  const headers: Record<string, string> = {
    Accept: 'application/json',
  };
  if (body !== undefined) {
    headers['Content-Type'] = 'application/json';
  }
  if (method !== 'GET' && currentCsrfToken) {
    headers['X-CSRF-Token'] = currentCsrfToken;
  }

  const res = await fetch(path, {
    method,
    credentials: 'same-origin',
    headers,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });

  return parseJsonOrThrow<T>(res);
}

export async function apiUpload<T>(path: string, formData: FormData): Promise<T> {
  const headers: Record<string, string> = {
    Accept: 'application/json',
  };
  if (currentCsrfToken) {
    headers['X-CSRF-Token'] = currentCsrfToken;
  }
  const res = await fetch(path, {
    method: 'POST',
    credentials: 'same-origin',
    headers,
    body: formData,
  });
  return parseJsonOrThrow<T>(res);
}

// ============================================================================
// Phase 5: WebAssembly Plugins (Wasmtime Sandbox)
// ============================================================================

export interface PluginLimits {
  maxMemoryMb: number;
  maxExecutionMs: number;
  maxFuel: number;
}

export interface PluginContentTypeDef {
  slug: string;
  nameVi: string;
  nameEn: string;
  description: string;
}

export interface PluginSettingField {
  key: string;
  labelVi: string;
  labelEn: string;
  kind: string;
  defaultValue: string;
  options: string[];
  description: string;
}

export interface PluginPermissions {
  kvStorage: boolean;
  routes: string[];
  hooks: string[];
  blocks: string[];
  contentTypes: PluginContentTypeDef[];
  httpOutbound: string[];
  fsData: boolean;
}

export interface PluginManifest {
  slug: string;
  name: string;
  version: string;
  description: string;
  author: string;
  apiVersion: number;
  wasmFile: string;
  devOnly: boolean;
  limits: PluginLimits;
  permissions: PluginPermissions;
  settingsSchema: PluginSettingField[];
}

export interface PluginRecord {
  id: string;
  slug: string;
  name: string;
  version: string;
  description: string;
  author: string;
  apiVersion: number;
  wasmPath: string;
  wasmSha256: string;
  manifest: PluginManifest;
  requestedPermissions: PluginPermissions;
  approvedPermissions: PluginPermissions;
  status: string;
  devOnly: boolean;
  settings: Record<string, unknown>;
  lastError: string;
  installedAt: string;
  updatedAt: string;
}

export interface BundledPluginSummary {
  slug: string;
  manifest: PluginManifest;
  wasmSizeBytes: number;
  wasmSha256: string;
}

export interface PluginsListResponse {
  installed: PluginRecord[];
  bundled: BundledPluginSummary[];
}

export interface PluginBlockCapability {
  pluginSlug: string;
  blockKind: string;
  pluginName: string;
}

export interface PluginPaymentGateway {
  pluginSlug: string;
  pluginName: string;
  devOnly: boolean;
}

export interface PluginCapabilitiesResponse {
  blocks: PluginBlockCapability[];
  paymentGateways: PluginPaymentGateway[];
}
