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
  | 'relation'
  | `custom:${string}:${string}`;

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
  | 'scene_3d'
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
  shippingProvider?: string;
  shippingService?: string;
  shippingTrackingCode?: string;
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
  required?: boolean;
  min?: number | null;
  max?: number | null;
  description: string;
}

export interface PluginApiRouteDef {
  path: string;
  methods: string[];
  auth: string;
}

export interface PluginBlockDef {
  key: string;
  labelVi: string;
  labelEn: string;
  category: string;
  icon: string;
  propsSchema: PluginSettingField[];
}

export interface PluginFieldTypeDef {
  key: string;
  labelVi: string;
  labelEn: string;
  storageType: string;
  inputKind: string;
  options: string[];
}

export interface PluginAdminPageDef {
  slug: string;
  titleVi: string;
  titleEn: string;
  icon: string;
  requiredPermission: string;
  uiMode: 'schema' | 'sandbox_iframe' | string;
  iframeEntry: string;
}

export interface PluginDashboardWidgetDef {
  key: string;
  titleVi: string;
  titleEn: string;
  size: 'sm' | 'md' | 'lg' | string;
}

export interface PluginCronJobDef {
  name: string;
  intervalSeconds: number;
  description: string;
}

export interface PluginPermissions {
  kvStorage: boolean;
  routes: string[];
  apiRoutes?: PluginApiRouteDef[];
  hooks: string[];
  blocks: string[];
  blockDefs?: PluginBlockDef[];
  contentTypes: PluginContentTypeDef[];
  fieldTypes?: PluginFieldTypeDef[];
  adminPages?: PluginAdminPageDef[];
  dashboardWidgets?: PluginDashboardWidgetDef[];
  cronJobs?: PluginCronJobDef[];
  httpOutbound: string[];
  fsData: boolean;
  adminIframe?: boolean;
}

export interface PluginManifest {
  specVersion?: number;
  id?: string;
  slug: string;
  name: string;
  version: string;
  description: string;
  author: string;
  homepage?: string;
  repository?: string;
  license?: string;
  apiVersion: number;
  wasmFile: string;
  devOnly: boolean;
  limits: PluginLimits;
  permissions: PluginPermissions;
  settingsSchema: PluginSettingField[];
}

export interface PluginRecord {
  id: string;
  extensionId?: string;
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
  sourceType?: string;
  sourceRef?: string;
  signatureStatus?: string;
  signerKeyId?: string;
  consecutiveFailures?: number;
  totalFailures?: number;
  autoDisabledAt?: string | null;
  previousVersion?: string;
  installedAt: string;
  updatedAt: string;
}

export interface BundledPluginSummary {
  id?: string;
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
  labelVi?: string;
  labelEn?: string;
  propsSchema?: PluginSettingField[];
}

export interface PluginPaymentGateway {
  pluginSlug: string;
  pluginName: string;
  devOnly: boolean;
  supportsVerify?: boolean;
  supportsRefund?: boolean;
}

export interface PluginShippingProvider {
  pluginSlug: string;
  pluginName: string;
  supportsShipment?: boolean;
}

export interface DashboardWidgetItem {
  label: string;
  value: string;
  percent?: number;
}

export interface DashboardWidgetPayload {
  kind: 'metric' | 'list' | 'status' | 'bars' | string;
  value: string;
  subtitle: string;
  tone: string;
  items: DashboardWidgetItem[];
}

export interface RenderedDashboardWidget {
  pluginSlug: string;
  pluginName: string;
  key: string;
  titleVi: string;
  titleEn: string;
  size: string;
  ok: boolean;
  payload: DashboardWidgetPayload | null;
  error: string | null;
}

export interface AdminUiDocument {
  title: string;
  subtitle: string;
  notice: string;
  components: Record<string, unknown>[];
}

export interface PluginAdminPageResponse {
  pluginSlug: string;
  pluginName: string;
  page: PluginAdminPageDef;
  document: AdminUiDocument | null;
  iframeUrl: string | null;
}

