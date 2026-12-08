import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Check, ChevronDown, Globe, Search, Sparkles, X } from 'lucide-react';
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

interface PopoverPos {
  top: number;
  left: number;
  width: number;
  maxHeight: number;
}

function getShortHost(url: string): string {
  return url.replace(/^https?:\/\//i, '').replace(/^www\./i, '').replace(/\/.*$/, '');
}

export const PlatformPicker: React.FC<PlatformPickerProps> = ({
  value,
  onChange,
  placeholder = '选择或搜索平台',
}) => {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState<PlatformCategory>('全部');
  const [activeIdx, setActiveIdx] = useState(0);
  const [pos, setPos] = useState<PopoverPos | null>(null);

  const triggerRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const matched = useMemo(() => matchPlatformPreset(value), [value]);

  const computePosition = useCallback(() => {
    const el = triggerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const margin = 12;
    const panelWidth = Math.min(400, Math.max(320, rect.width + 110, vw - margin * 2));
    // Right-align to trigger so it never gets clipped by right drawer edge or scrollbar
    const preferredLeft = rect.right - panelWidth;
    const left = Math.max(margin, Math.min(preferredLeft, vw - panelWidth - margin));

    const spaceBelow = vh - rect.bottom - margin;
    const spaceAbove = rect.top - margin;
    const idealHeight = 420;
    const openUp = spaceBelow < 300 && spaceAbove > spaceBelow;
    const maxHeight = Math.max(240, Math.min(idealHeight, openUp ? spaceAbove - 6 : spaceBelow - 6));
    const top = openUp ? Math.max(margin, rect.top - maxHeight - 6) : rect.bottom + 6;

    setPos({ top, left, width: panelWidth, maxHeight });
  }, []);

  useLayoutEffect(() => {
    if (!open) return;
    computePosition();
  }, [open, computePosition]);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (triggerRef.current?.contains(target) || panelRef.current?.contains(target)) return;
      setOpen(false);
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        setOpen(false);
      }
    };
    const handleReposition = () => computePosition();
    document.addEventListener('mousedown', handlePointerDown);
    document.addEventListener('keydown', handleKeyDown, true);
    window.addEventListener('resize', handleReposition);
    window.addEventListener('scroll', handleReposition, true);
    const t = window.setTimeout(() => inputRef.current?.focus(), 16);
    return () => {
      window.clearTimeout(t);
      document.removeEventListener('mousedown', handlePointerDown);
      document.removeEventListener('keydown', handleKeyDown, true);
      window.removeEventListener('resize', handleReposition);
      window.removeEventListener('scroll', handleReposition, true);
    };
  }, [open, computePosition]);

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

  useEffect(() => {
    setActiveIdx(0);
  }, [query, category, open]);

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

  const renderBadge = (preset: PlatformPreset, size: 'sm' | 'md' = 'md') => {
    const dim = size === 'sm' ? 'w-[18px] h-[18px] text-[10px] rounded-[5px]' : 'w-6 h-6 text-[11px] rounded-[7px]';
    const textColor = preset.color === '#FFE600' ? '#8A6D00' : preset.color;
    return (
      <span
        className={`${dim} font-semibold inline-flex items-center justify-center shrink-0 select-none`}
        style={{
          backgroundColor: `${preset.color}18`,
          color: textColor,
          boxShadow: `inset 0 0 0 1px ${preset.color}30`,
        }}
      >
        {preset.label.slice(0, 1).toUpperCase()}
      </span>
    );
  };

  const popover =
    open && pos
      ? createPortal(
          <div
            ref={panelRef}
            style={{
              position: 'fixed',
              top: pos.top,
              left: pos.left,
              width: pos.width,
              maxHeight: pos.maxHeight,
              zIndex: 9999,
            }}
            className="flex flex-col rounded-lg border border-black/[0.09] bg-white/95 backdrop-blur-xl shadow-[0_18px_48px_rgba(15,23,42,0.16),0_2px_8px_rgba(15,23,42,0.06)] overflow-hidden"
          >
            {/* Header: Search + Wrapped Category Pills (Zero Horizontal Scrollbar) */}
            <div className="p-2.5 pb-2 border-b border-black/[0.06] bg-parchment/70 shrink-0 space-y-2">
              <div className="relative flex items-center">
                <Search className="w-3.5 h-3.5 text-ink-48 absolute left-2.5 pointer-events-none" />
                <input
                  ref={inputRef}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'ArrowDown') {
                      e.preventDefault();
                      setActiveIdx((i) => Math.min(filtered.length - 1, i + 1));
                    } else if (e.key === 'ArrowUp') {
                      e.preventDefault();
                      setActiveIdx((i) => Math.max(0, i - 1));
                    } else if (e.key === 'Enter') {
                      e.preventDefault();
                      if (filtered[activeIdx]) {
                        handleSelect(filtered[activeIdx].value, filtered[activeIdx]);
                      } else if (filtered.length > 0) {
                        handleSelect(filtered[0].value, filtered[0]);
                      } else if (trimmedQuery) {
                        handleSelect(trimmedQuery);
                      }
                    }
                  }}
                  placeholder="搜索平台名称、拼音或域名..."
                  className="field w-full !h-8 !pl-8 !pr-14 !text-fine bg-white"
                />
                <div className="absolute right-2 flex items-center gap-1">
                  {query ? (
                    <button
                      type="button"
                      onClick={() => setQuery('')}
                      className="p-0.5 rounded-full text-ink-48 hover:text-ink hover:bg-black/[0.06] active:!scale-100"
                    >
                      <X className="w-3 h-3" />
                    </button>
                  ) : (
                    <span className="text-[11px] text-ink-48 tnum pr-0.5">{filtered.length}</span>
                  )}
                </div>
              </div>

              {!trimmedQuery && (
                <div className="flex flex-wrap gap-1">
                  {PLATFORM_CATEGORIES.map((cat) => {
                    const active = category === cat;
                    return (
                      <button
                        key={cat}
                        type="button"
                        onClick={() => setCategory(cat)}
                        className={`px-2 py-[3px] rounded-full text-[11px] leading-tight transition-colors active:!scale-100 ${
                          active
                            ? 'bg-primary text-white font-medium shadow-xs'
                            : 'bg-black/[0.045] text-ink-60 hover:bg-black/[0.08] hover:text-ink'
                        }`}
                      >
                        {cat}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>

            {/* Scrollable Platform List */}
            <div className="flex-1 min-h-0 overflow-y-auto px-1.5 py-1.5 space-y-2.5 [scrollbar-width:thin]">
              {!trimmedQuery && category === '全部' && (
                <button
                  type="button"
                  onClick={() => handleSelect('')}
                  className={`w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-sm text-fine transition-colors active:!scale-100 ${
                    !value
                      ? 'bg-primary-soft/75 text-primary font-medium'
                      : 'text-ink-80 hover:bg-black/[0.04]'
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    <span className="w-6 h-6 rounded-[7px] bg-black/[0.05] text-ink-60 inline-flex items-center justify-center shrink-0">
                      <Globe className="w-3.5 h-3.5" />
                    </span>
                    <span>自定义平台（不预设）</span>
                  </span>
                  {!value && <Check className="w-3.5 h-3.5 text-primary shrink-0" />}
                </button>
              )}

              {grouped.map(([catName, items]) => (
                <div key={catName}>
                  <div className="px-2.5 pb-1 text-[11px] font-semibold text-ink-48 flex items-center justify-between">
                    <span>{catName}</span>
                    <span className="font-normal tnum">{items.length}</span>
                  </div>
                  <div className="space-y-0.5">
                    {items.map((item) => {
                      const flatIndex = filtered.indexOf(item);
                      const isSelected = matched?.label === item.label;
                      const isHighlighted = Boolean(trimmedQuery) && flatIndex === activeIdx;
                      const shortHost = getShortHost(item.url);
                      return (
                        <button
                          key={item.label}
                          type="button"
                          onMouseEnter={() => {
                            if (trimmedQuery) setActiveIdx(flatIndex);
                          }}
                          onClick={() => handleSelect(item.value, item)}
                          className={`w-full flex items-center justify-between gap-3 px-2.5 py-1.5 rounded-sm text-left transition-colors active:!scale-100 ${
                            isSelected
                              ? 'bg-primary-soft/80 text-primary font-medium'
                              : isHighlighted
                                ? 'bg-black/[0.05] text-ink'
                                : 'text-ink hover:bg-black/[0.04]'
                          }`}
                        >
                          <span className="flex items-center gap-2.5 min-w-0 flex-1">
                            {renderBadge(item, 'md')}
                            <span className="text-[13px] truncate">{item.label}</span>
                          </span>
                          <span className="flex items-center gap-1.5 shrink-0 max-w-[155px]">
                            <span
                              className={`text-[11px] font-mono truncate ${
                                isSelected ? 'text-primary/70' : 'text-ink-48'
                              }`}
                            >
                              {shortHost}
                            </span>
                            {isSelected && <Check className="w-3.5 h-3.5 text-primary shrink-0" />}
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
                  className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-sm text-fine text-primary bg-primary-soft/50 hover:bg-primary-soft/80 transition-colors active:!scale-100"
                >
                  <span className="flex items-center gap-2 min-w-0">
                    <Sparkles className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate">使用自定义平台：“{trimmedQuery}”</span>
                  </span>
                  <span className="text-[11px] opacity-75 shrink-0">回车确认</span>
                </button>
              )}

              {filtered.length === 0 && !trimmedQuery && (
                <div className="py-8 text-center text-fine text-ink-48">暂无匹配平台</div>
              )}
            </div>
          </div>,
          document.body
        )
      : null;

  return (
    <div className="relative min-w-0">
      <button
        ref={triggerRef}
        type="button"
        onClick={() => setOpen((v) => !v)}
        className={`field w-full flex items-center justify-between gap-2 text-left cursor-pointer active:!scale-100 ${
          open ? '!border-primary-focus' : ''
        }`}
      >
        <span className="flex items-center gap-2 min-w-0 flex-1">
          {matched ? (
            renderBadge(matched, 'sm')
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
              className="p-0.5 rounded-full hover:bg-black/[0.07] text-ink-48 hover:text-ink"
            >
              <X className="w-3 h-3" />
            </span>
          )}
          <ChevronDown
            className={`w-3.5 h-3.5 text-ink-48 transition-transform duration-150 ${
              open ? 'rotate-180 text-ink' : ''
            }`}
          />
        </span>
      </button>
      {popover}
    </div>
  );
};
