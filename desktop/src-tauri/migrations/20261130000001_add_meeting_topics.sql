-- Topics of a meeting (plan Phase G, PG4): found by the chosen model only when the person asks,
-- or typed and edited by the person. Stored on this computer; gone with the meeting.
CREATE TABLE IF NOT EXISTS meeting_topics (
    meeting_id TEXT NOT NULL,
    topic TEXT NOT NULL COLLATE NOCASE,
    -- 'model' (found by "Find topics") or 'person' (renamed or added by the person)
    source TEXT NOT NULL CHECK (source IN ('model', 'person')),
    created_at TEXT NOT NULL,
    PRIMARY KEY (meeting_id, topic),
    FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_meeting_topics_topic ON meeting_topics(topic);

-- Meetings the model has already looked at, so "Find topics" does not ask again for a meeting
-- where it found none
CREATE TABLE IF NOT EXISTS meeting_topics_found (
    meeting_id TEXT PRIMARY KEY NOT NULL,
    found_at TEXT NOT NULL,
    FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
);

-- Topics the person removed or renamed away in a meeting: finding topics again never brings them
-- back there
CREATE TABLE IF NOT EXISTS meeting_topics_hidden (
    meeting_id TEXT NOT NULL,
    topic TEXT NOT NULL COLLATE NOCASE,
    PRIMARY KEY (meeting_id, topic),
    FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
);
