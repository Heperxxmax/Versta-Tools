import { LoaderCircle, Pencil, Plus, Server, Settings2, Trash2 } from 'lucide-react';
import type { CSSProperties } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { HostConfig } from '../../shared/types';

interface Props {
  hosts: HostConfig[];
  activeHostId: string | null;
  connectedHostIds: ReadonlySet<string>;
  connectingHostId: string | null;
  onConnect: (host: HostConfig) => void;
  onAdd: () => void;
  onEdit: (host: HostConfig) => void;
  onDelete: (host: HostConfig) => void;
  onOpenSettings: () => void;
}

export function Sidebar({ hosts, activeHostId, connectedHostIds, connectingHostId, onConnect, onAdd, onEdit, onDelete, onOpenSettings }: Props) {
  return (
    <aside className="sidebar">
      {navigator.userAgent.includes('Windows') && (
        <div className="workspace-title" data-tauri-drag-region>
          <div className="workspace-controls" role="group" aria-label="Window controls">
            <button type="button" className="close-window" aria-label="Close window" onClick={() => getCurrentWindow().close()} />
            <button type="button" className="minimize-window" aria-label="Minimize window" onClick={() => getCurrentWindow().minimize()} />
            <button type="button" className="zoom-window" aria-label="Maximize or restore window" onClick={() => getCurrentWindow().toggleMaximize()} />
          </div>
          Versta SFTP
        </div>
      )}
      <header className="saved-heading">
        <div className="saved-title">
          <h2 id="saved-connections-title">Saved connections</h2>
          <span className="saved-count" aria-label={`${hosts.length} saved connections`}>{hosts.length}</span>
        </div>
        <button type="button" className="btn saved-add" onClick={onAdd}>
          <Plus size={16} aria-hidden="true" />
          <span>Add server</span>
        </button>
      </header>

      <div className="host-list">
        {hosts.length === 0 ? (
          <div className="settings-group saved-empty">
            <span className="settings-header-icon" aria-hidden="true"><Server size={18} /></span>
            <strong>No saved connections</strong>
            <span>Add an SFTP server to start transferring files.</span>
          </div>
        ) : (
          <ul className="settings-group saved-list" aria-labelledby="saved-connections-title">
            {hosts.map((host) => {
              const isActive = host.id === activeHostId;
              const isConnected = connectedHostIds.has(host.id);
              const isConnecting = !isConnected && host.id === connectingHostId;
              const status = isConnecting ? 'connecting' : isConnected ? 'connected' : 'disconnected';
              const endpoint = `${host.username}@${host.address.includes(':') ? `[${host.address}]` : host.address}:${host.port}`;
              return (
                <li key={host.id} className="saved-row" data-status={status}>
                  <button
                    type="button"
                    className="saved-connect"
                    title={endpoint}
                    aria-label={`Connect to ${host.label} (${endpoint})`}
                    aria-current={isActive ? 'true' : undefined}
                    onClick={() => onConnect(host)}
                    onDoubleClick={() => onEdit(host)}
                  >
                    <span className="saved-server-icon" aria-hidden="true" style={host.color ? { '--host-color': host.color } as CSSProperties : undefined}>
                      {isConnecting ? <LoaderCircle size={16} className="connection-check-spinner" /> : <Server size={16} />}
                    </span>
                    <span className="saved-identity">
                      <strong>{host.label}</strong>
                      <span>{endpoint}</span>
                    </span>
                  </button>
                  <span className="saved-status" role="status">
                    <span key={status}>{isConnecting ? 'Connecting…' : isConnected ? 'Connected' : 'Disconnected'}</span>
                  </span>
                  <div className="saved-actions">
                    <button type="button" className="icon-btn" title="Edit server" aria-label={`Edit ${host.label}`} onClick={() => onEdit(host)}><Pencil size={14} /></button>
                    <button type="button" className="icon-btn danger" title="Delete server" aria-label={`Delete ${host.label}`} onClick={() => onDelete(host)}><Trash2 size={14} /></button>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </div>

      <div className="sidebar-footer">
        <button className="sidebar-settings-button" onClick={onOpenSettings}><Settings2 size={16} /><span>Settings</span></button>
      </div>
    </aside>
  );
}
