import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { IconChevronDown } from './icons';

export interface SelectOption {
  value: string;
  label: string;
}

interface Props {
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  disabled?: boolean;
  className?: string;
  menuClassName?: string;
  title?: string;
  placeholder?: string;
}

interface MenuPos {
  left: number;
  top: number;
  width: number;
}

/**
 * Custom dropdown replacing the native <select>.
 *
 * Native selects render their popup in the OS layer, which can't be animated
 * and leaves a focus ring behind after a mouse pick. Owning the open state here
 * lets us animate the menu, close it on select / outside click / Escape, and
 * keep focus styling to keyboard users only.
 *
 * The menu is portalled to <body> with fixed positioning so it can't be clipped
 * by scroll/overflow ancestors (e.g. the sidebar), and flips above the trigger
 * when there isn't room below.
 */
export function Select({ value, options, onChange, disabled, className, menuClassName, title, placeholder }: Props) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<MenuPos | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const current = options.find((o) => o.value === value);

  useLayoutEffect(() => {
    if (!open || !rootRef.current || !menuRef.current) return;
    const trigger = rootRef.current.getBoundingClientRect();
    const menuHeight = menuRef.current.offsetHeight;
    const margin = 6;
    const up = trigger.bottom + menuHeight + margin > window.innerHeight;
    setPos({
      left: Math.min(trigger.left, Math.max(margin, window.innerWidth - trigger.width - margin)),
      top: up ? Math.max(margin, trigger.top - menuHeight - 4) : trigger.bottom + 4,
      width: trigger.width,
    });
  }, [open, options.length]);

  useEffect(() => {
    if (!open) return;
    const close = () => setOpen(false);
    const onPointerDown = (e: MouseEvent) => {
      const target = e.target as Node;
      // A click anywhere outside the trigger or the menu dismisses it.
      if (!rootRef.current?.contains(target) && !menuRef.current?.contains(target)) close();
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') close();
    };
    const onScroll = (e: Event) => {
      // The menu is portalled to body. Its own scroll must not be mistaken for
      // a page/layout scroll, otherwise the dropdown disappears on the first
      // wheel movement. Scrolls elsewhere still dismiss the fixed-position menu.
      const target = e.target;
      if (target instanceof Node && menuRef.current?.contains(target)) return;
      close();
    };
    window.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    // Any layout change would leave the fixed-position menu stranded.
    window.addEventListener('resize', close);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('resize', close);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [open]);

  const pick = (next: string) => {
    onChange(next);
    setOpen(false);
  };

  return (
    <div className={`select${open ? ' open' : ''}${className ? ` ${className}` : ''}`} ref={rootRef}>
      <button
        type="button"
        className="select-trigger"
        disabled={disabled}
        title={title}
        onClick={() => {
          setPos(null);
          setOpen((o) => !o);
        }}
      >
        <span className="select-value">{current?.label ?? placeholder ?? ''}</span>
        <span className="select-chevron">
          <IconChevronDown size={10} />
        </span>
      </button>

      {open &&
        createPortal(
          <div
            ref={menuRef}
            className={`select-menu${menuClassName ? ` ${menuClassName}` : ''}`}
            style={
              pos
                ? { left: pos.left, top: pos.top, minWidth: pos.width }
                : // First paint: rendered offscreen so it can be measured before placing.
                  { left: -9999, top: 0, visibility: 'hidden' }
            }
          >
            {options.map((o) => (
              <button
                key={o.value}
                type="button"
                className={`select-option${o.value === value ? ' selected' : ''}`}
                onClick={() => pick(o.value)}
              >
                {o.label}
              </button>
            ))}
          </div>,
          document.body,
        )}
    </div>
  );
}
