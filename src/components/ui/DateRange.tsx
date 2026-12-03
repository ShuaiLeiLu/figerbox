import React from 'react';

interface DateRangeProps {
  start: string;
  end: string;
  onStart: (value: string) => void;
  onEnd: (value: string) => void;
}

export const DateRange: React.FC<DateRangeProps> = ({ start, end, onStart, onEnd }) => (
  <div className="inline-flex items-center gap-1.5">
    <input type="date" aria-label="开始日期" value={start} onChange={(e) => onStart(e.target.value)} className="field" />
    <span className="text-ink-60">至</span>
    <input type="date" aria-label="结束日期" value={end} onChange={(e) => onEnd(e.target.value)} className="field" />
  </div>
);
