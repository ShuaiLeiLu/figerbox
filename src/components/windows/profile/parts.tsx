import React from 'react';
import { SettingRow, Switch } from '../../ui';

export const SectionHeading: React.FC<{ title: string }> = ({ title }) => (
  <h3 className="mb-4 text-body font-semibold text-ink">{title}</h3>
);

export const ToggleRow: React.FC<{
  label: string;
  desc?: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}> = ({ label, desc, checked, onChange }) => (
  <SettingRow label={label} desc={desc}>
    <Switch checked={checked} onChange={onChange} label={label} />
  </SettingRow>
);
