import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';

export type ContextMenuTone = 'default' | 'up' | 'down' | 'danger';

export interface ContextMenuItem {
  label: string;
  onClick: () => void;
  icon?: ReactNode;
  shortcut?: string;
  tone?: ContextMenuTone;
  disabled?: boolean;
}

export interface ContextMenuSeparator {
  separator: true;
}

export type ContextMenuEntry = ContextMenuItem | ContextMenuSeparator;

interface Props {
  x: number;
  y: number;
  items: ContextMenuEntry[];
  title?: string;
  titleColor?: string;
  onClose: () => void;
}

export function ContextMenu({ x, y, items, title, titleColor, onClose }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number; visible: boolean }>({
    left: x,
    top: y,
    visible: false,
  });

  useLayoutEffect(() => {
    const handler = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    window.addEventListener('mousedown', handler);
    window.addEventListener('contextmenu', handler);
    return () => {
      window.removeEventListener('mousedown', handler);
      window.removeEventListener('contextmenu', handler);
    };
  }, [onClose]);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const { width, height } = el.getBoundingClientRect();
    const margin = 6;
    let left = x;
    let top = y;
    if (left + width + margin > window.innerWidth) left = Math.max(margin, window.innerWidth - width - margin);
    if (top + height + margin > window.innerHeight) top = Math.max(margin, window.innerHeight - height - margin);
    setPos({ left, top, visible: true });
  }, [x, y, items]);

  return createPortal(
    <div
      className="context-menu"
      style={{ left: pos.left, top: pos.top, visibility: pos.visible ? 'visible' : 'hidden' }}
      ref={ref}
    >
      {title && (
        <div className="context-menu-title">
          <span className="context-menu-title-dot" style={{ background: titleColor ?? 'var(--color-accent)' }} />
          <span>{title}</span>
        </div>
      )}
      {items.map((item, i) =>
        'separator' in item ? (
          <div key={i} className="context-menu-separator" />
        ) : (
          <div
            key={i}
            className={`context-menu-item${item.tone && item.tone !== 'default' ? ` tone-${item.tone}` : ''}${item.tone === 'danger' ? ' danger' : ''}`}
            style={item.disabled ? { opacity: 0.4, pointerEvents: 'none' } : undefined}
            onClick={() => {
              item.onClick();
              onClose();
            }}
          >
            {item.icon && <span className="context-menu-item-icon">{item.icon}</span>}
            <span className="context-menu-item-label">{item.label}</span>
            {item.shortcut && <span className="context-menu-item-shortcut">{item.shortcut}</span>}
          </div>
        ),
      )}
    </div>,
    document.body,
  );
}
