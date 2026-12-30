import { useEffect, useRef, useState } from 'react';
import type { TransferProgress } from '../../shared/types';
import { formatSize, formatSpeed } from '../utils/format';
import { IconChevronDown, IconDown, IconQueueList, IconUp } from './icons';
import { friendlyError, useToast } from './ToastProvider';

interface Props {
  /** Overall count across the current drag-drop operation. */
  batch: { done: number; total: number };
  firstTransferId?: string;
  onProgress: (progress: TransferProgress) => void;
}

interface Sample {
  bytes: number;
  time: number;
  speed: number;
}

export function TransferBar({ batch, firstTransferId, onProgress }: Props) {
  const toast = useToast();
  const [transfers, setTransfers] = useState<TransferProgress[]>([]);
  const samples = useRef<Map<string, Sample>>(new Map());
  const [collapsed, setCollapsed] = useState(false);

  useEffect(() => {
    const pending = new Map<string, TransferProgress>();
    const dismissTimers = new Map<string, ReturnType<typeof setTimeout>>();
    let flushTimer: ReturnType<typeof setTimeout> | null = null;
    const flush = () => {
      flushTimer = null;
      if (pending.size === 0) return;
      const updates = new Map(pending);
      pending.clear();
      setTransfers((current) => {
        const next = [...current];
        for (const progress of updates.values()) {
          const index = next.findIndex((item) => item.id === progress.id);
          if (index >= 0) next[index] = progress;
          else next.push(progress);
        }
        return next;
      });
    };
    const unsubscribe = window.sftpApi.onTransferProgress((progress) => {
      onProgress(progress);
      pending.set(progress.id, progress);
      if (progress.done) {
        if (flushTimer) clearTimeout(flushTimer);
        flush();
        if (progress.error) toast.error(progress.error);
        else toast.success(progress.direction === 'upload' ? 'File uploaded.' : 'File downloaded.');
        const existing = dismissTimers.get(progress.id);
        if (existing) clearTimeout(existing);
        dismissTimers.set(progress.id, setTimeout(() => {
          setTransfers((current) => current.filter((item) => item.id !== progress.id));
          dismissTimers.delete(progress.id);
        }, 4000));
      } else if (!flushTimer) {
        flushTimer = setTimeout(flush, 100);
      }
    });
    return () => {
      unsubscribe();
      if (flushTimer) clearTimeout(flushTimer);
      for (const timer of dismissTimers.values()) clearTimeout(timer);
    };
  }, [toast, onProgress]);

  const speedFor = (t: TransferProgress): number => {
    if (t.done || t.error) {
      samples.current.delete(t.id);
      return 0;
    }
    const now = performance.now();
    const prev = samples.current.get(t.id);
    if (!prev) {
      samples.current.set(t.id, { bytes: t.bytesTransferred, time: now, speed: 0 });
      return 0;
    }
    const dt = now - prev.time;
    const speed = dt > 150 ? ((t.bytesTransferred - prev.bytes) / dt) * 1000 : prev.speed;
    samples.current.set(t.id, { bytes: t.bytesTransferred, time: dt > 150 ? now : prev.time, speed });
    return Math.max(0, speed);
  };

  const rows = transfers.map((t) => ({ t, speed: speedFor(t) }));
  const activeCount = rows.filter((r) => !r.t.done && !r.t.error).length;
  const totalSpeed = rows.reduce((sum, r) => sum + r.speed, 0);
  const hasCompleted = rows.some((r) => r.t.done || r.t.error);

  // An empty queue collapses to just its header instead of holding open a tall
  // empty panel; it re-opens by itself as soon as a transfer shows up.
  const isEmpty = rows.length === 0;
  const expanded = !isEmpty && !collapsed;

  // Show the overall "done / remaining" summary only for multi-item operations;
  // a single transfer already spells everything out in its own row.
  const batchRemaining = Math.max(0, batch.total - batch.done);
  const showBatch = batch.total > 1;

  return (
    <div className={`transfer-queue${expanded ? '' : ' collapsed'}${expanded && firstTransferId ? ' first-transfer-open' : ''}`}>
      <div
        className={`queue-header${isEmpty ? '' : ' clickable'}`}
        onClick={() => !isEmpty && setCollapsed((c) => !c)}
      >
        <IconQueueList size={16} />
        <span className="queue-title">Transfer queue</span>
        {activeCount > 0 && <span className="queue-active-badge">{activeCount}</span>}
        {showBatch && (
          <span className="queue-batch">
            Transferred <strong>{batch.done}</strong> of <strong>{batch.total}</strong> · remaining{' '}
            <strong>{batchRemaining}</strong>
          </span>
        )}
        {isEmpty && !showBatch && <span className="queue-idle">No active transfers</span>}
        <div className="queue-header-spacer" />
        {totalSpeed > 0 && (
          <span className="queue-total">
            <strong>{formatSpeed(totalSpeed)}</strong>
          </span>
        )}
        {hasCompleted && (
          <span
            className="queue-clear"
            onClick={(e) => {
              e.stopPropagation();
              setTransfers((current) => current.filter((item) => !item.done && !item.error));
            }}
          >
            Clear finished
          </span>
        )}
        {!isEmpty && (
          <span className={`queue-chevron${expanded ? ' up' : ''}`}>
            <IconChevronDown size={12} />
          </span>
        )}
      </div>
      {expanded && (
      <div className="queue-list">
        {rows.map(({ t, speed }) => {
          const isUpload = t.direction === 'upload';
          const pct = t.totalBytes > 0 ? Math.min(100, Math.round((t.bytesTransferred / t.totalBytes) * 100)) : t.done ? 100 : 0;
          const tone = t.error ? undefined : t.done ? 'done' : isUpload ? 'up' : 'down';
          const active = !t.done && !t.error;
          return (
            <div key={t.id} className={`transfer-row${isUpload ? ' transfer-upload' : ''}${t.id === firstTransferId ? ' first-transfer-row' : ''}`}>
              <div className={`transfer-dir-icon ${isUpload ? 'up' : 'down'}`} aria-hidden="true">
                {isUpload ? <IconUp size={19} /> : <IconDown size={15} />}
              </div>
              <div className="transfer-info">
                {isUpload && <div className="transfer-direction">Upload to server</div>}
                <div className="transfer-name-row">
                  <span className="transfer-filename" title={t.fileName}>
                    {t.fileName}
                  </span>
                  <span className="transfer-sizelabel">
                    {formatSize(t.bytesTransferred, false)} / {formatSize(t.totalBytes, false)}
                  </span>
                  {t.totalFiles != null && t.totalFiles > 1 && (
                    <span className="transfer-filecount">
                      {t.filesTransferred ?? 0} / {t.totalFiles} files
                    </span>
                  )}
                </div>
                {t.error ? (
                  <div className="transfer-error-label">{friendlyError(t.error)}</div>
                ) : (
                  <div className="transfer-progress-track">
                    <div className={`transfer-progress-fill ${tone}`} style={{ width: `${pct}%` }}>
                      {active && <div className="transfer-progress-shimmer" />}
                    </div>
                  </div>
                )}
              </div>
              <div className="transfer-side">
                {t.error ? (
                  <span className="transfer-error-label">Error</span>
                ) : t.done ? (
                  <span className="transfer-done">✓ Done</span>
                ) : (
                  <>
                    <div className="transfer-pct">{pct}%</div>
                    <div className="transfer-speed">{formatSpeed(speed)}</div>
                  </>
                )}
              </div>
            </div>
          );
        })}
      </div>
      )}
    </div>
  );
}