export interface PluginCapabilitiesResponse {
  blocks: PluginBlockCapability[];
  paymentGateways: PluginPaymentGateway[];
  shippingProviders?: PluginShippingProvider[];
  fieldTypes?: { pluginSlug: string; pluginName: string; def: PluginFieldTypeDef }[];
  adminPages?: { pluginSlug: string; pluginName: string; page: PluginAdminPageDef }[];
  dashboardWidgets?: { pluginSlug: string; pluginName: string; widget: PluginDashboardWidgetDef }[];
}

// ============================================================================
// Extension Ecosystem (Spec v1): Staging Inspect, Trusted Keys, Registries, Rollback
// ============================================================================

export interface TrustedSigningKeyRecord {
  id: string;
  keyId: string;
  label: string;
  publicKey: string;
  addedBy: string | null;
  createdAt: string;
}

export interface RegistryReleaseEntry {
  version: string;
  cmsCompatibility: string;
  abiCompatibility: string;
  downloadUrl: string;
  sha256: string;
  signed: boolean;
  keyId: string;
  publishedAt: string;
}

export interface RegistryExtensionEntry {
  id: string;
  slug: string;
  kind: 'theme' | 'plugin';
  name: string;
  summary: string;
  author: string;
  license: string;
  homepage: string;
  previewImage: string;
  releases: RegistryReleaseEntry[];
}

export interface RegistryIndex {
  specVersion: number;
  registryName: string;
  description: string;
  homepage: string;
  generatedAt: string;
  extensions: RegistryExtensionEntry[];
}

export interface ExtensionRegistryRecord {
  id: string;
  name: string;
  url: string;
  publicKey: string;
  enabled: boolean;
  lastSyncedAt: string | null;
  lastError: string;
  cachedIndex: RegistryIndex | null;
  createdAt: string;
  updatedAt: string;
}

export interface ExtensionPolicy {
  requireSignedExtensions: boolean;
  circuitBreakerThreshold: number;
}

export interface SignatureVerificationReport {
  status: 'verified_trusted' | 'verified_untrusted_key' | 'unsigned' | 'invalid';
  keyId: string;
  publicKey: string;
  trustedLabel: string;
  signedAt: string;
  checksumsSha256: string;
  fileCountVerified: number;
  message: string;
}

export interface CompatibilityReport {
  compatible: boolean;
  cmsCompatible: boolean;
  abiCompatible: boolean;
  specCompatible: boolean;
  issues: string[];
  warnings: string[];
}

export interface ExtensionInspectReport {
  stageId: string;
  kind: 'theme' | 'plugin';
  extensionId: string;
  slug: string;
  name: string;
  version: string;
  author: string;
  license: string;
  description: string;
  homepage: string;
  repository: string;
  sourceType: string;
  sourceRef: string;
  packageSha256: string;
  totalUncompressedBytes: number;
  readmeMd: string;
  licenseText: string;
  locales: string[];
  previewUrls: string[];
  compatibility: CompatibilityReport;
  missingDependencies: string[];
  signature: SignatureVerificationReport;
  devOnly: boolean;
  existingVersion: string | null;
  riskLevel: 'low' | 'medium' | 'high';
  requestedPermissions: PluginPermissions | null;
  permissionDiff: string[];
  requiresUnsignedAck: boolean;
  blockedBySignedPolicy: boolean;
}

export interface ExtensionVersionRecord {
  id: string;
  kind: 'theme' | 'plugin';
  slug: string;
  extensionId: string;
  version: string;
  checksumSha256: string;
  signatureStatus: string;
  signerKeyId: string;
  installedAt: string;
  isCurrent: boolean;
}

// ============================================================================
// Visual Drag-and-Drop Builder & Three.js Studio Types
// ============================================================================

export type LayoutItemKind =
  | 'scene_3d'
  | 'hero'
  | 'heading'
  | 'paragraph'
  | 'image'
  | 'cta'
  | 'services'
  | 'pricing'
  | 'faq'
  | 'contact_form'
  | 'quote'
  | 'code'
  | 'list'
  | 'callout'
  | 'stats'
  | 'spacer'
  | 'divider'
  | 'recent_entries'
  | 'active_modules'
  | 'html';

export interface LayoutItem {
  id: string;
  kind: LayoutItemKind;
  colSpan: number;
  align: 'left' | 'center' | 'right';
  data: Record<string, unknown>;
}

