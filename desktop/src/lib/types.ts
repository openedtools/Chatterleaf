// The shapes the app's core returns (desktop/src-tauri/src/library.rs)

/** A folder; `leaf` (0 to 3) is its leaf colour, by the order folders were made in */
export type Folder = { id: string; name: string; leaf: number };

export type FolderChange = { folder: Folder | null; unfiled: number };

export type MeetingRow = {
  id: string;
  title: string;
  /** UTC, RFC 3339; null when the stored time could not be read */
  created_at: string | null;
  folder_id: string | null;
  kind: string | null;
  /** Seconds, where the last transcript line ends */
  length_s: number | null;
  /** How its notes begin, shown while it has no name of its own */
  opening?: string | null;
};

export type Listing = { folders: Folder[]; meetings: MeetingRow[] };

export type Segment = {
  id: string;
  text: string;
  start: number | null;
  end: number | null;
  speaker_key: string | null;
  speaker_name: string | null;
  /** The line's first text, when it was changed */
  edited_from?: string | null;
};

export type Meeting = {
  id: string;
  title: string;
  created_at: string | null;
  folder: Folder | null;
  kind: string | null;
  length_s: number | null;
  summary_markdown: string | null;
  notes_markdown: string | null;
  segments: Segment[];
  /** Recorded on another device: read only here */
  elsewhere: boolean;
  /** "completed", "pending", "failed", "cancelled"; null when none was asked for */
  summary_status: string | null;
  summary_error: string | null;
  decision_times: DecisionTime[];
  /** Parity: the person pasted this summary in themselves */
  summary_pasted?: boolean;
};

export type LibraryStatus = { ready: boolean; problem: string | null };

// Speech models (desktop/src-tauri/src/speech/commands.rs)

export type EngineKind = 'parakeet' | 'whisper';

export type ModelState = { state: 'installed' } | { state: 'partial'; bytes: number } | { state: 'set_aside' } | { state: 'missing' };

export type ModelRow = {
  id: string;
  engine: EngineKind;
  label: string;
  note: string;
  /** Bytes to download, all files together */
  size: number;
  /** Language codes, or null for "about 100" */
  languages: string[] | null;
  downloading: boolean;
  /** The model that transcribes */
  chosen: boolean;
} & ModelState;

export type ModelsView = { engine: EngineKind; models: ModelRow[]; folder: string };

export type DownloadEvent = {
  model: string;
  state: 'downloading' | 'ready' | 'cancelled' | 'failed';
  done: number;
  total: number;
  message: string | null;
};

// Summaries and AI (desktop/src-tauri/src/summary, providers)

export type DecisionTime = { text: string; at: number };

export type TemplateInfo = { id: string; name: string; description: string };

export type SummaryEvent = {
  meeting_id: string;
  state: 'reading' | 'writing' | 'text' | 'done' | 'failed' | 'cancelled' | 'renamed';
  part?: number;
  parts?: number;
  /** A piece while writing; the whole summary when done */
  text?: string;
  message?: string;
  decision_times?: DecisionTime[];
  title?: string;
};

export type ProviderKind = 'built_in' | 'open_ai' | 'claude';

export type ProviderRow = { id: string; label: string; kind: ProviderKind; cloud: boolean; needs_key: boolean; has_key: boolean };

export type BuiltInRow = {
  id: string;
  label: string;
  size_mb: number;
  downloaded: boolean;
  /** Parity: how its download stands, and whether it suits this computer best */
  note?: string;
  size?: number;
  state?: ModelState['state'];
  bytes?: number;
  downloading?: boolean;
  recommended?: boolean;
};

export type CustomServer = { endpoint: string; model: string; maxTokens?: number; temperature?: number; topP?: number; contextSize?: number };

export type AiView = {
  provider: string | null;
  model: string;
  ollama_endpoint: string;
  custom: CustomServer | null;
  allow_cloud: boolean;
  /** The chosen Ollama model is one Ollama runs on its own servers, not on this computer */
  model_in_cloud?: boolean;
  providers: ProviderRow[];
  built_in: BuiltInRow[];
  helper_found: boolean;
  claude_models: string[];
};

export type ChoiceForm = { provider: string; model?: string; endpoint?: string | null; context_size?: number | null; tuning?: Tuning | null };

/** Parity: a custom server's finer settings; one left out is the server's own */
export type Tuning = { context_size?: number | null; max_tokens?: number | null; temperature?: number | null; top_p?: number | null };

// Transcript check, Ask and people (AE3b)

