import React from 'react';

interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  disabled?: boolean;
}

export const Switch: React.FC<SwitchProps> = ({ checked, onChange, label, disabled }) => (
  <input
    type="checkbox"
    role="switch"
    aria-label={label}
    title={label}
    checked={checked}
    disabled={disabled}
    onChange={(e) => onChange(e.target.checked)}
    className="switch"
  />
);
