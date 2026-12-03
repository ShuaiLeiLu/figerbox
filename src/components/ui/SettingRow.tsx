import React from 'react';

interface SettingRowProps {
  label: React.ReactNode;
  desc?: React.ReactNode;
  children: React.ReactNode;
}

/** 设置项：左边名称和说明，右边控件。放在 setting-group 里会自动加分隔线。 */
export const SettingRow: React.FC<SettingRowProps> = ({ label, desc, children }) => (
  <div className="setting-row">
    <div className="min-w-0">
      <div className="text-caption text-ink">{label}</div>
      {desc && <div className="mt-0.5 text-fine text-ink-60">{desc}</div>}
    </div>
    <div className="shrink-0 flex items-center gap-2">{children}</div>
  </div>
);
