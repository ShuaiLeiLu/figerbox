import React from 'react';
import { Loader2, type LucideIcon } from 'lucide-react';

interface EmptyStateProps {
  icon?: LucideIcon;
  title: React.ReactNode;
  description?: React.ReactNode;
  action?: React.ReactNode;
}

/** 没有内容时的说明：这里是什么、下一步做什么。 */
export const EmptyState: React.FC<EmptyStateProps> = ({ icon: Icon, title, description, action }) => (
  <div className="flex flex-col items-center justify-center text-center py-16 px-6">
    {Icon && (
      <div className="w-12 h-12 rounded-md bg-parchment border border-black/[0.05] flex items-center justify-center mb-3.5 text-ink-60">
        <Icon className="w-6 h-6" strokeWidth={1.5} />
      </div>
    )}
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
      {loading ? (
        <div className="py-20 flex items-center justify-center gap-2 text-caption text-ink-60">
          <Loader2 className="w-4 h-4 animate-spin text-primary" />
          <span>正在加载…</span>
        </div>
      ) : (
        <EmptyState {...rest} />
      )}
    </td>
  </tr>
);
