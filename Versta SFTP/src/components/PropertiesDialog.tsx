import type { KeyboardEvent } from 'react';

interface Props {
  title: string;
  rows: { label: string; value: string }[];
  onClose: () => void;
}

/** In-app file properties window; values can be selected and copied. */
export function PropertiesDialog({ title, rows, onClose }: Props) {
  const handleKeyDown = (event: KeyboardEvent) => {
    // Keep shortcuts away from the file pane behind the dialog (Delete, Escape).
    event.stopPropagation();
    if (event.key === 'Escape') onClose();
    else if (event.key === 'Tab') event.preventDefault();
  };

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal properties-dialog" role="dialog" aria-modal="true" aria-labelledby="properties-title" onKeyDown={handleKeyDown}>
        <h3 id="properties-title">{title}</h3>
        <dl>
          {rows.map((row) => (
            <div key={row.label}>
              <dt>{row.label}</dt>
              <dd>{row.value}</dd>
            </div>
          ))}
        </dl>
        <div className="modal-actions">
          <button className="btn secondary" autoFocus onClick={onClose}>Close</button>
        </div>
      </div>
    </div>
  );
}
