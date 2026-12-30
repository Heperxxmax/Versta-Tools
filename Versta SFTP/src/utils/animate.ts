import { flushSync } from 'react-dom';

export function animateTabSwitch(update: () => void): ViewTransition | undefined {
  if (!document.startViewTransition || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  return document.startViewTransition(() => flushSync(update));
}

export function animateTabClose(tab: HTMLElement, collapse: boolean): Animation | undefined {
  if (!tab.animate || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;

  const duration = 180;
  const easing = 'cubic-bezier(.22, 1, .36, 1)';
  if (!collapse) {
    return tab.animate([{ opacity: 1 }, { opacity: 0 }], { duration, easing, fill: 'forwards' });
  }

  const width = `${tab.getBoundingClientRect().width}px`;
  const style = getComputedStyle(tab);
  const gap = tab.parentElement ? getComputedStyle(tab.parentElement).columnGap : '0px';
  return tab.animate([
    {
      width, minWidth: width, maxWidth: width, opacity: 1,
      paddingInline: style.paddingInline, borderInlineWidth: style.borderInlineWidth, marginInlineEnd: '0px',
    },
    {
      width: '0px', minWidth: '0px', maxWidth: '0px', opacity: 0,
      paddingInline: '0px', borderInlineWidth: '0px', marginInlineEnd: `calc(0px - ${gap})`,
    },
  ], { duration, easing, fill: 'forwards' });
}
