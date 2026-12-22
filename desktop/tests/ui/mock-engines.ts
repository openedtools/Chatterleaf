// Stands in for the core's commands of the "speech engines and settings" parity work, on top of
// mock-core.ts (and mock-ae5b.ts when used; call those first): it answers its own commands and
// hands the rest to the `window.__more` already there. `window.__engines.calls` lists what was asked.

import type { Page } from '@playwright/test';

export type EnginesMock = {
  /** The cloud service the one-time notice names */
  cloudNotice?: string;
  /** Cloud services are on from the start (as the summaries mock has it when unset) */
  cloudOn?: boolean;
};

export async function mockEngines(page: Page, options: EnginesMock = {}) {
  await page.addInitScript((o: EnginesMock) => {
    type Line = { id: string; text: string; edited_from?: string | null };
    type Core = { emit: (event: string, payload: unknown) => void; meetings: Record<string, { segments: Line[] } | undefined>; prefs: Record<string, unknown> };
    type More = (cmd: string, args: Record<string, unknown>, core: Core) => [unknown] | undefined;
    const w = window as unknown as { __more?: More; __engines: unknown };
    const before = w.__more;
    const calls: { cmd: string; args: Record<string, unknown> }[] = [];
    // Answered once, also across a reload, as the core's row is
    const NOTICE = 'mock-cloud-notice-answered';
    w.__engines = { calls };
    const service = { chosen: null as string | null, has_key: false, allow_cloud: Boolean(o.cloudOn) };
    w.__more = (cmd, args, c) => {
      switch (cmd) {
        case 'transcript_replace_everywhere': {
          calls.push({ cmd, args });
          const find = String(args.find);
          const word = new RegExp(`(?<![\\p{L}\\p{N}_])${find.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![\\p{L}\\p{N}_])`, 'gu');
          const changes = [];
          for (const l of c.meetings[args.meetingId as string]?.segments ?? []) {
            const now = l.text.replace(word, () => String(args.replace));
            if (now === l.text) continue;
            changes.push({ line_id: l.id, was: l.text, was_first: l.edited_from ?? null, now });
            l.edited_from ??= l.text;
            l.text = now;
          }
          return [changes];
        }
        case 'speech_service':
          return [{ ...service }];
        case 'speech_service_choose':
          calls.push({ cmd, args });
          if (args.service && !service.allow_cloud) throw new Error('Allow cloud services first, under Settings, Privacy.');
          service.chosen = args.service as string | null;
          return [{ ...service }];
        case 'speech_service_key':
          calls.push({ cmd, args });
          service.has_key = Boolean(String(args.key).trim());
          return [{ ...service }];
        case 'open_link':
          calls.push({ cmd, args });
          return [null];
        case 'cloud_notice':
          return [o.cloudNotice && !sessionStorage.getItem(NOTICE) ? o.cloudNotice : null];
        case 'cloud_notice_answer':
          calls.push({ cmd, args });
          sessionStorage.setItem(NOTICE, '1');
          return [null];
        case 'set_notifications_on':
          calls.push({ cmd, args });
          c.prefs.notifications = args.on;
          return [null];
        case 'set_name_format': {
          calls.push({ cmd, args });
          const kept = String(args.format).trim().replace(/\s+/g, ' ') || '{topic}';
          c.prefs.name_format = kept;
          return [kept];
        }
        case 'name_format_preview':
          return [
            (String(args.format).trim() || '{topic}')
              .replaceAll('{topic}', 'Budget review')
              .replaceAll('{date}', '2026-11-03')
              .replaceAll('{short date}', '11.03.26')
              .replaceAll('{time}', '14.05')
              .replaceAll('{folder}', 'Garden club'),
          ];
        default:
          return before?.(cmd, args, c);
      }
    };
  }, options);
}

export const engineCalls = (page: Page) => page.evaluate(() => (window as unknown as { __engines: { calls: { cmd: string; args: Record<string, unknown> }[] } }).__engines.calls);
