import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { Monitor, Server } from 'lucide-react';
import { v4 as uuid } from 'uuid';
import { Sidebar } from './components/Sidebar';
import { Horizon } from './components/Horizon';
import { HostDialog } from './components/HostDialog';
import { BootSplash, playSetupCue } from './components/BootSplash';
import type { FileSettings } from './components/FilePreferences';
import { FilePane, type DragPayload, type PaneSide } from './components/FilePane';
import { TransferBar } from './components/TransferBar';
import { BandwidthDisplay } from './components/BandwidthDisplay';
import { SettingsDialog } from './components/SettingsDialog';
import { OverwriteDialog, type OverwriteDecision } from './components/OverwriteDialog';
import { ConfirmDialog, type ConfirmRequest } from './components/ConfirmDialog';
import { DEFAULT_SETTINGS, type AppSettings, type FileEntry, type HostConfig, type SecurityInfo, type TransferProgress, type UpdateState } from '../shared/types';
import { posixDirname, posixJoin } from './utils/format';
import { animateTabClose, animateTabSwitch } from './utils/animate';
import { IconPlus, IconShield, IconX } from './components/icons';
import { useToast } from './components/ToastProvider';

interface PaneState {
  path: string;
  entries: FileEntry[];
  loading: boolean;
  error: string | null;
}

interface HistoryState {
  stack: string[];
  index: number;
}

interface Tab {
  id: string;
  activeHost: HostConfig | null;
  sessionId: string | null;
  security: SecurityInfo | null;
  local: PaneState;
  remote: PaneState;
  localHist: HistoryState;
  remoteHist: HistoryState;
}

function makeTab(homePath: string): Tab {
  return {
    id: uuid(),
    activeHost: null,
    sessionId: null,
    security: null,
    local: { path: homePath, entries: [], loading: false, error: null },
    remote: { path: '/', entries: [], loading: false, error: null },
    localHist: { stack: [homePath], index: 0 },
    remoteHist: { stack: ['/'], index: 0 },
  };
}

function navigateHistory(hist: HistoryState, path: string): HistoryState {
  const truncated = hist.stack.slice(0, hist.index + 1);
  truncated.push(path);
  return { stack: truncated, index: truncated.length - 1 };
}

function localJoin(base: string, name: string): string {
  return base.endsWith('\\') || base.endsWith('/') ? `${base}${name}` : `${base}\\${name}`;
}

/** `chacha20-poly1305@openssh.com` → `chacha20-poly1305`; the tooltip keeps the full name. */
function shortAlgorithm(name: string): string {
  return name.replace(/@[a-z0-9.-]+$/i, '');
}

