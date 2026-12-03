import React, { useId } from 'react';

interface FieldProps {
  label: React.ReactNode;
  required?: boolean;
  hint?: React.ReactNode;
  className?: string;
  children: React.ReactNode;
}

const isControl = (node: React.ReactNode): node is React.ReactElement<{ id?: string }> =>
  React.isValidElement(node) && ['input', 'select', 'textarea'].includes(String(node.type));

/** 表单的一行：标签 + 控件。只有一个控件时，点标签就能聚焦到它。 */
export const Field: React.FC<FieldProps> = ({ label, required, hint, className, children }) => {
  const id = useId();
  const control = isControl(children) ? React.cloneElement(children, { id: children.props.id || id }) : children;
  return (
    <div className={`min-w-0 ${className || ''}`}>
      <label htmlFor={isControl(children) ? children.props.id || id : undefined} className="form-label">
        {label}
        {required && <span className="text-danger"> *</span>}
      </label>
      {control}
      {hint && <p className="mt-1.5 text-fine text-ink-60">{hint}</p>}
    </div>
  );
};
