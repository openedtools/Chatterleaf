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
