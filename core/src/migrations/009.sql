ALTER TABLE extraction_jobs ADD COLUMN board_id TEXT REFERENCES boards(id) ON DELETE CASCADE;
CREATE INDEX extraction_ready ON extraction_jobs(state,next_attempt_at,id);
