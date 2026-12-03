import React from 'react';
import type { LucideIcon } from 'lucide-react';

interface EmptyStateProps {
  icon?: LucideIcon;
  title: React.ReactNode;
  description?: React.ReactNode;
  action?: React.ReactNode;
}

/** 没有内容时的说明：这里是什么、下一步做什么。 */
export const EmptyState: React.FC<EmptyStateProps> = ({ icon: Icon, title, description, action }) => (
  <div className="flex flex-col items-center justify-center text-center py-20 px-6">
    {Icon && <Icon className="w-9 h-9 mb-4 text-ink-48" strokeWidth={1.25} />}
    <div className="text-body font-semibold text-ink">{title}</div>
    {description && <p className="mt-1.5 max-w-[420px] text-caption text-ink-60">{description}</p>}
    {action && <div className="mt-5">{action}</div>}
  </div>
);

interface TableEmptyProps extends EmptyStateProps {
  colSpan: number;
  loading?: boolean;
}

/** 表格里的空行 / 加载行。 */
export const TableEmpty: React.FC<TableEmptyProps> = ({ colSpan, loading, ...rest }) => (
  <tr className="is-empty">
    <td colSpan={colSpan}>
      {loading ? <div className="py-24 text-center text-ink-60">正在加载…</div> : <EmptyState {...rest} />}
    </td>
  </tr>
);
