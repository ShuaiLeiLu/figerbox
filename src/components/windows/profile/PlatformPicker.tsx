import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Check, ChevronDown, Globe, Search, X } from 'lucide-react';
import {
  PLATFORM_CATEGORIES,
  PLATFORM_PRESETS,
  matchPlatformPreset,
  type PlatformCategory,
  type PlatformPreset,
} from './constants';

interface PlatformPickerProps {
  value: string;
  onChange: (value: string, preset?: PlatformPreset) => void;
  placeholder?: string;
}

export const PlatformPicker: React.FC<PlatformPickerProps> = ({
  value,
  onChange,
  placeholder = '选择或搜索平台（自定义平台）',
}) => {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState<PlatformCategory>('全部');
  const containerRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const matched = useMemo(() => matchPlatformPreset(value), [value]);

  useEffect(() => {
    if (!open) return;
    const handleClickOutside = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    document.addEventListener('mousedown', handleClickOutside);
    document.addEventListener('keydown', handleKeyDown);
    setTimeout(() => inputRef.current?.focus(), 20);
    return () => {
      document.removeEventListener('mousedown', handleClickOutside);
      document.removeEventListener('keydown', handleKeyDown);
    };
  }, [open]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return PLATFORM_PRESETS.filter((item) => {
      if (!q && category !== '全部' && item.category !== category) return false;
      if (!q) return true;
      return (
        item.label.toLowerCase().includes(q) ||
        item.value.toLowerCase().includes(q) ||
        item.url.toLowerCase().includes(q) ||
        item.category.toLowerCase().includes(q) ||
        item.keywords.toLowerCase().includes(q)
      );
    });
  }, [query, category]);

  const grouped = useMemo(() => {
    const map = new Map<string, PlatformPreset[]>();
    for (const item of filtered) {
      const list = map.get(item.category) || [];
      list.push(item);
      map.set(item.category, list);
    }
    return Array.from(map.entries());
  }, [filtered]);

  const displayLabel = matched ? matched.label : value?.trim() || '';
  const trimmedQuery = query.trim();
  const hasExactQueryMatch =
    Boolean(trimmedQuery) &&
    PLATFORM_PRESETS.some(
      (p) =>
        p.label.toLowerCase() === trimmedQuery.toLowerCase() ||
        p.value.toLowerCase() === trimmedQuery.toLowerCase()
    );

  const handleSelect = (val: string, preset?: PlatformPreset) => {
    onChange(val, preset);
    setOpen(false);
    setQuery('');
  };

  return (
    <div ref={containerRef} className="relative min-w-0">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="field w-full flex items-center justify-between gap-2 text-left cursor-pointer"
      >
        <span className="flex items-center gap-2 min-w-0 flex-1">
          {matched ? (
            <span
              className="w-4 h-4 rounded text-[10px] font-bold text-white inline-flex items-center justify-center shrink-0"
              style={{ backgroundColor: matched.color }}
            >
              {matched.label.slice(0, 1).toUpperCase()}
            </span>
          ) : (
            <Globe className="w-3.5 h-3.5 text-ink-48 shrink-0" />
          )}
          <span className={`truncate ${displayLabel ? 'text-ink' : 'text-ink-48'}`}>
            {displayLabel || placeholder}
          </span>
        </span>
        <span className="flex items-center gap-1 shrink-0">
          {displayLabel && (
            <span
              role="button"
              tabIndex={-1}
              title="清空平台"
              onClick={(e) => {
                e.stopPropagation();
                handleSelect('');
              }}
              className="p-0.5 rounded hover:bg-black/[0.06] text-ink-48 hover:text-ink"
            >
              <X className="w-3 h-3" />
            </span>
          )}
          <ChevronDown
            className={`w-3.5 h-3.5 text-ink-48 transition-transform ${open ? 'rotate-180' : ''}`}
          />
        </span>
      </button>

      {open && (
        <div className="absolute left-0 right-0 mt-1.5 z-50 rounded-md border border-black/[0.1] bg-white shadow-xl overflow-hidden min-w-[300px]">
          {/* Search Bar */}
          <div className="p-2 border-b border-black/[0.06] bg-parchment/60">
            <div className="relative">
              <Search className="w-3.5 h-3.5 text-ink-48 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
              <input
                ref={inputRef}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    if (filtered.length > 0) {
                      handleSelect(filtered[0].value, filtered[0]);
                    } else if (trimmedQuery) {
                      handleSelect(trimmedQuery);
                    }
                  }
                }}
                placeholder="搜索平台名称 / 拼音 / 域名（如 Gmail、Amazon、TK）..."
                className="field w-full !h-8 !pl-8 !pr-7 !text-fine bg-white"
              />
              {query && (
                <button
                  type="button"
                  onClick={() => setQuery('')}
                  className="absolute right-2 top-1/2 -translate-y-1/2 text-ink-48 hover:text-ink"
                >
                  <X className="w-3 h-3" />
                </button>
              )}
            </div>

            {/* Category Pills (when not searching) */}
            {!trimmedQuery && (
              <div className="flex items-center gap-1 mt-2 overflow-x-auto pb-0.5 no-scrollbar">
                {PLATFORM_CATEGORIES.map((cat) => (
                  <button
                    key={cat}
                    type="button"
                    onClick={() => setCategory(cat)}
                    className={`px-2 py-0.5 rounded-full text-micro whitespace-nowrap transition-colors ${
                      category === cat
                        ? 'bg-primary text-white font-medium'
                        : 'bg-black/[0.04] text-ink-60 hover:bg-black/[0.08] hover:text-ink'
                    }`}
                  >
                    {cat}
                  </button>
                ))}
              </div>
            )}
          </div>

          {/* Options List */}
          <div className="max-h-64 overflow-y-auto p-1.5 space-y-2">
            {!trimmedQuery && category === '全部' && (
              <button
                type="button"
                onClick={() => handleSelect('')}
                className={`w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded text-fine transition-colors ${
                  !value
                    ? 'bg-primary-soft/70 text-primary font-medium'
                    : 'text-ink-80 hover:bg-black/[0.04]'
                }`}
              >
                <span className="flex items-center gap-2">
                  <Globe className="w-3.5 h-3.5 text-ink-48" />
                  <span>自定义平台（不预设）</span>
                </span>
                {!value && <Check className="w-3.5 h-3.5 text-primary" />}
              </button>
            )}

            {grouped.map(([catName, items]) => (
              <div key={catName}>
                <div className="px-2.5 py-1 text-[11px] font-semibold text-ink-48 tracking-wide">
                  {catName}
                </div>
                <div className="space-y-0.5">
                  {items.map((item) => {
                    const isSelected = matched?.label === item.label;
                    const shortHost = item.url.replace(/^https?:\/\//, '').replace(/\/.*$/, '');
                    return (
                      <button
                        key={item.label}
                        type="button"
                        onClick={() => handleSelect(item.value, item)}
                        className={`w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded text-fine transition-colors ${
                          isSelected
                            ? 'bg-primary-soft/70 text-primary font-medium'
                            : 'text-ink hover:bg-black/[0.04]'
                        }`}
                      >
                        <span className="flex items-center gap-2 min-w-0">
                          <span
                            className="w-4 h-4 rounded text-[10px] font-bold text-white inline-flex items-center justify-center shrink-0"
                            style={{ backgroundColor: item.color }}
                          >
                            {item.label.slice(0, 1).toUpperCase()}
                          </span>
                          <span className="truncate">{item.label}</span>
                        </span>
                        <span className="flex items-center gap-1.5 shrink-0">
                          <span className="text-micro text-ink-48 font-mono hidden sm:inline">
                            {shortHost}
                          </span>
                          {isSelected && <Check className="w-3.5 h-3.5 text-primary" />}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>
            ))}

            {trimmedQuery && !hasExactQueryMatch && (
              <button
                type="button"
                onClick={() => handleSelect(trimmedQuery)}
                className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded text-fine text-primary bg-primary-soft/40 hover:bg-primary-soft/70 transition-colors"
              >
                <span className="truncate">使用自定义平台：“{trimmedQuery}”</span>
                <span className="text-micro shrink-0">回车确认</span>
              </button>
            )}

            {filtered.length === 0 && !trimmedQuery && (
              <div className="py-6 text-center text-fine text-ink-48">暂无匹配平台</div>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
