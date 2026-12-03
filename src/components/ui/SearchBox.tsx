import React from 'react';
import { Search, X } from 'lucide-react';

interface SearchBoxProps {
  value: string;
  onChange: (value: string) => void;
  /** 不传则是即输即搜，放大镜只作图示。 */
  onSearch?: () => void;
  placeholder: string;
  className?: string;
}

export const SearchBox: React.FC<SearchBoxProps> = ({ value, onChange, onSearch, placeholder, className = 'w-60' }) => (
  <div className={`relative ${className}`}>
    {onSearch ? (
      <button
        type="button"
        onClick={onSearch}
        title="搜索"
        aria-label="搜索"
        className="absolute left-1 top-1 w-6 h-6 inline-flex items-center justify-center rounded-full text-ink-48 hover:text-primary"
      >
        <Search className="w-3.5 h-3.5" />
      </button>
    ) : (
      <Search className="absolute left-2.5 top-2 w-4 h-4 text-ink-48 pointer-events-none" />
    )}
    <input
      type="text"
      value={value}
      onChange={(e) => onChange(e.target.value)}
      onKeyDown={(e) => e.key === 'Enter' && !e.nativeEvent.isComposing && onSearch?.()}
      placeholder={placeholder}
      aria-label={placeholder}
      className="search w-full"
    />
    {value && (
      <button
        type="button"
        onClick={() => {
          onChange('');
          onSearch?.();
        }}
        title="清空搜索"
        aria-label="清空搜索"
        className="absolute right-1.5 top-1.5 w-5 h-5 inline-flex items-center justify-center rounded-full bg-black/[0.06] text-ink-60 hover:bg-black/[0.12] hover:text-ink"
      >
        <X className="w-3 h-3" />
      </button>
    )}
  </div>
);
