// The shapes the app's core returns (desktop/src-tauri/src/library.rs)

export type Folder = { id: string; name: string };

export type MeetingRow = {
  id: string;
  title: string;
  /** UTC, RFC 3339; null when the stored time could not be read */
  created_at: string | null;
  folder_id: string | null;
  kind: string | null;
  /** Seconds, where the last transcript line ends */
  length_s: number | null;
};

export type Listing = { folders: Folder[]; meetings: MeetingRow[] };

export type Segment = {
  id: string;
  text: string;
  start: number | null;
  end: number | null;
  speaker_key: string | null;
  speaker_name: string | null;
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
