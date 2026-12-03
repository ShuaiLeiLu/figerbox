import React from 'react';

interface PageHeaderProps {
  title: string;
  /** 紧跟标题的分段切换 */
  tabs?: React.ReactNode;
  /** 右侧操作区，主按钮放最后 */
  children?: React.ReactNode;
}

/** 毛玻璃标题栏（设计准则中的 sub-nav-frosted） */
export const PageHeader: React.FC<PageHeaderProps> = ({ title, tabs, children }) => (
  <div className="subnav flex-wrap">
    <div className="flex items-center gap-5 min-w-0">
      <h1 className="subnav-title">{title}</h1>
      {tabs}
    </div>
    <div className="ml-auto flex items-center justify-end gap-2 flex-wrap">{children}</div>
  </div>
);
