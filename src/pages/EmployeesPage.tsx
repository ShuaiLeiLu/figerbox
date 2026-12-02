import React, { useEffect, useState } from 'react';
import {
  Plus,
  Search,
  RefreshCw,
  Edit3,
  Trash2,
  KeyRound,
  Shield,
  Users,
  X,
  ExternalLink,
  Wand2,
} from 'lucide-react';
import { api } from '../api';
import type { Group, Role, UserAccount } from '../types';

interface EmployeesPageProps {
  currentUser: UserAccount;
  groups: Group[];
  onJumpToEmployee: (ownerId: string) => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const USER_TYPE_LABELS: Record<number, { label: string; cls: string; tip: string }> = {
  1: { label: '主账号', cls: 'bg-blue-50 text-[#2563eb] border-blue-200', tip: '拥有本团队全部控制权限' },
  2: { label: '管理员', cls: 'bg-purple-50 text-purple-700 border-purple-200', tip: '可以管理所有员工账号及全部窗口与分组数据' },
  3: { label: '经理', cls: 'bg-amber-50 text-amber-700 border-amber-200', tip: '可以管理名下员工账号及下属窗口与分组数据' },
  4: { label: '成员', cls: 'bg-slate-50 text-slate-600 border-slate-200', tip: '仅可管理自己名下窗口、授权分组及被分享窗口' },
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

  const handleDeleteUser = async (u: UserAccount) => {
    if (!window.confirm(`确定删除员工「${u.username}」吗？（若名下仍有归属窗口需先转移或删除）`)) return;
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
    if (!window.confirm(`确定删除角色「${r.roleName}」吗？`)) return;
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
    <div className="h-full flex flex-col bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] overflow-hidden">
      {/* Header: Sub-tabs (员工列表 / 角色管理) + Action Button */}
      <div className="px-5 pt-4 pb-3 border-b border-[#f0f4fa] flex items-center justify-between gap-3">
        <div className="flex items-center gap-6">
          <button
            onClick={() => setSubTab('users')}
            className={`relative pb-1.5 inline-flex items-center gap-1.5 text-[14px] transition ${
              subTab === 'users' ? 'text-[#2563eb] font-semibold' : 'text-[#64748b] hover:text-[#2563eb]'
            }`}
          >
            <Users className="w-4 h-4" />
            <span>员工管理</span>
            {subTab === 'users' && (
              <span className="absolute left-0 right-0 -bottom-[13px] h-[2.5px] bg-[#2563eb] rounded-full" />
            )}
          </button>
          <button
            onClick={() => setSubTab('roles')}
            className={`relative pb-1.5 inline-flex items-center gap-1.5 text-[14px] transition ${
              subTab === 'roles' ? 'text-[#2563eb] font-semibold' : 'text-[#64748b] hover:text-[#2563eb]'
            }`}
          >
            <Shield className="w-4 h-4" />
            <span>角色管理</span>
            {subTab === 'roles' && (
              <span className="absolute left-0 right-0 -bottom-[13px] h-[2.5px] bg-[#2563eb] rounded-full" />
            )}
          </button>
        </div>

        <div className="flex items-center gap-2.5">
          {subTab === 'users' && (
            <div className="relative flex items-center">
              <input
                value={keyword}
                onChange={(e) => setKeyword(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && loadData()}
                placeholder="搜索用户名、姓名或手机"
                className="w-[220px] h-[34px] pl-3.5 pr-9 rounded-[8px] border border-[#e3eaf5] bg-[#f8fafd] focus:bg-white text-[12.5px] focus:outline-none focus:border-[#2563eb]"
              />
              <button onClick={loadData} className="absolute right-2.5 text-[#64748b] hover:text-[#2563eb]">
                <Search className="w-4 h-4" />
              </button>
            </div>
          )}

          {canManage && (
            <button
              onClick={subTab === 'users' ? openAddUser : openAddRole}
              className="inline-flex items-center gap-1.5 h-[36px] px-4 rounded-[8px] bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white text-[13px] font-medium hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_3px_10px_rgba(37,99,235,0.28)] transition"
            >
              <Plus className="w-4 h-4" />
              <span>{subTab === 'users' ? '添加员工' : '添加角色'}</span>
            </button>
          )}

          <button
            onClick={loadData}
            title="刷新"
            className="w-[34px] h-[34px] flex items-center justify-center rounded-[8px] border border-[#e3eaf5] bg-[#f8fafd] text-[#64748b] hover:bg-white hover:text-[#2563eb]"
          >
            <RefreshCw className={`w-4 h-4 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>

      {/* Tab Content */}
      <div className="flex-1 overflow-auto">
        {subTab === 'users' ? (
          <table className="w-full border-collapse text-left">
            <thead className="sticky top-0 z-10 bg-[#f7f9fc] text-[#64748b] text-[12px] border-b border-[#eff3f9]">
              <tr>
                <th className="py-3 pl-5 pr-2 font-medium">用户名</th>
                <th className="py-3 px-2 font-medium">姓名</th>
                <th className="py-3 px-2 font-medium">身份</th>
                <th className="py-3 px-2 font-medium">角色</th>
                <th className="py-3 px-2 font-medium">所属经理</th>
                <th className="py-3 px-2 font-medium">授权分组</th>
                <th className="py-3 px-2 font-medium">名下窗口</th>
                <th className="py-3 px-2 font-medium">状态</th>
                <th className="py-3 px-2 font-medium">添加日期</th>
                <th className="py-3 pl-2 pr-5 font-medium">操作</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[#f1f5f9] text-[12.5px] text-[#334155]">
              {users.map((u) => {
                const badge = USER_TYPE_LABELS[u.userType] || USER_TYPE_LABELS[4];
                return (
                  <tr key={u.id} className="hover:bg-[#f7faff] transition">
                    <td className="py-3 pl-5 pr-2 font-medium text-[#1e293b]">
                      {u.username}
                      {u.id === currentUser.id && (
                        <span className="ml-1.5 text-[10.5px] px-1.5 py-0.5 rounded bg-emerald-50 text-emerald-700">
                          当前
                        </span>
                      )}
                    </td>
                    <td className="py-3 px-2">{u.name || '-'}</td>
                    <td className="py-3 px-2">
                      <span className={`inline-block px-2 py-0.5 rounded-full text-[11px] border ${badge.cls}`}>
                        {badge.label}
                      </span>
                    </td>
                    <td className="py-3 px-2 text-[#475569]">{u.roleName || '-'}</td>
                    <td className="py-3 px-2 text-[#64748b]">{u.managerName || '-'}</td>
                    <td className="py-3 px-2 text-[#64748b]">
                      {u.userType <= 2
                        ? '全部'
                        : u.authorizedGroupIds?.length
                        ? `${u.authorizedGroupIds.length} 个分组`
                        : '仅自建'}
                    </td>
                    <td className="py-3 px-2">
                      <div className="inline-flex items-center gap-1.5">
                        <button
                          onClick={() => onJumpToEmployee(u.id)}
                          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[#eef4ff] text-[#2563eb] text-[12px] font-medium hover:bg-[#dce8ff]"
                          title="点击查看该员工名下窗口"
                        >
                          <span>
                            {u.profileCount}
                            {u.userType !== 1 ? ` / ${u.maxBrowsers && u.maxBrowsers > 0 ? u.maxBrowsers : '不限'}` : ''}
                          </span>
                          <ExternalLink className="w-3 h-3" />
                        </button>
                        {currentUser.userType === 1 && u.userType !== 1 && (
                          <button
                            onClick={async () => {
                              const raw = window.prompt(
                                `设置员工「${u.username}」可创建浏览器窗口额度（输入 0 表示不限制）：`,
                                String(u.maxBrowsers || 0)
                              );
                              if (raw === null) return;
                              const n = Math.max(0, parseInt(raw, 10) || 0);
                              try {
                                await api.setUserQuota(u.id, n);
                                onNotify('窗口额度设置成功', 'success');
                                await loadData();
                              } catch (err: unknown) {
                                onNotify(String((err as Error).message || err), 'error');
                              }
                            }}
                            className="text-[11px] text-[#64748b] hover:text-[#2563eb] underline"
                          >
                            额度
                          </button>
                        )}
                      </div>
                    </td>
                    <td className="py-3 px-2">
                      {u.userType === 1 || !canManage ? (
                        <span className="text-emerald-600 text-[12px]">启用</span>
                      ) : (
                        <button
                          onClick={() => handleToggleStatus(u)}
                          className={`px-2 py-0.5 rounded-full text-[11px] font-medium transition ${
                            u.status === 1
                              ? 'bg-emerald-50 text-emerald-700 hover:bg-emerald-100'
                              : 'bg-red-50 text-red-600 hover:bg-red-100'
                          }`}
                        >
                          {u.status === 1 ? '启用中' : '已停用'}
                        </button>
                      )}
                    </td>
                    <td className="py-3 px-2 text-[12px] text-[#64748b] whitespace-nowrap">
                      {u.createdTime.slice(0, 16)}
                    </td>
                    <td className="py-3 pl-2 pr-5 whitespace-nowrap">
                      <div className="flex items-center gap-2.5 text-[12px]">
                        {canManage && u.userType !== 1 && (
                          <>
                            <button
                              onClick={() => openEditUser(u)}
                              className="inline-flex items-center gap-0.5 text-[#475569] hover:text-[#2563eb]"
                            >
                              <Edit3 className="w-3.5 h-3.5" />
                              <span>编辑</span>
                            </button>
                            <button
                              onClick={() => {
                                setResetTarget(u);
                                setResetPwd('');
                              }}
                              className="inline-flex items-center gap-0.5 text-[#475569] hover:text-[#2563eb]"
                            >
                              <KeyRound className="w-3.5 h-3.5" />
                              <span>重置密码</span>
                            </button>
                            <button
                              onClick={() => handleDeleteUser(u)}
                              className="inline-flex items-center gap-0.5 text-red-500 hover:underline"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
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
          <table className="w-full border-collapse text-left">
            <thead className="sticky top-0 z-10 bg-[#f7f9fc] text-[#64748b] text-[12px] border-b border-[#eff3f9]">
              <tr>
                <th className="py-3 pl-5 pr-2 font-medium w-44">角色名称</th>
                <th className="py-3 px-2 font-medium">已授权权限</th>
                <th className="py-3 px-2 font-medium w-28">关联员工</th>
                <th className="py-3 px-2 font-medium w-40">创建时间</th>
                <th className="py-3 pl-2 pr-5 font-medium w-36">操作</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[#f1f5f9] text-[12.5px] text-[#334155]">
              {roles.map((r) => (
                <tr key={r.id} className="hover:bg-[#f7faff] transition">
                  <td className="py-3.5 pl-5 pr-2 font-medium text-[#1e293b]">
                    {r.roleName}
                    {r.isSystem && (
                      <span className="ml-1.5 text-[10.5px] px-1.5 py-0.5 rounded bg-slate-100 text-slate-500">
                        预置
                      </span>
                    )}
                  </td>
                  <td className="py-3.5 px-2">
                    <div className="flex flex-wrap gap-1.5">
                      <span className="px-2 py-0.5 rounded bg-[#eff5ff] text-[#2563eb] text-[11px] font-medium">
                        共 {r.permissions.length} 项权限
                      </span>
                      {r.permissions.slice(0, 5).map((p) => {
                        const label =
                          PERMISSION_TREE.flatMap((g) => g.items).find((i) => i.code === p)?.label || p;
                        return (
                          <span key={p} className="px-2 py-0.5 rounded bg-[#f8fafd] border border-[#e6edf7] text-[11px] text-[#475569]">
                            {label}
                          </span>
                        );
                      })}
                      {r.permissions.length > 5 && (
                        <span className="text-[11px] text-[#94a3b8]">+{r.permissions.length - 5} 项</span>
                      )}
                    </div>
                  </td>
                  <td className="py-3.5 px-2">{r.userCount} 人</td>
                  <td className="py-3.5 px-2 text-[12px] text-[#64748b]">{r.createdTime.slice(0, 16)}</td>
                  <td className="py-3.5 pl-2 pr-5 whitespace-nowrap">
                    {canManage && (
                      <div className="flex items-center gap-3 text-[12px]">
                        <button
                          onClick={() => openEditRole(r)}
                          className="inline-flex items-center gap-0.5 text-[#475569] hover:text-[#2563eb]"
                        >
                          <Edit3 className="w-3.5 h-3.5" />
                          <span>编辑</span>
                        </button>
                        {!r.isSystem && (
                          <button
                            onClick={() => handleDeleteRole(r)}
                            className="inline-flex items-center gap-0.5 text-red-500 hover:underline"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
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
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <form
            onSubmit={handleSaveUser}
            className="w-[520px] max-w-[94vw] rounded-[14px] bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden"
          >
            <div className="flex items-center justify-between px-5 py-3.5 border-b border-[#f0f4fa]">
              <span className="font-semibold text-[15px] text-[#1e293b]">
                {editingUser ? `修改员工 (${editingUser.username})` : '添加员工'}
              </span>
              <button type="button" onClick={() => setUserModalOpen(false)} className="text-[#64748b] hover:text-[#1e293b]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5 space-y-3.5 text-[13px] max-h-[72vh] overflow-y-auto">
              {!editingUser && (
                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="block text-[12px] text-[#475569] mb-1">
                      登录用户名 <span className="text-red-500">*</span>
                    </label>
                    <input
                      required
                      value={uUsername}
                      onChange={(e) => setUUsername(e.target.value)}
                      placeholder="3~30位字母/数字"
                      className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                    />
                  </div>
                  <div>
                    <div className="flex items-center justify-between mb-1">
                      <label className="text-[12px] text-[#475569]">
                        登录密码 <span className="text-red-500">*</span>
                      </label>
                      <button
                        type="button"
                        onClick={() => setUPassword('Fb' + Math.floor(100000 + Math.random() * 899999))}
                        className="inline-flex items-center gap-0.5 text-[11px] text-[#2563eb] hover:underline"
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
                      className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                    />
                  </div>
                </div>
              )}

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">姓名</label>
                  <input
                    value={uName}
                    onChange={(e) => setUName(e.target.value)}
                    placeholder="员工姓名"
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                  />
                </div>
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">分配角色</label>
                  <select
                    value={uRoleId}
                    onChange={(e) => setURoleId(e.target.value)}
                    className="w-full h-9 px-2.5 rounded-lg border border-[#d6dfee] bg-white"
                  >
                    {roles.map((r) => (
                      <option key={r.id} value={r.id}>
                        {r.roleName}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">团队身份</label>
                  <select
                    value={uType}
                    onChange={(e) => setUType(Number(e.target.value))}
                    className="w-full h-9 px-2.5 rounded-lg border border-[#d6dfee] bg-white"
                  >
                    {currentUser.userType <= 2 && <option value={2}>管理员（可管理全部员工与窗口）</option>}
                    {currentUser.userType <= 2 && <option value={3}>经理（管理名下成员与窗口）</option>}
                    <option value={4}>成员（仅本人及授权分组窗口）</option>
                  </select>
                </div>
                {uType === 4 && (
                  <div>
                    <label className="block text-[12px] text-[#475569] mb-1">所属经理</label>
                    <select
                      value={uManagerId}
                      onChange={(e) => setUManagerId(e.target.value)}
                      className="w-full h-9 px-2.5 rounded-lg border border-[#d6dfee] bg-white"
                    >
                      <option value="">直属主账号</option>
                      {managers.map((m) => (
                        <option key={m.id} value={m.id}>
                          {m.username} ({m.name || USER_TYPE_LABELS[m.userType]?.label})
                        </option>
                      ))}
                    </select>
                  </div>
                )}
              </div>

              {uType >= 3 && (
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1.5">
                    授权分组（可多选，该员工可查看并操作授权分组内的窗口）
                  </label>
                  {groups.length === 0 ? (
                    <div className="text-[12px] text-[#94a3b8] p-2.5 rounded-lg bg-[#f8fafd] border border-[#edf2fa]">
                      暂无分组可授权
                    </div>
                  ) : (
                    <div className="flex flex-wrap gap-2 p-2.5 rounded-lg bg-[#f8fafd] border border-[#edf2fa] max-h-[110px] overflow-y-auto">
                      {groups.map((g) => {
                        const checked = uAuthGroups.includes(g.id);
                        return (
                          <label
                            key={g.id}
                            className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] cursor-pointer border transition ${
                              checked
                                ? 'bg-[#eff5ff] border-[#2563eb] text-[#2563eb] font-medium'
                                : 'bg-white border-[#dce4f2] text-[#475569]'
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
                              className="accent-[#2563eb]"
                            />
                            <span>{g.groupName}</span>
                          </label>
                        );
                      })}
                    </div>
                  )}
                </div>
              )}

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">手机号（选填）</label>
                  <input
                    value={uTel}
                    onChange={(e) => setUTel(e.target.value)}
                    placeholder="选填"
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                  />
                </div>
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">邮箱（选填）</label>
                  <input
                    value={uEmail}
                    onChange={(e) => setUEmail(e.target.value)}
                    placeholder="选填"
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                  />
                </div>
              </div>
            </div>
            <div className="px-5 py-3.5 border-t border-[#f0f4fa] flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setUserModalOpen(false)}
                className="h-9 px-4 rounded-lg border border-[#d6dfee] text-[#475569] text-[13px]"
              >
                取消
              </button>
              <button
                type="submit"
                className="h-9 px-5 rounded-lg bg-[#2563eb] text-white text-[13px] font-medium hover:bg-[#1d4ed8]"
              >
                确定
              </button>
            </div>
          </form>
        </div>
      )}

      {/* Reset Password Modal */}
      {resetTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <form onSubmit={handleResetPwd} className="w-[380px] rounded-[14px] bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden">
            <div className="flex items-center justify-between px-5 py-3.5 border-b border-[#f0f4fa]">
              <span className="font-semibold text-[14.5px]">重置密码（{resetTarget.username}）</span>
              <button type="button" onClick={() => setResetTarget(null)} className="text-[#64748b]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5">
              <label className="block text-[12px] text-[#475569] mb-1.5">新登录密码（至少 6 位）</label>
              <input
                required
                minLength={6}
                value={resetPwd}
                onChange={(e) => setResetPwd(e.target.value)}
                placeholder="请输入新密码"
                className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
              />
            </div>
            <div className="px-5 py-3 border-t border-[#f0f4fa] flex justify-end gap-2">
              <button type="button" onClick={() => setResetTarget(null)} className="h-8 px-4 rounded-lg border border-[#d6dfee] text-[12.5px]">
                取消
              </button>
              <button type="submit" className="h-8 px-4 rounded-lg bg-[#2563eb] text-white text-[12.5px] font-medium">
                确认重置
              </button>
            </div>
          </form>
        </div>
      )}

      {/* Add / Edit Role Modal (with full 18-permission RBAC tree) */}
      {roleModalOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <form
            onSubmit={handleSaveRole}
            className="w-[560px] max-w-[94vw] rounded-[14px] bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden"
          >
            <div className="flex items-center justify-between px-5 py-3.5 border-b border-[#f0f4fa]">
              <span className="font-semibold text-[15px]">
                {editingRole ? `编辑角色 (${editingRole.roleName})` : '添加角色'}
              </span>
              <button type="button" onClick={() => setRoleModalOpen(false)} className="text-[#64748b]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5 space-y-4 text-[13px] max-h-[70vh] overflow-y-auto">
              <div className="flex items-end justify-between gap-3">
                <div className="flex-1">
                  <label className="block text-[12px] text-[#475569] mb-1">
                    角色名称 <span className="text-red-500">*</span>
                  </label>
                  <input
                    required
                    maxLength={20}
                    value={rName}
                    onChange={(e) => setRName(e.target.value)}
                    placeholder="如：高级运营 / 只读审核员"
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                  />
                </div>
                <button
                  type="button"
                  onClick={() =>
                    setRPerms(rPerms.length === ALL_PERM_CODES.length ? [] : [...ALL_PERM_CODES])
                  }
                  className="h-9 px-3 rounded-lg border border-[#d6dfee] text-[12px] text-[#2563eb] hover:bg-[#eff5ff]"
                >
                  {rPerms.length === ALL_PERM_CODES.length ? '全部取消' : '全选权限'}
                </button>
              </div>

              <div className="space-y-3">
                {PERMISSION_TREE.map((grp) => (
                  <div key={grp.group} className="rounded-xl border border-[#edf2fa] bg-[#fbfdff] p-3.5">
                    <div className="text-[12.5px] font-semibold text-[#334155] mb-2">{grp.group}</div>
                    <div className="grid grid-cols-2 gap-2">
                      {grp.items.map((item) => {
                        const checked = rPerms.includes(item.code);
                        return (
                          <label
                            key={item.code}
                            className="inline-flex items-center gap-2 text-[12.5px] text-[#475569] cursor-pointer"
                          >
                            <input
                              type="checkbox"
                              checked={checked}
                              onChange={() =>
                                setRPerms((prev) =>
                                  checked ? prev.filter((c) => c !== item.code) : [...prev, item.code]
                                )
                              }
                              className="rounded accent-[#2563eb]"
                            />
                            <span>{item.label}</span>
                          </label>
                        );
                      })}
                    </div>
                  </div>
                ))}
              </div>
            </div>
            <div className="px-5 py-3.5 border-t border-[#f0f4fa] flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setRoleModalOpen(false)}
                className="h-9 px-4 rounded-lg border border-[#d6dfee] text-[#475569] text-[13px]"
              >
                取消
              </button>
              <button
                type="submit"
                className="h-9 px-5 rounded-lg bg-[#2563eb] text-white text-[13px] font-medium hover:bg-[#1d4ed8]"
              >
                保存角色
              </button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
};
