import React, { useEffect, useState } from 'react';
import { ChevronLeft, ChevronRight } from 'lucide-react';

interface PaginationProps {
  /** 从 0 开始。 */
  page: number;
  pageSize: number;
  total: number;
  /** 数量单位，例如「个窗口」。 */
  unit: string;
  onPage: (page: number) => void;
  onPageSize: (size: number) => void;
}

const SIZES = [10, 20, 50, 100];

/** 列表底栏：左边总数，右边每页条数和翻页。页码可以直接改成要去的页。 */
export const Pagination: React.FC<PaginationProps> = ({ page, pageSize, total, unit, onPage, onPageSize }) => {
  const totalPages = Math.max(1, Math.ceil(total / pageSize));
  const [draft, setDraft] = useState(String(page + 1));
  useEffect(() => setDraft(String(page + 1)), [page]);

  const commit = () => {
    const n = Math.max(1, Math.min(totalPages, Math.floor(Number(draft)) || page + 1));
    setDraft(String(n));
    if (n - 1 !== page) onPage(n - 1);
  };

  return (
    <div className="page-footer">
      <span className="tnum">
        共 {total} {unit}
      </span>
      <div className="flex items-center gap-2">
        <select
          value={pageSize}
          onChange={(e) => onPageSize(Number(e.target.value))}
          aria-label="每页条数"
          className="field !h-7 text-fine"
        >
          {SIZES.map((n) => (
            <option key={n} value={n}>
              每页 {n} 条
            </option>
          ))}
        </select>
        <button
          type="button"
          disabled={page <= 0}
          onClick={() => onPage(page - 1)}
          title="上一页"
          aria-label="上一页"
          className="btn-icon"
        >
          <ChevronLeft className="w-4 h-4" />
        </button>
        <input
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === 'Enter' && commit()}
          inputMode="numeric"
          title="输入页码后回车"
          aria-label="当前页码"
          className="field !h-7 w-11 !px-1 text-center text-fine tnum"
        />
        <span className="tnum whitespace-nowrap">/ {totalPages}</span>
        <button
          type="button"
          disabled={page + 1 >= totalPages}
          onClick={() => onPage(page + 1)}
          title="下一页"
          aria-label="下一页"
          className="btn-icon"
        >
          <ChevronRight className="w-4 h-4" />
        </button>
      </div>
    </div>
  );
};
