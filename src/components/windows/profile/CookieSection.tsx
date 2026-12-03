import React from 'react';
import { ClipboardPaste } from 'lucide-react';
import { api } from '../../../api';
import type { BrowserProfile } from '../../../types';

interface CookieSectionProps {
  setForm: React.Dispatch<React.SetStateAction<Partial<BrowserProfile>>>;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
  editing: BrowserProfile | null;
  form: Partial<BrowserProfile>;
}

export const CookieSection: React.FC<CookieSectionProps> = ({ setForm, onNotify, editing, form }) => (
  <>
    <div className="flex items-center justify-between mb-3.5">
      <div className="flex items-center gap-2">
        <h3 className="text-body font-semibold text-ink">Cookie</h3>
        <span className="text-fine text-ink-60">仅存本机，不上传服务端</span>
      </div>
      <div className="flex items-center gap-2">
        <button
          type="button"
          onClick={async () => {
            try {
              const txt = await navigator.clipboard.readText();
              setForm((prev) => ({ ...prev, cookie: txt }));
            } catch {
              onNotify('请使用 Ctrl+V 手动粘贴 Cookie', 'info');
            }
          }}
          className="link"
        >
          <ClipboardPaste className="w-3.5 h-3.5" />
          <span>粘贴</span>
        </button>
        {editing?.id && (
          <>
            <button
              type="button"
              onClick={async () => {
                try {
                  await api.backupBrowserCookie(editing.id, form.cookie || '');
                  onNotify('Cookie 已备份至本机', 'success');
                } catch (err: unknown) {
                  onNotify(String((err as Error).message || err), 'error');
                }
              }}
              className="link"
            >
              本地备份
            </button>
            <button
              type="button"
              onClick={async () => {
                try {
                  const res = await api.restoreBrowserCookie(editing.id);
                  setForm((prev) => ({ ...prev, cookie: res.cookiesJson || '' }));
                  onNotify(`已从本机还原（备份时间：${res.createdTime}）`, 'success');
                } catch (err: unknown) {
                  onNotify(String((err as Error).message || err), 'error');
                }
              }}
              className="link"
            >
              本地还原
            </button>
          </>
        )}
        {form.cookie && (
          <button
            type="button"
            onClick={() => setForm((prev) => ({ ...prev, cookie: '' }))}
            className="text-fine text-ink-60 hover:text-danger"
          >
            清空
          </button>
        )}
      </div>
    </div>
    <textarea
      rows={3}
      value={form.cookie || ''}
      onChange={(e) => setForm({ ...form, cookie: e.target.value })}
      placeholder='选填，支持数组包含 JSON 格式的 Cookie，例如 [{"name":"sid","value":"...","domain":".example.com"}]'
      className="field w-full font-mono resize-none"
    />
  </>
);
