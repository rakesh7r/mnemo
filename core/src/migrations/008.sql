ALTER TABLE board_suggestions ADD COLUMN accepted_board_id TEXT REFERENCES boards(id) ON DELETE SET NULL;
