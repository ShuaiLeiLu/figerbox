import React, { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

export type MenuEntry =
  | { label: React.ReactNode; onSelect: () => void; danger?: boolean; disabled?: boolean; hint?: string }
  | { heading: React.ReactNode }
  | 'divider'
  | false
  | null
  | undefined;

interface MenuProps {
  items: MenuEntry[];
  /** 触发按钮的内容、样式和提示。 */
  children: React.ReactNode;
  className?: string;
  title?: string;
  width?: number;
}

/** 下拉菜单。渲染在页面最外层，不会被表格的滚动区裁掉；下方放不下时向上弹。 */
export const Menu: React.FC<MenuProps> = ({ items, children, className = 'btn btn-pearl', title, width = 176 }) => {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const close = useCallback((refocus = false) => {
    setOpen(false);
    setPos(null);
    if (refocus) triggerRef.current?.focus();
  }, []);

  useLayoutEffect(() => {
    if (!open || !triggerRef.current || !menuRef.current) return;
    const anchor = triggerRef.current.getBoundingClientRect();
    const height = menuRef.current.offsetHeight;
    const below = anchor.bottom + 6;
    const top = below + height > window.innerHeight - 8 ? Math.max(8, anchor.top - height - 6) : below;
    setPos({ top, left: Math.max(8, Math.min(anchor.right - width, window.innerWidth - width - 8)) });
  }, [open, width]);

  useEffect(() => {
    if (!open) return;
    const onPointer = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!menuRef.current?.contains(target) && !triggerRef.current?.contains(target)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      const buttons = [...(menuRef.current?.querySelectorAll<HTMLButtonElement>('button:not([disabled])') || [])];
      const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
      if (e.key === 'Escape') {
        e.preventDefault();
        close(true);
      } else if (e.key === 'Tab') {
        close();
      } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        const step = e.key === 'ArrowDown' ? 1 : -1;
        const next = index < 0 ? (step > 0 ? 0 : buttons.length - 1) : (index + step + buttons.length) % buttons.length;
        buttons[next]?.focus();
      }
    };
    const onMove = (e: Event) => {
      if (!menuRef.current?.contains(e.target as Node)) close();
    };
    document.addEventListener('mousedown', onPointer);
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('scroll', onMove, true);
    window.addEventListener('resize', onMove);
    return () => {
      document.removeEventListener('mousedown', onPointer);
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('scroll', onMove, true);
      window.removeEventListener('resize', onMove);
    };
  }, [open, close]);

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        onClick={() => (open ? close() : setOpen(true))}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={title}
        title={title}
        className={className}
      >
        {children}
      </button>
      {open &&
        createPortal(
          <div
            ref={menuRef}
            role="menu"
            className="menu menu-popup app-no-drag"
            style={{ width, top: pos?.top ?? 0, left: pos?.left ?? 0, visibility: pos ? 'visible' : 'hidden' }}
          >
            {items.map((item, i) => {
              if (!item) return null;
              if (item === 'divider') return <div key={i} className="my-1 border-t border-divider" />;
              if ('heading' in item) return <div key={i} className="px-3 py-1.5">{item.heading}</div>;
              return (
                <button
                  key={i}
                  type="button"
                  role="menuitem"
                  disabled={item.disabled}
                  title={item.hint}
                  onClick={() => {
                    close(true);
                    item.onSelect();
                  }}
                  className={`menu-item ${item.danger ? 'menu-item-danger' : ''}`}
                >
                  {item.label}
                </button>
              );
            })}
          </div>,
          document.body
        )}
    </>
  );
};
