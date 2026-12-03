import React from 'react';
import { Search } from 'lucide-react';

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
    <input
      type="text"
      value={value}
      onChange={(e) => onChange(e.target.value)}
      onKeyDown={(e) => e.key === 'Enter' && !e.nativeEvent.isComposing && onSearch?.()}
      placeholder={placeholder}
      aria-label={placeholder}
      className="search w-full"
    />
    {onSearch ? (
      <button
        type="button"
        onClick={onSearch}
        title="搜索"
        aria-label="搜索"
        className="absolute right-1 top-1 w-6 h-6 inline-flex items-center justify-center rounded-full text-ink-60 hover:text-primary"
      >
        <Search className="w-4 h-4" />
      </button>
    ) : (
      <Search className="absolute right-2.5 top-2 w-4 h-4 text-ink-60 pointer-events-none" />
    )}
  </div>
);
