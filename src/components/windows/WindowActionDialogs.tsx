import React, { useEffect, useState } from 'react';
import { api } from '../../api';
import type { BrowserProfile, Group, ProfileShareItem, ProxyItem, UserAccount } from '../../types';
import { Field, Modal } from '../ui';

type Notify = (msg: string, type?: 'success' | 'error' | 'info') => void;

const actions = (onClose: () => void, text: string, disabled = false) => (
  <>
    <button type="button" onClick={onClose} className="btn btn-pearl">
      取消
    </button>
    <button type="submit" disabled={disabled} className="btn btn-primary">
      {text}
    </button>
  </>
);

interface BatchGroupDialogProps {
  ids: string[];
  groups: Group[];
  onClose: () => void;
  onDone: () => void;
  onNotify: Notify;
}

export const BatchGroupDialog: React.FC<BatchGroupDialogProps> = ({ ids, groups, onClose, onDone, onNotify }) => {
  const [groupId, setGroupId] = useState(groups[0]?.id || '');
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await api.batchUpdateGroup(ids, groupId);
      onClose();
      onDone();
      onNotify('分组已批量更新', 'success');
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };
  return (
    <Modal title={`修改 ${ids.length} 个窗口的分组`} width={400} onClose={onClose} onSubmit={submit} footer={actions(onClose, '确定')}>
      <Field label="移到分组">
        <select value={groupId} onChange={(e) => setGroupId(e.target.value)} className="field w-full">
          <option value="">移出分组（默认无分组）</option>
          {groups.map((g) => (
            <option key={g.id} value={g.id}>
              {g.groupName}
            </option>
          ))}
        </select>
      </Field>
    </Modal>
  );
};

interface BatchProxyDialogProps {
  ids: string[];
  proxies: ProxyItem[];
  onClose: () => void;
  onDone: () => void;
  onNotify: Notify;
}

export const BatchProxyDialog: React.FC<BatchProxyDialogProps> = ({ ids, proxies, onClose, onDone, onNotify }) => {
  const [proxyId, setProxyId] = useState(proxies[0]?.id || '');
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      if (!proxyId) {
        await api.batchUpdateProxy({ ids, proxyMethod: 2, proxyType: 'noproxy' });
      } else {
        await api.batchUpdateProxy({ ids, proxyMethod: 3, proxyId, proxyType: 'socks5' });
      }
      onClose();
      onDone();
      onNotify('代理配置已批量更新', 'success');
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };
  return (
    <Modal title={`修改 ${ids.length} 个窗口的代理`} width={440} onClose={onClose} onSubmit={submit} footer={actions(onClose, '确定')}>
      <Field label="使用代理">
        <select value={proxyId} onChange={(e) => setProxyId(e.target.value)} className="field w-full">
          <option value="">改为直连（不使用代理）</option>
          {proxies.map((p) => (
            <option key={p.id} value={p.id}>
              [{p.proxyType.toUpperCase()}] {p.host}:{p.port}
              {p.countryName ? ` - ${p.countryName}` : ''}
            </option>
          ))}
        </select>
      </Field>
    </Modal>
  );
};

interface ShareDialogProps {
  target: BrowserProfile;
  currentUser: UserAccount;
  teamUsers: UserAccount[];
  onClose: () => void;
  onNotify: Notify;
}

