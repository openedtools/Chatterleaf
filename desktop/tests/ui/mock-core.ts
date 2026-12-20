// Stands in for the app's core in a browser: answers the three commands from the fixture.

import type { Page } from '@playwright/test';
import library from '../fixtures/library.json' with { type: 'json' };

export async function mockCore(page: Page, { problem }: { problem?: string } = {}) {
  await page.addInitScript(
    ({ library, problem }) => {
      const answer = (cmd: string, args: { id?: string }) => {
        switch (cmd) {
          case 'library_status':
            return problem ? { ready: false, problem } : { ready: true, problem: null };
          case 'list_meetings':
            return library.listing;
          case 'get_meeting':
            return (library.meetings as Record<string, unknown>)[args.id ?? ''] ?? null;
          default:
            throw new Error(`no such command: ${cmd}`);
        }
      };
      (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
        invoke: async (cmd: string, args: { id?: string }) => answer(cmd, args),
        transformCallback: () => 0,
        metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
      };
    },
    { library, problem },
  );
}
