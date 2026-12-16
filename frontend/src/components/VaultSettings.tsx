'use client';

import { MoreAbout } from './MoreAbout';
import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Cloud, FolderOpen, RefreshCw, Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { askConfirm } from '@/lib/confirm';
import { findLibrary, joinLibrary } from '@/lib/joinLibrary';
import { listen } from '@tauri-apps/api/event';
import { describePreview, syncLine, type VaultPreview, type VaultReport, type VaultStatus } from '@/lib/vault';
import { Switch } from './ui/switch';

const buttonClass =
  'flex items-center gap-2 min-h-9 px-4 rounded-control border text-sm transition-colors bg-surface border-line-strong text-ink hover:bg-surface-hover disabled:opacity-60';
const primaryClass =
  'flex items-center gap-2 min-h-9 px-4 rounded-control border text-sm transition-colors bg-accent-strong border-accent-strong text-on-accent hover:opacity-90 disabled:opacity-60';

function when(iso: string | null): string {
  if (!iso) return 'not yet';
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? 'not yet' : date.toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

/** Sync your devices (spec F-SYNC-1, 2, 3, 5, 9 and 11; plan Phase F). */
export function VaultSettings() {
  const [status, setStatus] = useState<VaultStatus | null>(null);
  const [busy, setBusy] = useState(false);
  // A library already in iCloud Drive is offered, not left to be found
  const [found, setFound] = useState<VaultPreview | null>(null);

  const refresh = useCallback(async () => {
    try {
      setStatus(await invoke<VaultStatus>('api_vault_status'));
    } catch (error) {
      console.error('Could not read the vault status:', error);
    }
  }, []);

  useEffect(() => {
    refresh();
    let stop: (() => void) | undefined;
    let gone = false;
    listen('vault-synced', () => refresh()).then((u) => (gone ? u() : (stop = u))).catch(() => {});
    return () => { gone = true; stop?.(); };
  }, [refresh]);

  useEffect(() => {
    let gone = false;
    findLibrary(status).then((p) => !gone && setFound(p));
    return () => { gone = true; };
  }, [status]);

  const turnOn = async (folder: string) => {
    setBusy(true);
    const next = await joinLibrary(folder);
    if (next) {
      setStatus(next);
      setTimeout(refresh, 3000);
    }
    setBusy(false);
  };

  const choose = async () => {
    try {
      const picked = await invoke<string | null>('api_vault_pick_folder');
      if (picked) await turnOn(picked);
    } catch (error) {
      toast.error('Could not open the folder picker', { description: String(error) });
    }
  };

  const turnOff = async () => {
    try {
      setStatus(await invoke<VaultStatus>('api_vault_disable'));
      toast.success('Sync is off', { description: 'Your meetings stay here, and the files stay in the folder.' });
    } catch (error) {
      toast.error('Could not turn sync off', { description: String(error) });
    }
  };

  const exportNow = async () => {
    setBusy(true);
    try {
      const report = await invoke<VaultReport>('api_vault_export_now');
      toast.success(report.verified === false ? 'Some files are not saved yet' : 'Up to date');
      await refresh();
    } catch (error) {
      toast.error('Sync did not finish', { description: String(error) });
    } finally {
      setBusy(false);
    }
  };

  const removeFiles = async () => {
    const yes = await askConfirm({
      title: "Remove this computer's files from the folder?",
      body: "This removes the files this computer wrote and turns sync off here. Other devices stop showing this computer's meetings. Other devices' files stay, and so do your meetings in Chatterleaf.",
      confirmLabel: 'Remove the files',
    });
    if (!yes) return;
    setBusy(true);
    try {
      const report = await invoke<{ removed: number; kept: number }>('api_vault_remove_files');
      toast.success(`Removed ${report.removed} file${report.removed === 1 ? '' : 's'}`, {
        description: report.kept ? `${report.kept} changed in the folder since were left in place.` : undefined,
      });
      await refresh();
    } catch (error) {
      toast.error('Could not remove the files', { description: String(error) });
    } finally {
      setBusy(false);
    }
  };

  if (!status) return null;
  const report = status.last_report;
  const devices = status.devices ?? [];

  return (
    <section aria-labelledby="vault-title" className="space-y-4 p-6 bg-paper rounded-card border border-line">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h3 id="vault-title" className="text-lg font-semibold text-ink mb-1">Sync your devices</h3>
          <p className="text-sm text-ink-muted">See the same meetings and folders on your Mac, PC, iPhone and iPad.</p>
          <MoreAbout>
            <p>Every device shows every meeting. Move and rename a meeting anywhere. Its transcript, notes and summary are changed on the device that recorded it, so two devices never disagree. Audio stays where it was recorded.</p>
            <p>iCloud Drive works with the iPhone app. Another shared folder can work between computers, but we have not tested it.</p>
          </MoreAbout>
        </div>
        {status.enabled && <Switch aria-label="Sync your devices" checked onCheckedChange={(on) => !on && turnOff()} />}
      </div>

      {!status.enabled && (
        <div className="space-y-3">
          {found && (
            <div role="status" className="rounded-control border border-accent bg-accent-tint p-3 text-sm text-ink">
              <p className="font-semibold">Found your Chatterleaf library in iCloud Drive</p>
              <p className="whitespace-pre-line">{describePreview(found)}</p>
            </div>
          )}
          {status.folder && (
            <div className="flex flex-wrap items-center gap-2">
              <p className="text-sm text-ink-muted">Off. Files already written stay in {status.folder}.</p>
              <button type="button" className={buttonClass} disabled={busy} onClick={removeFiles}>
                <Trash2 className="w-4 h-4" aria-hidden="true" />
                Remove this computer's files
              </button>
            </div>
          )}
          <div className="flex flex-wrap gap-2">
            {status.suggested_folder && (
              <button type="button" className={primaryClass} disabled={busy} onClick={() => turnOn(status.suggested_folder!)}>
                <Cloud className="w-4 h-4" aria-hidden="true" />
                {found ? 'Join' : 'Turn on sync'}
              </button>
            )}
            <button type="button" className={buttonClass} disabled={busy} onClick={choose}>
              <FolderOpen className="w-4 h-4" aria-hidden="true" />
              Use another folder
            </button>
          </div>
          {status.suggested_folder && <p className="text-xs text-ink-muted">iCloud Drive: {status.suggested_folder}</p>}
        </div>
      )}

      {status.enabled && (
        <div className="space-y-3">
          <p className="text-sm font-semibold text-ink" data-testid="sync-line">{syncLine(status)}</p>
          <p className="text-sm text-ink-muted">
            Last synced {when(status.last_export_at)}.{devices.length > 0 && ` With ${devices.join(', ')}.`}
          </p>
          <p className="text-sm text-ink-muted">
            Folder: <span className="break-all">{status.folder}</span>
          </p>
          {report && report.changed_in_vault > 0 && (
            <p role="status" className="text-sm text-ink rounded-control border border-warning bg-warning-tint p-3">
              {report.changed_in_vault} file{report.changed_in_vault === 1 ? ' was' : 's were'} changed in the folder since Chatterleaf wrote {report.changed_in_vault === 1 ? 'it' : 'them'}, so Chatterleaf left {report.changed_in_vault === 1 ? 'it' : 'them'} alone.
            </p>
          )}
          {status.long_path && (
            <p role="status" className="text-sm text-ink rounded-control border border-warning bg-warning-tint p-3">
              This folder's path is long. Windows limits paths to 260 characters, so a shorter folder is safer.
            </p>
          )}
          <p className="text-xs text-ink-muted">Audio is never put in this folder.</p>
          <MoreAbout className="text-xs">
            <p>For iCloud Drive on Windows, right-click the folder and choose Always keep on this device.</p>
          </MoreAbout>
          <div className="flex flex-wrap gap-2">
            <button type="button" className={buttonClass} disabled={busy} onClick={exportNow}>
              <RefreshCw className="w-4 h-4" aria-hidden="true" />
              Sync now
            </button>
            <button type="button" className={buttonClass} disabled={busy} onClick={choose}>
              <FolderOpen className="w-4 h-4" aria-hidden="true" />
              Change folder
            </button>
            <button type="button" className={buttonClass} disabled={busy} onClick={removeFiles}>
              <Trash2 className="w-4 h-4" aria-hidden="true" />
              Remove this computer's files
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
