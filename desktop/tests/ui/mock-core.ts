// Stands in for the app's core in a browser: answers the commands from the fixtures, keeps the
// speech models' and the AI choice's state in memory, and lets a test send download events
// (`window.__speech.emit(event)`) and summary events (`window.__summary.emit(event)`) as the core
// would. `window.__summary.calls` lists the summaries asked for. Transcript edits and speaker
// names change an in-memory copy of the meetings; `window.__check` and `window.__ask` send the
// transcript check's and Ask's events, and list what was asked.

import type { Page } from '@playwright/test';
import library from '../fixtures/library.json' with { type: 'json' };
import models from '../fixtures/models.json' with { type: 'json' };

export type RecorderMock = {
  /** The window this page is (the floating recorder is "recorder") */
  label?: string;
  /** A recording already going when the page opens */
  live?: boolean;
  /** Why no speech model can transcribe */
  modelProblem?: string;
  /** No speech model downloaded yet */
  noModel?: boolean;
};

export async function mockCore(page: Page, { problem, recorder = {} }: { problem?: string; recorder?: RecorderMock } = {}) {
  await page.addInitScript(
    ({ library, models, problem, recorder }) => {
      type Row = (typeof models.models)[number] & { bytes?: number };
      const view = structuredClone(models) as typeof models & { models: Row[] };
      if (recorder.noModel) for (const m of view.models) { m.state = 'missing'; delete m.bytes; }
      const callbacks = new Map<number, (e: unknown) => void>();
      const listeners: { event: string; handler: number; id: number }[] = [];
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
        if (e.state === 'ready') {
          m.state = 'installed';
          recorder.modelProblem = undefined;
        }
        if (e.state === 'cancelled' || e.state === 'failed') {
          m.state = e.done > 0 ? 'partial' : 'missing';
          m.bytes = e.done;
        }
        emit('speech-download', { message: null, ...e });
      };
      (window as unknown as { __speech: unknown }).__speech = { emit: speechEmit };
      const summaryCalls: unknown[] = [];
      const running = new Set<string>();
      const summaryEmit = (e: { meeting_id: string; state: string }) => {
        if (['done', 'failed', 'cancelled'].includes(e.state)) running.delete(e.meeting_id);
        emit('summary', e);
      };
      (window as unknown as { __summary: unknown }).__summary = { emit: summaryEmit, calls: summaryCalls };

      // The AI choice: nothing chosen yet, cloud off, the earlier app's built-in model on disk
      const ai = {
        provider: null as string | null,
        model: '',
        ollama_endpoint: 'http://localhost:11434',
        custom: null as unknown,
        allow_cloud: false,
        providers: [
          { id: 'builtin-ai', label: 'Built-in model', kind: 'built_in', cloud: false, needs_key: false, has_key: false },
          { id: 'ollama', label: 'Ollama', kind: 'open_ai', cloud: false, needs_key: false, has_key: false },
          { id: 'custom-openai', label: 'LM Studio or another server', kind: 'open_ai', cloud: false, needs_key: false, has_key: false },
          { id: 'claude', label: 'Claude', kind: 'claude', cloud: true, needs_key: true, has_key: false },
          { id: 'openai', label: 'OpenAI', kind: 'open_ai', cloud: true, needs_key: true, has_key: false },
          { id: 'gemini', label: 'Gemini', kind: 'open_ai', cloud: true, needs_key: true, has_key: false },
          { id: 'groq', label: 'Groq', kind: 'open_ai', cloud: true, needs_key: true, has_key: false },
          { id: 'openrouter', label: 'OpenRouter', kind: 'open_ai', cloud: true, needs_key: true, has_key: false },
        ],
        built_in: [
          { id: 'qwen3.5:2b', label: 'Qwen 3.5 2B, balanced', size_mb: 1221, downloaded: false },
          { id: 'qwen3.5:4b', label: 'Qwen 3.5 4B, best quality', size_mb: 2614, downloaded: true },
          { id: 'gemma3:4b', label: 'Gemma 3 4B, balanced', size_mb: 2374, downloaded: false },
          { id: 'gemma3:1b', label: 'Gemma 3 1B, fastest', size_mb: 1019, downloaded: false },
        ],
        helper_found: true,
        claude_models: ['claude-sonnet-5-5', 'claude-opus-5-5', 'claude-haiku-5-5'],
      };
      const keys = new Map<string, string>();

      // The meetings as edits leave them
      type Line = { id: string; text: string; start: number | null; speaker_key: string | null; speaker_name: string | null; edited_from?: string | null };
      type M = { id: string; elsewhere: boolean; segments: Line[]; folder?: { id: string; name: string; leaf: number } | null };
      const meetings = structuredClone(library.meetings) as unknown as Record<string, M>;
      const people = structuredClone(library.people);
      const lineOf = (meetingId: string, lineId: string) => {
        const m = meetings[meetingId];
        if (!m) throw new Error('The meeting was not found.');
        if (m.elsewhere) throw new Error('This meeting was recorded on another device; change it there.');
        const l = m.segments.find((x) => x.id === lineId);
        if (!l) throw new Error('The line was not found.');
        return l;
      };
      const setText = (l: Line, text: string) => {
        const first = l.edited_from ?? l.text;
        l.text = text;
        l.edited_from = first === text ? null : first;
      };
      const checkCalls: unknown[] = [];
      const askCalls: unknown[] = [];
      (window as unknown as { __check: unknown }).__check = { emit: (e: unknown) => emit('check', e), calls: checkCalls };
      const askCancelled: unknown[] = [];
      (window as unknown as { __ask: unknown }).__ask = { emit: (e: unknown) => emit('ask', e), calls: askCalls, cancelled: askCancelled };
      // The recorder: a test drives it with `window.__rec.emit(event)` as the core would, and
      // `window.__rec.calls` lists the commands it was sent
      const recCalls: { cmd: string; args: unknown }[] = [];
      const snapshot = () => ({
        phase: 'recording',
        meeting_id: 'meeting-recording-test',
        title: 'Meeting, 20 Dec 2026 09:05',
        folder: '/made/up/recordings/Meeting',
        seconds: 0,
        lines: [] as unknown[],
        model: 'loading',
        model_message: null,
        microphone: 'Desk microphone',
        system_audio: 'Speakers',
        bookmarks: [] as number[],
        waiting_seconds: 0,
        problems: [] as string[],
      });
      let live: ReturnType<typeof snapshot> | null = recorder.live ? snapshot() : null;
      let floatWanted = true;
      const recOverview = () => ({
        live: structuredClone(live),
        microphones: [
          { name: 'Built-in microphone', default: true },
          { name: 'Desk microphone', default: false },
        ],
        microphone: 'Desk microphone',
        system_audio: true,
        permissions: {
          microphone: 'granted',
          system_audio: 'unknown',
          microphone_settings: 'x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone',
          system_audio_settings: 'x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture',
          system_audio_supported: true,
        },
        model: recorder.modelProblem ? null : 'Parakeet v3',
        model_problem: recorder.modelProblem ?? null,
        recovered: [],
        float_wanted: floatWanted,
      });
      const recEmit = (e: { kind: string; [k: string]: unknown }) => {
        if (live && e.kind === 'line') live.lines.push(e.line);
        if (live && e.kind === 'state') live.phase = e.phase as string;
        emit('recording', e);
      };
      (window as unknown as { __rec: unknown }).__rec = { emit: recEmit, calls: recCalls };
      // Settings: the smaller choices and retention; `window.__settings` lets a test hold
      // recordings back, set the clock back, or see what was asked
      const settingsCalls: { cmd: string; args: unknown }[] = [];
      const prefs = {
        reminder: true,
        auto_name: true,
        version: '0.1.0',
        recordings_folder: '/Made Up/Chatterleaf/recordings',
        models_folder: '/Made Up/Chatterleaf/models',
        library_file: '/Made Up/Chatterleaf/meeting_minutes.sqlite',
      };
      const retention = { setting: 'd7', held: [] as [string, string][], clock_went_back: false, clock_jumped: false, earlier_app_open: false };
      // The next yes to deleting audio waits for a clean-up already going, until `finish`
      let cleanUp: Promise<string | null> | null = null;
      const yes = async () => {
        const refused = await cleanUp;
        cleanUp = null;
        if (refused) throw refused;
      };
      (window as unknown as { __settings: unknown }).__settings = {
        calls: settingsCalls,
        cleanUp: () => {
          cleanUp = new Promise((done) => {
            (window as unknown as { __settings: { finish: (refused: string | null) => void } }).__settings.finish = done;
          });
        },
        finish: (_refused: string | null) => {},
        hold: (held: [string, string][]) => {
          retention.held = held;
          emit('retention', { held: held.map(([id]) => id) });
        },
        clockBack: () => {
          retention.clock_went_back = true;
          emit('retention', { clock_went_back: true });
        },
        update: null as null | { available: string | null; notes: string | null },
      };
      const settingsState = (window as unknown as { __settings: { update: null | { available: string | null; notes: string | null } } }).__settings;
      // Folders change an in-memory copy of the list; `window.__folders.calls` lists the changes
      type Listing = { folders: { id: string; name: string; leaf: number }[]; meetings: { id: string; folder_id: string | null }[] };
      const listing = structuredClone(library.listing) as unknown as Listing;
      const folderCalls: { cmd: string; args: unknown }[] = [];
      const searchCalls: string[] = [];
      (window as unknown as { __search: unknown }).__search = { calls: searchCalls };
      (window as unknown as { __folders: unknown }).__folders = { calls: folderCalls };
      const aiView = () => structuredClone({ ...ai, providers: ai.providers.map((p) => ({ ...p, has_key: keys.has(p.id) })) });
      (window as unknown as { __keys: unknown }).__keys = keys;

      const answer = (cmd: string, args: Record<string, unknown>) => {
        switch (cmd) {
          case 'library_status':
            return problem ? { ready: false, problem } : { ready: true, problem: null };
          case 'list_meetings':
            return structuredClone(listing);
          case 'search_meetings': {
            // As the core finds them: titles and lines, case ignored, newest first
            const words = String(args.query).trim().replace(/\s+/g, ' ').toLowerCase();
            searchCalls.push(words);
            if (!words) return [];
            const rows = (library.listing.meetings as { id: string; title: string; created_at: string | null }[]).map((r) => ({
              ...r,
              folder_id: listing.meetings.find((m) => m.id === r.id)?.folder_id ?? null,
            }));
            return rows
              .map((r) => {
                const lines = (meetings[r.id]?.segments ?? []).filter((l) => l.text.toLowerCase().includes(words));
                const first = lines[0];
                const at = first ? first.text.toLowerCase().indexOf(words) : -1;
                return {
                  id: r.id,
                  title: r.title,
                  created_at: r.created_at,
                  folder_id: r.folder_id,
                  in_title: r.title.toLowerCase().includes(words),
                  snippet: first ? { text: first.text, at, len: words.length, start: first.start } : null,
                  lines: lines.length,
                };
              })
              .filter((f) => f.in_title || f.lines > 0);
          }
          case 'folder_create': {
            folderCalls.push({ cmd, args });
            const name = String(args.name).trim().replace(/\s+/g, ' ');
            if (!name) throw new Error('Type a name for the folder.');
            const clash = listing.folders.find((f) => f.name.toLowerCase() === name.toLowerCase());
            if (clash) throw new Error(`There is already a folder called \u201c${clash.name}\u201d.`);
            const folder = { id: `folder-made-${listing.folders.length + 1}`, name, leaf: listing.folders.length % 4 };
            listing.folders.push(folder);
            listing.folders.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
            return structuredClone(folder);
          }
          case 'folder_rename': {
            folderCalls.push({ cmd, args });
            const name = String(args.name).trim().replace(/\s+/g, ' ');
            if (!name) throw new Error('Type a name for the folder.');
            const clash = listing.folders.find((f) => f.name.toLowerCase() === name.toLowerCase() && f.id !== args.folderId);
            if (clash) throw new Error(`There is already a folder called \u201c${clash.name}\u201d.`);
            const folder = listing.folders.find((f) => f.id === args.folderId)!;
            folder.name = name;
            for (const m of Object.values(meetings)) if (m && m.folder?.id === folder.id) m.folder = { ...folder };
            return structuredClone(folder);
          }
          case 'folder_delete': {
            folderCalls.push({ cmd, args });
            listing.folders = listing.folders.filter((f) => f.id !== args.folderId);
            let unfiled = 0;
            for (const m of listing.meetings)
              if (m.folder_id === args.folderId) {
                m.folder_id = null;
                unfiled++;
              }
            for (const m of Object.values(meetings)) if (m && m.folder?.id === args.folderId) m.folder = null;
            return { folder: null, unfiled };
          }
          case 'meeting_move': {
            folderCalls.push({ cmd, args });
            const target = (args.folderId as string | null) ?? null;
            const folder = target ? listing.folders.find((f) => f.id === target) : null;
            if (target && !folder) throw new Error('That folder is no longer in the library.');
            const row = listing.meetings.find((m) => m.id === args.meetingId);
            if (row) row.folder_id = target;
            const m = meetings[args.meetingId as string];
            if (m) m.folder = folder ? { ...folder } : null;
            return folder ? structuredClone(folder) : null;
          }
          case 'get_meeting':
            return structuredClone(meetings[(args.id as string) ?? ''] ?? null);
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
          case 'summary_templates':
            return [
              { id: 'standard_meeting', name: 'Standard meeting', description: 'For most meetings.' },
              { id: 'daily_standup', name: 'Daily standup', description: 'Done, next, in the way.' },
              { id: 'thought_prompt', name: 'Prompt from my thoughts', description: 'One clear prompt.' },
            ];
          case 'summary_write': {
            const id = args.meetingId as string;
            if (running.has(id)) throw new Error('A summary for this meeting is already being written.');
            running.add(id);
            summaryCalls.push({ meetingId: id, templateId: args.templateId });
            return null;
          }
          case 'summary_cancel': {
            const id = args.meetingId as string;
            const was = running.has(id);
            if (was) setTimeout(() => summaryEmit({ meeting_id: id, state: 'cancelled' }), 10);
            return was;
          }
          case 'ai_settings':
            return aiView();
          case 'ai_choose': {
            const c = args.choice as { provider: string; model?: string; endpoint?: string | null };
            const p = ai.providers.find((r) => r.id === c.provider);
            if (!p) throw new Error('That provider is not one this app knows.');
            ai.provider = c.provider;
            ai.model = c.model || (c.provider === 'claude' ? 'claude-sonnet-5-5' : c.provider === 'builtin-ai' ? 'qwen3.5:2b' : '');
            if (c.provider === 'ollama' && c.endpoint) ai.ollama_endpoint = c.endpoint;
            return aiView();
          }
          case 'ai_set_key': {
            const key = String(args.key ?? '').trim();
            if (key) keys.set(args.provider as string, key);
            else keys.delete(args.provider as string);
            return aiView();
          }
          case 'ai_set_cloud':
            ai.allow_cloud = Boolean(args.allow);
            return aiView();
          case 'ai_models':
            if (args.provider === 'claude') return ai.claude_models;
            if (args.provider === 'ollama') return ['llama3.2', 'qwen2.5'];
            throw new Error('The server could not be reached. Check the address and that it is running, or the internet connection.');
          case 'transcript_edit_line': {
            const l = lineOf(args.meetingId as string, args.lineId as string);
            setText(l, String(args.text).trim());
            return l.edited_from ?? null;
          }
          case 'transcript_undo_line': {
            const l = lineOf(args.meetingId as string, args.lineId as string);
            if (!l.edited_from) throw new Error('This line has no change to undo.');
            l.text = l.edited_from;
            l.edited_from = null;
            return l.text;
          }
          case 'transcript_fix': {
            const l = lineOf(args.meetingId as string, args.lineId as string);
            const find = args.find as string;
            const at = args.at as number | null;
            // The page sends UTF-8 byte places from the core; the fixtures are plain ASCII here
            const spot = at != null && l.text.slice(at, at + find.length) === find ? at : l.text.indexOf(find);
            if (spot < 0) throw new Error('The line no longer has those words, so it was left as it is.');
            setText(l, l.text.slice(0, spot) + String(args.replace) + l.text.slice(spot + find.length));
            return l.text;
          }
          case 'transcript_replace_lines': {
            const m = meetings[args.meetingId as string];
            const word = new RegExp(`\\b${String(args.find).replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\b`, 'g');
            const changes: unknown[] = [];
            for (const id of args.lineIds as string[]) {
              const l = m.segments.find((x) => x.id === id);
              if (!l || !l.text.match(word)) continue;
              const was = l.text;
              const wasFirst = l.edited_from ?? null;
              setText(l, l.text.replace(word, args.replace as string));
              changes.push({ line_id: id, was, was_first: wasFirst, now: l.text });
            }
            return changes;
          }
          case 'transcript_restore_lines': {
            const m = meetings[args.meetingId as string];
            const back: string[] = [];
            for (const c of args.batch as { line_id: string; was: string; was_first: string | null; now: string }[]) {
              const l = m.segments.find((x) => x.id === c.line_id);
              if (!l || l.text !== c.now) continue;
              l.text = c.was;
              l.edited_from = c.was_first;
              back.push(c.line_id);
            }
            return back;
          }
          case 'line_speaker': {
            const l = lineOf(args.meetingId as string, args.lineId as string);
            const key = args.speakerKey as string;
            if (!/^S[1-9]\d*$/.test(key)) throw new Error('Lines can only be given to numbered speakers.');
            const m = meetings[args.meetingId as string];
            l.speaker_key = key;
            l.speaker_name = m.segments.find((x) => x.speaker_key === key && x !== l)?.speaker_name ?? null;
            return l.speaker_name;
          }
          case 'speaker_name': {
            if (!/^S[1-9]\d*$/.test(args.speakerKey as string)) throw new Error('Only numbered speakers can be named.');
            const m = meetings[args.meetingId as string];
            const name = (args.name as string | null)?.trim() || null;
            let kept = name;
            if (name) {
              const known = people.find((p) => p.name.toLowerCase() === name.toLowerCase());
              if (known) kept = known.name;
              else people.push({ id: `person-${people.length + 1}`, name, meetings: 1, last_met: "2026-12-01T10:00:00.000Z", is_me: false });
            }
            for (const l of m.segments) if (l.speaker_key === args.speakerKey) l.speaker_name = kept;
            return kept;
          }
          case 'people_list':
            return structuredClone(people);
          case 'person_meetings':
            return (library.person_meetings as Record<string, unknown>)[args.personId as string] ?? [];
          case 'check_transcript':
            checkCalls.push(args.meetingId);
            return null;
          case 'check_cancel':
            setTimeout(() => emit('check', { meeting_id: args.meetingId, state: 'cancelled' }), 10);
            return true;
          case 'ask':
            askCalls.push({ askId: args.askId, question: args.question, meetingId: args.meetingId });
            return null;
          case 'ask_cancel':
            askCancelled.push(args.askId);
            setTimeout(() => emit('ask', { ask_id: args.askId, state: 'cancelled' }), 10);
            return true;
          case 'recorder_overview':
            return recOverview();
          case 'recording_start':
            recCalls.push({ cmd, args });
            if (recorder.modelProblem) throw new Error(recorder.modelProblem);
            live = snapshot();
            setTimeout(() => recEmit({ kind: 'state', phase: 'recording', seconds: 0, meeting_id: live!.meeting_id }), 0);
            return structuredClone(live);
          case 'recording_pause':
            recCalls.push({ cmd, args });
            setTimeout(() => recEmit({ kind: 'state', phase: 'paused', seconds: 0, meeting_id: 'meeting-recording-test' }), 0);
            return null;
          case 'recording_resume':
            recCalls.push({ cmd, args });
            setTimeout(() => recEmit({ kind: 'state', phase: 'recording', seconds: 0, meeting_id: 'meeting-recording-test' }), 0);
            return null;
          case 'recording_bookmark':
            recCalls.push({ cmd, args });
            return 65;
          case 'recording_stop_and_quit':
            recCalls.push({ cmd, args });
            live = null;
            return null;
          case 'recording_stop': {
            recCalls.push({ cmd, args });
            const id = live?.meeting_id ?? 'meeting-recording-test';
            live = null;
            setTimeout(() => emit('recording', { kind: 'saved', meeting_id: id, audio_file: 'audio.mp4', problem: null }), 0);
            return { meeting_id: id, folder: '/made/up', seconds: 12, lines: 2, audio_file: 'audio.mp4', problem: null };
          }
          case 'recording_set_microphone':
            recCalls.push({ cmd, args });
            if (live) live.microphone = (args.name as string | null) ?? 'Built-in microphone';
            return (args.name as string | null) ?? 'Built-in microphone';
          case 'recording_set_system_audio':
          case 'open_privacy_settings':
          case 'show_main_window':
            recCalls.push({ cmd, args });
            return null;
          case 'recorder_float':
            recCalls.push({ cmd, args });
            floatWanted = Boolean(args.show);
            return null;
          case 'plugin:window|set_size':
            recCalls.push({ cmd, args });
            return null;
          case 'preferences':
            return structuredClone(prefs);
          case 'set_reminder_on':
            settingsCalls.push({ cmd, args });
            prefs.reminder = Boolean(args.on);
            return null;
          case 'set_auto_name':
            settingsCalls.push({ cmd, args });
            prefs.auto_name = Boolean(args.on);
            return null;
          case 'show_folder':
            settingsCalls.push({ cmd, args });
            return null;
          case 'check_for_update':
            settingsCalls.push({ cmd, args });
            return { current: '0.1.0', available: settingsState.update?.available ?? null, notes: settingsState.update?.notes ?? null };
          case 'retention_view':
            return structuredClone(retention);
          case 'retention_set':
            settingsCalls.push({ cmd, args });
            retention.setting = args.setting as string;
            if (retention.setting === 'keep') retention.held = [];
            return structuredClone(retention);
          case 'retention_preview':
            settingsCalls.push({ cmd, args });
            {
              const kept = args.includeKept ? 1 : 0;
              const due: [string, string][] = args.setting === 'h24' ? [['meeting-a', 'Seed swap'], ['meeting-b', 'Pond committee']] : [];
              if (kept && args.setting === 'h24') due.push(['meeting-c', 'Heron count']);
              return { recordings: 3 + kept, bytes: 180_000_000, due_now: due.length, due, kept: 1 };
            }
          case 'retention_apply':
            settingsCalls.push({ cmd, args });
            return yes().then(() => {
              retention.setting = args.setting as string;
              return structuredClone(retention);
            });
          case 'retention_confirm':
            settingsCalls.push({ cmd, args });
            return yes().then(() => {
              retention.held = [];
              return structuredClone(retention);
            });
          case 'retention_keep_held':
            settingsCalls.push({ cmd, args });
            retention.held = [];
            return structuredClone(retention);
          case 'retention_trust_clock':
            settingsCalls.push({ cmd, args });
            retention.clock_went_back = false;
            return structuredClone(retention);
          // ===== AE6 package 5: speakers (tests/ui/mock-speakers.ts answers the rest) =====
          case 'speaker_models': {
            const more = (window as unknown as { __more?: (cmd: string, args: Record<string, unknown>, core: unknown) => [unknown] | undefined }).__more;
            const answered = more?.(cmd, args, { emit, meetings, listing, people, prefs, recOverview, recCalls });
            if (answered) return answered[0];
            return { models: [{ id: 'speaker-voices', label: 'Speaker model', note: 'Tells one voice from another, to find who spoke each line.', size: 26_534_365, state: 'missing', downloading: false }], detect_on_save: false };
          }
          case 'plugin:event|listen':
            listeners.push({ event: args.event as string, handler: args.handler as number, id: next });
            return next++;
          case 'plugin:event|unlisten': {
            const at = listeners.findIndex((l) => l.id === args.eventId);
            if (at >= 0) listeners.splice(at, 1);
            return null;
          }
          default: {
            // Later steps answer their own commands (tests/ui/mock-ae5b.ts)
            const more = (window as unknown as { __more?: (cmd: string, args: Record<string, unknown>, core: unknown) => [unknown] | undefined }).__more;
            const answered = more?.(cmd, args, { emit, meetings, listing, people, prefs, recOverview, recCalls });
            if (answered) return answered[0];
            // Parity, speech engines: who transcribes live recordings (mock-engines.ts can change it)
            if (cmd === 'speech_service') return { chosen: null, has_key: false, allow_cloud: ai.allow_cloud };
            throw new Error(`no such command: ${cmd}`);
          }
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
        metadata: { currentWindow: { label: recorder.label ?? 'main' }, currentWebview: { windowLabel: recorder.label ?? 'main', label: recorder.label ?? 'main' } },
      };
    },
    { library, models, problem, recorder },
  );
}
