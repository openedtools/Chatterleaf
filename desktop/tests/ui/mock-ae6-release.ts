// Stands in for the AE6 commands (updates, About's texts, the app's version) on top of mockCore:
// it answers through `window.__more`, handing anything else to whatever answered before it.
// `window.__ae6Release` lists what was asked and lets a test set what installing does.

import type { Page } from '@playwright/test';

export type Ae6ReleaseState = {
  calls: { cmd: string; args: unknown }[];
  /** Why installing is refused now (a recording), or null */
  blocked: string | null;
  /** What the install answers with when it fails */
  installError: string | null;
};

export async function mockAe6Release(page: Page, { version = '0.15.0' }: { version?: string } = {}) {
  await page.addInitScript(
    ({ version }) => {
      type More = (cmd: string, args: Record<string, unknown>, core: unknown) => [unknown] | undefined;
      const w = window as unknown as { __more?: More; __ae6Release: Ae6ReleaseState };
      const state: Ae6ReleaseState = { calls: [], blocked: null, installError: null };
      w.__ae6Release = state;
      const before = w.__more;
      w.__more = (cmd, args, core) => {
        switch (cmd) {
          case 'plugin:app|version':
            return [version];
          case 'update_blocked':
            state.calls.push({ cmd, args });
            return [state.blocked];
          case 'update_install':
            state.calls.push({ cmd, args });
            if (state.installError) throw new Error(state.installError);
            return [null];
          case 'about_texts':
            return [{ licence: 'GNU AFFERO GENERAL PUBLIC LICENSE\nVersion 3 (a made-up excerpt)', notices: 'Third-party notices\nMIT License (a made-up excerpt)' }];
          default:
            return before?.(cmd, args, core);
        }
      };
    },
    { version },
  );
}
