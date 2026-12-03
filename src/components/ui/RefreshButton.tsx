import React from 'react';
import { RefreshCw } from 'lucide-react';

export const RefreshButton: React.FC<{ loading?: boolean; onClick: () => void }> = ({ loading, onClick }) => (
  <button type="button" onClick={onClick} title="刷新" aria-label="刷新" className="btn-icon">
    <RefreshCw className={`w-4 h-4 ${loading ? 'animate-spin' : ''}`} />
  </button>
);
