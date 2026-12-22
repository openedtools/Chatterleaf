-- The tables every library starts from, as they stood when the first public version was released
-- (November 2026). The files in `migrations/` build on them. Table and column names are fixed:
-- libraries already on people's computers use them.

-- A meeting, and the folder its recording is in
CREATE TABLE meetings (
  id          TEXT PRIMARY KEY,
  title       TEXT NOT NULL,
  created_at  TEXT NOT NULL,
  updated_at  TEXT NOT NULL,
  folder_path TEXT
);

-- What was said, a line at a time; the three times are seconds into the recording
CREATE TABLE transcripts (
  id               TEXT PRIMARY KEY,
  meeting_id       TEXT NOT NULL REFERENCES meetings (id) ON DELETE CASCADE,
  transcript       TEXT NOT NULL,
  timestamp        TEXT NOT NULL,
  summary          TEXT,
  action_items     TEXT,
  key_points       TEXT,
  audio_start_time REAL,
  audio_end_time   REAL,
  duration         REAL,
  speaker          TEXT
);

-- Each meeting's summary: how the writing went, its text, and the text it replaced
CREATE TABLE summary_processes (
  meeting_id              TEXT PRIMARY KEY REFERENCES meetings (id) ON DELETE CASCADE,
  status                  TEXT NOT NULL,
  created_at              TEXT NOT NULL,
  updated_at              TEXT NOT NULL,
  error                   TEXT,
  result                  TEXT,
  start_time              TEXT,
  end_time                TEXT,
  chunk_count             INTEGER DEFAULT 0,
  processing_time         REAL DEFAULT 0.0,
  metadata                TEXT,
  result_backup           TEXT,
  result_backup_timestamp TEXT
);

-- The transcript a summary was written from, and the model that wrote it
CREATE TABLE transcript_chunks (
  meeting_id      TEXT PRIMARY KEY REFERENCES meetings (id) ON DELETE CASCADE,
  meeting_name    TEXT,
  transcript_text TEXT NOT NULL,
  model           TEXT NOT NULL,
  model_name      TEXT NOT NULL,
  chunk_size      INTEGER,
  overlap         INTEGER,
  created_at      TEXT NOT NULL
);

-- One row each: the model for summaries, and the one for speech. Keys are kept in the system's
-- credential store; the key columns are only here because older libraries have them.
CREATE TABLE settings (
  id                 TEXT PRIMARY KEY,
  provider           TEXT NOT NULL,
  model              TEXT NOT NULL,
  whisperModel       TEXT NOT NULL,
  groqApiKey         TEXT,
  openaiApiKey       TEXT,
  anthropicApiKey    TEXT,
  ollamaApiKey       TEXT,
  openRouterApiKey   TEXT,
  ollamaEndpoint     TEXT,
  customOpenAIConfig TEXT,
  geminiApiKey       TEXT
);

CREATE TABLE transcript_settings (
  id               TEXT PRIMARY KEY,
  provider         TEXT NOT NULL,
  model            TEXT NOT NULL,
  whisperApiKey    TEXT,
  deepgramApiKey   TEXT,
  elevenLabsApiKey TEXT,
  groqApiKey       TEXT,
  openaiApiKey     TEXT
);
