import { ChangeEvent, FormEvent, useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  Github,
  Globe,
  KeyRound,
  Package,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  Upload,
} from 'lucide-react';
import {
  apiRequest,
  apiUpload,
  ExtensionInspectReport,
  ExtensionRegistryRecord,
  PluginPermissions,
  TrustedSigningKeyRecord,
} from '../api/client';
import { tr, UiLang } from '../i18n';

interface Props {
  kind: 'theme' | 'plugin';
  lang: UiLang;
  onInstalled: (msg: string) => Promise<void> | void;
}

type SourceTab = 'upload' | 'url' | 'github' | 'registry' | 'keys';

export function ExtensionInstallPanel({ kind, lang, onInstalled }: Props) {
  const [tab, setTab] = useState<SourceTab>('upload');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  // External source form state
  const [httpsUrl, setHttpsUrl] = useState('');
  const [githubRepo, setGithubRepo] = useState('');
  const [githubTag, setGithubTag] = useState('');

  // Registries & Trusted Keys
  const [registries, setRegistries] = useState<ExtensionRegistryRecord[]>([]);
  const [regName, setRegName] = useState('');
  const [regUrl, setRegUrl] = useState('');
  const [regPubKey, setRegPubKey] = useState('');

  const [trustedKeys, setTrustedKeys] = useState<TrustedSigningKeyRecord[]>([]);
  const [keyLabel, setKeyLabel] = useState('');
  const [keyPublic, setKeyPublic] = useState('');

  // Staged inspection & review state
  const [report, setReport] = useState<ExtensionInspectReport | null>(null);
  const [ackUnsigned, setAckUnsigned] = useState(false);
  const [trustKey, setTrustKey] = useState(false);
  const [trustLabel, setTrustLabel] = useState('');
  const [confirmDevOnly, setConfirmDevOnly] = useState(false);
  const [activateNow, setActivateNow] = useState(true);
  const [chosenPerms, setChosenPerms] = useState<PluginPermissions | null>(null);

  const loadMeta = useCallback(async () => {
    try {
      const [regRes, keyRes] = await Promise.all([
        apiRequest<{ items: ExtensionRegistryRecord[] }>('GET', '/api/v1/extensions/registries'),
        apiRequest<{ items: TrustedSigningKeyRecord[] }>('GET', '/api/v1/extensions/trusted-keys'),
      ]);
      setRegistries(regRes.items);
      setTrustedKeys(keyRes.items);
    } catch {
      // ignore if user lacks extensions permission
    }
  }, []);

  useEffect(() => {
    void loadMeta();
  }, [loadMeta]);

  function openReport(r: ExtensionInspectReport) {
    setReport(r);
    setAckUnsigned(false);
    setTrustKey(false);
    setTrustLabel(r.author || r.signature.keyId);
    setConfirmDevOnly(false);
    setActivateNow(kind === 'plugin' ? !r.devOnly : true);
    setChosenPerms(r.requestedPermissions ? structuredClone(r.requestedPermissions) : null);
    setError('');
    setNotice('');
  }

  async function handleInspectUpload(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    setBusy(true);
    setError('');
    try {
      const fd = new FormData();
      fd.append('kind', kind);
      fd.append('file', file);
      const rep = await apiUpload<ExtensionInspectReport>('/api/v1/extensions/inspect-upload', fd);
      openReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Inspect failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleInspectUrl(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      const rep = await apiRequest<ExtensionInspectReport>('POST', '/api/v1/extensions/inspect-source', {
        kind,
        sourceType: 'url',
        url: httpsUrl.trim(),
      });
      openReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'HTTPS inspect failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleInspectGithub(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      const rep = await apiRequest<ExtensionInspectReport>('POST', '/api/v1/extensions/inspect-source', {
        kind,
        sourceType: 'github',
        githubRepo: githubRepo.trim(),
        githubTag: githubTag.trim(),
      });
      openReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'GitHub Release inspect failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleInspectFromRegistry(registryId: string, extensionId: string, version: string) {
    setBusy(true);
    setError('');
    try {
      const rep = await apiRequest<ExtensionInspectReport>('POST', '/api/v1/extensions/inspect-source', {
        kind,
        sourceType: 'registry',
        registryId,
        extensionId,
        version,
      });
      openReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Registry inspect failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleAddRegistry(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError('');
    setNotice('');
    try {
      const created = await apiRequest<ExtensionRegistryRecord>('POST', '/api/v1/extensions/registries', {
        name: regName.trim(),
        url: regUrl.trim(),
        publicKey: regPubKey.trim(),
      });
      setRegName('');
      setRegUrl('');
      setRegPubKey('');
      await apiRequest('POST', `/api/v1/extensions/registries/${created.id}/sync`);
      setNotice(tr(lang, `Đã thêm và đồng bộ kho '${created.name}'.`, `Added and synced registry '${created.name}'.`));
      await loadMeta();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Add registry failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleSyncRegistry(id: string) {
    setBusy(true);
    setError('');
    try {
      await apiRequest('POST', `/api/v1/extensions/registries/${id}/sync`);
      setNotice(tr(lang, 'Đã đồng bộ chỉ mục registry.', 'Registry index synced.'));
      await loadMeta();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Registry sync failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleDeleteRegistry(id: string) {
    setBusy(true);
    try {
      await apiRequest('DELETE', `/api/v1/extensions/registries/${id}`);
      await loadMeta();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete registry failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleAddTrustedKey(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      const added = await apiRequest<TrustedSigningKeyRecord>('POST', '/api/v1/extensions/trusted-keys', {
        label: keyLabel.trim(),
        publicKey: keyPublic.trim(),
      });
      setKeyLabel('');
      setKeyPublic('');
      setNotice(tr(lang, `Đã thêm khóa tin cậy ${added.keyId}.`, `Added trusted key ${added.keyId}.`));
      await loadMeta();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Invalid Ed25519 public key');
    } finally {
      setBusy(false);
    }
  }

  async function handleDeleteKey(id: string) {
    setBusy(true);
    try {
      await apiRequest('DELETE', `/api/v1/extensions/trusted-keys/${id}`);
      await loadMeta();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Delete key failed');
    } finally {
      setBusy(false);
    }
  }

  async function handleCommit(e: FormEvent) {
    e.preventDefault();
    if (!report) return;
    setBusy(true);
    setError('');
    try {
      const res = await apiRequest<{ slug: string; version: string; previousVersion: string }>(
        'POST',
        `/api/v1/extensions/commit/${encodeURIComponent(report.stageId)}`,
        {
          acknowledgeUnsigned: ackUnsigned,
          trustSignerKey: trustKey,
          trustKeyLabel: trustLabel,
          confirmDevOnly,
          approvedPermissions: chosenPerms,
          activateImmediately: activateNow,
        },
      );
      setReport(null);
      await loadMeta();
      await onInstalled(
        tr(
          lang,
          `Đã cài đặt ${kind} '${res.slug}' v${res.version}${res.previousVersion ? ` (nâng cấp từ v${res.previousVersion}, có thể rollback)` : ''}.`,
          `Installed ${kind} '${res.slug}' v${res.version}${res.previousVersion ? ` (upgraded from v${res.previousVersion}, rollback ready)` : ''}.`,
        ),
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Commit install failed');
    } finally {
      setBusy(false);
    }
  }

  const togglePermStr = (field: 'routes' | 'hooks' | 'blocks' | 'httpOutbound', val: string) => {
    if (!chosenPerms) return;
    const cur = chosenPerms[field];
    const next = cur.includes(val) ? cur.filter((x) => x !== val) : [...cur, val];
    setChosenPerms({ ...chosenPerms, [field]: next });
  };

  return (
    <div className="rounded-2xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="text-sm font-bold flex items-center gap-2">
          <Download className="w-4 h-4 text-orange-600" />
          {kind === 'theme'
            ? tr(lang, 'Cài Theme từ bên ngoài (Spec v1 — Duyệt & Xác minh chữ ký)', 'Install External Theme (Spec v1 — Inspect & Verify Signature)')
            : tr(lang, 'Cài Plugin từ bên ngoài (Spec v1 — Duyệt chữ ký & Quyền)', 'Install External Plugin (Spec v1 — Verify Signature & Permissions)')}
        </div>
        <div className="flex flex-wrap gap-1.5 text-xs">
          {(
            [
              ['upload', Upload, tr(lang, 'Tải .zip', 'Upload .zip')],
              ['url', Globe, 'HTTPS URL'],
              ['github', Github, 'GitHub Release'],
              ['registry', Package, tr(lang, 'Kho (Registry)', 'Registries')],
              ['keys', KeyRound, tr(lang, 'Khóa Ed25519', 'Trusted Keys')],
            ] as const
          ).map(([id, Icon, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={`inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg font-medium cursor-pointer border ${
                tab === id
                  ? 'bg-orange-600 text-white border-orange-600'
                  : 'border-slate-200 dark:border-slate-700 hover:border-orange-400'
              }`}
            >
              <Icon className="w-3.5 h-3.5" />
              {label}
            </button>
          ))}
        </div>
      </div>

      {error && (
        <div className="p-3 rounded-xl bg-red-50 dark:bg-red-950/40 border border-red-300 dark:border-red-800 text-xs text-red-700 dark:text-red-300">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3 rounded-xl bg-emerald-50 dark:bg-emerald-950/40 border border-emerald-300 dark:border-emerald-800 text-xs text-emerald-700 dark:text-emerald-300">
          {notice}
        </div>
      )}

      {tab === 'upload' && (
        <div className="flex flex-wrap items-center gap-3 text-xs">
          <label className="inline-flex items-center gap-2 px-4 py-2 rounded-xl bg-orange-600 hover:bg-orange-700 text-white font-semibold cursor-pointer">
            <Upload className="w-4 h-4" />
            {busy ? tr(lang, 'Đang kiểm duyệt gói…', 'Inspecting package…') : tr(lang, 'Chọn file .zip để kiểm tra trước khi cài', 'Choose .zip to Inspect Before Install')}
            <input
              type="file"
              accept=".zip,application/zip"
              disabled={busy}
              onChange={(e) => void handleInspectUpload(e)}
              className="hidden"
            />
          </label>
          <span className="text-slate-500">
            {tr(
              lang,
              'Chống zip-slip, zip-bomb (tỷ lệ nén <= 100:1), kiểm tra SemVer, SHA-256 và chữ ký Ed25519 trước khi ghi đĩa.',
              'Checks zip-slip, zip-bomb (ratio <= 100:1), SemVer compatibility, SHA-256 checksums, and Ed25519 signature before touching disk.',
            )}
          </span>
        </div>
      )}

      {tab === 'url' && (
        <form onSubmit={(e) => void handleInspectUrl(e)} className="flex flex-wrap gap-2">
          <input
            type="url"
            required
            placeholder="https://releases.example.org/acme.package-1.0.0.zip"
            value={httpsUrl}
            onChange={(e) => setHttpsUrl(e.target.value)}
            className="flex-1 min-w-[260px] px-3 py-2 rounded-xl border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
          />
          <button
            type="submit"
            disabled={busy}
            className="px-4 py-2 rounded-xl bg-orange-600 text-white text-xs font-semibold cursor-pointer disabled:opacity-50"
          >
            {busy ? tr(lang, 'Đang tải & kiểm duyệt…', 'Fetching…') : tr(lang, 'Tải & Kiểm tra', 'Fetch & Inspect')}
          </button>
        </form>
      )}

      {tab === 'github' && (
        <form onSubmit={(e) => void handleInspectGithub(e)} className="flex flex-wrap gap-2">
          <input
            type="text"
            required
            placeholder="owner/repo (vd: Ferrous-panel/ferrouscms-theme-nordic-journal)"
            value={githubRepo}
            onChange={(e) => setGithubRepo(e.target.value)}
            className="flex-1 min-w-[240px] px-3 py-2 rounded-xl border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
          />
          <input
            type="text"
            placeholder={tr(lang, 'Tag (để trống = mới nhất)', 'Tag (blank = latest)')}
            value={githubTag}
            onChange={(e) => setGithubTag(e.target.value)}
            className="w-44 px-3 py-2 rounded-xl border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
          />
          <button
            type="submit"
            disabled={busy}
            className="px-4 py-2 rounded-xl bg-orange-600 text-white text-xs font-semibold cursor-pointer disabled:opacity-50"
          >
            {busy ? tr(lang, 'Đang tải…', 'Fetching…') : tr(lang, 'Lấy GitHub Release', 'Fetch Release')}
          </button>
        </form>
      )}

      {tab === 'registry' && (
        <div className="space-y-4">
          <form onSubmit={(e) => void handleAddRegistry(e)} className="grid sm:grid-cols-12 gap-2">
            <input
              required
              placeholder={tr(lang, 'Tên kho', 'Registry name')}
              value={regName}
              onChange={(e) => setRegName(e.target.value)}
              className="sm:col-span-3 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
            />
            <input
              required
              type="url"
              placeholder="https://registry.example.org/index.json"
              value={regUrl}
              onChange={(e) => setRegUrl(e.target.value)}
              className="sm:col-span-4 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
            />
            <input
              placeholder={tr(lang, 'Khóa Ed25519 (tùy chọn)', 'Ed25519 pubkey (optional)')}
              value={regPubKey}
              onChange={(e) => setRegPubKey(e.target.value)}
              className="sm:col-span-3 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
            />
            <button
              type="submit"
              disabled={busy}
              className="sm:col-span-2 px-3 py-1.5 rounded-lg bg-slate-900 dark:bg-slate-100 text-white dark:text-slate-900 text-xs font-semibold cursor-pointer"
            >
              {tr(lang, 'Thêm kho', 'Add Registry')}
            </button>
          </form>

          {registries.length === 0 ? (
            <p className="text-xs text-slate-500">
              {tr(lang, 'Chưa thêm kho (registry) ngoài nào. Bạn có thể thêm bất kỳ URL HTTPS index.json chuẩn Spec v1 nào ở trên.', 'No external registries configured yet. Add any Spec v1 HTTPS index.json URL above.')}
            </p>
          ) : (
            <div className="space-y-3">
              {registries.map((r) => {
                const matching = (r.cachedIndex?.extensions ?? []).filter((e) => e.kind === kind);
                return (
                  <div key={r.id} className="rounded-xl border border-slate-200 dark:border-slate-800 p-3 space-y-2">
                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                      <div>
                        <span className="font-bold">{r.name}</span>{' '}
                        <span className="font-mono text-slate-500">{r.url}</span>
                        {r.lastError && <span className="ml-2 text-red-600">({r.lastError})</span>}
                      </div>
                      <div className="flex gap-1.5">
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void handleSyncRegistry(r.id)}
                          className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer"
                        >
                          <RefreshCw className="w-3 h-3" />
                          {tr(lang, 'Đồng bộ', 'Sync')}
                        </button>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void handleDeleteRegistry(r.id)}
                          className="p-1 rounded-lg border border-red-200 text-red-600 cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>
                    {matching.length > 0 && (
                      <div className="grid sm:grid-cols-2 gap-2 pt-1">
                        {matching.map((ext) => {
                          const latest = ext.releases[0];
                          return (
                            <div
                              key={ext.id}
                              className="p-2.5 rounded-lg bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-800 flex items-center justify-between gap-2 text-xs"
                            >
                              <div>
                                <div className="font-semibold">
                                  {ext.name} <span className="font-mono text-[11px] text-slate-500">v{latest?.version}</span>
                                </div>
                                <div className="font-mono text-[11px] text-slate-500">{ext.id}</div>
                              </div>
                              {latest && (
                                <button
                                  type="button"
                                  disabled={busy}
                                  onClick={() => void handleInspectFromRegistry(r.id, ext.id, latest.version)}
                                  className="px-2.5 py-1 rounded-lg bg-orange-600 text-white font-semibold cursor-pointer"
                                >
                                  {tr(lang, 'Kiểm tra & Cài', 'Inspect')}
                                </button>
                              )}
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {tab === 'keys' && (
        <div className="space-y-3">
          <form onSubmit={(e) => void handleAddTrustedKey(e)} className="grid sm:grid-cols-12 gap-2">
            <input
              required
              placeholder={tr(lang, 'Nhãn nhà phát hành', 'Publisher label')}
              value={keyLabel}
              onChange={(e) => setKeyLabel(e.target.value)}
              className="sm:col-span-4 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs"
            />
            <input
              required
              placeholder={tr(lang, 'Khóa công khai Ed25519 (base64 hoặc 64 hex)', 'Ed25519 public key (base64 or 64 hex)')}
              value={keyPublic}
              onChange={(e) => setKeyPublic(e.target.value)}
              className="sm:col-span-6 px-3 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-transparent text-xs font-mono"
            />
            <button
              type="submit"
              disabled={busy}
              className="sm:col-span-2 px-3 py-1.5 rounded-lg bg-emerald-600 text-white text-xs font-semibold cursor-pointer"
            >
              {tr(lang, 'Thêm khóa', 'Trust Key')}
            </button>
          </form>
          {trustedKeys.length === 0 ? (
            <p className="text-xs text-slate-500">
              {tr(lang, 'Chưa có khóa công khai Ed25519 nào trong danh sách tin cậy.', 'No trusted Ed25519 publisher keys added yet.')}
            </p>
          ) : (
            <div className="space-y-1.5">
              {trustedKeys.map((k) => (
                <div
                  key={k.id}
                  className="flex items-center justify-between gap-2 p-2.5 rounded-lg bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-800 text-xs"
                >
                  <div>
                    <span className="font-semibold">{k.label}</span>{' '}
                    <span className="font-mono text-emerald-700 dark:text-emerald-400">{k.keyId}</span>
                    <div className="font-mono text-[11px] text-slate-500 truncate max-w-md">{k.publicKey}</div>
                  </div>
                  <button
                    type="button"
                    onClick={() => void handleDeleteKey(k.id)}
                    className="p-1 rounded border border-red-200 text-red-600 cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Pre-Install Staging Review Card */}
      {report && (
        <form
          onSubmit={(e) => void handleCommit(e)}
          className="mt-4 rounded-2xl border-2 border-orange-500 bg-slate-50/70 dark:bg-slate-950 p-4 space-y-4"
        >
          <div className="flex flex-wrap items-start justify-between gap-2">
            <div>
              <h3 className="text-sm font-bold flex items-center gap-2">
                <ShieldCheck className="w-4 h-4 text-orange-600" />
                {report.name} <span className="font-mono text-xs text-slate-500">v{report.version}</span>
                {report.existingVersion && (
                  <span className="text-[11px] font-mono px-2 py-0.5 rounded-full bg-blue-100 text-blue-800 dark:bg-blue-950 dark:text-blue-200">
                    {tr(lang, `Nâng cấp từ v${report.existingVersion}`, `Upgrade from v${report.existingVersion}`)}
                  </span>
                )}
              </h3>
              <p className="text-[11px] font-mono text-slate-500 mt-0.5">
                id: {report.extensionId} · slug: {report.slug} · author: {report.author || 'N/A'} · license: {report.license || 'N/A'}
              </p>
            </div>
            <button
              type="button"
              onClick={() => setReport(null)}
              className="text-xs px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer"
            >
              {tr(lang, 'Hủy', 'Cancel')}
            </button>
          </div>

          {/* Signature Verification Banner */}
          {report.signature.status === 'verified_trusted' && (
            <div className="p-3 rounded-xl border border-emerald-400 bg-emerald-50 dark:bg-emerald-950/40 text-xs text-emerald-800 dark:text-emerald-200 flex items-center gap-2">
              <CheckCircle2 className="w-4 h-4 shrink-0" />
              <span>
                <strong>Ed25519 Verified:</strong> {report.signature.trustedLabel} ({report.signature.keyId}) ·{' '}
                {report.signature.fileCountVerified} files checked.
              </span>
            </div>
          )}

          {report.signature.status === 'verified_untrusted_key' && (
            <div className="p-3 rounded-xl border border-amber-400 bg-amber-50 dark:bg-amber-950/40 text-xs text-amber-900 dark:text-amber-200 space-y-2">
              <div className="font-bold flex items-center gap-1.5">
                <ShieldAlert className="w-4 h-4 shrink-0" />
                {tr(
                  lang,
                  `Chữ ký Ed25519 hợp lệ (${report.signature.keyId}) nhưng khóa nhà phát hành chưa có trong danh sách tin cậy.`,
                  `Valid Ed25519 signature (${report.signature.keyId}), but signer key is not yet in Trusted Keys.`,
                )}
              </div>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={trustKey}
                  onChange={(e) => {
                    setTrustKey(e.target.checked);
                    if (e.target.checked) setAckUnsigned(true);
                  }}
                />
                <span>{tr(lang, 'Tin cậy khóa nhà phát hành này cho các bản cập nhật sau', 'Trust this publisher signing key')}</span>
              </label>
              {trustKey && (
                <input
                  value={trustLabel}
                  onChange={(e) => setTrustLabel(e.target.value)}
                  placeholder="Publisher label"
                  className="px-2.5 py-1 rounded-lg border border-amber-400 bg-white dark:bg-slate-900 text-xs"
                />
              )}
              {!trustKey && (
                <label className="flex items-center gap-2 cursor-pointer font-semibold">
                  <input type="checkbox" checked={ackUnsigned} onChange={(e) => setAckUnsigned(e.target.checked)} />
                  <span>{tr(lang, 'Cài 1 lần mà không thêm khóa vào danh sách tin cậy', 'Install once without adding key to Trusted Keys')}</span>
                </label>
              )}
            </div>
          )}

          {report.signature.status === 'unsigned' && (
            <div className="p-3.5 rounded-xl border-2 border-red-400 bg-red-50 dark:bg-red-950/50 text-xs text-red-900 dark:text-red-200 space-y-2">
              <div className="font-bold flex items-center gap-1.5">
                <AlertTriangle className="w-4 h-4 shrink-0" />
                {tr(
                  lang,
                  'CẢNH BÁO: GÓI CHƯA ĐƯỢC KÝ SỐ (UNSIGNED)! Chỉ cài đặt nếu bạn hoàn toàn tin tưởng nguồn gốc file.',
                  'WARNING: UNSIGNED PACKAGE! No Ed25519 signature found. Only proceed if you trust this source.',
                )}
              </div>
              {report.blockedBySignedPolicy ? (
                <div className="font-semibold">
                  {tr(
                    lang,
                    'Chính sách bảo mật hiện tại đang bật "Bắt buộc gói đã ký" (requireSignedExtensions=true). Không thể cài gói chưa ký.',
                    'Site security policy requires signed extensions (requireSignedExtensions=true). Installation is blocked.',
                  )}
                </div>
              ) : (
                <label className="flex items-center gap-2 cursor-pointer font-semibold">
                  <input type="checkbox" checked={ackUnsigned} onChange={(e) => setAckUnsigned(e.target.checked)} />
                  <span>
                    {tr(
                      lang,
                      'Tôi hiểu rủi ro của gói chưa ký và xác nhận tiếp tục cài đặt.',
                      'I understand the risk of an unsigned package and confirm installation.',
                    )}
                  </span>
                </label>
              )}
            </div>
          )}

          {/* Compatibility & Missing Dependencies */}
          {(!report.compatibility.compatible || report.missingDependencies.length > 0) && (
            <div className="p-3 rounded-xl border border-red-400 bg-red-50 dark:bg-red-950/40 text-xs text-red-800 dark:text-red-200 space-y-1">
              <div className="font-bold">{tr(lang, 'Không tương thích / Thiếu phụ thuộc:', 'Compatibility / Dependency Errors:')}</div>
              {[...report.compatibility.issues, ...report.missingDependencies].map((issue, i) => (
                <div key={i}>• {issue}</div>
              ))}
            </div>
          )}

          {/* Preview Images */}
          {report.previewUrls.length > 0 && (
            <div className="flex flex-wrap gap-3">
              {report.previewUrls.map((u) => (
                <img
                  key={u}
                  src={u}
                  alt="Extension preview"
                  className="h-28 rounded-lg border border-slate-200 dark:border-slate-700 object-cover"
                />
              ))}
            </div>
          )}

          {/* Permission Diff on Upgrade */}
          {report.permissionDiff.length > 0 && (
            <div className="p-3 rounded-xl border border-amber-300 bg-amber-50/70 dark:bg-amber-950/30 text-xs space-y-1">
              <div className="font-bold">{tr(lang, 'Quyền mới được yêu cầu trong bản nâng cấp:', 'New permissions requested in this upgrade:')}</div>
              <div className="font-mono">{report.permissionDiff.join(', ')}</div>
            </div>
          )}

          {/* Plugin Permission Review Checklist */}
          {kind === 'plugin' && report.requestedPermissions && chosenPerms && (
            <div className="p-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 space-y-2 text-xs">
              <div className="flex items-center justify-between">
                <span className="font-bold">
                  {tr(lang, 'Quyền Plugin yêu cầu', 'Requested Plugin Permissions')}
                </span>
                <span className="font-mono uppercase px-2 py-0.5 rounded bg-slate-100 dark:bg-slate-800">
                  Risk: {report.riskLevel}
                </span>
              </div>
              <div className="grid sm:grid-cols-2 gap-2">
                {report.requestedPermissions.kvStorage && (
                  <label className="flex items-center gap-2">
                    <input
                      type="checkbox"
                      checked={chosenPerms.kvStorage}
                      onChange={(e) => setChosenPerms({ ...chosenPerms, kvStorage: e.target.checked })}
                    />
                    <span>kv_storage</span>
                  </label>
                )}
                {report.requestedPermissions.fsData && (
                  <label className="flex items-center gap-2">
                    <input
                      type="checkbox"
                      checked={chosenPerms.fsData}
                      onChange={(e) => setChosenPerms({ ...chosenPerms, fsData: e.target.checked })}
                    />
                    <span>fs_data (chroot)</span>
                  </label>
                )}
                {report.requestedPermissions.adminIframe && (
                  <label className="flex items-center gap-2 text-red-600 font-semibold">
                    <input
                      type="checkbox"
                      checked={Boolean(chosenPerms.adminIframe)}
                      onChange={(e) => setChosenPerms({ ...chosenPerms, adminIframe: e.target.checked })}
                    />
                    <span>admin_iframe (sandboxed null-origin iframe)</span>
                  </label>
                )}
                {report.requestedPermissions.hooks.map((h) => (
                  <label key={h} className="flex items-center gap-2 font-mono">
                    <input
                      type="checkbox"
                      checked={chosenPerms.hooks.includes(h)}
                      onChange={() => togglePermStr('hooks', h)}
                    />
                    <span>hook:{h}</span>
                  </label>
                ))}
                {report.requestedPermissions.routes.map((r) => (
                  <label key={r} className="flex items-center gap-2 font-mono">
                    <input
                      type="checkbox"
                      checked={chosenPerms.routes.includes(r)}
                      onChange={() => togglePermStr('routes', r)}
                    />
                    <span>route:{r}</span>
                  </label>
                ))}
                {report.requestedPermissions.httpOutbound.map((h) => (
                  <label key={h} className="flex items-center gap-2 font-mono">
                    <input
                      type="checkbox"
                      checked={chosenPerms.httpOutbound.includes(h)}
                      onChange={() => togglePermStr('httpOutbound', h)}
                    />
                    <span>http:{h}</span>
                  </label>
                ))}
              </div>
              <label className="flex items-center gap-2 pt-2 border-t border-slate-100 dark:border-slate-800 font-semibold">
                <input
                  type="checkbox"
                  checked={activateNow}
                  onChange={(e) => setActivateNow(e.target.checked)}
                />
                <span>{tr(lang, 'Duyệt các quyền đã chọn & kích hoạt ngay sau khi cài', 'Approve checked permissions & activate immediately')}</span>
              </label>
              {report.devOnly && activateNow && (
                <label className="flex items-center gap-2 text-red-700 dark:text-red-300 font-semibold">
                  <input
                    type="checkbox"
                    checked={confirmDevOnly}
                    onChange={(e) => setConfirmDevOnly(e.target.checked)}
                  />
                  <span>{tr(lang, 'Xác nhận bật plugin DEV ONLY', 'Confirm activating DEV-ONLY plugin')}</span>
                </label>
              )}
            </div>
          )}

          {report.readmeMd && (
            <details className="text-xs">
              <summary className="cursor-pointer font-semibold text-slate-600 dark:text-slate-300">
                README.md
              </summary>
              <pre className="mt-2 p-3 rounded-lg bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 whitespace-pre-wrap max-h-48 overflow-auto font-mono text-[11px]">
                {report.readmeMd}
              </pre>
            </details>
          )}

          <div className="flex items-center gap-3">
            <button
              type="submit"
              disabled={
                busy ||
                !report.compatibility.compatible ||
                report.missingDependencies.length > 0 ||
                report.blockedBySignedPolicy ||
                (report.requiresUnsignedAck && !ackUnsigned && !trustKey) ||
                (report.devOnly && activateNow && !confirmDevOnly)
              }
              className="px-4 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-700 text-white text-xs font-semibold disabled:opacity-50 cursor-pointer"
            >
              {busy
                ? tr(lang, 'Đang cài đặt…', 'Installing…')
                : tr(lang, 'Xác nhận & Cài đặt', 'Confirm & Install')}
            </button>
          </div>
        </form>
      )}
    </div>
  );
}