export interface LayoutRow {
  id: string;
  label: string;
  columns: 1 | 2 | 3 | 4;
  gap: 'none' | 'sm' | 'md' | 'lg';
  paddingY: 'none' | 'sm' | 'md' | 'lg' | 'xl';
  background: 'transparent' | 'surface' | 'muted' | 'dark' | 'accent' | 'custom';
  customBg: string;
  customText: string;
  radius: 'none' | 'sm' | 'md' | 'lg';
  maxWidth: 'container' | 'narrow' | 'wide' | 'full';
  hideOnDesktop: boolean;
  hideOnTablet: boolean;
  hideOnMobile: boolean;
  items: LayoutItem[];
}

export interface HeaderBuilderConfig {
  sticky: boolean;
  showTagline: boolean;
  showLangSwitch: boolean;
  showThemeToggle: boolean;
  ctaLabel: string;
  ctaUrl: string;
  leftWidgets: string[];
  centerWidgets: string[];
  rightWidgets: string[];
}

export interface FooterLinkConfig {
  label: string;
  url: string;
}

export interface FooterColumnConfig {
  id: string;
  title: string;
  text: string;
  links: FooterLinkConfig[];
}

export interface FooterBuilderConfig {
  layoutStyle: 'columns' | 'minimal' | 'centered';
  copyright: string;
  showApiLinks: boolean;
  columns: FooterColumnConfig[];
}

export interface VisualLayoutDoc {
  schemaVersion: number;
  enabled: boolean;
  rows: LayoutRow[];
  header?: HeaderBuilderConfig | null;
  footer?: FooterBuilderConfig | null;
  customCss: string;
}

export interface ThemeLayoutResponse {
  themeSlug: string;
  target: string;
  isCustomSaved: boolean;
  layout: VisualLayoutDoc;
  updatedAt: string | null;
}

export interface LayoutPatternRecord {
  id: string;
  name: string;
  category: string;
  description: string;
  row: LayoutRow;
  createdBy: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface ThemeLayoutExportBundle {
  schemaVersion: number;
  themeSlug: string;
  exportedAt: string;
  customizerValues: Record<string, string>;
  layouts: Record<string, VisualLayoutDoc>;
}

export interface ImportLayoutResponse {
  ok: boolean;
  importedTargets: string[];
  importedCustomizerKeys: number;
}

// ============================================================================
// Version & Update Center Types
// ============================================================================

export interface UpdateConfig {
  channel: 'stable' | 'prerelease' | 'custom';
  repoOwner: string;
  repoName: string;
  pinnedVersion: string;
  customManifestUrl: string;
  autoBackupBeforeUpdate: boolean;
  autoCheckEnabled: boolean;
}

export interface ReleaseAssetInfo {
  name: string;
  downloadUrl: string;
  sizeBytes: number;
}

export interface ReleaseInfo {
  tag: string;
  version: string;
  name: string;
  prerelease: boolean;
  publishedAt: string;
  htmlUrl: string;
  notes: string;
  assets: ReleaseAssetInfo[];
}

export interface ExtensionUpdateItem {
  kind: 'theme' | 'plugin';
  slug: string;
  extensionId: string;
  name: string;
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  registryId: string;
  registryName: string;
  packageUrl: string;
}

export interface UpdateStatusReport {
  currentVersion: string;
  targetPlatform: string;
  dbDriver: string;
  binaryPath: string;
  canSelfReplaceBinary: boolean;
  hasBinaryRollback: boolean;
  config: UpdateConfig;
  lastCheckedAt: string | null;
  lastError: string;
  updateAvailable: boolean;
  latestRelease: ReleaseInfo | null;
  availableReleases: ReleaseInfo[];
  extensionUpdates: ExtensionUpdateItem[];
}

export interface ApplyUpdateResult {
  ok: boolean;
  applied: boolean;
  requiresRestart: boolean;
  requiresManualStep: boolean;
  previousVersion: string;
  targetVersion: string;
  backupFilename: string | null;
  verifiedSha256: string | null;
  message: string;
  fallbackCommand: string | null;
}

export interface RollbackBinaryResult {
  ok: boolean;
  requiresRestart: boolean;
  message: string;
}


