import React, { useState } from 'react';
import { X, LayoutGrid } from 'lucide-react';
import { api } from '../api';

interface WindowArrangeModalProps {
  open: boolean;
  onClose: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const WindowArrangeModal: React.FC<WindowArrangeModalProps> = ({
  open,
  onClose,
  onNotify,
}) => {
  const [type, setType] = useState<'box' | 'diagonal'>('box');
  const [startX, setStartX] = useState(0);
  const [startY, setStartY] = useState(0);
  const [width, setWidth] = useState(640);
  const [height, setHeight] = useState(480);
  const [col, setCol] = useState(3);
  const [spaceX, setSpaceX] = useState(0);
  const [spaceY, setSpaceY] = useState(0);
  const [offsetX, setOffsetX] = useState(50);
  const [offsetY, setOffsetY] = useState(50);
  const [orderBy, setOrderBy] = useState<'asc' | 'desc'>('asc');
  const [submitting, setSubmitting] = useState(false);

  if (!open) return null;

  const handleArrange = async () => {
    setSubmitting(true);
    try {
      const res = await api.arrangeCustom({
        type,
        startX,
        startY,
        width,
        height,
        col,
        spaceX,
        spaceY,
        offsetX,
        offsetY,
        orderBy,
      });
      onNotify(`已排列 ${res.arranged} 个运行中窗口`, 'success');
      onClose();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
      <div className="w-[460px] rounded-xl bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden">
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[#edf2fa] bg-[#f8faff]">
          <div className="flex items-center gap-2 font-semibold text-[15px]">
            <LayoutGrid className="w-4 h-4 text-[#2468f2]" />
            <span>自定义排列窗口</span>
          </div>
          <button onClick={onClose} className="text-[#64748b] hover:text-[#1f2937]">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-3.5 text-[12px]">
          <div className="flex items-center gap-3">
            <span className="w-20 text-[#64748b]">排列方式</span>
            <label className="flex items-center gap-1.5 cursor-pointer">
              <input type="radio" checked={type === 'box'} onChange={() => setType('box')} />
              宫格排列 (Box)
            </label>
            <label className="flex items-center gap-1.5 cursor-pointer">
              <input type="radio" checked={type === 'diagonal'} onChange={() => setType('diagonal')} />
              对角线排列 (Diagonal)
            </label>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[#64748b] mb-1">起始 X</label>
              <input type="number" value={startX} onChange={(e) => setStartX(+e.target.value)} className="w-full h-8 px-2.5 rounded border border-[#d6dfee]" />
            </div>
            <div>
              <label className="block text-[#64748b] mb-1">起始 Y</label>
              <input type="number" value={startY} onChange={(e) => setStartY(+e.target.value)} className="w-full h-8 px-2.5 rounded border border-[#d6dfee]" />
            </div>
            <div>
              <label className="block text-[#64748b] mb-1">窗口宽度 (px)</label>
              <input type="number" value={width} onChange={(e) => setWidth(+e.target.value)} className="w-full h-8 px-2.5 rounded border border-[#d6dfee]" />
            </div>
            <div>
              <label className="block text-[#64748b] mb-1">窗口高度 (px)</label>
              <input type="number" value={height} onChange={(e) => setHeight(+e.target.value)} className="w-full h-8 px-2.5 rounded border border-[#d6dfee]" />
            </div>
          </div>

          {type === 'box' ? (
            <div className="grid grid-cols-3 gap-3">
              <div>
                <label className="block text-[#64748b] mb-1">每行列数</label>
                <input type="number" min={1} value={col} onChange={(e) => setCol(+e.target.value || 1)} className="w-full h-8 px-2.5 rounded border border-[#d6dfee]" />
              </div>
              <div>
                <label className="block text-[#64748b] mb-1">横向间距</label>
                <input type="number" value={spaceX} onChange={(e) => setSpaceX(+e.target.value)} className="w-full h-8 px-2.5 rounded border border-[#d6dfee]" />
              </div>
              <div>
                <label className="block text-[#64748b] mb-1">纵向间距</label>
                <input type="number" value={spaceY} onChange={(e) => setSpaceY(+e.target.value)} className="w-full h-8 px-2.5 rounded border border-[#d6dfee]" />
              </div>
            </div>
          ) : (
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block text-[#64748b] mb-1">横向偏移 (offsetX)</label>
                <input type="number" value={offsetX} onChange={(e) => setOffsetX(+e.target.value)} className="w-full h-8 px-2.5 rounded border border-[#d6dfee]" />
              </div>
              <div>
                <label className="block text-[#64748b] mb-1">纵向偏移 (offsetY)</label>
                <input type="number" value={offsetY} onChange={(e) => setOffsetY(+e.target.value)} className="w-full h-8 px-2.5 rounded border border-[#d6dfee]" />
              </div>
            </div>
          )}

          <div className="flex items-center gap-3 pt-1">
            <span className="w-20 text-[#64748b]">窗口顺序</span>
            <select
              value={orderBy}
              onChange={(e) => setOrderBy(e.target.value as 'asc' | 'desc')}
              className="h-8 px-2.5 rounded border border-[#d6dfee] bg-white"
            >
              <option value="asc">按序号升序</option>
              <option value="desc">按序号降序</option>
            </select>
          </div>
        </div>

        <div className="flex justify-end gap-2 px-5 py-3 border-t border-[#edf2fa] bg-[#fafcff]">
          <button onClick={onClose} className="px-4 py-1.5 rounded-md border border-[#d6dfee] bg-white text-[#475569]">
            取消
          </button>
          <button
            onClick={handleArrange}
            disabled={submitting}
            className="px-4 py-1.5 rounded-md bg-[#2468f2] text-white hover:bg-[#1d56d8] disabled:opacity-50"
          >
            立即排列
          </button>
        </div>
      </div>
    </div>
  );
};
