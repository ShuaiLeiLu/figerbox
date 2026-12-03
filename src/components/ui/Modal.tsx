import React, { useEffect, useId, useRef } from 'react';
import { createPortal } from 'react-dom';
import { X } from 'lucide-react';

interface ModalProps {
  title: React.ReactNode;
  icon?: React.ReactNode;
  /** 标题下方的一句说明。 */
  description?: React.ReactNode;
  width?: number;
  /** center：居中弹窗；drawer：贴右侧的长表单。 */
  variant?: 'center' | 'drawer';
  onClose: () => void;
  /** 传入后整个弹窗就是一个表单，回车即提交。 */
  onSubmit?: (e: React.FormEvent) => void;
  /** 底部按钮区，主按钮放最后。 */
  footer?: React.ReactNode;
  bodyClassName?: string;
  /** 长表单关掉 Esc，避免误按丢内容。 */
  closeOnEsc?: boolean;
  children: React.ReactNode;
}

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** 打开中的弹窗，只有最上层响应键盘。 */
const stack: symbol[] = [];

export const Modal: React.FC<ModalProps> = ({
  title,
  icon,
  description,
  width = 480,
  variant = 'center',
  onClose,
  onSubmit,
  footer,
  bodyClassName = 'space-y-4',
  closeOnEsc = true,
  children,
}) => {
  const titleId = useId();
  const panelRef = useRef<HTMLDivElement>(null);
  const latest = useRef({ onClose, closeOnEsc });
  latest.current = { onClose, closeOnEsc };

  useEffect(() => {
    const token = Symbol('modal');
    const opener = document.activeElement as HTMLElement | null;
    stack.push(token);

    const panel = panelRef.current;
    if (panel && !panel.contains(document.activeElement)) {
      const first = panel.querySelector<HTMLElement>('[data-modal-body] input:not([type="checkbox"]):not([type="radio"]):not([disabled]), [data-modal-body] select:not([disabled]), [data-modal-body] textarea, [data-autofocus]');
      (first || panel).focus({ preventScroll: true });
    }

    const onKey = (e: KeyboardEvent) => {
      if (stack[stack.length - 1] !== token || !panelRef.current) return;
      if (e.key === 'Escape' && !e.isComposing && !e.defaultPrevented && latest.current.closeOnEsc) {
        e.preventDefault();
        latest.current.onClose();
        return;
      }
      if (e.key !== 'Tab') return;
      const items = [...panelRef.current.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
        (el) => el.offsetParent !== null
      );
      if (!items.length) return;
      const current = document.activeElement;
      const first = items[0];
      const last = items[items.length - 1];
      const outside = !panelRef.current.contains(current);
      if (e.shiftKey && (outside || current === first || current === panelRef.current)) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && (outside || current === last)) {
        e.preventDefault();
        first.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
      stack.splice(stack.indexOf(token), 1);
      opener?.focus?.({ preventScroll: true });
    };
  }, []);

  const content = (
    <>
      <div className="modal-header">
        <div className="min-w-0">
          <h2 id={titleId} className="flex items-center gap-2 text-tagline font-semibold text-ink">
            {icon}
            <span className="min-w-0 break-words">{title}</span>
          </h2>
          {description && <p className="mt-1.5 text-caption text-ink-60">{description}</p>}
        </div>
        <button type="button" onClick={onClose} className="btn-icon -mr-2 -mt-0.5" aria-label="关闭" title="关闭">
          <X className="w-4 h-4" />
        </button>
      </div>
      <div data-modal-body className={`modal-body ${bodyClassName}`}>
        {children}
      </div>
      {footer && <div className="modal-footer">{footer}</div>}
    </>
  );

  const drawer = variant === 'drawer';
  return createPortal(
    <div className={`scrim flex ${drawer ? 'justify-end p-2.5' : 'items-center justify-center p-4'}`}>
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        className={`modal app-no-drag ${drawer ? 'h-full' : ''}`}
        style={{ width }}
      >
        {onSubmit ? (
          <form onSubmit={onSubmit} className="flex flex-col flex-1 min-h-0">
            {content}
          </form>
        ) : (
          content
        )}
      </div>
    </div>,
    document.body
  );
};
