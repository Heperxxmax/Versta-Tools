import { useEffect, useState } from 'react';
import { FileImage, FileVideo2, LoaderCircle } from 'lucide-react';
import type { FileEntry, MediaPreviewUrl } from '../../shared/types';
import { isVideoName } from '../../shared/fileKind';
import { formatSize } from '../utils/format';
import { friendlyError, useToast } from './ToastProvider';
import { ViewerHeader } from './ViewerHeader';

interface Props {
  side: 'local' | 'remote';
  entry: FileEntry;
  sessionId: string | null;
  onClose: () => void;
}

export function MediaFileViewer({ side, entry, sessionId, onClose }: Props) {
  const toast = useToast();
  const [preview, setPreview] = useState<MediaPreviewUrl | null>(null);
  const [error, setError] = useState('');
  const [decodeError, setDecodeError] = useState(false);
  const isVideo = isVideoName(entry.name);

  useEffect(() => {
    let cancelled = false;
    let previewUrl: string | undefined;
    setPreview(null);
    setError('');
    setDecodeError(false);

    const create = side === 'local'
      ? window.sftpApi.local.createMediaPreview(entry.path)
      : sessionId
        ? window.sftpApi.sftp.createMediaPreview(sessionId, entry.path)
        : Promise.reject(new Error('No active connection to the server.'));

    create.then((result) => {
      previewUrl = result.url;
      if (cancelled) {
        void window.sftpApi.mediaPreview.release(result.url);
        return;
      }
      setPreview(result);
    }).catch((reason) => {
      if (!cancelled) {
        setError(friendlyError(reason));
        toast.error(reason);
      }
    });

    return () => {
      cancelled = true;
      if (previewUrl) void window.sftpApi.mediaPreview.release(previewUrl);
    };
  }, [side, entry.path, sessionId]);

  const Icon = isVideo ? FileVideo2 : FileImage;

  return (
    <div className="modal-overlay" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div className="modal viewer-modal media-viewer-modal" role="dialog" aria-modal="true" aria-label={`Preview: ${entry.name}`}>
        <ViewerHeader name={entry.name} path={entry.path} icon={<Icon size={19} />} onClose={onClose} />
        <div className="viewer-body media-viewer-body">
          <div className={`media-stage${isVideo ? ' is-video' : ''}`}>
            {error && <div className="viewer-error" role="alert">{error}</div>}
            {!error && !preview && <div className="viewer-status"><LoaderCircle size={18} className="connection-check-spinner" />Loading the preview…</div>}
            {!error && preview && !decodeError && (isVideo
              ? <video className="media-preview-video" src={preview.url} controls preload="metadata" onError={() => setDecodeError(true)} />
              : <img className="media-preview-image" src={preview.url} alt={entry.name} onError={() => setDecodeError(true)} />)}
            {!error && decodeError && <div className="viewer-status">The built-in viewer could not open this format or video codec. Try converting video to MP4 (H.264) and images to PNG or JPEG.</div>}
          </div>
        </div>
        <footer className="viewer-statusbar">
          <span>{isVideo ? 'Video' : 'Image'}</span>
          {preview && <span className="viewer-details">{formatSize(preview.size, false)}</span>}
        </footer>
      </div>
    </div>
  );
}
