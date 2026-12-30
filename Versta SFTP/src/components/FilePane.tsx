import { memo, useCallback, useDeferredValue, useEffect, useLayoutEffect, useMemo, useRef, useState, type DragEvent, type RefObject } from 'react';
import { flushSync } from 'react-dom';
import type { AppSettings, FileEntry } from '../../shared/types';
import { useToast } from './ToastProvider';
import { isImageName, isLikelyCodeOrText, isVideoName } from '../../shared/fileKind';
import { formatDate, formatSize } from '../utils/format';
import { ContextMenu, type ContextMenuEntry } from './ContextMenu';
import { FileViewer } from './FileViewer';
import { NewFileDialog } from './NewFileDialog';
import { PropertiesDialog } from './PropertiesDialog';
import { Select } from './Select';
import { ArrowLeft, ArrowRight, FilePlusCorner, FolderPlus, Monitor, RefreshCw, Server } from 'lucide-react';
import {
  IconChevronDown,
  IconCode,
  IconCopy,
  IconDelete,
  IconDown,
  IconEye,
  IconFile,
  IconFolder,
  IconImage,
  IconInfo,
  IconNewFile,
  IconNewFolder,
  IconOpen,
  IconRefresh,
  IconRename,
  IconSearch,
  IconUp,
  IconVideo,
  IconX,
} from './icons';

export type PaneSide = 'local' | 'remote';

type SortKey = 'name' | 'size' | 'modified';
const FILE_ROW_HEIGHT = 34;
const VIRTUALIZE_AFTER = 100;
const VIRTUAL_OVERSCAN = 14;
const VIRTUAL_RANGE_BUFFER = 8;
const nameCollator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
interface SortState {
  key: SortKey;
  dir: 'asc' | 'desc';
}

export interface DragPayload {
  tabId: string;
  side: PaneSide;
  entries: FileEntry[];
}

interface Props {
  tabId: string;
  side: PaneSide;
  title: string;
  currentPath: string;
  entries: FileEntry[];
  loading: boolean;
  error: string | null;
  disabled?: boolean;
  connecting?: boolean;
  sessionId?: string | null;
  spotlightPath?: string;
  revealEntries?: boolean;
  onUploadFiles?: () => Promise<void>;
  drives?: string[];
  onSelectDrive?: (drive: string) => void;
  onNavigate: (path: string) => void;
  onEnterDir: (entry: FileEntry) => void;
  canGoBack: boolean;
  canGoForward: boolean;
  onGoBack: () => void;
  onGoForward: () => void;
  onRefresh: () => void;
  onNewFolder: (name: string) => void;
  onNewFile: (name: string) => void;
  onDelete: (entry: FileEntry) => void;
  onDeleteMany?: (entries: FileEntry[]) => void;
  onRename: (entry: FileEntry, newName: string) => void;
  onDropFromOther: (payload: DragPayload) => void;
  onPaneMouseEnter?: () => void;
  transferLabel?: string;
  onTransfer?: (entry: FileEntry) => void;
  settings: AppSettings;
}

function SortArrow({ dir }: { dir: 'asc' | 'desc' }) {
  return (
    <span className={`sort-arrow${dir === 'asc' ? ' up' : ''}`} aria-hidden="true">
      <IconChevronDown size={9} />
    </span>
  );
}

function iconFor(entry: FileEntry, side: PaneSide) {
  if (entry.isDirectory) {
    return <IconFolder className={`file-icon ${side === 'local' ? 'folder' : 'remote-folder'}`} />;
  }
  if (isImageName(entry.name)) return <IconImage size={17} className="file-icon image" />;
  if (isVideoName(entry.name)) return <IconVideo size={17} className="file-icon video" />;
  if (isLikelyCodeOrText(entry.name)) return <IconCode size={17} className="file-icon code" />;
  return <IconFile size={17} className="file-icon file" />;
}

interface FileEntryRowProps {
  entry: FileEntry;
  side: PaneSide;
  index: number;
  selected: boolean;
  spotlight: boolean;
  pointerOver: boolean;
  renaming: boolean;
  renameValue: string;
  sizeLabel: string;
  onSelect: (event: React.MouseEvent, entry: FileEntry, index: number) => void;
  onOpen: (entry: FileEntry) => void;
  onContextMenu: (event: React.MouseEvent, entry: FileEntry) => void;
  onDragStart: (event: DragEvent, entry: FileEntry) => void;
  onRenameChange: (value: string) => void;
  onRenameCommit: (entry: FileEntry, value: string) => void;
  onRenameCancel: () => void;
}

