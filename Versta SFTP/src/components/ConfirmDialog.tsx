import { useRef, type KeyboardEvent } from 'react';

export interface ConfirmRequest {
  title: string;
  text: string;
  actionLabel: string;
  cancelLabel?: string;
}

interface Props extends ConfirmRequest {
  onDecide: (confirmed: boolean) => void;
}

/** In-app confirmation for destructive actions, used instead of the system dialog. */
export function ConfirmDialog({ title, text, actionLabel, cancelLabel = 'Cancel', onDecide }: Props) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  const actionRef = useRef<HTMLButtonElement>(null);

  const handleKeyDown = (event: KeyboardEvent) => {
    // Keep shortcuts away from the file pane behind the dialog (Delete, Escape).
    event.stopPropagation();
    if (event.key === 'Escape') {
      onDecide(false);
    } else if (event.key === 'Tab') {
      event.preventDefault();
      (document.activeElement === cancelRef.current ? actionRef : cancelRef).current?.focus();
    }
  };

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && onDecide(false)}>
      <div
        className="modal confirm-dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="confirm-title"
        aria-describedby="confirm-text"
        onKeyDown={handleKeyDown}
      >
        <h3 id="confirm-title">{title}</h3>
        <p id="confirm-text">{text}</p>
        <div className="modal-actions">
          <button ref={cancelRef} className="btn secondary" autoFocus onClick={() => onDecide(false)}>{cancelLabel}</button>
          <button ref={actionRef} className="btn danger" onClick={() => onDecide(true)}>{actionLabel}</button>
        </div>
      </div>
    </div>
  );
}
