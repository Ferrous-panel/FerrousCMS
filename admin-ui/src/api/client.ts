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