const FileEntryRow = memo(function FileEntryRow({
  entry,
  side,
  index,
  selected,
  spotlight,
  pointerOver,
  renaming,
  renameValue,
  sizeLabel,
  onSelect,
  onOpen,
  onContextMenu,
  onDragStart,
  onRenameChange,
  onRenameCommit,
  onRenameCancel,
}: FileEntryRowProps) {
  return (
    <div
      data-file-path={entry.path}
      className={`file-row${selected ? ` selected ${side}` : pointerOver ? ' pointer-over' : ''}${spotlight ? ' first-transfer-source' : ''}`}
      draggable={!renaming}
      onDragStart={(event) => onDragStart(event, entry)}
      onClick={(event) => onSelect(event, entry, index)}
      onDoubleClick={() => onOpen(entry)}
      onContextMenu={(event) => onContextMenu(event, entry)}
    >
      <div className="file-row-name-cell">
        {iconFor(entry, side)}
        {renaming ? (
          <input
            autoFocus
            value={renameValue}
            onChange={(event) => onRenameChange(event.target.value)}
            onClick={(event) => event.stopPropagation()}
            onKeyDown={(event) => {
              if (event.key === 'Enter') onRenameCommit(entry, renameValue);
              else if (event.key === 'Escape') onRenameCancel();
            }}
            onBlur={onRenameCancel}
          />
        ) : (
          <span className="file-row-name" title={entry.name}>
            {entry.name}
          </span>
        )}
      </div>
      <span className="file-row-size">{sizeLabel}</span>
      <span className="file-row-date">{formatDate(entry.modifiedAt)}</span>
    </div>
  );
});

interface PaneView {
  tabId: string;
  path: string;
  screen: 'files' | 'connecting' | 'offline';
  entries: FileEntry[];
  loading: boolean;
  error: string | null;
}

function usePaneFade(next: PaneView, contentRef: RefObject<HTMLDivElement | null>, side: PaneSide) {
  const [shown, setShown] = useState(next);
  const [fadingOut, setFadingOut] = useState(false);
  const latest = useRef(next);
  const outgoing = useRef<Animation | null>(null);
  const incoming = useRef<Animation | null>(null);

  useLayoutEffect(() => {
    latest.current = next;
    const content = contentRef.current;
    if (!content?.animate || next.tabId !== shown.tabId || !shown.path ||
        window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      outgoing.current?.cancel();
      outgoing.current = null;
      incoming.current?.cancel();
      setFadingOut(false);
      setShown(next);
      return;
    }

    if (outgoing.current) return;
    const changingScreen = shown.screen !== next.screen;
    const changingFolder = shown.screen === 'files' && shown.path !== next.path;
    const finishedLoading = shown.screen === 'files' && shown.loading && shown.entries.length === 0 && !next.loading;
    if (!changingScreen && !changingFolder && !finishedLoading) {
      setShown(next);
      return;
    }

    const opacity = getComputedStyle(content).opacity;
    incoming.current?.cancel();
    const fade = content.animate([{ opacity }, { opacity: 0 }], {
      duration: side === 'remote' && finishedLoading ? 0 : 130,
      easing: 'ease-in-out',
      fill: 'forwards',
    });
    outgoing.current = fade;
    setFadingOut(true);

    // Keep the old contents until they are invisible. Use the latest response
    // at the midpoint so a fast listing can skip the loading screen entirely.
    void fade.finished.then(() => {
      if (outgoing.current !== fade) return;
      flushSync(() => {
        setShown(latest.current);
        setFadingOut(false);
      });
      outgoing.current = null;
      fade.cancel();
      incoming.current = content.animate([{ opacity: 0 }, { opacity: 1 }], {
        duration: 210,
        easing: 'ease-out',
      });
    }, () => {});
  }, [contentRef, next, shown, side]);

  useLayoutEffect(() => () => {
    outgoing.current?.cancel();
    outgoing.current = null;
    incoming.current?.cancel();
  }, []);

  return { shown, fadingOut };
}

