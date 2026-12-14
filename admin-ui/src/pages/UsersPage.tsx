import React, { useEffect, useState } from 'react';
import {
  apiRequest,
  hasPermission,
  PublicUser,
  RoleWithPermissions,
} from '../api/client';
import { fmtDateTime, tr, UiLang } from '../i18n';

interface Props {
  lang: UiLang;
  currentUser: PublicUser;
}

export function UsersPage({ lang, currentUser }: Props) {
  const [users, setUsers] = useState<PublicUser[]>([]);
  const [roles, setRoles] = useState<RoleWithPermissions[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  // Create form state
  const [showCreate, setShowCreate] = useState(false);
  const [username, setUsername] = useState('');
  const [email, setEmail] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState('');
  const [selectedRoles, setSelectedRoles] = useState<string[]>(['editor']);
  const [busy, setBusy] = useState(false);

  // Edit/reset state
  const [editing, setEditing] = useState<PublicUser | null>(null);
  const [editDisplayName, setEditDisplayName] = useState('');
  const [editEmail, setEditEmail] = useState('');
  const [editActive, setEditActive] = useState(true);
  const [editRoles, setEditRoles] = useState<string[]>([]);
  const [resetTarget, setResetTarget] = useState<PublicUser | null>(null);
  const [resetPassword, setResetPassword] = useState('');

  const canManage = hasPermission(currentUser, 'users.manage');

  async function loadAll() {
    setLoading(true);
    setError('');
    try {
      const [uList, rList] = await Promise.all([
        apiRequest<PublicUser[]>('GET', '/api/v1/users'),
        apiRequest<RoleWithPermissions[]>('GET', '/api/v1/roles'),
      ]);
      setUsers(uList);
      setRoles(rList);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void loadAll();
  }, []);

  function toggleRole(list: string[], slug: string, setter: (next: string[]) => void) {
    if (list.includes(slug)) {
      setter(list.filter((r) => r !== slug));
    } else {
      setter([...list, slug]);
    }
  }

  async function handleCreate(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    setNotice('');
    setBusy(true);
    try {
      await apiRequest<PublicUser>('POST', '/api/v1/users', {
        username,
        email,
        displayName,
        password,
        locale: lang,
        isActive: true,
        roles: selectedRoles,
      });
      setUsername('');
      setEmail('');
      setDisplayName('');
      setPassword('');
      setSelectedRoles(['editor']);
      setShowCreate(false);
      setNotice(tr(lang, 'Đã tạo người dùng mới thành công.', 'Created user successfully.'));
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  function startEdit(u: PublicUser) {
    setEditing(u);
    setEditDisplayName(u.displayName);
    setEditEmail(u.email);
    setEditActive(u.isActive);
    setEditRoles(u.roles);
    setError('');
    setNotice('');
  }

  async function handleSaveEdit(e: React.FormEvent) {
    e.preventDefault();
    if (!editing) return;
    setError('');
    setNotice('');
    setBusy(true);
    try {
      await apiRequest<PublicUser>('PUT', `/api/v1/users/${encodeURIComponent(editing.id)}`, {
        displayName: editDisplayName,
        email: editEmail,
        isActive: editActive,
        roles: editRoles,
      });
      setEditing(null);
      setNotice(tr(lang, 'Đã cập nhật tài khoản & phân quyền.', 'Updated user and roles.'));
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleResetPassword(e: React.FormEvent) {
    e.preventDefault();
    if (!resetTarget) return;
    setError('');
    setNotice('');
    setBusy(true);
    try {
      await apiRequest('POST', `/api/v1/users/${encodeURIComponent(resetTarget.id)}/reset-password`, {
        newPassword: resetPassword,
      });
      setResetTarget(null);
      setResetPassword('');
      setNotice(tr(lang, 'Đã đặt lại mật khẩu và thu hồi các phiên cũ.', 'Password reset and old sessions revoked.'));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleDelete(u: PublicUser) {
    if (!window.confirm(tr(lang, `Xác nhận xóa tài khoản "${u.username}"?`, `Delete user "${u.username}"?`))) {
      return;
    }
    setError('');
    setNotice('');
    try {
      await apiRequest('DELETE', `/api/v1/users/${encodeURIComponent(u.id)}`);
      setNotice(tr(lang, `Đã xóa tài khoản ${u.username}.`, `Deleted user ${u.username}.`));
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">{tr(lang, 'Người dùng & Phân quyền (RBAC)', 'Users & Roles (RBAC)')}</h1>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            {tr(lang, 'Quản lý tài khoản quản trị, vai trò và quyền hạn chi tiết.', 'Manage administrator accounts, roles, and granular permissions.')}
          </p>
        </div>
        {canManage && (
          <button
            type="button"
            onClick={() => setShowCreate((v) => !v)}
            className="px-3.5 py-2 text-xs font-semibold rounded-lg bg-orange-600 text-white hover:bg-orange-700 cursor-pointer"
          >
            {showCreate ? tr(lang, 'Đóng biểu mẫu', 'Close Form') : `+ ${tr(lang, 'Thêm người dùng', 'Add User')}`}
          </button>
        )}
      </div>

      {error && (
        <div className="p-3.5 rounded-xl border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 text-sm text-red-700 dark:text-red-300">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3.5 rounded-xl border border-emerald-300 dark:border-emerald-800 bg-emerald-50 dark:bg-emerald-950/40 text-sm text-emerald-700 dark:text-emerald-300">
          {notice}
        </div>
      )}

      {showCreate && canManage && (
        <form
          onSubmit={handleCreate}
          className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5 space-y-4"
        >
          <h2 className="text-sm font-semibold">{tr(lang, 'Tạo tài khoản mới', 'Create New User')}</h2>
          <div className="grid sm:grid-cols-2 lg:grid-cols-4 gap-3">
            <label className="block">
              <span className="text-xs font-medium">{tr(lang, 'Tên đăng nhập', 'Username')}</span>
              <input required value={username} onChange={(e) => setUsername(e.target.value)} className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm font-mono" />
            </label>
            <label className="block">
              <span className="text-xs font-medium">Email</span>
              <input required type="email" value={email} onChange={(e) => setEmail(e.target.value)} className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm" />
            </label>
            <label className="block">
              <span className="text-xs font-medium">{tr(lang, 'Tên hiển thị', 'Display Name')}</span>
              <input required value={displayName} onChange={(e) => setDisplayName(e.target.value)} className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm" />
            </label>
            <label className="block">
              <span className="text-xs font-medium">{tr(lang, 'Mật khẩu (≥10 ký tự)', 'Password (≥10 chars)')}</span>
              <input required minLength={10} type="password" value={password} onChange={(e) => setPassword(e.target.value)} className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm" />
            </label>
          </div>
          <div>
            <span className="text-xs font-medium">{tr(lang, 'Vai trò RBAC', 'RBAC Roles')}</span>
            <div className="flex flex-wrap gap-2 mt-1.5">
              {roles.map((r) => (
                <label key={r.slug} className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 text-xs cursor-pointer">
                  <input
                    type="checkbox"
                    checked={selectedRoles.includes(r.slug)}
                    onChange={() => toggleRole(selectedRoles, r.slug, setSelectedRoles)}
                  />
                  <span>{r.name}</span>
                </label>
              ))}
            </div>
          </div>
          <button type="submit" disabled={busy} className="px-4 py-2 text-xs font-semibold rounded-lg bg-orange-600 text-white hover:bg-orange-700 disabled:opacity-60 cursor-pointer">
            {tr(lang, 'Tạo tài khoản', 'Create User')}
          </button>
        </form>
      )}

      {editing && (
        <form onSubmit={handleSaveEdit} className="rounded-xl border border-orange-400/60 bg-white dark:bg-slate-900 p-5 space-y-4">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-semibold">
              {tr(lang, `Chỉnh sửa tài khoản: ${editing.username}`, `Edit User: ${editing.username}`)}
            </h2>
            <button type="button" onClick={() => setEditing(null)} className="text-xs text-slate-500 hover:text-slate-800 cursor-pointer">✕</button>
          </div>
          <div className="grid sm:grid-cols-2 gap-3">
            <label className="block">
              <span className="text-xs font-medium">{tr(lang, 'Tên hiển thị', 'Display Name')}</span>
              <input required value={editDisplayName} onChange={(e) => setEditDisplayName(e.target.value)} className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm" />
            </label>
            <label className="block">
              <span className="text-xs font-medium">Email</span>
              <input required type="email" value={editEmail} onChange={(e) => setEditEmail(e.target.value)} className="mt-1 w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm" />
            </label>
          </div>
          <label className="inline-flex items-center gap-2 text-xs">
            <input type="checkbox" checked={editActive} onChange={(e) => setEditActive(e.target.checked)} />
            <span>{tr(lang, 'Tài khoản đang kích hoạt', 'Account active')}</span>
          </label>
          <div className="flex flex-wrap gap-2">
            {roles.map((r) => (
              <label key={r.slug} className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border border-slate-300 dark:border-slate-700 text-xs cursor-pointer">
                <input type="checkbox" checked={editRoles.includes(r.slug)} onChange={() => toggleRole(editRoles, r.slug, setEditRoles)} />
                <span>{r.name}</span>
              </label>
            ))}
          </div>
          <div className="flex gap-2">
            <button type="submit" disabled={busy} className="px-4 py-1.5 text-xs font-semibold rounded-lg bg-orange-600 text-white cursor-pointer">
              {tr(lang, 'Lưu thay đổi', 'Save Changes')}
            </button>
            <button type="button" onClick={() => setEditing(null)} className="px-3 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer">
              {tr(lang, 'Hủy', 'Cancel')}
            </button>
          </div>
        </form>
      )}

      {resetTarget && (
        <form onSubmit={handleResetPassword} className="rounded-xl border border-amber-400/60 bg-white dark:bg-slate-900 p-5 space-y-3">
          <h2 className="text-sm font-semibold">
            {tr(lang, `Đặt lại mật khẩu cho: ${resetTarget.username}`, `Reset Password for: ${resetTarget.username}`)}
          </h2>
          <input required minLength={10} type="password" value={resetPassword} onChange={(e) => setResetPassword(e.target.value)} placeholder={tr(lang, 'Mật khẩu mới (tối thiểu 10 ký tự)', 'New password (min 10 chars)')} className="w-full max-w-md rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-sm" />
          <div className="flex gap-2">
            <button type="submit" disabled={busy} className="px-4 py-1.5 text-xs font-semibold rounded-lg bg-orange-600 text-white cursor-pointer">
              {tr(lang, 'Xác nhận đặt lại', 'Reset Password')}
            </button>
            <button type="button" onClick={() => setResetTarget(null)} className="px-3 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 cursor-pointer">
              {tr(lang, 'Hủy', 'Cancel')}
            </button>
          </div>
        </form>
      )}

      <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead className="border-b border-slate-200 dark:border-slate-800 text-xs uppercase text-slate-500">
            <tr>
              <th className="p-3.5">{tr(lang, 'Tài khoản', 'User')}</th>
              <th className="p-3.5">{tr(lang, 'Vai trò', 'Roles')}</th>
              <th className="p-3.5">2FA</th>
              <th className="p-3.5">{tr(lang, 'Trạng thái', 'Status')}</th>
              <th className="p-3.5">{tr(lang, 'Đăng nhập cuối', 'Last Login')}</th>
              {canManage && <th className="p-3.5 text-right">{tr(lang, 'Thao tác', 'Actions')}</th>}
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
            {loading ? (
              <tr><td colSpan={6} className="p-4 text-xs text-slate-500">{tr(lang, 'Đang tải…', 'Loading…')}</td></tr>
            ) : (
              users.map((u) => (
                <tr key={u.id}>
                  <td className="p-3.5">
                    <div className="font-semibold">{u.displayName}</div>
                    <div className="text-xs text-slate-500 font-mono">@{u.username} · {u.email}</div>
                  </td>
                  <td className="p-3.5">
                    <div className="flex flex-wrap gap-1">
                      {u.roles.map((r) => (
                        <span key={r} className="px-2 py-0.5 rounded bg-slate-100 dark:bg-slate-800 font-mono text-xs">{r}</span>
                      ))}
                    </div>
                  </td>
                  <td className="p-3.5 text-xs">
                    {u.totpEnabled ? (
                      <span className="text-emerald-600 dark:text-emerald-400 font-semibold">TOTP ✓</span>
                    ) : (
                      <span className="text-slate-400">—</span>
                    )}
                  </td>
                  <td className="p-3.5 text-xs">
                    <span className={`px-2 py-0.5 rounded-full font-semibold ${u.isActive ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300' : 'bg-red-100 text-red-700 dark:bg-red-950 dark:text-red-300'}`}>
                      {u.isActive ? tr(lang, 'Hoạt động', 'Active') : tr(lang, 'Khóa', 'Disabled')}
                    </span>
                  </td>
                  <td className="p-3.5 text-xs text-slate-500">{fmtDateTime(u.lastLoginAt, lang)}</td>
                  {canManage && (
                    <td className="p-3.5 text-right space-x-1.5 whitespace-nowrap">
                      <button type="button" onClick={() => startEdit(u)} className="px-2.5 py-1 text-xs rounded border border-slate-300 dark:border-slate-700 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer">
                        {tr(lang, 'Sửa', 'Edit')}
                      </button>
                      <button type="button" onClick={() => { setResetTarget(u); setResetPassword(''); }} className="px-2.5 py-1 text-xs rounded border border-slate-300 dark:border-slate-700 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer">
                        {tr(lang, 'Đổi MK', 'Reset PW')}
                      </button>
                      {u.id !== currentUser.id && (
                        <button type="button" onClick={() => void handleDelete(u)} className="px-2.5 py-1 text-xs rounded border border-red-300 dark:border-red-800 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 cursor-pointer">
                          {tr(lang, 'Xóa', 'Delete')}
                        </button>
                      )}
                    </td>
                  )}
                </tr>
              ))
            )}
          </tbody>
        </table>
      </section>

      <section className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-5">
        <h2 className="text-sm font-semibold mb-3">{tr(lang, 'Ma trận Vai trò & Quyền RBAC', 'RBAC Roles & Permission Matrix')}</h2>
        <div className="grid md:grid-cols-2 gap-3">
          {roles.map((r) => (
            <div key={r.id} className="p-3.5 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950">
              <div className="flex items-center justify-between">
                <span className="font-semibold text-sm">{r.name}</span>
                <code className="text-xs font-mono text-orange-600 dark:text-orange-400">{r.slug}</code>
              </div>
              <p className="text-xs text-slate-500 mt-0.5">{r.description}</p>
              <div className="flex flex-wrap gap-1 mt-2">
                {r.permissions.map((p) => (
                  <span key={p} className="px-1.5 py-0.5 rounded bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 font-mono text-[11px]">
                    {p}
                  </span>
                ))}
              </div>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