export const ShareDialog: React.FC<ShareDialogProps> = ({ target, currentUser, teamUsers, onClose, onNotify }) => {
  const [list, setList] = useState<ProfileShareItem[]>([]);
  const [username, setUsername] = useState('');
  const [remark, setRemark] = useState('');

  useEffect(() => {
    let alive = true;
    api
      .listBrowserShares(target.id)
      .catch(() => [] as ProfileShareItem[])
      .then((res) => alive && setList(res || []));
    return () => {
      alive = false;
    };
  }, [target.id]);

  return (
    <Modal
      title={`分享窗口 #${target.seq} ${target.name}`}
      description="分享给同团队成员使用（被分享成员仅可打开使用，不可编辑或删除）。选择成员后点「添加」。"
      width={460}
      onClose={onClose}
      footer={
        <button type="button" onClick={onClose} className="btn btn-pearl">
          完成
        </button>
      }
    >
      <div className="flex items-center gap-2">
        <select
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          className="field flex-1"
        >
          <option value="">请选择要分享的团队成员</option>
          {teamUsers
            .filter((u) => u.id !== currentUser.id)
            .map((u) => (
              <option key={u.id} value={u.username}>
                {u.username} {u.name ? `(${u.name})` : ''}
              </option>
            ))}
        </select>
        <button
          onClick={async () => {
            if (!username) return onNotify('请选择团队成员', 'error');
            try {
              await api.shareBrowser(target.id, username, remark);
              const updated = await api.listBrowserShares(target.id);
              setList(updated || []);
              setUsername('');
              setRemark('');
              onNotify('窗口分享成功', 'success');
            } catch (e: unknown) {
              onNotify(String((e as Error).message || e), 'error');
            }
          }}
          className="btn btn-primary"
        >
          添加
        </button>
      </div>
      <input
        value={remark}
        onChange={(e) => setRemark(e.target.value)}
        placeholder="分享备注（选填）"
        className="field w-full"
      />

      <div className="border-t border-divider pt-3">
        <div className="text-fine font-semibold text-ink-80 mb-2">已分享成员（{list.length}）</div>
        {list.length === 0 ? (
          <div className="text-fine text-ink-60 py-3 text-center">暂未分享给任何成员</div>
        ) : (
          <div className="space-y-1.5 max-h-[150px] overflow-y-auto">
            {list.map((s) => (
              <div
                key={s.id}
                className="flex items-center justify-between px-3 py-1.5 rounded-sm bg-pearl border border-divider"
              >
                <div>
                  <span className="font-semibold text-ink">{s.sharedWithUsername}</span>
                  {s.sharedWithName && <span className="ml-1.5 text-fine text-ink-60">({s.sharedWithName})</span>}
                  {s.remark && <span className="ml-2 text-fine text-ink-60">{s.remark}</span>}
                </div>
                <button
                  onClick={async () => {
                    await api.removeBrowserShare(s.id);
                    setList((prev) => prev.filter((x) => x.id !== s.id));
                    onNotify('已取消分享', 'info');
                  }}
                  className="link-danger"
                >
                  移除
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

    </Modal>
  );
};

interface TransferDialogProps {
  target: BrowserProfile;
  groups: Group[];
  onClose: () => void;
  onDone: () => void;
  onNotify: Notify;
}

export const TransferDialog: React.FC<TransferDialogProps> = ({ target, groups, onClose, onDone, onNotify }) => {
  const [username, setUsername] = useState('');
  const [groupId, setGroupId] = useState('');
  const [recipients, setRecipients] = useState<UserAccount[] | null>(null);
  const [loadError, setLoadError] = useState('');

  useEffect(() => {
    let active = true;
    api.listUsers().then((users) => {
      if (active) setRecipients(users.filter((u) => u.status === 1 && u.id !== target.ownerId));
    }).catch((err: unknown) => {
      if (active) setLoadError(err instanceof Error ? err.message : String(err));
    });
    return () => { active = false; };
  }, [target.ownerId]);

  let prompt = '请选择目标成员';
  if (loadError) prompt = '成员列表加载失败';
  else if (!recipients) prompt = '正在加载团队成员…';
  else if (!recipients.length) prompt = '没有可接收此窗口的成员';
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!username) return onNotify('请选择目标成员', 'error');
    try {
      await api.transferBrowsers([target.id], username, groupId);
      onClose();
      onDone();
      onNotify('窗口转移成功', 'success');
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };
  return (
    <Modal
      title={`转移窗口（团队内）#${target.seq} ${target.name}`}
      description="仅限当前团队内部成员交接，转移后窗口仍归属当前团队。"
      width={440}
      onClose={onClose}
      onSubmit={submit}
      footer={actions(onClose, '确认转移', !username)}
    >
      <Field label="转移给用户" hint={loadError && `${loadError}。请重新打开弹窗重试。`}>
        <select value={username} disabled={!recipients?.length} onChange={(e) => setUsername(e.target.value)} className="field w-full">
          <option value="">{prompt}</option>
          {recipients?.map((u) => (
            <option key={u.id} value={u.username}>
              {u.username} {u.name ? `(${u.name})` : ''}
            </option>
          ))}
        </select>
      </Field>
      <Field label="目标分组（选填）">
        <select value={groupId} onChange={(e) => setGroupId(e.target.value)} className="field w-full">
          <option value="">保持原分组不变</option>
          {groups.map((g) => (
            <option key={g.id} value={g.id}>
              {g.groupName}
            </option>
          ))}
        </select>
      </Field>
    </Modal>
  );
};

interface GiftDialogProps {
  targets: BrowserProfile[];
  currentUser: UserAccount;
  onClose: () => void;
  onDone: (giftedIds: string[]) => void;
  onNotify: Notify;
}

export const GiftDialog: React.FC<GiftDialogProps> = ({ targets, currentUser, onClose, onDone, onNotify }) => {
  const [username, setUsername] = useState('');
  const [requirePwd, setRequirePwd] = useState(false);
  const [password, setPassword] = useState('');
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    let active = true;
    api
      .getSecurity()
      .then((info) => {
        if (active) setRequirePwd(Boolean(info.requireTransferPwd));
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  const hasRunning = targets.some((t) => t.status === 1 || t.status === 2);
  const trimmedUsername = username.trim();

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!trimmedUsername) return onNotify('请输入接收方已注册的用户名', 'error');
    if (trimmedUsername === currentUser.username) return onNotify('不能赠送给自己', 'error');
    if (hasRunning) return onNotify('所选窗口正在打开或已打开，请先关闭窗口后再赠送', 'error');

    setSubmitting(true);
    try {
      if (requirePwd) {
        if (!password.trim()) {
          onNotify('请输入当前账号登录密码以确认赠送', 'error');
          setSubmitting(false);
          return;
        }
        const check = await api.verifyPassword(password);
        if (!check.valid) {
          onNotify('登录密码不正确，已取消赠送', 'error');
          setSubmitting(false);
          return;
        }
      }
      const ids = targets.map((t) => t.id);
      const res = await api.giftBrowsers(ids, trimmedUsername);
      onClose();
      onDone(ids);
      onNotify(
        targets.length === 1
          ? `已将窗口「${targets[0].name}」赠送给账号「${res.username}」`
          : `已将 ${res.count} 个窗口赠送给账号「${res.username}」`,
        'success'
      );
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    } finally {
      setSubmitting(false);
    }
  };

  const title =
    targets.length === 1
      ? `赠送窗口（全局）#${targets[0].seq} ${targets[0].name}`
      : `批量赠送 ${targets.length} 个窗口（全局）`;

  return (
    <Modal
      title={title}
      description="支持赠送给任意已注册账号（可跨团队）。如需在当前团队内交接给员工，请使用「转移窗口」。"
      width={460}
      onClose={onClose}
      onSubmit={submit}
      footer={actions(
        onClose,
        submitting ? '赠送中...' : '确认赠送',
        submitting || !trimmedUsername || hasRunning || (requirePwd && !password.trim())
      )}
    >
      <div className="p-3 rounded-md bg-danger-soft border border-danger/15 text-danger text-fine leading-relaxed">
        赠送后，窗口归属权将永久转交给对方账号，<strong>当前账号将不再展示该窗口</strong>且不可撤销。请务必核对对方注册用户名。
      </div>
      {hasRunning && (
        <div className="p-2.5 rounded-md bg-warning-soft border border-warning/25 text-warning-dark text-fine">
          所选窗口中包含正在运行的窗口，请先关闭窗口后再执行赠送。
        </div>
      )}
      <Field label="接收方用户名（任意已注册账号）" required>
        <input
          autoFocus
          required
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          placeholder="请输入对方注册的登录用户名"
          className="field w-full"
        />
      </Field>
      {requirePwd && (
        <Field label="登录密码校验（已开启转移/赠送保护）" required>
          <input
            type="password"
            required
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            placeholder="请输入当前账号登录密码"
            className="field w-full"
          />
        </Field>
      )}
    </Modal>
  );
};
