import React, { useEffect, useState } from 'react';
import { Plus, Users, Wand2 } from 'lucide-react';
import {
  confirmDialog,
  Field,
  Modal,
  PageHeader,
  promptDialog,
  RefreshButton,
  SearchBox,
  Segment,
  Switch,
  TableEmpty,
} from '../components/ui';
import { api } from '../api';
import type { Group, Role, UserAccount } from '../types';

interface EmployeesPageProps {
  currentUser: UserAccount;
  groups: Group[];
  onJumpToEmployee: (ownerId: string) => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const USER_TYPE_LABELS: Record<number, { label: string; cls: string; tip: string }> = {
  1: { label: '主账号', cls: 'bg-primary-soft text-primary', tip: '拥有本团队全部控制权限' },
  2: { label: '管理员', cls: '', tip: '可以管理所有员工账号及全部窗口与分组数据' },
  3: { label: '经理', cls: 'tag-warning', tip: '可以管理名下员工账号及下属窗口与分组数据' },
  4: { label: '成员', cls: '', tip: '仅可管理自己名下窗口、授权分组及被分享窗口' },
};

const PERMISSION_TREE: { group: string; items: { code: string; label: string }[] }[] = [
  {
    group: '浏览器窗口',
    items: [
      { code: 'browser:list', label: '查看窗口列表' },
      { code: 'browser:open', label: '打开 / 启动窗口' },
      { code: 'browser:create:single', label: '创建窗口' },
      { code: 'browser:update:single', label: '编辑窗口配置' },
      { code: 'browser:delete:recycle', label: '删除窗口至回收站' },
      { code: 'browser:delete:forever', label: '彻底删除窗口' },
      { code: 'browser:share', label: '分享窗口给他人' },
      { code: 'browser:transform', label: '转移窗口给他人' },
      { code: 'browser:clear:cache', label: '清空窗口缓存/Cookie' },
    ],
  },
  {
    group: '窗口回收站',
    items: [
      { code: 'recycle:list', label: '查看回收站' },
      { code: 'recycle:recover:selection', label: '恢复选中窗口' },
      { code: 'recycle:recover:all', label: '恢复全部窗口' },
      { code: 'recycle:delete:selection', label: '彻底删除选中' },
      { code: 'recycle:delete:all', label: '删除全部/清空回收站' },
    ],
  },
  {
    group: '操作日志',
    items: [
      { code: 'logs:list', label: '查看操作与登录日志' },
    ],
  },
  {
    group: '扩展中心',
    items: [
      { code: 'extensions:index', label: '查看扩展中心' },
      { code: 'extensions:manage', label: '上传 / 设置 / 删改扩展' },
    ],
  },
  {
    group: '系统设置',
    items: [
      { code: 'setting:manage', label: '修改系统全局设置与API鉴权' },
    ],
  },
  {
    group: '分组管理',
    items: [
      { code: 'group:list', label: '查看分组列表' },
      { code: 'group:add', label: '创建分组' },
      { code: 'group:edit', label: '修改分组' },
      { code: 'group:delete', label: '删除分组' },
    ],
  },
  {
    group: '代理 IP',
    items: [
      { code: 'proxy:list', label: '查看代理列表' },
      { code: 'proxy:add', label: '添加 / 导入代理' },
      { code: 'proxy:edit', label: '编辑代理' },
      { code: 'proxy:delete', label: '删除代理' },
      { code: 'proxy:check', label: '检测代理连通性' },
    ],
  },
  {
    group: '员工与权限',
    items: [{ code: 'user:manage', label: '管理员工账号与角色权限' }],
  },
];

const ALL_PERM_CODES = PERMISSION_TREE.flatMap((g) => g.items.map((i) => i.code));

export const EmployeesPage: React.FC<EmployeesPageProps> = ({
  currentUser,
  groups,
  onJumpToEmployee,
  onNotify,
}) => {
  const [subTab, setSubTab] = useState<'users' | 'roles'>('users');
  const [users, setUsers] = useState<UserAccount[]>([]);
  const [roles, setRoles] = useState<Role[]>([]);
  const [keyword, setKeyword] = useState('');
  const [loading, setLoading] = useState(false);

  // Employee modal state
  const [userModalOpen, setUserModalOpen] = useState(false);
  const [editingUser, setEditingUser] = useState<UserAccount | null>(null);
  const [uUsername, setUUsername] = useState('');
  const [uPassword, setUPassword] = useState('');
  const [uName, setUName] = useState('');
  const [uEmail, setUEmail] = useState('');
  const [uTel, setUTel] = useState('');
  const [uType, setUType] = useState(4);
  const [uRoleId, setURoleId] = useState('');
  const [uManagerId, setUManagerId] = useState('');
  const [uAuthGroups, setUAuthGroups] = useState<string[]>([]);

  // Reset password modal
  const [resetTarget, setResetTarget] = useState<UserAccount | null>(null);
  const [resetPwd, setResetPwd] = useState('');

  // Role modal state
  const [roleModalOpen, setRoleModalOpen] = useState(false);
  const [editingRole, setEditingRole] = useState<Role | null>(null);
  const [rName, setRName] = useState('');
  const [rPerms, setRPerms] = useState<string[]>([]);

  const canManage = currentUser.userType <= 3 || currentUser.permissions.includes('user:manage');

  const loadData = async () => {
    setLoading(true);
    try {
      const [uList, rList] = await Promise.all([api.listUsers(keyword), api.listRoles()]);
      setUsers(uList || []);
      setRoles(rList || []);
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadData();
  }, []);

  const openAddUser = () => {
    setEditingUser(null);
    setUUsername('');
    setUPassword('');
    setUName('');
    setUEmail('');
    setUTel('');
    setUType(4);
    setURoleId(roles.find((r) => r.roleName === '普通运营')?.id || roles[0]?.id || '');
    setUManagerId(currentUser.userType === 3 ? currentUser.id : '');
    setUAuthGroups([]);
    setUserModalOpen(true);
  };

  const openEditUser = (u: UserAccount) => {
    setEditingUser(u);
    setUUsername(u.username);
    setUPassword('');
    setUName(u.name);
    setUEmail(u.email);
    setUTel(u.tel);
    setUType(u.userType);
    setURoleId(u.roleId);
    setUManagerId(u.managerId);
    setUAuthGroups(u.authorizedGroupIds || []);
    setUserModalOpen(true);
  };

  const handleSaveUser = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      if (editingUser) {
        await api.editEmployee({
          id: editingUser.id,
          name: uName,
          email: uEmail,
          tel: uTel,
          userType: uType,
          roleId: uRoleId,
          managerId: uManagerId,
          authorizedGroupIds: uAuthGroups,
        });
        onNotify('员工信息已更新', 'success');
      } else {
        await api.addEmployee({
          username: uUsername,
          password: uPassword,
          name: uName,
          email: uEmail,
          tel: uTel,
          userType: uType,
          roleId: uRoleId,
          managerId: uManagerId,
          authorizedGroupIds: uAuthGroups,
        });
        onNotify('员工添加成功', 'success');
      }
      setUserModalOpen(false);
      await loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleToggleStatus = async (u: UserAccount) => {
    const next = u.status === 1 ? 0 : 1;
    try {
      await api.toggleUserStatus(u.id, next);
      onNotify(next === 1 ? '已启用该员工' : '已停用该员工并强制下线', 'success');
      await loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleSetQuota = async (u: UserAccount) => {
    const raw = await promptDialog({
      title: `设置「${u.username}」的窗口额度`,
      label: '最多可创建的窗口数',
      message: '填 0 表示不限制。',
      type: 'number',
      defaultValue: String(u.maxBrowsers || 0),
      confirmText: '保存',
    });
    if (raw === null) return;
    const n = Math.max(0, parseInt(raw, 10) || 0);
    try {
      await api.setUserQuota(u.id, n);
      onNotify('窗口额度设置成功', 'success');
      await loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleDeleteUser = async (u: UserAccount) => {
    const ok = await confirmDialog({
      title: `删除员工「${u.username}」`,
      message: '如果名下还有窗口，需要先转移或删除这些窗口。',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteEmployee(u.id);
      onNotify('员工已删除', 'success');
      await loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleResetPwd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!resetTarget) return;
    try {
      await api.resetUserPassword(resetTarget.id, resetPwd);
      onNotify(`已重置「${resetTarget.username}」的登录密码`, 'success');
      setResetTarget(null);
      setResetPwd('');
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const openAddRole = () => {
    setEditingRole(null);
    setRName('');
    setRPerms(['browser:list', 'browser:open', 'group:list', 'proxy:list']);
    setRoleModalOpen(true);
  };

  const openEditRole = (r: Role) => {
    setEditingRole(r);
    setRName(r.roleName);
    setRPerms([...(r.permissions || [])]);
    setRoleModalOpen(true);
  };

  const handleSaveRole = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      if (editingRole) {
        await api.editRole(editingRole.id, rName, rPerms);
        onNotify('角色权限已更新', 'success');
      } else {
        await api.addRole(rName, rPerms);
        onNotify('角色添加成功', 'success');
      }
      setRoleModalOpen(false);
      await loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleDeleteRole = async (r: Role) => {
    const ok = await confirmDialog({
      title: `删除角色「${r.roleName}」`,
      message: '确定删除这个角色吗？',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteRole(r.id);
      onNotify('角色已删除', 'success');
      await loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const managers = users.filter((u) => u.userType === 1 || u.userType === 2 || u.userType === 3);

  return (
    <div className="page">
      <PageHeader
        title="员工管理"
        tabs={
          <Segment
            value={subTab}
            onChange={setSubTab}
            options={[
              ['users', '员工'],
              ['roles', '角色'],
            ]}
          />
        }
      >
        {canManage && (
          <button
            onClick={subTab === 'users' ? openAddUser : openAddRole}
            className="btn btn-primary"
          >
            <Plus className="w-4 h-4" />
            <span>{subTab === 'users' ? '添加员工' : '添加角色'}</span>
          </button>
        )}
      </PageHeader>

      <div className="toolbar">
        {subTab === 'users' ? (
          <SearchBox value={keyword} onChange={setKeyword} onSearch={loadData} placeholder="搜索用户名、姓名或手机" />
        ) : (
          <p className="self-center text-caption text-ink-60">角色决定员工能看到和操作哪些功能。</p>
        )}
        <RefreshButton loading={loading} onClick={loadData} />
      </div>

      {/* Tab Content */}
      <div className="flex-1 overflow-auto">
        {subTab === 'users' ? (
          <table className="data-table has-actions">
            <thead>
              <tr>
                <th>用户名</th>
                <th>姓名</th>
                <th>身份</th>
                <th>角色</th>
                <th>所属经理</th>
                <th>授权分组</th>
                <th>名下窗口</th>
                <th>状态</th>
                <th>添加日期</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              {users.length === 0 && (
                <TableEmpty colSpan={10} loading={loading} icon={Users} title="没有符合条件的员工" />
              )}
              {users.map((u) => {
                const badge = USER_TYPE_LABELS[u.userType] || USER_TYPE_LABELS[4];
                return (
                  <tr key={u.id}>
                    <td className="font-semibold text-ink">
                      {u.username}
                      {u.id === currentUser.id && (
                        <span className="tag tag-success ml-1.5">
                          当前
                        </span>
                      )}
                    </td>
                    <td>{u.name || '-'}</td>
                    <td>
                      <span className={`tag ${badge.cls}`} title={badge.tip}>
                        {badge.label}
                      </span>
                    </td>
                    <td className="text-ink-80">{u.roleName || '-'}</td>
                    <td className="text-ink-60">{u.managerName || '-'}</td>
                    <td className="text-ink-60">
                      {u.userType <= 2
                        ? '全部'
                        : u.authorizedGroupIds?.length
                          ? `${u.authorizedGroupIds.length} 个分组`
                          : '仅自建'}
                    </td>
                    <td>
                      <div className="inline-flex items-center gap-1.5">
                        <button
                          onClick={() => onJumpToEmployee(u.id)}
                          className="link tnum"
                          title="查看该员工名下窗口"
                        >
                          {u.profileCount}
                          {u.userType !== 1 ? ` / ${u.maxBrowsers && u.maxBrowsers > 0 ? u.maxBrowsers : '不限'}` : ''}
                        </button>
                        {currentUser.userType === 1 && u.userType !== 1 && (
                          <button
                            onClick={() => handleSetQuota(u)}
                            className="link text-fine"
                          >
                            改额度
                          </button>
                        )}
                      </div>
                    </td>
                    <td>
                      {u.userType === 1 || !canManage ? (
                        <span className={u.status === 1 ? 'tag tag-success' : 'tag tag-danger'}>{u.status === 1 ? '启用' : '已停用'}</span>
                      ) : (
                        <Switch
                          checked={u.status === 1}
                          onChange={() => handleToggleStatus(u)}
                          label={u.status === 1 ? '启用中，点击停用' : '已停用，点击启用'}
                        />
                      )}
                    </td>
                    <td className="text-fine text-ink-60 whitespace-nowrap tnum">
                      {u.createdTime.slice(0, 16)}
                    </td>
                    <td className="whitespace-nowrap">
                      <div className="flex items-center gap-3">
                        {canManage && u.userType !== 1 && (
                          <>
                            <button
                              onClick={() => openEditUser(u)}
                              className="link"
                            >
                              <span>编辑</span>
                            </button>
                            <button
                              onClick={() => {
                                setResetTarget(u);
                                setResetPwd('');
                              }}
                              className="link"
                            >
                              <span>重置密码</span>
                            </button>
                            <button
                              onClick={() => handleDeleteUser(u)}
                              className="link-danger"
                            >
                              <span>删除</span>
                            </button>
                          </>
                        )}
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        ) : (
          <table className="data-table has-actions">
            <thead>
              <tr>
                <th className="w-44">角色名称</th>
                <th>已授权权限</th>
                <th className="w-28">关联员工</th>
                <th className="w-40">创建时间</th>
                <th className="w-36">操作</th>
              </tr>
            </thead>
            <tbody>
              {roles.length === 0 && <TableEmpty colSpan={5} loading={loading} icon={Users} title="还没有角色" />}
              {roles.map((r) => (
                <tr key={r.id}>
                  <td className="font-semibold text-ink">
                    {r.roleName}
                    {r.isSystem && (
                      <span className="tag ml-1.5">
                        预置
                      </span>
                    )}
                  </td>
                  <td>
                    <div className="flex flex-wrap gap-1.5">
                      <span className="tag">
                        共 {r.permissions.length} 项权限
                      </span>
                      {r.permissions.slice(0, 5).map((p) => {
                        const label =
                          PERMISSION_TREE.flatMap((g) => g.items).find((i) => i.code === p)?.label || p;
                        return (
                          <span key={p} className="tag">
                            {label}
                          </span>
                        );
                      })}
                      {r.permissions.length > 5 && (
                        <span className="text-fine text-ink-60">+{r.permissions.length - 5} 项</span>
                      )}
                    </div>
                  </td>
                  <td className="tnum">{r.userCount} 人</td>
                  <td className="text-fine text-ink-60 tnum">{r.createdTime.slice(0, 16)}</td>
                  <td className="whitespace-nowrap">
                    {canManage && (
                      <div className="flex items-center gap-3">
                        <button
                          onClick={() => openEditRole(r)}
                          className="link"
                        >
                          <span>编辑</span>
                        </button>
                        {!r.isSystem && (
                          <button
                            onClick={() => handleDeleteRole(r)}
                            className="link-danger"
                          >
                            <span>删除</span>
                          </button>
                        )}
                      </div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      {/* Add / Edit Employee Modal */}
      {userModalOpen && (
        <Modal
          title={editingUser ? `修改员工 (${editingUser.username})` : '添加员工'}
          width={520}
          onClose={() => setUserModalOpen(false)}
          onSubmit={handleSaveUser}
          bodyClassName="space-y-3.5"
          footer={<>
            <button
              type="button"
              onClick={() => setUserModalOpen(false)}
              className="btn btn-pearl"
            >
              取消
            </button>
            <button
              type="submit"
              className="btn btn-primary"
            >
              确定
            </button>
          </>}
        >
          {!editingUser && (
            <div className="grid grid-cols-2 gap-3">
              <Field label="登录用户名" required>
                <input
                  required
                  value={uUsername}
                  onChange={(e) => setUUsername(e.target.value)}
                  placeholder="3~30位字母/数字"
                  className="field w-full"
                />
              </Field>
              <div>
                <div className="flex items-center justify-between mb-1">
                  <label className="text-fine text-ink-80">
                    登录密码 <span className="text-danger">*</span>
                  </label>
                  <button
                    type="button"
                    onClick={() => setUPassword('Fb' + Math.floor(100000 + Math.random() * 899999))}
                    className="link"
                  >
                    <Wand2 className="w-3 h-3" />
                    一键生成
                  </button>
                </div>
                <input
                  required
                  value={uPassword}
                  onChange={(e) => setUPassword(e.target.value)}
                  placeholder="至少 6 位密码"
                  className="field w-full"
                />
              </div>
            </div>
          )}

          <div className="grid grid-cols-2 gap-3">
            <Field label="姓名">
              <input
                value={uName}
                onChange={(e) => setUName(e.target.value)}
                placeholder="员工姓名"
                className="field w-full"
              />
            </Field>
            <Field label="分配角色">
              <select
                value={uRoleId}
                onChange={(e) => setURoleId(e.target.value)}
                className="field w-full"
              >
                {roles.map((r) => (
                  <option key={r.id} value={r.id}>
                    {r.roleName}
                  </option>
                ))}
              </select>
            </Field>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <Field label="团队身份">
              <select
                value={uType}
                onChange={(e) => setUType(Number(e.target.value))}
                className="field w-full"
              >
                {currentUser.userType <= 2 && <option value={2}>管理员（可管理全部员工与窗口）</option>}
                {currentUser.userType <= 2 && <option value={3}>经理（管理名下成员与窗口）</option>}
                <option value={4}>成员（仅本人及授权分组窗口）</option>
              </select>
            </Field>
            {uType === 4 && (
              <Field label="所属经理">
                <select
                  value={uManagerId}
                  onChange={(e) => setUManagerId(e.target.value)}
                  className="field w-full"
                >
                  <option value="">直属主账号</option>
                  {managers.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.username} ({m.name || USER_TYPE_LABELS[m.userType]?.label})
                    </option>
                  ))}
                </select>
              </Field>
            )}
          </div>

          {uType >= 3 && (
            <Field label="授权分组（可多选，该员工可查看并打开授权分组内的窗口，不可编辑或删除他人窗口）">
              {groups.length === 0 ? (
                <div className="text-fine text-ink-60 p-2.5 rounded-md bg-parchment/80 border border-black/[0.06]">
                  暂无分组可授权
                </div>
              ) : (
                <div className="flex flex-wrap gap-2 p-2.5 rounded-md bg-parchment/80 border border-black/[0.06] max-h-[116px] overflow-y-auto">
                  {groups.map((g) => {
                    const checked = uAuthGroups.includes(g.id);
                    return (
                      <label
                        key={g.id}
                        className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-sm text-fine cursor-pointer border transition-colors ${
                          checked
                            ? 'bg-primary-soft border-primary text-primary font-semibold'
                            : 'bg-canvas border-black/[0.08] text-ink-80 hover:border-black/[0.15]'
                        }`}
                      >
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() =>
                            setUAuthGroups((prev) =>
                              checked ? prev.filter((id) => id !== g.id) : [...prev, g.id]
                            )
                          }
                        />
                        <span>{g.groupName}</span>
                      </label>
                    );
                  })}
                </div>
              )}
            </Field>
          )}

          <div className="grid grid-cols-2 gap-3">
            <Field label="手机号（选填）">
              <input
                value={uTel}
                onChange={(e) => setUTel(e.target.value)}
                placeholder="选填"
                className="field w-full"
              />
            </Field>
            <Field label="邮箱（选填）">
              <input
                value={uEmail}
                onChange={(e) => setUEmail(e.target.value)}
                placeholder="选填"
                className="field w-full"
              />
            </Field>
          </div>
        </Modal>
      )}

      {/* Reset Password Modal */}
      {resetTarget && (
        <Modal
          title={`重置密码（${resetTarget.username}）`}
          width={380}
          onClose={() => setResetTarget(null)}
          onSubmit={handleResetPwd}
          bodyClassName=""
          footer={<>
            <button type="button" onClick={() => setResetTarget(null)} className="btn btn-pearl">
              取消
            </button>
            <button type="submit" className="btn btn-primary">
              确认重置
            </button>
          </>}
        >
          <Field label="新登录密码（至少 6 位）">
            <input
              required
              minLength={6}
              value={resetPwd}
              onChange={(e) => setResetPwd(e.target.value)}
              placeholder="请输入新密码"
              className="field w-full"
            />
          </Field>
        </Modal>
      )}

      {/* Add / Edit Role Modal (with full 18-permission RBAC tree) */}
      {roleModalOpen && (
        <Modal
          title={editingRole ? `编辑角色 (${editingRole.roleName})` : '添加角色'}
          width={560}
          onClose={() => setRoleModalOpen(false)}
          onSubmit={handleSaveRole}
          bodyClassName="space-y-4"
          footer={<>
            <button
              type="button"
              onClick={() => setRoleModalOpen(false)}
              className="btn btn-pearl"
            >
              取消
            </button>
            <button
              type="submit"
              className="btn btn-primary"
            >
              保存角色
            </button>
          </>}
        >
          <div className="flex items-end justify-between gap-3">
            <Field label="角色名称" required className="flex-1">
              <input
                required
                maxLength={20}
                value={rName}
                onChange={(e) => setRName(e.target.value)}
                placeholder="如：高级运营 / 只读审核员"
                className="field w-full"
              />
            </Field>
            <button
              type="button"
              onClick={() =>
                setRPerms(rPerms.length === ALL_PERM_CODES.length ? [] : [...ALL_PERM_CODES])
              }
              className="btn btn-pearl"
            >
              {rPerms.length === ALL_PERM_CODES.length ? '全部取消' : '全选权限'}
            </button>
          </div>

          <div className="space-y-3">
            {PERMISSION_TREE.map((grp) => (
              <div key={grp.group} className="rounded-md border border-black/[0.05] bg-parchment/75 p-3.5">
                <div className="text-caption font-semibold text-ink mb-2">{grp.group}</div>
                <div className="grid grid-cols-2 gap-2">
                  {grp.items.map((item) => {
                    const checked = rPerms.includes(item.code);
                    return (
                      <label
                        key={item.code}
                        className="inline-flex items-center gap-2 text-caption text-ink-80 cursor-pointer"
                      >
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() =>
                            setRPerms((prev) =>
                              checked ? prev.filter((c) => c !== item.code) : [...prev, item.code]
                            )
                          }
                        />
                        <span>{item.label}</span>
                      </label>
                    );
                  })}
                </div>
              </div>
            ))}
          </div>
        </Modal>
      )}
    </div>
  );
};