export function FilePane({
  tabId,
  side,
  title,
  currentPath,
  entries: currentEntries,
  loading: currentLoading,
  error,
  disabled,
  connecting,
  sessionId,
  spotlightPath,
  revealEntries,
  onUploadFiles,
  drives,
  onSelectDrive,
  onNavigate,
  onEnterDir,
  canGoBack,
  canGoForward,
  onGoBack,
  onGoForward,
  onRefresh,
  onNewFolder,
  onNewFile,
  onDelete,
  onDeleteMany,
  onRename,
  onDropFromOther,
  onPaneMouseEnter,
  transferLabel,
  onTransfer,
  settings,
}: Props) {
  const toast = useToast();
  useEffect(() => {
    if (error) toast.error(error);
  }, [error, toast]);
  const runAction = useCallback((action: () => void | Promise<void>) => {
    try {
      void Promise.resolve(action()).catch(toast.error);
    } catch (cause) {
      toast.error(cause);
    }
  }, [toast]);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [lastIndex, setLastIndex] = useState<number | null>(null);
  const [hovered, setHovered] = useState(false);
  const [pointerPath, setPointerPath] = useState<string | null>(null);
  const [pathInput, setPathInput] = useState(currentPath);
  const [menu, setMenu] = useState<{ x: number; y: number; entry: FileEntry | null } | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState('');
  const [dragOver, setDragOver] = useState(false);
  const [creatingFolder, setCreatingFolder] = useState(false);
  const [newFolderName, setNewFolderName] = useState('');
  const [showNewFileDialog, setShowNewFileDialog] = useState(false);
  const [viewingEntry, setViewingEntry] = useState<FileEntry | null>(null);
  const [propertiesEntry, setPropertiesEntry] = useState<FileEntry | null>(null);
  const [filter, setFilter] = useState('');
  const deferredFilter = useDeferredValue(filter);
  const [sort, setSort] = useState<SortState>({ key: 'name', dir: 'asc' });
  const [lastPath, setLastPath] = useState(currentPath);
  const [marqueeActive, setMarqueeActive] = useState(false);
  const [marqueeSelection, setMarqueeSelection] = useState<Set<string> | null>(null);
  const marqueeRef = useRef<{
    startX: number;
    startY: number;
    curX: number;
    curY: number;
    moved: boolean;
    base: Set<string>;
    bodyLeft: number;
    bodyTop: number;
    rows: Array<{ path: string; left: number; right: number; top: number; bottom: number }>;
  } | null>(null);
  const marqueeBoxRef = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const screen = connecting && (disabled || currentLoading) ? 'connecting' : disabled ? 'offline' : 'files';
  const nextView = useMemo<PaneView>(() => ({
    tabId, path: currentPath, screen, entries: currentEntries, loading: currentLoading, error,
  }), [tabId, currentPath, screen, currentEntries, currentLoading, error]);
  const { shown, fadingOut } = usePaneFade(nextView, contentRef, side);
  const { entries, loading } = shown;
  const showingFiles = shown.screen === 'files';
  const [visibleRange, setVisibleRange] = useState({ start: 0, end: 80 });
  const dirSizesRef = useRef<Map<string, number>>(new Map());
  const sizingDirsRef = useRef<Set<string>>(new Set());
  // Bumped whenever a directory size lands, to re-render rows reading the refs above.
  const [sizeTick, setSizeTick] = useState(0);

  // Navigating to another directory resets the view-local state.
  if (lastPath !== shown.path) {
    setLastPath(shown.path);
    setFilter('');
    setSelected(new Set());
    setLastIndex(null);
  }

  useLayoutEffect(() => {
    if (bodyRef.current) bodyRef.current.inert = fadingOut;
    setMenu(null);
    setPointerPath(null);
    marqueeRef.current = null;
    setMarqueeSelection(null);
    setMarqueeActive(false);
  }, [fadingOut, shown.tabId, shown.path, shown.screen]);

  const visibleEntries = useMemo(() => {
    const needle = deferredFilter.trim().toLowerCase();
    let shown = settings.showHidden ? entries : entries.filter((e) => !e.name.startsWith('.'));
    if (needle) shown = shown.filter((e) => e.name.toLowerCase().includes(needle));
    const sizeOf = (e: FileEntry) => (e.isDirectory ? dirSizesRef.current.get(e.path) ?? -1 : e.size);
    const mul = sort.dir === 'asc' ? 1 : -1;
    return [...shown].sort((a, b) => {
      // Directories stay grouped above files regardless of the sort column.
      if (a.isDirectory !== b.isDirectory) return a.isDirectory ? -1 : 1;
      let cmp: number;
      if (sort.key === 'size') cmp = sizeOf(a) - sizeOf(b);
      else if (sort.key === 'modified') cmp = a.modifiedAt - b.modifiedAt;
      else cmp = nameCollator.compare(a.name, b.name);
      // Fall back to name so equal keys keep a stable, predictable order.
      return (cmp || nameCollator.compare(a.name, b.name)) * mul;
    });
    // sizeTick: directory sizes arrive async and feed the 'size' comparator.
  }, [entries, deferredFilter, sort, sort.key === 'size' ? sizeTick : 0, settings.showHidden]);

  const entriesByPath = useMemo(() => new Map(visibleEntries.map((entry) => [entry.path, entry])), [visibleEntries]);
  const selectedEntries = useMemo(
    () => Array.from(selected, (entryPath) => entriesByPath.get(entryPath)).filter((entry): entry is FileEntry => entry !== undefined),
    [selected, entriesByPath],
  );
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const selectedEntriesRef = useRef(selectedEntries);
  selectedEntriesRef.current = selectedEntries;
  const lastIndexRef = useRef(lastIndex);
  lastIndexRef.current = lastIndex;

  useEffect(() => {
    const body = bodyRef.current;
    if (!body) return;
    let frame = 0;
    const update = () => {
      const firstVisible = Math.floor(body.scrollTop / FILE_ROW_HEIGHT);
      const lastVisible = Math.ceil((body.scrollTop + body.clientHeight) / FILE_ROW_HEIGHT);
      setVisibleRange((current) => {
        // Keep the DOM window stable while scrolling inside its buffer. Rebuilding
        // rows for every 34 px step competes with Chromium's scroll compositor.
        if (current.start <= Math.max(0, firstVisible - VIRTUAL_RANGE_BUFFER) &&
            current.end >= Math.min(visibleEntries.length, lastVisible + VIRTUAL_RANGE_BUFFER)) return current;
        const start = Math.max(0, firstVisible - VIRTUAL_OVERSCAN);
        const end = Math.min(visibleEntries.length, lastVisible + VIRTUAL_OVERSCAN);
        return current.start === start && current.end === end ? current : { start, end };
      });
    };
    const onScroll = () => {
      if (frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        update();
      });
    };
    update();
    body.addEventListener('scroll', onScroll, { passive: true });
    const observer = new ResizeObserver(update);
    observer.observe(body);
    return () => {
      body.removeEventListener('scroll', onScroll);
      observer.disconnect();
      if (frame) cancelAnimationFrame(frame);
    };
  }, [visibleEntries.length]);

  useLayoutEffect(() => {
    const body = bodyRef.current;
    if (!body) return;
    body.scrollTop = 0;
    const end = Math.min(visibleEntries.length, Math.ceil(body.clientHeight / FILE_ROW_HEIGHT) + VIRTUAL_OVERSCAN);
    setVisibleRange((current) => current.start === 0 && current.end === end ? current : { start: 0, end });
  }, [shown.tabId, shown.path, filter, sort.key, sort.dir]);

  const virtualized = showingFiles && !creatingFolder && visibleEntries.length > VIRTUALIZE_AFTER;
  const virtualStart = virtualized
    ? Math.min(visibleRange.start, visibleEntries.length - 1)
    : 0;
  const virtualEnd = virtualized
    ? Math.max(virtualStart, Math.min(visibleEntries.length, visibleRange.end))
    : visibleEntries.length;
  const renderedEntries = virtualized ? visibleEntries.slice(virtualStart, virtualEnd) : visibleEntries;

  useEffect(() => {
    const clearPointer = () => setPointerPath(null);
    window.addEventListener('blur', clearPointer);
    return () => window.removeEventListener('blur', clearPointer);
  }, []);

  const toggleSort = (key: SortKey) =>
    setSort((s) => (s.key === key ? { key, dir: s.dir === 'asc' ? 'desc' : 'asc' } : { key, dir: 'asc' }));

  useEffect(() => {
    if (!marqueeActive) return;
    document.body.classList.add('no-select');
    const frame = { id: 0 };
    const updateVisuals = (m: NonNullable<typeof marqueeRef.current>) => {
      const body = bodyRef.current;
      if (!body) return m.base;
      const left = Math.min(m.startX, m.curX) - m.bodyLeft + body.scrollLeft;
      const right = Math.max(m.startX, m.curX) - m.bodyLeft + body.scrollLeft;
      const top = Math.min(m.startY, m.curY) - m.bodyTop + body.scrollTop;
      const bottom = Math.max(m.startY, m.curY) - m.bodyTop + body.scrollTop;
      const box = marqueeBoxRef.current;
      if (box) {
        box.style.display = m.moved ? 'block' : 'none';
        box.style.left = `${left}px`;
        box.style.top = `${top}px`;
        box.style.width = `${right - left}px`;
        box.style.height = `${bottom - top}px`;
      }
      const hits = new Set(m.base);
      for (const row of m.rows) {
        const intersects = row.bottom >= top && row.top <= bottom && row.right >= left && row.left <= right;
        if (intersects) hits.add(row.path);
      }
      return hits;
    };
    const handleMove = (e: MouseEvent) => {
      const m = marqueeRef.current;
      if (!m) return;
      m.curX = e.clientX;
      m.curY = e.clientY;
      m.moved ||= Math.abs(e.clientX - m.startX) > 3 || Math.abs(e.clientY - m.startY) > 3;
      if (!frame.id && m.moved) {
        frame.id = requestAnimationFrame(() => {
          frame.id = 0;
          const latest = marqueeRef.current;
          if (latest?.moved) setMarqueeSelection(updateVisuals(latest));
        });
      }
    };
    const handleUp = (e: MouseEvent) => {
      const m = marqueeRef.current;
      if (!m) return;
      m.curX = e.clientX;
      m.curY = e.clientY;
      m.moved ||= Math.abs(e.clientX - m.startX) > 3 || Math.abs(e.clientY - m.startY) > 3;
      if (frame.id) cancelAnimationFrame(frame.id);
      if (m.moved) setSelected(updateVisuals(m));
      else setSelected(new Set());
      marqueeRef.current = null;
      setMarqueeSelection(null);
      setMarqueeActive(false);
    };
    window.addEventListener('mousemove', handleMove, { passive: true });
    window.addEventListener('mouseup', handleUp);
    return () => {
      document.body.classList.remove('no-select');
      window.removeEventListener('mousemove', handleMove);
      window.removeEventListener('mouseup', handleUp);
      if (frame.id) cancelAnimationFrame(frame.id);
    };
  }, [marqueeActive]);

  useEffect(() => {
    if (!hovered || fadingOut || !showingFiles) return;
    const handler = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA')) return;
      if (e.key === 'Delete' && selected.size > 0) {
        if (selectedEntries.length > 1 && onDeleteMany) runAction(() => onDeleteMany(selectedEntries));
        else if (selectedEntries.length === 1) runAction(() => onDelete(selectedEntries[0]));
      } else if (e.key === 'Escape') {
        setPointerPath(null);
        marqueeRef.current = null;
        setMarqueeSelection(null);
        setMarqueeActive(false);
        setSelected(new Set());
      }
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hovered, fadingOut, showingFiles, selected, entries]);

  useEffect(() => {
    if (!settings.computeFolderSizes || side === 'remote') return;
    let cancelled = false;
    const dirs = currentEntries.filter((e) =>
      e.isDirectory && !e.isSymlink && !dirSizesRef.current.has(e.path) && !sizingDirsRef.current.has(e.path),
    );
    if (dirs.length === 0) return;
    const concurrency = 3;
    let idx = 0;
    const worker = async () => {
      while (!cancelled) {
        const dir = dirs[idx];
        idx += 1;
        if (!dir) return;
        sizingDirsRef.current.add(dir.path);
        try {
          const size =
            side === 'local'
              ? await window.sftpApi.local.dirSize(dir.path)
              : sessionId
                ? await window.sftpApi.sftp.dirSize(sessionId, dir.path)
                : undefined;
          if (!cancelled && size !== undefined) {
            dirSizesRef.current.set(dir.path, size);
            changedAnySize = true;
          }
        } catch {
          // leave unknown; will show as '—'
        } finally {
          sizingDirsRef.current.delete(dir.path);
        }
      }
    };
    let changedAnySize = false;
    void Promise.all(Array.from({ length: concurrency }, () => worker())).then(() => {
      if (!cancelled && changedAnySize) setSizeTick((t) => t + 1);
    });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentEntries, side, sessionId, settings.computeFolderSizes]);

  const sizeLabel = (entry: FileEntry): string => {
    if (!entry.isDirectory) return formatSize(entry.size, false);
    if (side === 'remote') return '—';
    if (!settings.computeFolderSizes) return '—';
    const known = dirSizesRef.current.get(entry.path);
    if (known !== undefined) return formatSize(known, false);
    if (sizingDirsRef.current.has(entry.path)) return '…';
    return '—';
  };

  if (pathInput !== currentPath && document.activeElement?.tagName !== 'INPUT') {
    setPathInput(currentPath);
  }

  const handleDragStart = useCallback((e: DragEvent, entry: FileEntry) => {
    const payload: DragPayload = {
      tabId,
      side,
      entries: selectedRef.current.has(entry.path) ? selectedEntriesRef.current : [entry],
    };
    e.dataTransfer.setData('application/json', JSON.stringify(payload));
    e.dataTransfer.effectAllowed = 'copy';
  }, [side, tabId]);

  const handleDrop = (e: DragEvent) => {
    e.preventDefault();
    setDragOver(false);
    const raw = e.dataTransfer.getData('application/json');
    if (!raw) return;
    try {
      const payload: DragPayload = JSON.parse(raw);
      if (payload.side !== side || payload.tabId !== tabId) runAction(() => onDropFromOther(payload));
    } catch {
      // ignore malformed payload
    }
  };

  const openMenu = useCallback((e: React.MouseEvent, entry: FileEntry | null) => {
    e.preventDefault();
    e.stopPropagation();
    if (entry) {
      setSelected((prev) => (prev.has(entry.path) ? prev : new Set([entry.path])));
    } else {
      setSelected(new Set());
    }
    setMenu({ x: e.clientX, y: e.clientY, entry });
  }, [side]);

  const toggleSelect = useCallback((e: React.MouseEvent, entry: FileEntry, index: number) => {
    e.stopPropagation();
    const last = lastIndexRef.current;
    if (e.shiftKey && last !== null) {
      const [start, end] = index < last ? [index, last] : [last, index];
      setSelected(new Set(visibleEntries.slice(start, end + 1).map((en) => en.path)));
    } else if (e.ctrlKey || e.metaKey) {
      setSelected((prev) => {
        const next = new Set(prev);
        if (next.has(entry.path)) next.delete(entry.path);
        else next.add(entry.path);
        return next;
      });
      setLastIndex(index);
    } else {
      setSelected(new Set([entry.path]));
      setLastIndex(index);
    }
  }, [visibleEntries]);

  const openEntry = useCallback((entry: FileEntry) => {
    if (entry.isDirectory) onEnterDir(entry);
    else setViewingEntry(entry);
  }, [onEnterDir]);
  const commitRename = useCallback((entry: FileEntry, value: string) => {
    runAction(() => onRename(entry, value));
    setRenaming(null);
  }, [onRename, runAction]);
  const cancelRename = useCallback(() => setRenaming(null), []);

  const transferTone = side === 'local' ? 'up' : 'down';
  const rootPath = side === 'remote' ? '/' : drives?.[0];
  const transferIcon = side === 'local' ? <IconUp size={15} /> : <IconDown size={15} />;

  const isMultiTarget = !!menu?.entry && selected.size > 1 && selected.has(menu.entry.path);

  const menuItems: ContextMenuEntry[] = menu
    ? menu.entry
      ? isMultiTarget
        ? [
            {
              label: `Delete (${selectedEntries.length})`,
              icon: <IconDelete size={15} />,
              tone: 'danger' as const,
              shortcut: 'Del',
              onClick: () => runAction(() => onDeleteMany?.(selectedEntries)),
            },
          ]
        : [
          {
            label: menu.entry.isDirectory ? 'Open' : 'View',
            icon: menu.entry.isDirectory ? <IconOpen size={15} /> : <IconEye size={15} />,
            onClick: () => (menu.entry!.isDirectory ? onEnterDir(menu.entry!) : setViewingEntry(menu.entry!)),
          },
          ...(onTransfer
            ? [
                {
                  label: transferLabel ?? 'Transfer',
                  icon: transferIcon,
                  tone: transferTone as 'up' | 'down',
                  onClick: () => onTransfer(menu.entry!),
                },
              ]
            : []),
          { separator: true } as const,
          {
            label: 'Copy name',
            icon: <IconCopy size={15} />,
            onClick: () => navigator.clipboard.writeText(menu.entry!.name),
          },
          {
            label: 'Copy path',
            icon: <IconCopy size={15} />,
            onClick: () => navigator.clipboard.writeText(menu.entry!.path),
          },
          {
            label: 'Rename',
            icon: <IconRename size={15} />,
            shortcut: 'F2',
            onClick: () => {
              setRenaming(menu.entry!.path);
              setRenameValue(menu.entry!.name);
            },
          },
          {
            label: 'Properties',
            icon: <IconInfo size={15} />,
            onClick: () => setPropertiesEntry(menu.entry!),
          },
          { separator: true } as const,
          {
            label: 'Delete',
            icon: <IconDelete size={15} />,
            tone: 'danger' as const,
            shortcut: 'Del',
            onClick: () => runAction(() => onDelete(menu.entry!)),
          },
        ]
      : [
          { label: 'New folder', icon: <IconNewFolder size={15} />, onClick: () => setCreatingFolder(true) },
          { label: 'New file', icon: <IconNewFile size={15} />, onClick: () => setShowNewFileDialog(true) },
          { separator: true } as const,
          { label: 'Refresh', icon: <IconRefresh size={15} />, onClick: onRefresh },
        ]
    : [];

  return (
    <div
      className="pane"
      onDragOver={(e) => {
        e.preventDefault();
        setDragOver(true);
      }}
      onDragLeave={() => setDragOver(false)}
      onDrop={handleDrop}
      onMouseEnter={() => {
        onPaneMouseEnter?.();
        setHovered(true);
      }}
      onMouseLeave={() => setHovered(false)}
      style={dragOver ? { outline: '2px dashed var(--color-accent)', outlineOffset: -2 } : undefined}
    >
      <div className="pane-header">
        <span className="pane-kind-icon" role="img" aria-label={title} title={title}>
          {side === 'local' ? <Monitor size={18} strokeWidth={1.8} /> : <Server size={18} strokeWidth={1.8} />}
        </span>
        {side === 'local' && drives && drives.length > 1 ? (
          <Select
            className="drive-picker"
            menuClassName="drive-picker-menu"
            title="Drive"
            value={drives.find((d) => currentPath.toLowerCase().startsWith(d.toLowerCase())) ?? drives[0]}
            onChange={(d) => onSelectDrive?.(d)}
            options={drives.map((d) => ({ value: d, label: d }))}
            disabled={disabled}
          />
        ) : rootPath ? (
          <button
            className="select-trigger pane-root-button"
            type="button"
            title={`Go to ${title.toLowerCase()} root`}
            aria-label={`Go to ${title.toLowerCase()} root`}
            onClick={() => onNavigate(rootPath)}
            disabled={disabled}
          >
            <span className="select-value">{rootPath}</span>
          </button>
        ) : (
          <span className="pane-drive-placeholder" aria-hidden="true" />
        )}
        <div className="pane-path">
          <input
            value={pathInput}
            onChange={(e) => setPathInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') onNavigate(pathInput);
            }}
            disabled={disabled}
          />
        </div>
        <button className="icon-btn pane-action-btn" title="Refresh" aria-label="Refresh the file list" onClick={onRefresh} disabled={disabled}>
          <RefreshCw size={16} strokeWidth={1.8} aria-hidden="true" />
        </button>
        <button className="icon-btn pane-action-btn" title="New folder" aria-label="Create a folder" onClick={() => setCreatingFolder(true)} disabled={disabled}>
          <FolderPlus size={16} strokeWidth={1.8} aria-hidden="true" />
        </button>
        <button className="icon-btn pane-action-btn" title="New file" aria-label="Create a file" onClick={() => setShowNewFileDialog(true)} disabled={disabled}>
          <FilePlusCorner size={16} strokeWidth={1.8} aria-hidden="true" />
        </button>
      </div>

      <div className="pane-filter">
        <div className="pane-filter-navigation" aria-label="Folder history">
          <button className="icon-btn pane-action-btn" aria-label="Back in folder history" onClick={onGoBack} disabled={disabled || !canGoBack}>
            <ArrowLeft size={20} strokeWidth={1.9} aria-hidden="true" />
          </button>
          <button className="icon-btn pane-action-btn" aria-label="Forward in folder history" onClick={onGoForward} disabled={disabled || !canGoForward}>
            <ArrowRight size={20} strokeWidth={1.9} aria-hidden="true" />
          </button>
        </div>
        {!disabled && <>
          <IconSearch size={13} />
          <input
            value={filter}
            placeholder="Filter by name…"
            onChange={(e) => setFilter(e.target.value)}
            onKeyDown={(e) => e.key === 'Escape' && setFilter('')}
          />
          {filter && (
            <button className="pane-filter-clear" title="Clear" onClick={() => setFilter('')}>
              <IconX size={9} />
            </button>
          )}
        </>}
      </div>

      <div className="pane-columns">
        <button className={`col-btn${sort.key === 'name' ? ' sorted' : ''}`} onClick={() => toggleSort('name')}>
          <span>NAME</span>
          <SortArrow dir={sort.key === 'name' ? sort.dir : 'asc'} />
        </button>
        <button className={`col-btn${sort.key === 'size' ? ' sorted' : ''}`} onClick={() => toggleSort('size')}>
          <span>SIZE</span>
          <SortArrow dir={sort.key === 'size' ? sort.dir : 'asc'} />
        </button>
        <button className={`col-btn${sort.key === 'modified' ? ' sorted' : ''}`} onClick={() => toggleSort('modified')}>
          <span>MODIFIED</span>
          <SortArrow dir={sort.key === 'modified' ? sort.dir : 'asc'} />
        </button>
      </div>

      <div
        className="pane-body"
        ref={bodyRef}
        aria-busy={side === 'remote' && showingFiles && loading ? true : undefined}
        onPointerMove={(e) => {
          if (e.buttons === 0 && e.target instanceof Element) {
            const row = e.target.closest<HTMLElement>('.file-row');
            setPointerPath(row?.dataset.filePath ?? null);
          }
        }}
        onPointerLeave={() => setPointerPath(null)}
        onPointerDown={() => setPointerPath(null)}
        onScroll={() => setPointerPath(null)}
        onDragStartCapture={() => setPointerPath(null)}
        onContextMenu={(e) => openMenu(e, null)}
        onMouseDown={(e) => {
          if (disabled || e.button !== 0) return;
          const target = e.target as HTMLElement;
          // Rows are draggable everywhere, so a marquee may only start off a
          // row: the gutter on the right or the empty area below the list.
          if (target.closest('.file-row, input, button')) return;
          e.preventDefault();
          const bounds = bodyRef.current?.getBoundingClientRect();
          const body = bodyRef.current;
          if (!bounds || !body) return;
          marqueeRef.current = {
            startX: e.clientX,
            startY: e.clientY,
            curX: e.clientX,
            curY: e.clientY,
            moved: false,
            base: e.ctrlKey || e.metaKey ? new Set(selected) : new Set(),
            bodyLeft: bounds.left,
            bodyTop: bounds.top,
            rows: Array.from(body.querySelectorAll<HTMLElement>('[data-file-path]'), (row) => {
              const rect = row.getBoundingClientRect();
              return {
                path: row.dataset.filePath!,
                left: rect.left - bounds.left + body.scrollLeft,
                right: rect.right - bounds.left + body.scrollLeft,
                top: rect.top - bounds.top + body.scrollTop,
                bottom: rect.bottom - bounds.top + body.scrollTop,
              };
            }),
          };
          setMarqueeActive(true);
        }}
      >
        <div className={`pane-content${revealEntries ? ' setup-file-reveal' : ''}`} ref={contentRef}>
          {marqueeActive && (
            <div
              className="marquee-select"
              ref={marqueeBoxRef}
              style={{ display: 'none' }}
            />
          )}
          {shown.screen === 'connecting' && (
            <div className="remote-connection-progress" role="progressbar" aria-label="Connecting to server" />
          )}
          {shown.screen === 'offline' && !shown.error && (
            <div className="remote-empty-state" role="status">
              <div className="remote-empty-icon" aria-hidden="true">
                <Server size={24} strokeWidth={1.6} />
              </div>
              <strong>Connect to a server</strong>
              <span>Choose a saved server on the left and its files appear here.</span>
            </div>
          )}
          {side === 'local' && showingFiles && loading && entries.length === 0 && <div className="pane-empty">Loading…</div>}
          {showingFiles && creatingFolder && (
            <div className="file-row">
              <div className="file-row-name-cell">
                <IconFolder className={`file-icon ${side === 'local' ? 'folder' : 'remote-folder'}`} />
                <input
                  autoFocus
                  value={newFolderName}
                  placeholder="New folder name"
                  onChange={(e) => setNewFolderName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && newFolderName.trim()) {
                      runAction(() => onNewFolder(newFolderName.trim()));
                      setCreatingFolder(false);
                      setNewFolderName('');
                    } else if (e.key === 'Escape') {
                      setCreatingFolder(false);
                      setNewFolderName('');
                    }
                  }}
                  onBlur={() => {
                    setCreatingFolder(false);
                    setNewFolderName('');
                  }}
                />
              </div>
            </div>
          )}
          {showingFiles && !loading && entries.length > 0 && visibleEntries.length === 0 && (
            <div className="pane-empty">Nothing matches “{filter}”</div>
          )}
          {showingFiles && !loading && !shown.error && entries.length === 0 && !creatingFolder && (
            <div className="pane-empty">
              <span>This folder is empty</span>
              {onUploadFiles && shown.path === currentPath && (
                <button type="button" className="btn secondary pane-upload-files" onClick={() => runAction(onUploadFiles)}>
                  <IconUp size={15} aria-hidden="true" />
                  Upload files
                </button>
              )}
            </div>
          )}
          {virtualized && <div className="file-row-spacer" style={{ height: virtualStart * FILE_ROW_HEIGHT }} aria-hidden="true" />}
          {showingFiles &&
            (!loading || entries.length > 0) &&
            renderedEntries.map((entry, index) => (
              <FileEntryRow
                key={entry.path}
                entry={entry}
                side={side}
                index={virtualStart + index}
                selected={(marqueeSelection ?? selected).has(entry.path)}
                spotlight={spotlightPath === entry.path}
                pointerOver={!marqueeActive && pointerPath === entry.path}
                renaming={renaming === entry.path}
                renameValue={renameValue}
                sizeLabel={sizeLabel(entry)}
                onSelect={toggleSelect}
                onOpen={openEntry}
                onContextMenu={openMenu}
                onDragStart={handleDragStart}
                onRenameChange={setRenameValue}
                onRenameCommit={commitRename}
                onRenameCancel={cancelRename}
              />
            ))}
          {virtualized && <div className="file-row-spacer" style={{ height: (visibleEntries.length - virtualEnd) * FILE_ROW_HEIGHT }} aria-hidden="true" />}
        </div>
      </div>

      {menu && !fadingOut && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          items={menuItems}
          title={menu.entry?.name}
          titleColor={side === 'local' ? 'var(--color-accent)' : 'var(--color-accent-secondary)'}
          onClose={() => setMenu(null)}
        />
      )}

      {showNewFileDialog && (
        <NewFileDialog
          onClose={() => setShowNewFileDialog(false)}
          onCreate={(name) => {
            runAction(() => onNewFile(name));
            setShowNewFileDialog(false);
          }}
        />
      )}

      {propertiesEntry && (
        <PropertiesDialog
          title={propertiesEntry.name}
          rows={[
            { label: 'Path', value: propertiesEntry.path },
            { label: 'Type', value: propertiesEntry.isDirectory ? 'Folder' : 'File' },
            { label: 'Size', value: sizeLabel(propertiesEntry) },
            { label: 'Modified', value: formatDate(propertiesEntry.modifiedAt) },
            ...(propertiesEntry.permissions ? [{ label: 'Permissions', value: propertiesEntry.permissions }] : []),
          ]}
          onClose={() => setPropertiesEntry(null)}
        />
      )}

      {viewingEntry && (
        <FileViewer
          side={side}
          entry={viewingEntry}
          sessionId={sessionId ?? null}
          onClose={() => setViewingEntry(null)}
          onExtracted={() => onRefresh()}
        />
      )}
    </div>
  );
}
