import React from 'react';

interface CardProps {
  title: React.ReactNode;
  description?: React.ReactNode;
  /** 标题右侧的操作。 */
  action?: React.ReactNode;
  className?: string;
  children: React.ReactNode;
}

/** 带标题的一块内容。 */
export const Card: React.FC<CardProps> = ({ title, description, action, className = '', children }) => (
  <section className={`hig-card p-5 ${className}`}>
    <div className="flex items-start justify-between gap-4 flex-wrap mb-3.5">
      <div className="min-w-0">
        <h3 className="text-body font-semibold text-ink">{title}</h3>
        {description && <p className="mt-0.5 text-fine text-ink-60">{description}</p>}
      </div>
      {action && <div className="flex items-center gap-2 flex-wrap">{action}</div>}
    </div>
    {children}
  </section>
);