export default function App() {
  const toast = useToast();
  const [hosts, setHosts] = useState<HostConfig[]>([]);
  const [dialogHost, setDialogHost] = useState<HostConfig | null | 'new'>(null);
  const [setupPhase, setSetupPhase] = useState<'loading' | 'ordinary' | 'intro' | 'ready' | 'finishing' | 'complete'>('loading');
  const [setupHasSavedHosts, setSetupHasSavedHosts] = useState(false);
  const showSetup = setupPhase === 'intro' || setupPhase === 'ready' || setupPhase === 'finishing';
  const finishIntro = useCallback(() => setSetupPhase('ready'), []);
  const workspaceRef = useRef<HTMLDivElement>(null);
  const setupWasVisible = useRef(false);
  const [setupLanding, setSetupLanding] = useState<{ tabId: string; path: string } | null>(null);
  const firstTransferSeen = useRef(false);
  const transferOrigins = useRef(new Map<string, { tabId: string; side: PaneSide }>());
  const uploadPickerOpen = useRef(false);
  const [firstTransfer, setFirstTransfer] = useState<{
    id: string;
    path: string;
    origin?: { tabId: string; side: PaneSide };
  } | null>(null);
  const [connecting, setConnecting] = useState<{ hostId: string; tabId: string } | null>(null);
  const [disconnectingTabs, setDisconnectingTabs] = useState<ReadonlySet<string>>(() => new Set());
  const connectionInProgress = useRef<{ tabId: string; cancelled: boolean } | null>(null);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [showSettings, setShowSettings] = useState(false);
  const [updateState, setUpdateState] = useState<UpdateState>({ status: 'idle', currentVersion: '' });

  const [tabs, setTabs] = useState<Tab[]>(() => [makeTab('')]);
  const [activeTabId, setActiveTabId] = useState(() => tabs[0].id);
  const activeTab = tabs.find((tab) => tab.id === activeTabId) ?? tabs[0];

  const [drives, setDrives] = useState<string[]>([]);
  const activeSideRef = useRef<PaneSide>('local');
  const [splitPct, setSplitPct] = useState(50);
  const panesRowRef = useRef<HTMLDivElement>(null);
  const activeTabButtonRef = useRef<HTMLButtonElement>(null);
  const tabIndicatorRef = useRef<HTMLSpanElement>(null);
  const tabTransitionRef = useRef<ViewTransition | null>(null);
  const focusTabAfterClose = useRef(false);
  const closingTabs = useRef(new Map<string, Animation>());
  const revealTabIndicator = useRef(false);

  useEffect(() => {
    const animations = closingTabs.current;
    return () => {
      for (const animation of animations.values()) animation.cancel();
      animations.clear();
    };
  }, []);

  useLayoutEffect(() => {
    if (!setupLanding) return;
    if (showSetup) return;
    const timer = window.setTimeout(() => setSetupLanding(null), 1200);
    return () => window.clearTimeout(timer);
  }, [showSetup, setupLanding]);

  useEffect(() => {
    if (setupPhase !== 'finishing') return;
    let active = true;
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    void window.sftpApi.resizeSetupWindow(true, reduced).catch(toast.error).finally(() => {
      if (active) setSetupPhase('complete');
    });
    return () => { active = false; };
  }, [setupPhase, toast]);

  useEffect(() => {
    if (!firstTransfer) return;
    const timer = window.setTimeout(() => setFirstTransfer(null), 1150);
    return () => window.clearTimeout(timer);
  }, [firstTransfer]);

  useLayoutEffect(() => {
    if (workspaceRef.current) workspaceRef.current.inert = showSetup || setupPhase === 'loading';
    if (setupWasVisible.current && !showSetup) activeTabButtonRef.current?.focus();
    setupWasVisible.current = showSetup;
  }, [showSetup, setupPhase]);

  useLayoutEffect(() => {
    if (!showSetup && setupPhase !== 'loading') return;

    const handleContextMenu = (event: MouseEvent) => {
      const field = event.target instanceof Element && event.target.closest('input, textarea');
      if (setupPhase === 'ready' && field && field.closest('.setup-dialog .connection-scroll:not([hidden]):not([inert])')) return;
      event.preventDefault();
    };

    document.addEventListener('contextmenu', handleContextMenu, true);
    return () => document.removeEventListener('contextmenu', handleContextMenu, true);
  }, [showSetup, setupPhase]);

  useLayoutEffect(() => {
    const button = activeTabButtonRef.current;
    const tab = button?.parentElement;
    const track = tab?.parentElement;
    const strip = track?.parentElement;
    const indicator = tabIndicatorRef.current;
    if (!tab || !track || !strip || !indicator) return;

    const syncIndicator = () => {
      indicator.style.width = `${tab.offsetWidth}px`;
      indicator.style.height = `${tab.offsetHeight}px`;
      indicator.style.top = `${tab.offsetTop}px`;
      indicator.style.transform = `translateX(${tab.offsetLeft}px)`;
    };
    if (revealTabIndicator.current) {
      revealTabIndicator.current = false;
      indicator.style.transition = 'none';
      syncIndicator();
      void indicator.offsetWidth;
      indicator.style.removeProperty('transition');
      indicator.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 140, easing: 'ease-out' });
      tab.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 140, easing: 'ease-out' });
    } else {
      syncIndicator();
    }
    const resizeObserver = new ResizeObserver(syncIndicator);
    resizeObserver.observe(strip);
    for (const sibling of track.children) {
      if (sibling !== indicator) resizeObserver.observe(sibling);
    }

    if (focusTabAfterClose.current) {
      button?.focus({ preventScroll: true });
      focusTabAfterClose.current = false;
    }
    const left = track.offsetLeft + tab.offsetLeft;
    const right = left + tab.offsetWidth;
    if (left < strip.scrollLeft) strip.scrollLeft = left;
    else if (right > strip.scrollLeft + strip.clientWidth) strip.scrollLeft = right - strip.clientWidth;
    return () => resizeObserver.disconnect();
  }, [activeTabId, tabs.length]);

  // Overall progress across a whole drag-drop of several items: how many have
  // finished vs. how many were queued. Kept in a ref so overlapping drops
  // accumulate into the same running total without stale-closure races.
  const [batch, setBatch] = useState({ done: 0, total: 0 });
  const batchRef = useRef({ done: 0, total: 0 });
  const batchGen = useRef(0);

  const beginBatch = useCallback((count: number) => {
    if (count <= 0) return;
    // A settled batch is cleared before the next one starts counting.
    if (batchRef.current.done >= batchRef.current.total) {
      batchRef.current = { done: 0, total: 0 };
      batchGen.current += 1;
    }
    batchRef.current = { ...batchRef.current, total: batchRef.current.total + count };
    setBatch({ ...batchRef.current });
  }, []);

  const finishBatchOne = useCallback(() => {
    batchRef.current = { ...batchRef.current, done: batchRef.current.done + 1 };
    setBatch({ ...batchRef.current });
    if (batchRef.current.done >= batchRef.current.total) {
      const gen = batchGen.current;
      setTimeout(() => {
        if (batchGen.current === gen && batchRef.current.done >= batchRef.current.total) {
          batchRef.current = { done: 0, total: 0 };
          setBatch({ done: 0, total: 0 });
        }
      }, 4000);
    }
  }, []);

  // Overwrite confirmation: a promise-based modal so the drop loop can `await`
  // the user's choice for each colliding name.
  const [overwriteAsk, setOverwriteAsk] = useState<{ name: string; multiple: boolean } | null>(null);
  const overwriteResolve = useRef<((decision: OverwriteDecision) => void) | null>(null);

  const [confirmAsk, setConfirmAsk] = useState<ConfirmRequest | null>(null);
  const confirmResolve = useRef<((confirmed: boolean) => void) | null>(null);

  const askConfirm = useCallback(
    (request: ConfirmRequest) =>
      new Promise<boolean>((resolve) => {
        // Only one question at a time: a repeated request is simply declined.
        if (confirmResolve.current) {
          resolve(false);
          return;
        }
        confirmResolve.current = resolve;
        setConfirmAsk(request);
      }),
    [],
  );

  const decideConfirm = useCallback((confirmed: boolean) => {
    setConfirmAsk(null);
    const resolve = confirmResolve.current;
    confirmResolve.current = null;
    resolve?.(confirmed);
  }, []);

  const askOverwrite = useCallback(
    (name: string, multiple: boolean) =>
      new Promise<OverwriteDecision>((resolve) => {
        overwriteResolve.current = resolve;
        setOverwriteAsk({ name, multiple });
      }),
    [],
  );

  const decideOverwrite = useCallback((decision: OverwriteDecision) => {
    setOverwriteAsk(null);
    const resolve = overwriteResolve.current;
    overwriteResolve.current = null;
    resolve?.(decision);
  }, []);

  // Filters `entries` to those the user wants to transfer, prompting once per
  // name that already exists at the destination (with an "apply to all"
  // shortcut). Returns null if the user cancels the whole operation.
  const resolveOverwrites = useCallback(
    async (entries: FileEntry[], existingNames: Set<string>): Promise<FileEntry[] | null> => {
      const conflicts = entries.filter((e) => existingNames.has(e.name)).length;
      if (conflicts === 0) return entries;
      let blanket: 'overwrite-all' | 'skip-all' | null = null;
      let remaining = conflicts;
      const result: FileEntry[] = [];
      for (const entry of entries) {
        if (!existingNames.has(entry.name)) {
          result.push(entry);
          continue;
        }
        let decision: OverwriteDecision;
        if (blanket) {
          decision = blanket;
        } else {
          decision = await askOverwrite(entry.name, remaining > 1);
          if (decision === 'cancel') return null;
          if (decision === 'overwrite-all' || decision === 'skip-all') blanket = decision;
        }
        remaining -= 1;
        if (decision === 'overwrite' || decision === 'overwrite-all') result.push(entry);
      }
      return result;
    },
    [askOverwrite],
  );

  // "Latest" refs so the window-level (mouse/keyboard) listeners always act on
  // the currently active tab/side without stale closures.
  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  const activeTabRef = useRef(activeTab);
  activeTabRef.current = activeTab;
  const onTransferProgress = useCallback((progress: TransferProgress) => {
    if (firstTransferSeen.current || progress.error || (!progress.done && progress.bytesTransferred === 0)) return;
    firstTransferSeen.current = true;
    const origin = transferOrigins.current.get(JSON.stringify([progress.sourcePath, progress.destPath]));
    setFirstTransfer({ id: progress.id, path: progress.sourcePath, origin });
    void window.sftpApi.settings.set({ firstTransferSeen: true }).catch(toast.error);
  }, [toast]);
  const homeRef = useRef('');
  const localRequestIds = useRef(new Map<string, number>());
  const remoteRequestIds = useRef(new Map<string, number>());
  const setActiveLocalPane = useCallback(() => { activeSideRef.current = 'local'; }, []);
  const setActiveRemotePane = useCallback(() => { activeSideRef.current = 'remote'; }, []);

  const refreshHosts = useCallback(() => {
    window.sftpApi.hosts.list().then(setHosts);
  }, []);

  const patchTab = useCallback((tabId: string, patch: (t: Tab) => Partial<Tab>) => {
    setTabs((prev) => prev.map((t) => (t.id === tabId ? { ...t, ...patch(t) } : t)));
  }, []);

  const loadLocal = useCallback(
    async (tabId: string, path: string) => {
      const requestId = (localRequestIds.current.get(tabId) ?? 0) + 1;
      localRequestIds.current.set(tabId, requestId);
      patchTab(tabId, (t) => ({
        local: {
          ...t.local,
          path,
          entries: t.local.path === path ? t.local.entries : [],
          loading: true,
          error: null,
        },
      }));
      try {
        const entries = await window.sftpApi.local.list(path);
        if (localRequestIds.current.get(tabId) !== requestId) return;
        patchTab(tabId, () => ({ local: { path, entries, loading: false, error: null } }));
      } catch (err) {
        if (localRequestIds.current.get(tabId) !== requestId) return;
        const rawMessage = err instanceof Error ? err.message : '';
        const message = /\b(EPERM|EACCES)\b/.test(rawMessage)
          ? `Windows denied access to the folder “${path}”. Try opening another folder.`
          : rawMessage
              .replace(/^Error invoking remote method 'local:list': Error:\s*/, '')
              .replace(/^Error:\s*/, '');
        patchTab(tabId, (t) => ({
          local: {
            ...t.local,
            entries: [],
            loading: false,
            error: message || `Could not open the folder “${path}”.`,
          },
        }));
      }
    },
    [patchTab],
  );

  const loadRemote = useCallback(
    async (tabId: string, sid: string, path: string) => {
      const requestId = (remoteRequestIds.current.get(tabId) ?? 0) + 1;
      remoteRequestIds.current.set(tabId, requestId);
      patchTab(tabId, (t) => ({
        remote: {
          ...t.remote,
          path,
          entries: t.remote.path === path ? t.remote.entries : [],
          loading: true,
          error: null,
        },
      }));
      try {
        const entries = await window.sftpApi.sftp.list(sid, path);
        if (remoteRequestIds.current.get(tabId) !== requestId) return;
        patchTab(tabId, () => ({ remote: { path, entries, loading: false, error: null } }));
        return true;
      } catch (err) {
        if (remoteRequestIds.current.get(tabId) !== requestId) return;
        const rawMessage = err instanceof Error ? err.message : String(err);
        const message = rawMessage
          .replace(/^Error invoking remote method 'sftp:list': Error:\s*/, '')
          .replace(/^Error:\s*/, '');
        patchTab(tabId, (t) => ({ remote: { ...t.remote, entries: [], loading: false, error: message } }));
        return false;
      }
    },
    [patchTab],
  );

  useEffect(() => {
    let active = true;
    void Promise.allSettled([
      window.sftpApi.hosts.list(),
      window.sftpApi.settings.get(),
      window.sftpApi.setupRequestedOnLaunch(),
    ]).then(([savedHosts, savedSettings, setupRequested]) => {
      if (!active) return;
      if (savedHosts.status === 'fulfilled') setHosts(savedHosts.value);
      else toast.error(savedHosts.reason);
      if (savedSettings.status === 'fulfilled') {
        firstTransferSeen.current ||= savedSettings.value.firstTransferSeen;
        setSettings(savedSettings.value);
      }
      else toast.error(savedSettings.reason);
      if (setupRequested.status === 'rejected') toast.error(setupRequested.reason);
      const needsSetup = setupRequested.status === 'fulfilled' && setupRequested.value;
      if (needsSetup && savedHosts.status === 'fulfilled') {
        setSetupHasSavedHosts(savedHosts.value.length > 0);
      }
      setSetupPhase(needsSetup ? 'intro' : 'ordinary');
    });
    window.sftpApi.updates.getState().then(setUpdateState);
    const unsubscribeUpdates = window.sftpApi.updates.onState(setUpdateState);
    window.sftpApi.local.home().then((home) => {
      homeRef.current = home;
      const firstId = tabsRef.current[0].id;
      patchTab(firstId, () => ({ localHist: { stack: [home], index: 0 } }));
      loadLocal(firstId, home);
    });
    window.sftpApi.local.drives().then(setDrives);

    return () => {
      active = false;
      unsubscribeUpdates();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const navigateLocal = async (path: string) => {
    const tabId = activeTabRef.current.id;
    const targetPath = await window.sftpApi.local.resolvePath(path);
    const tab = tabsRef.current.find((candidate) => candidate.id === tabId);
    if (!tab || targetPath === tab.local.path) return;
    patchTab(tabId, (t) => ({ localHist: navigateHistory(t.localHist, targetPath) }));
    loadLocal(tabId, targetPath);
  };

  const navigateRemote = (path: string) => {
    const tab = activeTabRef.current;
    if (!tab.sessionId || path === tab.remote.path) return;
    patchTab(tab.id, (t) => ({ remoteHist: navigateHistory(t.remoteHist, path) }));
    loadRemote(tab.id, tab.sessionId, path);
  };

  const goLocalBack = () => {
    const tab = activeTabRef.current;
    if (tab.localHist.index <= 0) return;
    const index = tab.localHist.index - 1;
    patchTab(tab.id, (t) => ({ localHist: { ...t.localHist, index } }));
    loadLocal(tab.id, tab.localHist.stack[index]);
  };

  const goLocalForward = () => {
    const tab = activeTabRef.current;
    if (tab.localHist.index >= tab.localHist.stack.length - 1) return;
    const index = tab.localHist.index + 1;
    patchTab(tab.id, (t) => ({ localHist: { ...t.localHist, index } }));
    loadLocal(tab.id, tab.localHist.stack[index]);
  };

  const goRemoteBack = () => {
    const tab = activeTabRef.current;
    if (!tab.sessionId || tab.remoteHist.index <= 0) return;
    const index = tab.remoteHist.index - 1;
    patchTab(tab.id, (t) => ({ remoteHist: { ...t.remoteHist, index } }));
    loadRemote(tab.id, tab.sessionId, tab.remoteHist.stack[index]);
  };

  const goRemoteForward = () => {
    const tab = activeTabRef.current;
    if (!tab.sessionId || tab.remoteHist.index >= tab.remoteHist.stack.length - 1) return;
    const index = tab.remoteHist.index + 1;
    patchTab(tab.id, (t) => ({ remoteHist: { ...t.remoteHist, index } }));
    loadRemote(tab.id, tab.sessionId, tab.remoteHist.stack[index]);
  };

  // Mouse side buttons (back/forward) and Alt+Arrow shortcuts, routed to the
  // pane last hovered in the active tab.
  useEffect(() => {
    const route = (back: boolean) => {
      if (activeSideRef.current === 'local') back ? goLocalBack() : goLocalForward();
      else back ? goRemoteBack() : goRemoteForward();
    };
    const handleMouseUp = (e: MouseEvent) => {
      if (e.button === 3 || e.button === 4) {
        e.preventDefault();
        route(e.button === 3);
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (!e.altKey || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight')) return;
      e.preventDefault();
      route(e.key === 'ArrowLeft');
    };
    window.addEventListener('mouseup', handleMouseUp);
    window.addEventListener('keydown', handleKeyDown);
    return () => {
      window.removeEventListener('mouseup', handleMouseUp);
      window.removeEventListener('keydown', handleKeyDown);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const skipTabTransition = () => {
    const transition = tabTransitionRef.current;
    tabTransitionRef.current = null;
    transition?.skipTransition();
  };

  const selectTab = (id: string, animate: boolean) => {
    if (id === activeTabRef.current.id && !tabTransitionRef.current) return;
    skipTabTransition();
    if (id === activeTabRef.current.id) return;

    const transition: ViewTransition | undefined = animate ? animateTabSwitch(() => {
      if (tabTransitionRef.current === transition) setActiveTabId(id);
    }) : undefined;
    if (!transition) {
      setActiveTabId(id);
      return;
    }

    tabTransitionRef.current = transition;
    const clearTransition = () => {
      if (tabTransitionRef.current === transition) tabTransitionRef.current = null;
    };
    void transition.finished.then(clearTransition, clearTransition);
  };

  const addTab = () => {
    skipTabTransition();
    const tab = makeTab(homeRef.current);
    setTabs((prev) => [...prev, tab]);
    setActiveTabId(tab.id);
    if (homeRef.current) loadLocal(tab.id, homeRef.current);
    return tab;
  };

  const closeTab = (id: string, element: HTMLElement | null, restoreFocus = false) => {
    if (closingTabs.current.has(id)) return;
    skipTabTransition();
    const animation = element && animateTabClose(element, tabsRef.current.length > 1);
    const finish = () => {
      const current = tabsRef.current;
      const index = current.findIndex((tab) => tab.id === id);
      if (index < 0) return;
      skipTabTransition();
      const request = connectionInProgress.current;
      if (request?.tabId === id) request.cancelled = true;
      const session = current[index].sessionId;
      if (session) void window.sftpApi.sftp.disconnect(session).catch(() => {});

      const remaining = current.filter((tab) => tab.id !== id);
      const fresh = remaining.length === 0 ? makeTab(homeRef.current) : null;
      const selected = id === activeTabRef.current.id;
      const replacement = fresh ?? remaining[Math.min(index, remaining.length - 1)];
      const focused = document.activeElement;
      focusTabAfterClose.current = restoreFocus && (focused === document.body || Boolean(element?.contains(focused)));
      revealTabIndicator.current = Boolean(animation && selected && !closingTabs.current.has(replacement.id));
      flushSync(() => {
        setTabs(fresh ? [fresh] : remaining);
        if (selected || fresh) setActiveTabId(replacement.id);
      });
      if (fresh && homeRef.current) loadLocal(fresh.id, homeRef.current);
    };
    if (!animation || !element) {
      finish();
      return;
    }
    closingTabs.current.set(id, animation);
    element.inert = true;
    element.dataset.closing = 'true';
    const complete = () => {
      if (closingTabs.current.get(id) !== animation) return;
      closingTabs.current.delete(id);
      finish();
    };
    void animation.finished.then(complete, complete);
  };

  const handleConnect = async (host: HostConfig) => {
    const active = activeTabRef.current;
    const existing = tabsRef.current.find((tab) => tab.sessionId && tab.activeHost?.id === host.id);
    if (existing) {
      if (existing.id === active.id) toast.error('You are already connected to this server.');
      else selectTab(existing.id, true);
      return;
    }
    if (connectionInProgress.current) return;

    const tab = active.sessionId ? addTab() : active;
    const request = { tabId: tab.id, cancelled: false };
    connectionInProgress.current = request;
    setConnecting({ hostId: host.id, tabId: tab.id });
    const startPath = host.remotePath || '/';
    try {
      patchTab(tab.id, () => ({
        activeHost: null,
        sessionId: null,
        security: null,
        remote: { path: startPath, entries: [], loading: true, error: null },
        remoteHist: { stack: ['/'], index: 0 },
      }));

      const { sessionId: sid, security } = await window.sftpApi.sftp.connect(host.id);
      if (request.cancelled) {
        await window.sftpApi.sftp.disconnect(sid).catch(() => {});
        return;
      }
      patchTab(tab.id, () => ({
        activeHost: host,
        sessionId: sid,
        security: security ?? null,
        remoteHist: { stack: [startPath], index: 0 },
      }));
      const loaded = await loadRemote(tab.id, sid, startPath);
      if (request.cancelled) return;
      refreshHosts();
      if (loaded) toast.success('Connected.');
    } catch (err) {
      if (!request.cancelled) {
        toast.error(err);
        patchTab(tab.id, (t) => ({ remote: { ...t.remote, loading: false, error: '' } }));
      }
    } finally {
      connectionInProgress.current = null;
      setConnecting(null);
    }
  };

  const handleDisconnect = async () => {
    const tab = activeTabRef.current;
    if (!tab.sessionId || connecting?.tabId === tab.id || disconnectingTabs.has(tab.id)) return;
    setDisconnectingTabs((current) => new Set(current).add(tab.id));
    try {
      await window.sftpApi.sftp.disconnect(tab.sessionId);
    } catch (error) {
      toast.error(error);
    } finally {
      setDisconnectingTabs((current) => {
        const remaining = new Set(current);
        remaining.delete(tab.id);
        return remaining;
      });
    }
    remoteRequestIds.current.set(tab.id, (remoteRequestIds.current.get(tab.id) ?? 0) + 1);
    patchTab(tab.id, () => ({
      activeHost: null,
      sessionId: null,
      security: null,
      remote: { path: '/', entries: [], loading: false, error: null },
      remoteHist: { stack: ['/'], index: 0 },
    }));
    toast.success('Disconnected.');
  };

  const handleSaveHost = async (host: HostConfig) => {
    await window.sftpApi.hosts.save(host);
    refreshHosts();
    toast.success('Connection saved.');
  };

  const finishSetup = (preferences: FileSettings) => {
    setSettings((current) => ({ ...current, ...preferences, setupCompleted: true }));
    playSetupCue(1.55);
    setSetupPhase('finishing');
  };

  const finishSetupWithoutServer = async (preferences: FileSettings) => {
    await window.sftpApi.finishSetupWithoutServer(preferences);
    finishSetup(preferences);
  };

  const connectSetupServer = async (draft: HostConfig, preferences: FileSettings) => {
    const { host, sessionId, security, entries } = await window.sftpApi.sftp.connectAndSave(draft, preferences);
    const active = activeTabRef.current;
    const tabId = active.sessionId ? addTab().id : active.id;
    const path = host.remotePath || '/';
    setSetupLanding({ tabId, path });
    setHosts((current) => [...current.filter((saved) => saved.id !== host.id), host]);
    patchTab(tabId, () => ({
      activeHost: host,
      sessionId,
      security: security ?? null,
      remote: { path, entries, loading: false, error: null },
      remoteHist: { stack: [path], index: 0 },
    }));
    finishSetup(preferences);
  };

  const handleDeleteHost = async (host: HostConfig) => {
    const confirmed = await askConfirm({
      title: `Delete server “${host.label}”?`,
      text: 'The saved connection will be deleted. Files on the server will not change.',
      actionLabel: 'Delete',
    });
    if (!confirmed) return;
    try {
      await window.sftpApi.hosts.delete(host.id);
      toast.success('Connection deleted.');
    } catch (error) {
      toast.error(error);
      return;
    }
    for (const tab of tabsRef.current) {
      if (tab.activeHost?.id === host.id) {
        if (tab.sessionId) await window.sftpApi.sftp.disconnect(tab.sessionId).catch(() => {});
        patchTab(tab.id, () => ({
          activeHost: null,
          sessionId: null,
          security: null,
          remote: { path: '/', entries: [], loading: false, error: null },
          remoteHist: { stack: ['/'], index: 0 },
        }));
      }
    }
    refreshHosts();
  };

  const updateSettings = (patch: Partial<AppSettings>) => {
    window.sftpApi.settings.set(patch).then(setSettings).catch(toast.error);
  };

  /** Honours the "confirm before delete" setting. */
  const confirmDelete = async (title: string, place: 'from this computer' | 'from the server') =>
    !settings.confirmDelete || askConfirm({
      title,
      text: `Deleting ${place} cannot be undone.`,
      actionLabel: 'Delete',
    });

  const startSplitDrag = (e: React.MouseEvent) => {
    e.preventDefault();
    const row = panesRowRef.current;
    if (!row) return;
    const rect = row.getBoundingClientRect();
    let nextPct = splitPct;
    let frame = 0;
    const onMove = (ev: MouseEvent) => {
      nextPct = Math.min(80, Math.max(20, ((ev.clientX - rect.left) / rect.width) * 100));
      if (!frame) frame = requestAnimationFrame(() => {
        frame = 0;
        row.style.setProperty('--local-pane', `${nextPct}%`);
      });
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      if (frame) cancelAnimationFrame(frame);
      row.style.setProperty('--local-pane', `${nextPct}%`);
      setSplitPct(nextPct);
      document.body.classList.remove('col-resizing');
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
    document.body.classList.add('col-resizing');
  };

  const handleLocalDrop = async (payload: DragPayload) => {
    const destTab = activeTabRef.current;
    const sourceTab = tabsRef.current.find((t) => t.id === payload.tabId);
    if (!sourceTab) return;
    if (payload.side === 'remote' && !sourceTab.sessionId) return;

    // Skip no-op self-drops (dragging within the same folder), then confirm any
    // name collisions with what's already in the destination.
    const candidates = payload.entries.filter(
      (entry) => !(payload.side === 'local' && entry.path === localJoin(destTab.local.path, entry.name)),
    );
    const existing = new Set(destTab.local.entries.map((e) => e.name));
    const jobs = await resolveOverwrites(candidates, existing);
    if (!jobs || jobs.length === 0) return;

    // Only server→local downloads report progress in the queue, so only those
    // feed the batch counter (local→local copies have no progress UI).
    if (payload.side === 'remote') beginBatch(jobs.length);
    for (const entry of jobs) {
      const destPath = localJoin(destTab.local.path, entry.name);
      if (payload.side === 'local') {
        await window.sftpApi.local.copyEntry(entry.path, destPath);
      } else {
        const key = JSON.stringify([entry.path, destPath]);
        transferOrigins.current.set(key, { tabId: payload.tabId, side: 'remote' });
        try {
          await window.sftpApi.sftp.downloadEntry(sourceTab.sessionId!, entry.path, destPath, entry.name, entry.isDirectory);
        } finally {
          transferOrigins.current.delete(key);
          finishBatchOne();
        }
      }
    }
    loadLocal(destTab.id, destTab.local.path);
  };

  const handleRemoteDrop = async (payload: DragPayload) => {
    const destTab = activeTabRef.current;
    const sourceTab = tabsRef.current.find((t) => t.id === payload.tabId);
    if (!sourceTab || !destTab.sessionId) return;
    if (payload.side === 'remote' && !sourceTab.sessionId) return;

    // Drop the no-op self-copies up front, then confirm any name collisions
    // with the remote destination before overwriting.
    const candidates = payload.entries.filter(
      (entry) =>
        !(
          payload.side === 'remote' &&
          sourceTab.sessionId === destTab.sessionId &&
          entry.path === posixJoin(destTab.remote.path, entry.name)
        ),
    );
    const existing = new Set(destTab.remote.entries.map((e) => e.name));
    const jobs = await resolveOverwrites(candidates, existing);
    if (!jobs || jobs.length === 0) return;
    beginBatch(jobs.length);
    for (const entry of jobs) {
      const destPath = posixJoin(destTab.remote.path, entry.name);
      const key = JSON.stringify([entry.path, destPath]);
      transferOrigins.current.set(key, { tabId: payload.tabId, side: payload.side });
      try {
        if (payload.side === 'local') {
          await window.sftpApi.sftp.uploadEntry(destTab.sessionId, entry.path, destPath, entry.name);
        } else {
          await window.sftpApi.sftp.copyRemoteEntry(
            sourceTab.sessionId!,
            entry.path,
            destTab.sessionId,
            destPath,
            entry.name,
            entry.isDirectory,
          );
        }
      } finally {
        transferOrigins.current.delete(key);
        finishBatchOne();
      }
    }
    loadRemote(destTab.id, destTab.sessionId, destTab.remote.path);
  };

  const pickUploadFiles = async () => {
    if (uploadPickerOpen.current) return;
    const destination = activeTabRef.current;
    uploadPickerOpen.current = true;
    let entries: FileEntry[];
    try {
      entries = await window.sftpApi.dialogs.pickLocalFiles();
    } finally {
      uploadPickerOpen.current = false;
    }
    if (entries.length === 0) return;
    const current = activeTabRef.current;
    if (current.id !== destination.id || current.sessionId !== destination.sessionId || current.remote.path !== destination.remote.path) {
      toast.error('The upload destination changed. Choose the files again.');
      return;
    }
    await handleRemoteDrop({ tabId: current.id, side: 'local', entries });
  };

  const { local, remote, sessionId, activeHost, security } = activeTab;
  const disconnecting = disconnectingTabs.has(activeTab.id);
  const spotlight = firstTransfer?.origin?.tabId === activeTab.id ? firstTransfer : null;

  return (
    <div className="app-backdrop" data-setup-phase={setupPhase}>
      <div className="app-window" ref={workspaceRef}>
        <div className="body-grid">
          <Sidebar
            hosts={hosts}
            activeHostId={activeHost?.id ?? null}
            connectedHostIds={new Set(tabs.flatMap((tab) => tab.sessionId && tab.activeHost ? [tab.activeHost.id] : []))}
            connectingHostId={connecting?.hostId ?? null}
            onConnect={handleConnect}
            onAdd={() => setDialogHost('new')}
            onEdit={(host) => setDialogHost(host)}
            onDelete={handleDeleteHost}
            onOpenSettings={() => setShowSettings(true)}
          />

          <div className="main-area">
            <div className="tab-bar" data-tauri-drag-region>
              <div className="tab-controls">
                <div className="tab-strip" role="group" aria-label="Workspace tabs">
                  <div className="tab-track">
                    <span ref={tabIndicatorRef} className="tab-indicator" aria-hidden="true" />
                    {tabs.map((tab) => {
                      const selected = tab.id === activeTabId;
                      const label = tab.activeHost?.label ?? 'New tab';
                      const Icon = tab.activeHost ? Server : Monitor;
                      const connection = tab.activeHost && (tab.sessionId ? 'Connected' : 'Disconnected');
                      const location = tab.activeHost
                        ? `${tab.activeHost.username}@${tab.activeHost.address}`
                        : tab.local.path;
                      return (
                        <div
                          key={tab.id}
                          className={`tab${selected ? ' active' : ''}`}
                          onDragEnter={() => selectTab(tab.id, false)}
                          onDragOver={(event) => event.preventDefault()}
                          onMouseDown={(event) => {
                            if (event.button !== 1) return;
                            event.preventDefault();
                            closeTab(tab.id, event.currentTarget);
                          }}
                        >
                          <button
                            type="button"
                            className="tab-select"
                            ref={selected ? activeTabButtonRef : undefined}
                            aria-pressed={selected}
                            aria-label={connection ? `${label}, ${connection}` : label}
                            title={connection ? `${location} · ${connection}` : location || label}
                            onClick={() => selectTab(tab.id, true)}
                          >
                            <span className="tab-icon" aria-hidden="true">
                              <Icon size={15} strokeWidth={1.7} />
                            </span>
                            <span className="tab-text">
                              <span className="tab-label">{label}</span>
                              {location && (
                                <span className="tab-location">
                                  {tab.sessionId && <span className="tab-dot" aria-hidden="true" />}
                                  <span>{location}</span>
                                </span>
                              )}
                            </span>
                          </button>
                          <button
                            type="button"
                            className="tab-close"
                            title="Close tab"
                            aria-label={`Close ${label}`}
                            onClick={(event) => {
                              closeTab(tab.id, event.currentTarget.parentElement, event.detail === 0);
                            }}
                          >
                            <IconX size={14} />
                          </button>
                        </div>
                      );
                    })}
                  </div>
                </div>
                <button type="button" className="tab-new" title="New tab" aria-label="Add tab" onClick={addTab}>
                  <IconPlus size={17} />
                </button>
              </div>

              <Horizon />
              {sessionId && (
                <div className="tab-connection">
                  {security && (
                    <div
                      className="security-pill"
                      title={`Encrypted connection\nKey exchange: ${security.kex}\nCipher: ${security.cipher}\nServer key: ${security.hostKeyType}`}
                    >
                      <IconShield size={15} />
                      <span className="security-pill-title">Secured</span>
                      <span className="security-pill-sub">
                        {shortAlgorithm(security.kex)} · {shortAlgorithm(security.cipher)}
                      </span>
                    </div>
                  )}
                  <BandwidthDisplay />
                  {activeHost && (
                    <button type="button" className="disconnect-btn" onClick={handleDisconnect} disabled={disconnecting}>
                      {disconnecting ? 'Disconnecting…' : 'Disconnect'}
                    </button>
                  )}
                </div>
              )}
            </div>

            <div
              className="panes-row"
              ref={panesRowRef}
              style={{ '--local-pane': `${splitPct}%` } as React.CSSProperties}
            >
              <FilePane
                tabId={activeTab.id}
                side="local"
                spotlightPath={spotlight?.origin?.side === 'local' ? spotlight.path : undefined}
                title="Local"
                currentPath={local.path}
                entries={local.entries}
                loading={local.loading}
                error={local.error}
                drives={drives}
                onSelectDrive={(drive) => navigateLocal(drive)}
                onNavigate={(path) => navigateLocal(path)}
                onEnterDir={(entry) => navigateLocal(entry.path)}
                canGoBack={activeTab.localHist.index > 0}
                canGoForward={activeTab.localHist.index < activeTab.localHist.stack.length - 1}
                onGoBack={goLocalBack}
                onGoForward={goLocalForward}
                onRefresh={() => loadLocal(activeTab.id, local.path)}
                onPaneMouseEnter={setActiveLocalPane}
                settings={settings}
                transferLabel="Upload to server"
                onTransfer={(entry) => handleRemoteDrop({ tabId: activeTab.id, side: 'local', entries: [entry] })}
                onNewFolder={async (name) => {
                  await window.sftpApi.local.mkdir(`${local.path}\\${name}`);
                  loadLocal(activeTab.id, local.path);
                  toast.success('Folder created.');
                }}
                onNewFile={async (name) => {
                  await window.sftpApi.local.createFile(`${local.path}\\${name}`);
                  loadLocal(activeTab.id, local.path);
                  toast.success('File created.');
                }}
                onDelete={async (entry) => {
                  if (!(await confirmDelete(`Delete “${entry.name}”?`, 'from this computer'))) return;
                  await window.sftpApi.local.delete(entry.path);
                  loadLocal(activeTab.id, local.path);
                  toast.success('Deleted.');
                }}
                onDeleteMany={async (ents) => {
                  if (!(await confirmDelete(`Delete ${ents.length} selected items?`, 'from this computer'))) return;
                  for (const entry of ents) await window.sftpApi.local.delete(entry.path);
                  loadLocal(activeTab.id, local.path);
                  toast.success(`Deleted ${ents.length} items.`);
                }}
                onRename={async (entry, newName) => {
                  const dir = entry.path.slice(0, entry.path.length - entry.name.length);
                  await window.sftpApi.local.rename(entry.path, `${dir}${newName}`);
                  loadLocal(activeTab.id, local.path);
                  toast.success('Renamed.');
                }}
                onDropFromOther={handleLocalDrop}
              />
              <div
                className="pane-divider"
                title="Drag to resize the panes"
                onMouseDown={startSplitDrag}
                onDoubleClick={() => setSplitPct(50)}
              />
              <FilePane
                tabId={activeTab.id}
                side="remote"
                spotlightPath={spotlight?.origin?.side === 'remote' ? spotlight.path : undefined}
                revealEntries={!showSetup && setupLanding?.tabId === activeTab.id && setupLanding.path === remote.path}
                onUploadFiles={sessionId ? pickUploadFiles : undefined}
                title="Server"
                currentPath={remote.path}
                entries={remote.entries}
                loading={remote.loading}
                error={remote.error}
                disabled={!sessionId}
                connecting={connecting?.tabId === activeTab.id}
                sessionId={sessionId}
                onNavigate={(path) => navigateRemote(path)}
                onEnterDir={(entry) => navigateRemote(entry.path)}
                canGoBack={activeTab.remoteHist.index > 0}
                canGoForward={activeTab.remoteHist.index < activeTab.remoteHist.stack.length - 1}
                onGoBack={goRemoteBack}
                onGoForward={goRemoteForward}
                onRefresh={() => sessionId && loadRemote(activeTab.id, sessionId, remote.path)}
                onPaneMouseEnter={setActiveRemotePane}
                settings={settings}
                transferLabel="Download"
                onTransfer={(entry) => handleLocalDrop({ tabId: activeTab.id, side: 'remote', entries: [entry] })}
                onNewFolder={async (name) => {
                  if (!sessionId) return;
                  await window.sftpApi.sftp.mkdir(sessionId, posixJoin(remote.path, name));
                  loadRemote(activeTab.id, sessionId, remote.path);
                  toast.success('Folder created on the server.');
                }}
                onNewFile={async (name) => {
                  if (!sessionId) return;
                  await window.sftpApi.sftp.createFile(sessionId, posixJoin(remote.path, name));
                  loadRemote(activeTab.id, sessionId, remote.path);
                  toast.success('File created on the server.');
                }}
                onDelete={async (entry) => {
                  if (!sessionId) return;
                  if (!(await confirmDelete(`Delete “${entry.name}”?`, 'from the server'))) return;
                  await window.sftpApi.sftp.delete(sessionId, entry);
                  loadRemote(activeTab.id, sessionId, remote.path);
                  toast.success('Deleted.');
                }}
                onDeleteMany={async (ents) => {
                  if (!sessionId) return;
                  if (!(await confirmDelete(`Delete ${ents.length} selected items?`, 'from the server'))) return;
                  for (const entry of ents) await window.sftpApi.sftp.delete(sessionId, entry);
                  loadRemote(activeTab.id, sessionId, remote.path);
                  toast.success(`Deleted ${ents.length} items.`);
                }}
                onRename={async (entry, newName) => {
                  if (!sessionId) return;
                  await window.sftpApi.sftp.rename(sessionId, entry.path, posixJoin(posixDirname(entry.path), newName));
                  loadRemote(activeTab.id, sessionId, remote.path);
                  toast.success('Renamed on the server.');
                }}
                onDropFromOther={handleRemoteDrop}
              />
            </div>

            <TransferBar batch={batch} firstTransferId={firstTransfer?.id} onProgress={onTransferProgress} />
          </div>
        </div>

        <div className="status-bar">
          <div className="status-connected">
            <span className={`status-dot ${sessionId ? 'online' : 'offline'}`} />
            {sessionId && activeHost ? (
              <span>
                Connected: <span className="status-host">{activeHost.username}@{activeHost.address}:{activeHost.port}</span>
              </span>
            ) : (
              <span>Not connected</span>
            )}
          </div>
          <div className="status-bar-spacer" />
          <span className="status-selection">
            Local: {local.entries.length} · Server: {sessionId ? remote.entries.length : '—'}
          </span>
        </div>
      </div>

      {(setupPhase === 'ready' || setupPhase === 'finishing') && (
        <HostDialog
          initial={null}
          setup={{
            phase: setupPhase,
            preferences: settings,
            includeServer: !setupHasSavedHosts,
            onFinishWithoutServer: finishSetupWithoutServer,
          }}
          onClose={() => setSetupPhase('complete')}
          onSave={connectSetupServer}
        />
      )}

      {dialogHost && (
        <HostDialog
          initial={dialogHost === 'new' ? null : dialogHost}
          onClose={() => setDialogHost(null)}
          onSave={handleSaveHost}
        />
      )}

      {showSettings && (
        <SettingsDialog
          settings={settings}
          updateState={updateState}
          onChange={updateSettings}
          onCheckUpdates={() => { void window.sftpApi.updates.check().catch(toast.error); }}
          onInstallUpdate={() => { void window.sftpApi.updates.install().catch(toast.error); }}
          onClose={() => setShowSettings(false)}
        />
      )}

      {confirmAsk && <ConfirmDialog {...confirmAsk} onDecide={decideConfirm} />}

      {overwriteAsk && (
        <OverwriteDialog name={overwriteAsk.name} multiple={overwriteAsk.multiple} onDecide={decideOverwrite} />
      )}
      {(setupPhase === 'loading' || setupPhase === 'ordinary' || setupPhase === 'intro') && (
        <BootSplash mode={setupPhase === 'ordinary' ? 'normal' : setupPhase === 'intro' ? 'setup' : 'loading'} onSetupReady={finishIntro} />
      )}
    </div>
  );
}
