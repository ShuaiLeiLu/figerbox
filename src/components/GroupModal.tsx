import React, { useEffect, useState } from 'react';
import { api } from '../api';
import { Field, Modal } from './ui';
import type { Group } from '../types';

interface GroupModalProps {
  open: boolean;
  editing: Group | null;
  onClose: () => void;
  onSaved: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const GroupModal: React.FC<GroupModalProps> = ({
  open,
  editing,
  onClose,
  onSaved,
  onNotify,
}) => {
  const [groupName, setGroupName] = useState('');
  const [sortNum, setSortNum] = useState(0);
  const [remark, setRemark] = useState('');
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open) {
      setGroupName(editing?.groupName || '');
      setSortNum(editing?.sortNum ?? 0);
      setRemark(editing?.remark || '');
    }
  }, [open, editing]);

  if (!open) return null;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!groupName.trim()) {
      onNotify('请输入分组名称', 'error');
      return;
    }
    setSaving(true);
    try {
      if (editing) {
        await api.editGroup({ id: editing.id, groupName: groupName.trim(), sortNum, remark: remark.trim() });
        onNotify('分组已更新', 'success');
      } else {
        await api.addGroup({ groupName: groupName.trim(), sortNum, remark: remark.trim() });
        onNotify('分组已创建', 'success');
      }
      onSaved();
      onClose();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      title={editing ? '编辑分组' : '创建分组'}
      width={420}
      onClose={onClose}
      onSubmit={handleSubmit}
      bodyClassName="space-y-3.5"
      footer={<>
        <button type="button" onClick={onClose} className="btn btn-pearl">
          取消
        </button>
        <button type="submit" disabled={saving} className="btn btn-primary">
          {saving ? '保存中...' : '确定'}
        </button>
      </>}
    >
      <Field label="分组名称" required>
        <input
          maxLength={50}
          value={groupName}
          onChange={(e) => setGroupName(e.target.value)}
          placeholder="例如：抖音、亚马逊、TikTok"
          className="field w-full"
        />
      </Field>
      <Field label="排序号（越小越靠前）">
        <input
          type="number"
          value={sortNum}
          onChange={(e) => setSortNum(Number(e.target.value) || 0)}
          className="field w-full"
        />
      </Field>
      <Field label="备注">
        <textarea
          rows={3}
          value={remark}
          onChange={(e) => setRemark(e.target.value)}
          placeholder="选填分组说明"
          className="field w-full resize-none"
        />
      </Field>
    </Modal>
  );
};
