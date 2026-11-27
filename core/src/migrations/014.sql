CREATE TABLE provider_settings (
    id INTEGER PRIMARY KEY CHECK(id=1),
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    local_only INTEGER NOT NULL,
    daily_limit INTEGER NOT NULL CHECK(daily_limit BETWEEN 1 AND 100)
);
CREATE TABLE intelligence_jobs (
    id TEXT PRIMARY KEY,
    board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    operation TEXT NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    input_fingerprint TEXT NOT NULL,
    schema_version INTEGER NOT NULL,
    consent_generation INTEGER NOT NULL,
    state TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    error_code TEXT
);
CREATE INDEX intelligence_cache ON intelligence_jobs(board_id,input_fingerprint,state);
CREATE TABLE job_sources (
    job_id TEXT NOT NULL REFERENCES intelligence_jobs(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    start_offset INTEGER NOT NULL,
    end_offset INTEGER NOT NULL,
    PRIMARY KEY(job_id,message_id)
);
CREATE INDEX intelligence_jobs_by_source ON job_sources(message_id);
CREATE TABLE intelligence_results (
    job_id TEXT PRIMARY KEY REFERENCES intelligence_jobs(id) ON DELETE CASCADE,
    validated_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE consent_grants (
    job_id TEXT PRIMARY KEY REFERENCES intelligence_jobs(id) ON DELETE CASCADE,
    approved_at INTEGER NOT NULL,
    generation INTEGER NOT NULL
);
CREATE TABLE usage_events (
    id TEXT PRIMARY KEY,
    job_id TEXT REFERENCES intelligence_jobs(id) ON DELETE SET NULL,
    provider TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    reported_tokens INTEGER,
    outcome TEXT NOT NULL
);
CREATE INDEX usage_by_start ON usage_events(started_at);
CREATE TABLE intelligence_exclusions (
    conversation_id TEXT PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE
);
CREATE TRIGGER intelligence_remove_source BEFORE DELETE ON messages BEGIN
    DELETE FROM intelligence_jobs WHERE id IN (SELECT job_id FROM job_sources WHERE message_id=OLD.id);
END;
CREATE TRIGGER intelligence_invalidate_source AFTER UPDATE OF revision,status ON messages
WHEN OLD.revision!=NEW.revision OR NEW.status!='final' BEGIN
    DELETE FROM intelligence_jobs WHERE id IN (SELECT job_id FROM job_sources WHERE message_id=NEW.id);
END;
