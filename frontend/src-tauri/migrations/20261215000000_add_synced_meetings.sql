-- Phase F: meetings, folders and people from other devices (sync-format.md sections 9a and 9b).
-- NULL means made on this computer; otherwise the device ID that recorded it, and its contents
-- are read-only here.
ALTER TABLE meetings ADD COLUMN origin_device TEXT;
ALTER TABLE people ADD COLUMN origin_device TEXT;

-- What was last read of each file another device wrote, so an unchanged one is not read in again.
CREATE TABLE vault_imports (
    kind TEXT NOT NULL,
    sync_id TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    -- For a person: the person here it stands for (one with the same name is used, not doubled)
    local_id TEXT,
    PRIMARY KEY (kind, sync_id)
);

-- The title and folder this computer and the vault last agreed on, per meeting ('filing') and
-- the name per folder ('folder'): what differs from it was changed here.
CREATE TABLE vault_base (
    kind TEXT NOT NULL,
    sync_id TEXT NOT NULL,
    name TEXT NOT NULL,
    folder_sync_id TEXT,
    changed_at TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (kind, sync_id)
);

CREATE TABLE vault_devices (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    platform TEXT NOT NULL
);

-- The last line of defence for "edited only where it was recorded". The importer clears
-- origin_device inside its own transaction while it writes.
CREATE TRIGGER synced_transcripts_insert BEFORE INSERT ON transcripts
WHEN (SELECT origin_device FROM meetings WHERE id = NEW.meeting_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
CREATE TRIGGER synced_transcripts_update BEFORE UPDATE ON transcripts
WHEN (SELECT origin_device FROM meetings WHERE id = OLD.meeting_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
CREATE TRIGGER synced_transcripts_delete BEFORE DELETE ON transcripts
WHEN (SELECT origin_device FROM meetings WHERE id = OLD.meeting_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
CREATE TRIGGER synced_notes_insert BEFORE INSERT ON meeting_user_notes
WHEN (SELECT origin_device FROM meetings WHERE id = NEW.meeting_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
CREATE TRIGGER synced_notes_update BEFORE UPDATE ON meeting_user_notes
WHEN (SELECT origin_device FROM meetings WHERE id = OLD.meeting_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
CREATE TRIGGER synced_notes_delete BEFORE DELETE ON meeting_user_notes
WHEN (SELECT origin_device FROM meetings WHERE id = OLD.meeting_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
CREATE TRIGGER synced_summary_insert BEFORE INSERT ON summary_processes
WHEN (SELECT origin_device FROM meetings WHERE id = NEW.meeting_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
CREATE TRIGGER synced_summary_update BEFORE UPDATE ON summary_processes
WHEN (SELECT origin_device FROM meetings WHERE id = OLD.meeting_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
CREATE TRIGGER synced_summary_delete BEFORE DELETE ON summary_processes
WHEN (SELECT origin_device FROM meetings WHERE id = OLD.meeting_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
CREATE TRIGGER synced_meeting_delete BEFORE DELETE ON meetings
WHEN OLD.origin_device IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'recorded on another device'); END;
