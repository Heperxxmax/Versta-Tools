import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Check, CircleX, X } from 'lucide-react';

type ToastKind = 'success' | 'error';
interface Toast { id: number; kind: ToastKind; message: string; count: number; leaving: boolean }
interface ToastApi { success: (message: string) => void; error: (error: unknown) => void }

const ToastContext = createContext<ToastApi | null>(null);

export function friendlyError(error: unknown): string {
  let message = error instanceof Error ? error.message : String(error ?? '');
  message = message
    .replace(/^Error invoking remote method '[^']+':\s*/i, '')
    .replace(/^Error:\s*/i, '')
    .split('\n')[0]
    .trim();
  // The app's own messages are already readable, and wording like "archive" or
  // "timeout" must not send them into the rules for raw system errors below.
  if (/^(could not|no access|the |this |you are already connected|windows denied|connect to|first connect|zip|ssh |~\/\.ssh|symbolic|encrypted zip|compression method|unsafe|preview|only regular|enter your|for this connection|for key sign-in|there is too much|encryption is)/i.test(message)) return message;
  if (/\b(EPERM|EACCES)\b|permission denied|operation not permitted/i.test(message)) return 'No access to this file or folder. Check the permissions and try again.';
  if (/\bENOENT\b|no such file or directory/i.test(message)) return 'This file or folder no longer exists. Refresh the list and try again.';
  if (/\bENOTDIR\b|not a directory/i.test(message)) return 'This path is not a folder. Check it and try again.';
  if (/\bEISDIR\b|is a directory/i.test(message)) return 'This is a folder. Choose a file or double-click to open the folder.';
  if (/\bECONNREFUSED\b/i.test(message)) return 'The server refused the connection. Check the address and port.';
  if (/\bETIMEDOUT\b|timed out|timeout/i.test(message)) return 'The server did not respond in time. Check your network connection.';
  if (/\bENOTFOUND\b|\bEAI_AGAIN\b|getaddrinfo/i.test(message)) return 'Could not find the server. Check its address.';
  if (/\bECONNRESET\b|connection.*closed|socket.*closed/i.test(message)) return 'The connection to the server was lost. Connect again.';
  if (/authentication failed|configured authentication methods failed|all authentication/i.test(message)) return 'The server rejected the sign-in details. Check the username, password or SSH key.';
  if (/not connected|no active connection/i.test(message)) return 'First connect to a server.';
  if (/file exists|already exists|\bEEXIST\b/i.test(message)) return 'A file or folder with this name already exists.';
  if (/archive|zip|unsupported format/i.test(message)) return 'Could not read the archive. The format may be unsupported or the archive damaged.';
  return 'Something went wrong. Please try again.';
}

function ToastNotice({ toast, onDismiss, onRemove }: {
  toast: Toast;
  onDismiss: (id: number, expectedCount?: number) => void;
  onRemove: (id: number, expectedCount: number) => void;
}) {
  const { id, kind, message, count, leaving } = toast;
  const duration = kind === 'error' ? 6500 : 3800;
  useEffect(() => {
    const exitFallback = window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 240;
    const timer = leaving
      ? setTimeout(() => onRemove(id, count), exitFallback)
      : setTimeout(() => onDismiss(id, count), duration);
    return () => clearTimeout(timer);
  }, [id, duration, count, leaving, onDismiss, onRemove]);

  const Icon = kind === 'error' ? CircleX : Check;
  return (
    <div
      className={`toast-slot${leaving ? ' is-leaving' : ''}`}
      onTransitionEnd={(event) => {
        if (leaving && event.target === event.currentTarget && event.propertyName === 'grid-template-rows') onRemove(id, count);
      }}
    >
      <div className="toast-slot-content">
        <div className={`toast-notice toast-${kind}`} role={kind === 'error' ? 'alert' : 'status'}>
          <div className="toast-card">
            <span className="toast-icon" aria-hidden="true"><Icon size={15} strokeWidth={1.75} /></span>
            <span className="toast-message">{message}</span>
            <button className="toast-dismiss" type="button" disabled={leaving} onClick={() => onDismiss(id)} aria-label="Dismiss notification"><X size={14} /></button>
          </div>
          {count > 1 && <span className="toast-count" key={count}>×{count}</span>}
        </div>
      </div>
    </div>
  );
}

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const nextId = useRef(0);

  const dismiss = useCallback((id: number, expectedCount?: number) => {
    setToasts((current) => current.map((toast) => {
      if (toast.id !== id || toast.leaving || (expectedCount !== undefined && toast.count !== expectedCount)) return toast;
      return { ...toast, leaving: true };
    }));
  }, []);

  const remove = useCallback((id: number, expectedCount: number) => {
    setToasts((current) => current.filter((toast) => toast.id !== id || !toast.leaving || toast.count !== expectedCount));
  }, []);

  const push = useCallback((kind: ToastKind, message: string) => {
    const id = ++nextId.current;
    setToasts((current) => {
      const existing = current.find((toast) => toast.kind === kind && toast.message === message);
      if (existing) {
        return current.map((toast) => toast === existing ? { ...toast, count: toast.count + 1, leaving: false } : toast);
      }
      return [...current.slice(-3), { id, kind, message, count: 1, leaving: false }];
    });
  }, []);

  const success = useCallback((message: string) => push('success', message), [push]);
  const reportError = useCallback((error: unknown) => push('error', friendlyError(error)), [push]);
  const api = useMemo(() => ({ success, error: reportError }), [success, reportError]);

  return <ToastContext.Provider value={api}>
    {children}
    <div className="toast-stack">
      {toasts.map((toast) => <ToastNotice key={toast.id} toast={toast} onDismiss={dismiss} onRemove={remove} />)}
    </div>
  </ToastContext.Provider>;
}

export function useToast() {
  const value = useContext(ToastContext);
  if (!value) throw new Error('useToast must be used inside ToastProvider');
  return value;
}
