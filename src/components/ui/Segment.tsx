import React from 'react';

interface SegmentProps<T extends string> {
  value: T;
  options: readonly (readonly [T, React.ReactNode])[];
  onChange: (value: T) => void;
  label?: string;
}

/** 分段切换：同一块内容的几种看法，二到六项。 */
export const Segment = <T extends string>({ value, options, onChange, label }: SegmentProps<T>) => (
  <div className="segment" role="group" aria-label={label}>
    {options.map(([key, text]) => (
      <button
        key={key}
        type="button"
        onClick={() => onChange(key)}
        aria-pressed={value === key}
        className={value === key ? 'is-active' : ''}
      >
        {text}
      </button>
    ))}
  </div>
);
