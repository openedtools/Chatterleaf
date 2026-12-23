-- The person who is yourself, so the people map can hide you (plan Phase G, PG3). At most one.
ALTER TABLE people ADD COLUMN is_me INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX IF NOT EXISTS idx_people_one_me ON people(is_me) WHERE is_me = 1;
