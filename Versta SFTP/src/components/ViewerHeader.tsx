import type { ReactNode } from 'react';
import { X } from 'lucide-react';

interface Props {
  name: string;
  path: string;
  icon: ReactNode;
  actions?: ReactNode;
  onClose: () => void;
}

export function ViewerHeader({ name, path, icon, actions, onClose }: Props) {
  return (
    <header className="viewer-titlebar">
      <div className="viewer-heading" title={path}>
        <span className="viewer-file-icon" aria-hidden="true">{icon}</span>
        <div className="viewer-heading-copy">
          <h2 className="viewer-filename">{name}</h2>
          <span className="viewer-path">{path}</span>
        </div>
      </div>
      <div className="viewer-actions">
        {actions}
        <button type="button" className="icon-btn viewer-close" onClick={onClose} title="Close preview" aria-label="Close preview">
          <X size={16} aria-hidden="true" />
        </button>
      </div>
    </header>
  );
}