export type Suggestion = { line_id: string; start: number | null; line_text: string; lead: string; at: number; find: string; replace: string; reason: string };

/** A line changed by "accept all", kept so the batch can be undone at once */
export type LineChange = { line_id: string; was: string; was_first: string | null; now: string };

export type CheckEvent = {
  meeting_id: string;
  state: 'reading' | 'done' | 'failed' | 'cancelled';
  part?: number;
  parts?: number;
  message?: string;
  suggestions?: Suggestion[];
};

export type AskSource = { n: number; meeting_id: string; title: string; created_at: string | null; starts: number[] };

export type AskEvent = { ask_id: string; state: 'text' | 'done' | 'failed' | 'cancelled'; text?: string; message?: string; sources?: AskSource[] };

export type Person = { id: string; name: string; meetings: number; last_met: string | null; is_me: boolean };

export type PersonMeeting = { id: string; title: string; created_at: string | null };

// Settings (desktop/src-tauri/src/settings.rs, retention)

export type Preferences = {
  reminder: boolean;
  auto_name: boolean;
  /** Parity: notifications for recordings */
  notifications?: boolean;
  version: string;
  recordings_folder: string;
  models_folder: string;
  library_file: string;
};

export type RetentionChoice = 'off' | 'h24' | 'd7' | 'd14' | 'd30' | 'keep';

export type RetentionView = {
  setting: RetentionChoice;
  /** Recordings due at once, waiting for a yes: [meeting id, title] */
  held: [string, string][];
  clock_went_back: boolean;
  clock_jumped: boolean;
  earlier_app_open: boolean;
};

/** What applying a setting to the recordings already kept would do; `due` names (id, title) those going at once, to the Bin */
export type ApplyPreview = { recordings: number; bytes: number; due_now: number; due: [string, string][]; kept: number };

export type UpdateCheck = { current: string; available: string | null; notes: string | null };

/** A meeting a sidebar search found (desktop/src-tauri/src/search.rs) */
export type Snippet = { text: string; at: number; len: number; start: number | null };
export type Found = {
  id: string;
  title: string;
  created_at: string | null;
  folder_id: string | null;
  in_title: boolean;
  snippet: Snippet | null;
  lines: number;
  /** The words are in the typed notes */
  in_notes?: boolean;
};

// ===== AE6: meetings made, renamed and deleted; the meeting page (desktop/src-tauri/src/meetings.rs) =====

export type Made = { meeting: MeetingRow; problem: string | null };

/** One continued part (the first part has none) */
export type Part = { part: number; offset_s: number; started_at: string | null };

export type AudioView = {
  state: 'present' | 'none' | 'deleted' | string;
  mode: 'audio' | 'transcript_only' | string;
  retention: string | null;
  expires_at: string | null;
  deleted_at: string | null;
  finalized: boolean;
  has_folder: boolean;
  elsewhere: boolean;
};

/** A meeting page's first look: the meeting with its first lines */
export type Opened = { meeting: Meeting; total_lines: number; parts: Part[]; audio: AudioView; next: LineCursor | null };

/** Where a page of lines ended; the next page starts after it */
export type LineCursor = { start: number; at: string; id: string };
export type LinePage = { lines: Segment[]; next: LineCursor | null };

/** How a delete ended; `kept` lists the folders left as they are (outside the recordings folder) */
export type MeetingDeleted = 'gone' | 'waiting' | { kept: string[] };
export type AudioDone = { result: 'deleted' | 'waiting' | 'shared' | 'outside' | 'missing' | 'unfinished'; audio: AudioView | null };

// ===== Parity: summaries and models (desktop/src-tauri/src/summary/more.rs) =====

/** A meeting's summary language: its own choice, and what its transcript is in */
export type LanguageView = { language: string | null; kept_here: boolean } & ({ found: 'one'; code: string } | { found: 'two'; code: string; other: string } | { found: 'unsure' });

export type OllamaModel = { name: string; size: number; elsewhere?: boolean };

/** A model that answered, and how long it took */
export type Tried = { model: string; seconds: number };

export type Advice = { id: string; label: string; why: string };

export type ModelGuide = { memory_gb: number | null; graphics: 'apple_silicon' | 'nvidia' | 'other'; computer: string; summary: Advice; speech: Advice; other_languages: Advice };

export type NameFormat = { format: string; example: string };

/** Parity: who transcribes live recordings */
export type SpeechServiceView = { chosen: string | null; has_key: boolean; allow_cloud: boolean };
