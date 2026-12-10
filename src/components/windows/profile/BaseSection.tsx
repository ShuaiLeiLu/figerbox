import React, { useState } from 'react';
import { Eye, EyeOff, Plus, Trash2 } from 'lucide-react';
import { api } from '../../../api';
import type { BrowserProfile, Group } from '../../../types';
import { Field } from '../../ui';
import { matchPlatformPreset } from './constants';
import { PlatformPicker } from './PlatformPicker';
import { SectionHeading } from './parts';

interface BaseSectionProps {
  ordinary: boolean;
  form: Partial<BrowserProfile>;
  setForm: React.Dispatch<React.SetStateAction<Partial<BrowserProfile>>>;
  nameLen: number;
  groups: Group[];
  checkDupByUser: boolean;
  setCheckDupByUser: React.Dispatch<React.SetStateAction<boolean>>;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
  urlDraft: string;
  setUrlDraft: React.Dispatch<React.SetStateAction<string>>;
  handleAddDraftUrls: () => void;
  extraUrls: string[];
  setExtraUrls: React.Dispatch<React.SetStateAction<string[]>>;
}

export const BaseSection: React.FC<BaseSectionProps> = ({ ordinary, form, setForm, nameLen, groups, checkDupByUser, setCheckDupByUser, onNotify, urlDraft, setUrlDraft, handleAddDraftUrls, extraUrls, setExtraUrls }) => {
  const [showPassword, setShowPassword] = useState(false);

  return (
  <>
    <SectionHeading title="基础设置" />
    <div className="space-y-4">
      <div className="grid grid-cols-2 gap-4">
        <Field label="窗口名称">
          <div className="relative min-w-0">
            <input
              maxLength={100}
              value={form.name || ''}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
              placeholder="自定义浏览器窗口名称"
              className="field w-full !pl-3 !pr-14"
            />
            <span className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-micro text-ink-48 tnum">
              {nameLen}/100
            </span>
          </div>
        </Field>
        <Field label="标签">
          <input
            value={form.tags || ''}
            onChange={(e) => setForm({ ...form, tags: e.target.value })}
            placeholder="请输入标签（多个用逗号分隔）"
            className="field w-full"
          />
        </Field>
      </div>

      <div className="grid grid-cols-2 gap-4">
        <Field label="选择分组">
          <select
            value={form.groupId || ''}
            onChange={(e) => setForm({ ...form, groupId: e.target.value })}
            className="field w-full"
          >
            <option value="">选择分组（默认未分组）</option>
            {groups.map((g) => (
              <option key={g.id} value={g.id}>
                {g.groupName}
              </option>
            ))}
          </select>
        </Field>
        <Field label="平台">
          <PlatformPicker
            value={form.platform || ''}
            onChange={(val, preset) => {
              const prevPreset = matchPlatformPreset(form.platform || '');
              setForm((prev) => ({ ...prev, platform: val }));
              if (preset?.url) {
                setExtraUrls((prev) => {
                  if (prev.length === 0) return [preset.url];
                  if (prevPreset && prev.length === 1 && prev[0] === prevPreset.url) {
                    return [preset.url];
                  }
                  return prev;
                });
              }
            }}
          />
        </Field>
      </div>

      {!ordinary && <>
      <div className="grid grid-cols-2 gap-4">
        <Field label="用户名">
          <input
            value={form.username || ''}
            onChange={(e) => setForm({ ...form, username: e.target.value })}
            placeholder="设置平台登录用户名"
            className="field w-full"
          />
        </Field>
        <Field label="密码">
          <div className="relative min-w-0">
            <input
              type={showPassword ? 'text' : 'password'}
              value={form.password || ''}
              onChange={(e) => setForm({ ...form, password: e.target.value })}
              placeholder="设置平台登录密码"
              className="field w-full !pr-9"
            />
            <button
              type="button"
              onClick={() => setShowPassword((v) => !v)}
              title={showPassword ? '隐藏密码' : '显示密码'}
              aria-label={showPassword ? '隐藏密码' : '显示密码'}
              className="absolute right-2 top-1/2 -translate-y-1/2 text-ink-48 hover:text-ink transition-colors p-0.5"
            >
              {showPassword ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
            </button>
          </div>
        </Field>
      </div>

      <div className="grid grid-cols-2 gap-4 items-center">
        <div className="flex items-center gap-3 text-caption text-ink-80 min-w-0">
          <span className="font-semibold text-ink shrink-0">校验重复项</span>
          <label className="inline-flex items-center gap-1.5 cursor-pointer select-none whitespace-nowrap">
            <input
              type="checkbox"
              checked={checkDupByUser}
              onChange={(e) => setCheckDupByUser(e.target.checked)}
            />
            <span>根据用户名校验</span>
          </label>
        </div>

        <div className="flex items-center gap-3 text-caption text-ink min-w-0">
          <span className="font-semibold text-ink shrink-0">多开设置</span>
          <label className="inline-flex items-center gap-1.5 cursor-pointer whitespace-nowrap">
            <input
              type="radio"
              name="multiOpen"
              checked={form.allowMultiOpen !== false}
              onChange={() => setForm({ ...form, allowMultiOpen: true })}
            />
            <span>允许</span>
          </label>
          <label className="inline-flex items-center gap-1.5 cursor-pointer whitespace-nowrap">
            <input
              type="radio"
              name="multiOpen"
              checked={form.allowMultiOpen === false}
              onChange={() => setForm({ ...form, allowMultiOpen: false })}
            />
            <span>不允许</span>
          </label>
        </div>
      </div>

      <Field label="2FA秘钥">
        <div className="flex items-center gap-2 min-w-0">
          <input
            value={form.faSecretKey || ''}
            onChange={(e) => setForm({ ...form, faSecretKey: e.target.value })}
            placeholder="请输入 Base32 秘钥或 otpauth:// 链接"
            className="field flex-1 min-w-0 font-mono"
          />
          {form.faSecretKey?.trim() && (
            <button
              type="button"
              onClick={async () => {
                try {
                  const r = await api.generateTotp(form.faSecretKey!.trim());
                  navigator.clipboard?.writeText(r.code);
                  onNotify(`2FA 验证码：${r.code}（剩余 ${r.remainingSeconds}s，已复制）`, 'success');
                } catch (err: unknown) {
                  onNotify(String((err as Error).message || err), 'error');
                }
              }}
              className="btn btn-pearl shrink-0 whitespace-nowrap"
            >
              获取验证码
            </button>
          )}
        </div>
      </Field>
      </>}

      <Field label="备注">
        <input
          value={form.remark || ''}
          onChange={(e) => setForm({ ...form, remark: e.target.value })}
          placeholder="请填写浏览器窗口备注"
          className="field w-full"
        />
      </Field>

      <Field label="打开指定网址">
        <div className="flex items-center gap-2 min-w-0">
          <textarea
            rows={3}
            value={urlDraft}
            onChange={(e) => setUrlDraft(e.target.value)}
            placeholder={ordinary
              ? '每行填写一个 HTTP、HTTPS 网址或 about:blank。'
              : '1.网址前请加http://或https://或chrome-extension://;\n2.输入框中支持输入多行网址，每行填写一条网址;\n3.网址输入后，请点击右侧的"+"按钮。'}
            className="field flex-1 min-w-0 resize-none"
          />
          <button
            type="button"
            onClick={handleAddDraftUrls}
            title="添加到打开网址列表"
            className="btn-icon shrink-0"
          >
            <Plus className="w-4 h-4" />
          </button>
        </div>
        {extraUrls.length > 0 && (
          <div className="mt-2 space-y-1">
            {extraUrls.map((u, idx) => (
              <div
                key={`${u}-${idx}`}
                className="tag"
              >
                <span className="truncate tnum">{u}</span>
                <button
                  type="button"
                  onClick={() => setExtraUrls((prev) => prev.filter((_, i) => i !== idx))}
                  className="text-ink-60 hover:text-danger"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            ))}
          </div>
        )}
      </Field>
    </div>
  </>
  );
};
