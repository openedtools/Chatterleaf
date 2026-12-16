-- A line whose speaker the person chose (plan Phase Z, Z5): finding speakers again leaves it alone.
ALTER TABLE transcripts ADD COLUMN speaker_by_hand INTEGER NOT NULL DEFAULT 0;
