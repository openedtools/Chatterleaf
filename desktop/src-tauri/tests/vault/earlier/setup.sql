-- Run on the fictional sample library before the earlier app wrote the vault and the Markdown
-- copies in `vault/` and `markdown/`. The new app runs the same steps and must write the same bytes,
-- so the two apps never take turns rewriting each other's files.
INSERT INTO vault_settings (id, device_id) VALUES (1, 'dev-0a1b2c3d');
UPDATE folders SET sync_id = '01KA0000000000000000000GAR' WHERE id = 'folder-garden-club';
UPDATE folders SET sync_id = '01KA0000000000000000000NBH' WHERE id = 'folder-neighbourhood';
UPDATE folders SET sync_id = '01KA0000000000000000000PND' WHERE id = 'folder-pond-watch';
UPDATE people SET sync_id = '01KA00000000000000000000SM' WHERE id = 'person-sam';
UPDATE people SET sync_id = '01KA00000000000000000000PR' WHERE id = 'person-priya';
UPDATE people SET sync_id = '01KA00000000000000000000W0' WHERE id = 'person-lou';
UPDATE people SET notes = 'Looks after the benches.' WHERE id = 'person-sam';
UPDATE meetings SET sync_id = '01KA0000000000000000000P0N' WHERE id = 'meeting-pond-committee';
UPDATE meetings SET sync_id = '01KA0000000000000000000P1A' WHERE id = 'meeting-planting-plan';
UPDATE meetings SET sync_id = '01KA0000000000000000000SH0' WHERE id = 'meeting-show-prep';
UPDATE meetings SET sync_id = '01KA0000000000000000000HER' WHERE id = 'meeting-heron';
UPDATE meetings SET sync_id = '01KA0000000000000000000PAD' WHERE id = 'meeting-lily-pads';
UPDATE meetings SET sync_id = '01KA0000000000000000000DWD' WHERE id = 'meeting-old-duckweed';
UPDATE meetings SET audio_retention = 'd7', audio_expires_at = '2026-11-19T10:32:00Z', audio_state = 'present' WHERE id = 'meeting-pond-committee';
UPDATE meetings SET audio_retention = 'keep', audio_state = 'deleted', audio_deleted_at = '2026-11-01T08:00:00Z', mode = 'transcript_only' WHERE id = 'meeting-show-prep';
-- A recording of thoughts with notes that try to load and run things in Obsidian
INSERT INTO meetings (id, title, created_at, updated_at, sync_id, kind) VALUES
  ('meeting-thoughts', 'Ideas for the seed table', '2026-11-20T07:15:00Z', '2026-11-20T07:20:00Z', '01KA0000000000000000000TH0', 'thoughts');
INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES
  ('line-th', 'meeting-thoughts', 'Label every packet with the year it was saved.', '2026-11-20T07:15:00Z', 0.0, 12.5, 12.5, 'mic');
INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES
  ('meeting-thoughts', '[]', '![pic](https://example.com/a.png) <script>alert(1)</script>' || char(10) || '[x](javascript:alert(1))' || char(10) || '```dataviewjs' || char(10) || 'dv.list()' || char(10) || '```' || char(10) || 'Plain line<br>next', '2026-11-20T07:20:00Z');
