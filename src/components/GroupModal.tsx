import React, { useEffect, useState } from 'react';
import { X } from 'lucide-react';
import { api } from '../api';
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
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
      <form onSubmit={handleSubmit} className="w-[420px] rounded-xl bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden">
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[#edf2fa] bg-[#f8faff]">
          <span className="font-semibold text-[15px]">{editing ? '编辑分组' : '创建分组'}</span>
          <button type="button" onClick={onClose} className="text-[#64748b] hover:text-[#1f2937]">
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="p-5 space-y-3.5 text-[13px]">
          <div>
            <label className="block text-[12px] text-[#475569] mb-1">
              分组名称 <span className="text-red-500">*</span>
            </label>
            <input
              maxLength={50}
              value={groupName}
              onChange={(e) => setGroupName(e.target.value)}
              placeholder="例如：抖音、亚马逊、TikTok"
              className="w-full h-9 px-3 rounded-md border border-[#d6dfee] focus:outline-none focus:border-[#2468f2]"
            />
          </div>
          <div>
            <label className="block text-[12px] text-[#475569] mb-1">排序号（越小越靠前）</label>
            <input
              type="number"
              value={sortNum}
              onChange={(e) => setSortNum(Number(e.target.value) || 0)}
              className="w-full h-9 px-3 rounded-md border border-[#d6dfee] focus:outline-none focus:border-[#2468f2]"
            />
          </div>
          <div>
            <label className="block text-[12px] text-[#475569] mb-1">备注</label>
            <textarea
              rows={3}
              value={remark}
              onChange={(e) => setRemark(e.target.value)}
              placeholder="选填分组说明"
              className="w-full px-3 py-2 rounded-md border border-[#d6dfee] focus:outline-none focus:border-[#2468f2] resize-none"
            />
          </div>
        </div>
        <div className="flex justify-end gap-2 px-5 py-3 border-t border-[#edf2fa] bg-[#fafcff]">
          <button type="button" onClick={onClose} className="px-4 py-1.5 rounded-md border border-[#d6dfee] bg-white text-[#475569]">
            取消
          </button>
          <button type="submit" disabled={saving} className="px-4 py-1.5 rounded-md bg-[#2468f2] text-white hover:bg-[#1d56d8] disabled:opacity-50">
            {saving ? '保存中...' : '确定'}
          </button>
        </div>
      </form>
    </div>
  );
};
