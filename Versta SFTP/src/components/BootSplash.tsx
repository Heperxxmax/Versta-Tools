import { useLayoutEffect, useState, type CSSProperties } from 'react';
import { LogoMark } from './Logo';
import { useToast } from './ToastProvider';

const WORDMARK = 'VerstaSFTP';
const setupCue = new URL('../assets/setup-cue.ogg', import.meta.url).href;
const WORDMARK_FADE_AT_MS = 900;
const WORDMARK_FADE_MS = 280;

export function playSetupCue(rate = 1) {
  const audio = new Audio(setupCue);
  audio.playbackRate = rate;
  void audio.play().catch(() => {});
}

export function BootSplash({ mode, onSetupReady }: {
  mode: 'loading' | 'normal' | 'setup';
  onSetupReady: () => void;
}) {
  const toast = useToast();
  const [leaving, setLeaving] = useState(false);
  const [gone, setGone] = useState(false);

  useLayoutEffect(() => {
    if (mode === 'loading') return;
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (mode === 'normal') {
      const fade = window.setTimeout(() => setLeaving(true), reduced ? 50 : 400);
      const remove = window.setTimeout(() => setGone(true), reduced ? 150 : 660);
      return () => {
        window.clearTimeout(fade);
        window.clearTimeout(remove);
      };
    }

    let active = true;
    const sound = window.setTimeout(() => playSetupCue(), 0);
    const shrink = window.setTimeout(() => {
      void window.sftpApi.resizeSetupWindow(false, reduced).catch(toast.error).finally(() => {
        if (active) onSetupReady();
      });
    }, reduced ? 160 : WORDMARK_FADE_AT_MS + WORDMARK_FADE_MS + 20);

    return () => {
      window.clearTimeout(sound);
      window.clearTimeout(shrink);
      active = false;
    };
  }, [mode, onSetupReady, toast]);

  if (gone) return null;
  const setup = mode === 'setup';
  return (
    <div className={`boot-splash${setup ? ' boot-setup' : ''}${leaving ? ' is-leaving' : ''}`} role="status" aria-label="Loading VerstaSFTP">
      {mode !== 'loading' && <div
        className="boot-lockup"
        aria-hidden="true"
        style={setup ? {
          '--boot-fade-delay': `${WORDMARK_FADE_AT_MS}ms`,
          '--boot-fade-duration': `${WORDMARK_FADE_MS}ms`,
        } as CSSProperties : undefined}
      >
        <LogoMark className="boot-mark" size={62} />
        <span className="boot-wordmark">{setup ? [...WORDMARK].map((letter, index) => (
          <span key={index} style={{ '--letter-index': index } as CSSProperties}>{letter}</span>
        )) : WORDMARK}</span>
      </div>}
    </div>
  );
}
