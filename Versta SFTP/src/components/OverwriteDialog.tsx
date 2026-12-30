import { useState } from 'react';

export type OverwriteDecision = 'overwrite' | 'skip' | 'overwrite-all' | 'skip-all' | 'cancel';

interface Props {
  name: string;
  /** Whether more conflicts remain, enabling the "apply to all" shortcut. */
  multiple: boolean;
  onDecide: (decision: OverwriteDecision) => void;
}

export function OverwriteDialog({ name, multiple, onDecide }: Props) {
  const [applyAll, setApplyAll] = useState(false);

  return (
    <div className="modal-overlay" onMouseDown={(e) => e.target === e.currentTarget && onDecide('cancel')}>
      <div className="modal">
        <h3>This file already exists</h3>
        <p className="overwrite-text">
          “{name}” is already in the destination folder. Overwrite it?
        </p>
        {multiple && (
          <label className="overwrite-all">
            <input type="checkbox" checked={applyAll} onChange={(e) => setApplyAll(e.target.checked)} />
            Apply to all remaining conflicts
          </label>
        )}
        <div className="modal-actions">
          <button className="btn" onClick={() => onDecide(applyAll ? 'overwrite-all' : 'overwrite')}>
            Overwrite
          </button>
          <button className="btn secondary" onClick={() => onDecide(applyAll ? 'skip-all' : 'skip')}>
            Skip
          </button>
          <button className="btn secondary" onClick={() => onDecide('cancel')}>
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}
