-- The names a person had before, so a line written under one still means them. Kept by the
-- library itself, whichever way a name changes: here, or on the device that added them.
CREATE TABLE person_earlier_names (
    person_id TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    name TEXT NOT NULL COLLATE NOCASE,
    PRIMARY KEY (person_id, name)
);

CREATE TRIGGER people_earlier_name AFTER UPDATE OF name ON people
WHEN OLD.name <> NEW.name COLLATE NOCASE
BEGIN
    INSERT OR IGNORE INTO person_earlier_names (person_id, name) VALUES (OLD.id, OLD.name);
    DELETE FROM person_earlier_names WHERE person_id = NEW.id AND name = NEW.name;
END;
