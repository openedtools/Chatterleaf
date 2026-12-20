// Stands in for the app's core in a browser: answers the commands from the fixtures, keeps the
// speech models' state in memory, and lets a test send download events
// (`window.__speech.emit(event)`) as the core would.

import type { Page } from '@playwright/test';
import library from '../fixtures/library.json' with { type: 'json' };
import models from '../fixtures/models.json' with { type: 'json' };

export async function mockCore(page: Page, { problem }: { problem?: string } = {}) {
  await page.addInitScript(
    ({ library, models, problem }) => {
      type Row = (typeof models.models)[number] & { bytes?: number };
      const view = structuredClone(models) as typeof models & { models: Row[] };
      const callbacks = new Map<number, (e: unknown) => void>();
      const listeners: { event: string; handler: number }[] = [];
      let next = 1;
      const row = (id?: string) => {
        const m = view.models.find((r) => r.id === id);
        if (!m) throw new Error(`There is no model called "${id}".`);
        return m;
      };
      const emit = (event: string, payload: unknown) => {
        for (const l of listeners.filter((l) => l.event === event)) callbacks.get(l.handler)?.({ event, id: 0, payload });
      };
      const speechEmit = (e: { model: string; state: string; done: number; total: number; message?: string | null }) => {
        const m = row(e.model);
        m.downloading = e.state === 'downloading';
        if (e.state === 'downloading') m.bytes = e.done;
        if (e.state === 'ready') m.state = 'installed';
        if (e.state === 'cancelled' || e.state === 'failed') {
          m.state = e.done > 0 ? 'partial' : 'missing';
          m.bytes = e.done;
        }
        emit('speech-download', { message: null, ...e });
      };
      (window as unknown as { __speech: unknown }).__speech = { emit: speechEmit };

      const answer = (cmd: string, args: Record<string, unknown>) => {
        switch (cmd) {
          case 'library_status':
            return problem ? { ready: false, problem } : { ready: true, problem: null };
          case 'list_meetings':
            return library.listing;
          case 'get_meeting':
            return (library.meetings as Record<string, unknown>)[(args.id as string) ?? ''] ?? null;
          case 'speech_models':
            return structuredClone(view);
          case 'speech_download': {
            const m = row(args.model as string);
            if (m.downloading) throw new Error(`${m.label} is already downloading.`);
            m.downloading = true;
            return null;
          }
          case 'speech_cancel_download': {
            const m = row(args.model as string);
            if (m.downloading) speechEmit({ model: m.id, state: 'cancelled', done: m.bytes ?? 0, total: m.size });
            return null;
          }
          case 'speech_delete_model': {
            const m = row(args.model as string);
            m.state = 'missing';
            delete m.bytes;
            return structuredClone(view);
          }
          case 'speech_select_model': {
            const m = row(args.model as string);
            if (m.state !== 'installed') throw new Error(`Download ${m.label} before choosing it.`);
            for (const r of view.models) r.chosen = r.id === m.id;
            view.engine = m.engine;
            return structuredClone(view);
          }
          case 'plugin:event|listen':
            listeners.push({ event: args.event as string, handler: args.handler as number });
            return listeners.length;
          case 'plugin:event|unlisten':
            return null;
          default:
            throw new Error(`no such command: ${cmd}`);
        }
      };
      (window as unknown as Record<string, unknown>).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
      (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
        invoke: async (cmd: string, args: Record<string, unknown>) => answer(cmd, args ?? {}),
        transformCallback: (callback: (e: unknown) => void) => {
          const id = next++;
          callbacks.set(id, callback);
          return id;
        },
        metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
      };
    },
    { library, models, problem },
  );
}
