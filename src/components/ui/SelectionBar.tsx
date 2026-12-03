import React from 'react';

interface SelectionBarProps {
  count: number;
  unit: string;
  onClear: () => void;
  children: React.ReactNode;
}

/** 勾选了行才出现的操作条，批量操作都放这里。 */
export const SelectionBar: React.FC<SelectionBarProps> = ({ count, unit, onClear, children }) => {
  if (count === 0) return null;
  return (
    <div className="selection-bar" role="region" aria-label="批量操作">
      <div className="flex items-center gap-3 whitespace-nowrap">
        <span className="text-caption font-semibold text-ink">
          已选 {count} {unit}
        </span>
        <button type="button" onClick={onClear} className="link">
          取消选择
        </button>
      </div>
      <div className="flex items-center justify-end gap-1.5 flex-wrap">{children}</div>
    </div>
  );
};
