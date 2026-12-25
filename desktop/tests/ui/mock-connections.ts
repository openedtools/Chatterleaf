// Stands in for the core's Connections commands (AE5c): sync, the Markdown export and the Claude
// connector, on top of mock-core.ts (call mockCore first). `window.__connections.calls` lists
// what was asked. Every path is made up.

import type { Page } from '@playwright/test';

export type ConnectionsMock = {
  /** Meetings that came from another device, and the device's general name */
  elsewhere?: Record<string, string>;
  /** Sync already on, as after a few runs */
  syncOn?: boolean;
  /** The iPhone keeps its library in Chatterleaf's own folder in iCloud Drive */
  phoneInICloud?: boolean;
  /** Markdown files changed in another app */
  changed?: boolean;
  /** The earlier app's state cannot be told */
  cannotTell?: boolean;
  /** The chosen folder is not a library yet */
  notLibrary?: boolean;
  /** Two changed Markdown files instead of one */
  twoChanged?: boolean;
  /** The release notes an update check finds */
  update?: { available: string; notes: string };
};

export async function mockConnections(page: Page, options: ConnectionsMock = {}) {
  await page.addInitScript((o: ConnectionsMock) => {
    const w = window as unknown as Record<string, unknown> & { __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> } };
    const inner = w.__TAURI_INTERNALS__.invoke;
    const calls: { cmd: string; args: unknown }[] = [];
    w.__connections = { calls };
    const ran = new Date(Date.now() - 2 * 60_000).toISOString();
    const report = { written: 3, unchanged: 2, changed_in_vault: 0, moved: 0, deleted: 0, failed: 0, notes: 5, people: 2, folders: 2, verified: true };
    const own = '/made/up/Library/Mobile Documents/iCloud~com~openedtools~notes/Documents';
    const sync = {
      icloud_folder: o.syncOn && o.phoneInICloud ? own : null,
      enabled: !!o.syncOn,
      folder: o.syncOn ? '/made/up/iCloud Drive/Chatterleaf' : null,
      last_run_at: o.syncOn ? ran : null,
      last_report: o.syncOn ? report : null,
      suggested_folder: o.phoneInICloud ? own : '/made/up/iCloud Drive/Chatterleaf',
      last_read: o.syncOn ? { added: 2, updated: 0, removed: 0, filed: 1, waiting: 0, skipped: 0, folders_changed: false } : null,
      last_error: o.cannotTell ? 'Paused: this app could not tell whether the earlier Chatterleaf app is open (the running programs could not be listed). If it is closed, choose Sync anyway.' : null,
      may_sync_anyway: !!o.cannotTell,
      devices: o.syncOn ? ['iPhone', 'iPad'] : [],
      long_path: false,
    };
    const markdown = {
      enabled: !!o.changed,
      folder: o.changed ? '/made/up/Notes/Meetings' : null,
      last_export_at: o.changed ? ran : null,
      exported: o.changed ? 5 : 0,
      changed: o.changed
        ? [
            { meeting_id: 'meeting-heron', title: 'Heron count', path: '/made/up/Notes/Meetings/2026-08-05 Heron count.md', state: 'edited' },
            ...(o.twoChanged ? [{ meeting_id: 'meeting-lily-pads', title: 'Lily pad survey', path: '/made/up/Notes/Meetings/2026-07-19 Lily pad survey.md', state: 'missing' }] : []),
          ]
        : [],
    };
    const config = { mcpServers: { quire: { command: '/Applications/Chatterleaf.app/Contents/MacOS/chatterleaf', args: ['--mcp'] } } };
    const connector = {
      state: 'absent',
      command: '/Applications/Chatterleaf.app/Contents/MacOS/chatterleaf',
      config: JSON.stringify(config, null, 2),
      settings_file: '/made/up/Claude/claude_desktop_config.json',
      unreadable_file: null,
      claude_desktop_found: true,
      development: false,
    };
    const answer = (cmd: string, args: Record<string, unknown>): unknown => {
      switch (cmd) {
        case 'sync_status':
          return structuredClone(sync);
        case 'sync_preview':
          return o.notLibrary ? { found: false, to_add: 0, to_share: 6, to_combine: 0, leaves_current: false, downloading: false } : { found: true, to_add: 4, to_share: 6, to_combine: 1, leaves_current: !!o.syncOn && args.folder !== sync.folder, downloading: false };
        case 'sync_turn_on':
          Object.assign(sync, { enabled: true, icloud_folder: null, folder: args.folder, last_run_at: new Date().toISOString(), last_report: report, devices: ['iPhone'] });
          return structuredClone(sync);
        case 'sync_turn_off':
          sync.enabled = false;
          return structuredClone(sync);
        case 'sync_now':
          sync.last_run_at = new Date().toISOString();
          return structuredClone(sync);
        case 'sync_anyway':
          Object.assign(sync, { last_error: null, may_sync_anyway: false, last_run_at: new Date().toISOString() });
          return structuredClone(sync);
        case 'sync_remove_files':
          Object.assign(sync, { enabled: false, folder: null });
          return { removed: 9, kept: 1 };
        case 'sync_recorded_on':
          return o.elsewhere?.[args.meetingId as string] ?? null;
        case 'choose_folder':
          return String(args.title).includes('Markdown') ? '/made/up/Notes/Meetings' : '/made/up/Shared/Chatterleaf';
        case 'markdown_status':
          return structuredClone(markdown);
        case 'markdown_turn_on':
          Object.assign(markdown, { enabled: true, folder: args.folder, exported: 5 });
          return { written: 5, unchanged: 0, changed_outside: 0, removed: 0, failed: 0 };
        case 'markdown_turn_off':
          markdown.enabled = false;
          return structuredClone(markdown);
        case 'markdown_export_all':
          return { written: 0, unchanged: 5, changed_outside: markdown.changed.length, removed: 0, failed: 0 };
        case 'markdown_replace':
          markdown.changed = markdown.changed.filter((c) => c.meeting_id !== args.meetingId);
          return structuredClone(markdown);
        case 'connector_status':
          return structuredClone(connector);
        case 'connector_add':
          connector.state = 'current';
          return structuredClone(connector);
        case 'connector_remove':
          connector.state = 'absent';
          return structuredClone(connector);
        case 'connector_test':
          return { ok: true, tools: 4, meetings: 5, message: 'The connector works: Claude can read your meetings.' };
        default:
          return undefined;
      }
    };
    w.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      const mine = answer(cmd, args ?? {});
      if (mine !== undefined) {
        calls.push({ cmd, args });
        return mine;
      }
      if (cmd === 'check_for_update' && o.update) return { current: '0.1.0', available: o.update.available, notes: o.update.notes };
      const result = (await inner(cmd, args)) as { id?: string; elsewhere?: boolean } | null;
      if (cmd === 'get_meeting' && result?.id && o.elsewhere?.[result.id]) result.elsewhere = true;
      return result;
    };
  }, options);
}
