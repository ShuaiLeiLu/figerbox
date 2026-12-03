import React, { useEffect, useState } from 'react';
import { Modal } from './Modal';
import { Field } from './Field';

/**
 * 代替系统自带的 window.confirm / window.prompt。
 * Electron 不支持 window.prompt，调用它不会弹出任何输入框。
 */
interface ConfirmOptions {
  title: string;
  message?: React.ReactNode;
  confirmText?: string;
  danger?: boolean;
}

interface PromptOptions extends ConfirmOptions {
  label: string;
  defaultValue?: string;
  placeholder?: string;
  type?: 'text' | 'number';
}

type Request =
  | { kind: 'confirm'; options: ConfirmOptions; resolve: (ok: boolean) => void }
  | { kind: 'prompt'; options: PromptOptions; resolve: (value: string | null) => void };

let show: ((req: Request) => void) | null = null;

export const confirmDialog = (options: ConfirmOptions) =>
  new Promise<boolean>((resolve) => {
    if (show) show({ kind: 'confirm', options, resolve });
    else resolve(false);
  });

export const promptDialog = (options: PromptOptions) =>
  new Promise<string | null>((resolve) => {
    if (show) show({ kind: 'prompt', options, resolve });
    else resolve(null);
  });

/** 整个应用只挂一个，放在 App 根部。 */
export const DialogHost: React.FC = () => {
  const [req, setReq] = useState<Request | null>(null);
  const [value, setValue] = useState('');

  useEffect(() => {
    show = (next) => {
      setValue(next.kind === 'prompt' ? next.options.defaultValue || '' : '');
      setReq((prev) => {
        if (prev?.kind === 'confirm') prev.resolve(false);
        if (prev?.kind === 'prompt') prev.resolve(null);
        return next;
      });
    };
    return () => {
      show = null;
    };
  }, []);

  if (!req) return null;
  const { options } = req;

  const close = (ok: boolean) => {
    setReq(null);
    if (req.kind === 'confirm') req.resolve(ok);
    else req.resolve(ok ? value : null);
  };

  return (
    <Modal
      title={options.title}
      width={420}
      onClose={() => close(false)}
      onSubmit={(e) => {
        e.preventDefault();
        close(true);
      }}
      footer={
        <>
          <button type="button" onClick={() => close(false)} className="btn btn-pearl">
            取消
          </button>
          <button
            type="submit"
            data-autofocus
            className={`btn ${options.danger ? 'btn-danger-solid' : 'btn-primary'}`}
          >
            {options.confirmText || '确定'}
          </button>
        </>
      }
    >
      {options.message && <div className="text-ink-80 leading-relaxed">{options.message}</div>}
      {req.kind === 'prompt' && (
        <Field label={req.options.label}>
          <input
            type={req.options.type || 'text'}
            min={req.options.type === 'number' ? 0 : undefined}
            value={value}
            onChange={(e) => setValue(e.target.value)}
            placeholder={req.options.placeholder}
            className="field w-full"
          />
        </Field>
      )}
    </Modal>
  );
};
