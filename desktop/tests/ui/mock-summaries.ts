// The parity commands for summaries and models, answered in the browser on top of mock-core.ts
// (call that first, and mock-ae5b.ts and mock-ae6.ts when a test needs them). `window.__sum`
// lists what was asked and sends events as the core would. Every name and text is made up.

import type { Page } from '@playwright/test';

type Row = { state?: string; bytes?: number; downloading?: boolean; recommended?: boolean };

export type SummariesOptions = {
  /** How the built-in models stand, by id (4B is downloaded otherwise) */
  models?: Record<string, Row>;
  /** Meetings whose summary the person pasted in */
  pasted?: string[];
  /** What each meeting's transcript is in (English otherwise) */
  found?: Record<string, { found: string; code?: string; other?: string }>;
  /** Meetings with no folder to keep a language in */
  noFolder?: string[];
  /** Recordings waiting for a summary or a name when the window opens */
  waiting?: string[];
  /** Why a name cannot be suggested */
  suggestProblem?: string;
  /** Why the test of the connection fails */
  testProblem?: string;
};

export async function mockSummaries(page: Page, options: SummariesOptions = {}) {
  await page.addInitScript((o: SummariesOptions) => {
    type Args = Record<string, unknown>;
    type Core = { emit: (event: string, payload: unknown) => void };
    type View = { provider: string | null; model: string; custom: Record<string, unknown> | null; built_in: (Row & { id: string; size_mb: number; downloaded: boolean })[] };
    const w = window as unknown as Record<string, unknown> & {
      __TAURI_INTERNALS__: { invoke: (cmd: string, args?: Args) => Promise<unknown> };
      __more?: (cmd: string, args: Args, core: Core) => [unknown] | undefined;
    };
    let core: Core | null = null;
    const before = w.__more;
    w.__more = (cmd, args, c) => {
      core = c;
      return cmd === 'mock_hello' ? [null] : before?.(cmd, args, c);
    };
    const inner = w.__TAURI_INTERNALS__.invoke;
    void inner('mock_hello', {});
    const calls: { cmd: string; args: Args }[] = [];
    const models: Record<string, Row> = { 'qwen3.5:2b': {}, 'qwen3.5:4b': { state: 'installed', recommended: true }, 'gemma3:4b': {}, 'gemma3:1b': {}, ...o.models };
    const notes: Record<string, string> = { 'qwen3.5:2b': 'Good summaries on most computers.', 'qwen3.5:4b': 'The best summaries here. Wants 16 GB of memory.', 'gemma3:4b': 'Another way of writing.', 'gemma3:1b': 'Small and quick, for older computers.' };
    const pasted = new Map<string, string | null>((o.pasted ?? []).map((id) => [id, null]));
    const language = new Map<string, string | null>();
    let waiting = o.waiting ?? [];
    let tuning: Record<string, number | null> | null = null;
    let endpoint = 'http://localhost:1234/v1';
    let format = '{topic}';
    let ollama = [
      { name: 'llama3.2:latest', size: 2_019_393_189 },
      { name: 'qwen2.5:latest', size: 4_683_087_332 },
    ];
    let ended: ((e: unknown) => void) | null = null;
    const emit = (event: string, payload: unknown) => {
      if (event === 'summary-model-download') {
        const e = payload as { model: string; state: string; done: number };
        models[e.model] = { ...models[e.model], downloading: e.state === 'downloading', state: e.state === 'ready' ? 'installed' : e.done ? 'partial' : 'missing', bytes: e.done };
      }
      core?.emit(event, payload);
    };
    w.__sum = {
      calls,
      emit,
      saved: (id: string) => {
        waiting = [...waiting, id];
        emit('recording-kept', id);
      },
      endTest: () => ended?.(null),
    };
    const example = (f: string) => {
      const parts: Record<string, string> = { topic: 'Benches by the pond', date: '2026-11-12', 'short date': '11.12.26', time: '10.00', folder: 'Garden committee' };
      return { format: f, example: f.replace(/\{([^}]+)\}/g, (all, p: string) => parts[p] ?? all) };
    };
    const show = (view: View): View => {
      const custom = view.provider === 'custom-openai' ? { endpoint, model: view.model, contextSize: tuning?.context_size ?? undefined, maxTokens: tuning?.max_tokens ?? undefined, temperature: tuning?.temperature ?? undefined, topP: tuning?.top_p ?? undefined } : view.custom;
      return { ...view, custom, built_in: view.built_in.map((m) => ({ ...m, note: notes[m.id], size: m.size_mb * 1024 * 1024, recommended: false, downloading: false, ...models[m.id], state: models[m.id].state ?? 'missing', downloaded: models[m.id].state === 'installed' })) };
    };
    const withPasted = <T extends { id: string } | null>(m: T): T => {
      if (!m || !pasted.has(m.id)) return m;
      const text = pasted.get(m.id);
      return { ...m, summary_pasted: true, ...(text ? { summary_markdown: text } : {}) };
    };
    w.__TAURI_INTERNALS__.invoke = async (cmd, args = {}) => {
      const id = (args.meetingId ?? args.id) as string;
      const keep = () => calls.push({ cmd, args: structuredClone(args) });
      switch (cmd) {
        case 'ai_settings':
        case 'ai_set_key':
        case 'ai_set_cloud':
          return show((await inner(cmd, args)) as View);
        case 'ai_choose': {
          keep();
          const c = args.choice as { endpoint?: string | null; tuning?: Record<string, number | null> | null };
          if (c.endpoint) endpoint = c.endpoint;
          if (c.tuning) tuning = c.tuning;
          return show((await inner(cmd, args)) as View);
        }
        case 'summary_write':
          keep();
          return inner(cmd, args);
        case 'get_meeting':
          return withPasted((await inner(cmd, args)) as { id: string } | null);
        case 'meeting_open': {
          const opened = (await inner(cmd, args)) as { meeting: { id: string } } | null;
          return opened && { ...opened, meeting: withPasted(opened.meeting) };
        }
        case 'summary_paste': {
          keep();
          const md = String(args.markdown).trim();
          pasted.set(id, md);
          return md;
        }
        case 'summary_language':
          return { language: language.get(id) ?? null, kept_here: !o.noFolder?.includes(id), ...(o.found?.[id] ?? { found: 'one', code: 'en' }) };
        case 'summary_set_language':
          keep();
          if (o.noFolder?.includes(id)) return false;
          language.set(id, args.language as string | null);
          return true;
        case 'summary_model_download':
          keep();
          emit('summary-model-download', { model: args.model, state: 'downloading', done: models[args.model as string].bytes ?? 0, total: 1, message: null });
          return null;
        case 'summary_model_cancel': {
          keep();
          const m = models[args.model as string];
          setTimeout(() => emit('summary-model-download', { model: args.model, state: 'cancelled', done: m.bytes ?? 0, total: 1, message: null }), 10);
          return null;
        }
        case 'summary_model_delete':
          keep();
          models[args.model as string] = { ...models[args.model as string], state: 'missing', bytes: 0 };
          return show((await inner('ai_settings', {})) as View);
        case 'ollama_models':
          return ollama;
        case 'ollama_pull':
          keep();
          emit('ollama-download', { model: args.model, state: 'downloading', done: 0, total: 0, message: null });
          return null;
        case 'ollama_pull_cancel':
          keep();
          setTimeout(() => emit('ollama-download', { model: 'tinyllama', state: 'cancelled', done: 0, total: 0, message: null }), 10);
          return true;
        case 'ollama_delete':
          keep();
          ollama = ollama.filter((m) => m.name !== args.model);
          return ollama;
        case 'ai_test':
          keep();
          if (o.testProblem) throw o.testProblem;
          return { model: 'garden-7b', seconds: 1.24 };
        case 'price_page_open':
          keep();
          return null;
        case 'model_guide':
          return {
            memory_gb: 16,
            graphics: 'apple_silicon',
            computer: 'Apple silicon, 16 GB of memory',
            summary: { id: 'qwen3.5:4b', label: 'Qwen 3.5 4B, best quality', why: 'There is room for the largest built-in model, which writes the best summaries.' },
            speech: { id: 'parakeet-tdt-0.6b-v3-int8', label: 'Parakeet TDT 0.6B v3', why: 'Fast on any computer, for English and 24 other European languages.' },
            other_languages: { id: 'large-v3-turbo-q5_0', label: 'Whisper large v3 turbo', why: 'Close to the most accurate Whisper, and this computer keeps up with it.' },
          };
        case 'model_speed_test':
          keep();
          return new Promise((done, fail) => {
            ended = (e) => (e ? fail(e) : done({ model: 'qwen3.5:4b', seconds: 12.4 }));
          });
        case 'model_speed_stop':
          ended?.('Stopped.');
          return ended !== null;
        case 'name_format':
          return example(format);
        case 'name_format_try':
          return example(String(args.format).trim() || '{topic}');
        case 'name_format_set':
          keep();
          format = String(args.format).trim() || '{topic}';
          return example(format);
        case 'meeting_suggest_name':
          keep();
          if (o.suggestProblem) throw o.suggestProblem;
          return 'Two benches and a seed swap';
        case 'after_recordings': {
          keep();
          const ids = waiting;
          waiting = [];
          return ids;
        }
        default:
          return inner(cmd, args);
      }
    };
  }, options);
}
