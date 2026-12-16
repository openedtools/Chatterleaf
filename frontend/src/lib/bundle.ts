import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';

/** What to copy or export: every meeting in a folder, or one meeting. */
export type BundleTarget = { folderId: string } | { meetingId: string };

interface BundleText { text: string; words: number; meetings: number }
interface BundleSaved { words: number; meetings: number; name: string }

const count = (r: { words: number; meetings: number }) =>
  `${r.meetings === 1 ? '1 meeting' : `${r.meetings.toLocaleString()} meetings`}, about ${r.words.toLocaleString()} words`;

const failed = (title: string, error: unknown) =>
  toast.error(title, { description: error instanceof Error ? error.message : String(error) });

/**
 * Copies text that is still being gathered. Handing the clipboard a promise keeps the click's
 * permission while a large folder is read; a webview without that support waits first.
 */
async function copyWhenReady(text: Promise<string>): Promise<void> {
  if (typeof ClipboardItem !== 'undefined' && navigator.clipboard.write) {
    const blob = text.then((t) => new Blob([t], { type: 'text/plain' }));
    blob.catch(() => {});
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'text/plain': blob })]);
      return;
    } catch {
      // Falls through: either the text failed, which the await below reports, or this is unsupported
    }
  }
  await navigator.clipboard.writeText(await text);
}

export async function copyForAI(target: BundleTarget): Promise<void> {
  const gathered = invoke<BundleText>('api_bundle_text', { ...target });
  try {
    await copyWhenReady(gathered.then((r) => r.text));
    toast.success(`Copied ${count(await gathered)}`, { description: 'Paste it into any AI chat. For a lot of words, exporting one file and attaching it works better.' });
  } catch (error) {
    failed('Nothing was copied', error);
  }
}

async function save(command: string, target: BundleTarget): Promise<void> {
  try {
    const saved = await invoke<BundleSaved | null>(command, { ...target });
    if (saved) toast.success(`Saved ${saved.name}`, { description: count(saved) });
  } catch (error) {
    failed('Nothing was exported', error);
  }
}

export const exportOneFile = (target: BundleTarget) => save('api_bundle_save_file', target);
export const exportEachFile = (folderId: string) => save('api_bundle_save_each', { folderId });

/** True when meetings are also kept as Markdown files, so a folder has files to show. */
export async function savesMarkdownFiles(): Promise<boolean> {
  try {
    return (await invoke<{ enabled: boolean }>('api_markdown_export_status')).enabled;
  } catch {
    return false;
  }
}

export async function showFiles(folderId: string): Promise<void> {
  try {
    await invoke('api_show_exported_folder', { folderId });
  } catch (error) {
    failed('Could not show the files', error);
  }
}
