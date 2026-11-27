CREATE TABLE excluded_cli_sessions (
    source_kind TEXT NOT NULL,
    session_id TEXT NOT NULL,
    PRIMARY KEY(source_kind,session_id)
);
