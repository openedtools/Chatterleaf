import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { askConfirm } from './confirm';
import { describePreview, VAULT_DISCLOSURE, type VaultPreview, type VaultStatus } from './vault';

/**
 * Turns sync on with `folder`, or joins the library already in it. Nothing is written until the
 * person has read what it does and said yes (F-SYNC-1, F-SYNC-2). Null when it did not happen.
 */
export async function joinLibrary(folder: string): Promise<VaultStatus | null> {
  try {
    const preview = await invoke<VaultPreview>('api_vault_preview', { folder });
    const yes = await askConfirm({
      title: preview?.found ? 'Join this Chatterleaf library?' : 'Turn on sync?',
      body: [folder, preview ? describePreview(preview) : '', VAULT_DISCLOSURE].filter(Boolean).join('\n\n'),
      confirmLabel: preview?.found ? 'Join' : 'Turn on sync',
    });
    if (!yes) return null;
    const status = await invoke<VaultStatus>('api_vault_enable', { folder });
    toast.success('Sync is on', { description: 'Your meetings are syncing in the background.' });
    return status;
  } catch (error) {
    toast.error('Could not use that folder', { description: String(error) });
    return null;
  }
}

/** The library waiting in iCloud Drive while sync is off here, or null. */
export async function findLibrary(status: VaultStatus | null): Promise<VaultPreview | null> {
  if (!status || status.enabled || !status.suggested_folder) return null;
  try {
    const preview = await invoke<VaultPreview>('api_vault_preview', { folder: status.suggested_folder });
    return preview?.found ? preview : null;
  } catch {
    return null;
  }
}
