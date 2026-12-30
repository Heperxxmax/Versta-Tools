import { lazy, Suspense } from 'react';
import { createPortal } from 'react-dom';
import type { FileEntry } from '../../shared/types';
import { isArchiveName } from '../../shared/archive';
import { isImageName, isVideoName } from '../../shared/fileKind';

interface Props {
  side: 'local' | 'remote';
  entry: FileEntry;
  sessionId: string | null;
  onClose: () => void;
  onExtracted?: (path: string) => void;
}

const ArchiveViewer = lazy(() => import('./ArchiveViewer').then((module) => ({ default: module.ArchiveViewer })));
const TextFileViewer = lazy(() => import('./TextFileViewer').then((module) => ({ default: module.TextFileViewer })));
const MediaFileViewer = lazy(() => import('./MediaFileViewer').then((module) => ({ default: module.MediaFileViewer })));

export function FileViewer(props: Props) {
  return createPortal(
    <Suspense fallback={
      <div className="modal-overlay">
        <div className="modal viewer-modal" role="dialog" aria-modal="true" aria-label="Loading preview">
          <div className="viewer-status">Opening the preview…</div>
        </div>
      </div>
    }>
      {isArchiveName(props.entry.name)
        ? <ArchiveViewer {...props} />
        : isImageName(props.entry.name) || isVideoName(props.entry.name)
          ? <MediaFileViewer {...props} />
          : <TextFileViewer {...props} />}
    </Suspense>,
    document.body,
  );
}
