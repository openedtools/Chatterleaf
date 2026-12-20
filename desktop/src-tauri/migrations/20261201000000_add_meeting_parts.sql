-- Continue recording (the owner's request, 2026-12-01): each part added to a finished meeting,
-- where it starts on the meeting's timeline and when it was recorded. The first part has no row.
CREATE TABLE IF NOT EXISTS meeting_parts (
    meeting_id TEXT NOT NULL,
    part INTEGER NOT NULL,
    -- Seconds from the start of the meeting's transcript and audio
    offset_s REAL NOT NULL,
    started_at TEXT NOT NULL,
    -- The part's audio was joined to the meeting's file (1), or there was none to join (1), or the
    -- join failed and it stays in its own folder (0)
    joined INTEGER NOT NULL DEFAULT 1,
    -- Silence stood in for earlier audio already deleted: the file does not hold every line's voice
    silence_before INTEGER NOT NULL DEFAULT 0,
    -- The part's own folder while it is kept apart (a failed join)
    part_folder TEXT,
    PRIMARY KEY (meeting_id, part),
    FOREIGN KEY (meeting_id) REFERENCES meetings(id) ON DELETE CASCADE
);
