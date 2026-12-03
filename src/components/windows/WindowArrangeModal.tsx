import React, { useState } from 'react';
import { LayoutGrid } from 'lucide-react';
import { api } from '../../api';
import { Field, Modal } from '../ui';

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
    <Modal
      title="自定义排列窗口"
      icon={<LayoutGrid className="w-5 h-5 text-primary" />}
      width={460}
      onClose={onClose}
      bodyClassName="space-y-3.5 text-fine"
      footer={<>
        <button onClick={onClose} className="btn btn-pearl">
          取消
        </button>
        <button
          onClick={handleArrange}
          disabled={submitting}
          className="btn btn-primary"
        >
          立即排列
        </button>
      </>}
    >
      <div className="flex items-center gap-3">
        <span className="w-20 text-ink-60">排列方式</span>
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
        <Field label="起始 X">
          <input type="number" value={startX} onChange={(e) => setStartX(+e.target.value)} className="field w-full" />
        </Field>
        <Field label="起始 Y">
          <input type="number" value={startY} onChange={(e) => setStartY(+e.target.value)} className="field w-full" />
        </Field>
        <Field label="窗口宽度 (px)">
          <input type="number" value={width} onChange={(e) => setWidth(+e.target.value)} className="field w-full" />
        </Field>
        <Field label="窗口高度 (px)">
          <input type="number" value={height} onChange={(e) => setHeight(+e.target.value)} className="field w-full" />
        </Field>
      </div>

      {type === 'box' ? (
        <div className="grid grid-cols-3 gap-3">
          <Field label="每行列数">
            <input type="number" min={1} value={col} onChange={(e) => setCol(+e.target.value || 1)} className="field w-full" />
          </Field>
          <Field label="横向间距">
            <input type="number" value={spaceX} onChange={(e) => setSpaceX(+e.target.value)} className="field w-full" />
          </Field>
          <Field label="纵向间距">
            <input type="number" value={spaceY} onChange={(e) => setSpaceY(+e.target.value)} className="field w-full" />
          </Field>
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-3">
          <Field label="横向偏移 (offsetX)">
            <input type="number" value={offsetX} onChange={(e) => setOffsetX(+e.target.value)} className="field w-full" />
          </Field>
          <Field label="纵向偏移 (offsetY)">
            <input type="number" value={offsetY} onChange={(e) => setOffsetY(+e.target.value)} className="field w-full" />
          </Field>
        </div>
      )}

      <div className="flex items-center gap-3 pt-1">
        <span className="w-20 text-ink-60">窗口顺序</span>
        <select
          value={orderBy}
          onChange={(e) => setOrderBy(e.target.value as 'asc' | 'desc')}
          className="field"
        >
          <option value="asc">按序号升序</option>
          <option value="desc">按序号降序</option>
        </select>
      </div>
    </Modal>
  );
};
