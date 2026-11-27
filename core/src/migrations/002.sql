CREATE INDEX index_jobs_ready ON index_jobs(state, next_attempt_at, id);

INSERT OR IGNORE INTO index_jobs(id, message_id, revision, state)
SELECT lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
             substr(hex(randomblob(2)), 2) || '-8' || substr(hex(randomblob(2)), 2) ||
             '-' || hex(randomblob(6))), id, revision, 'pending'
FROM messages WHERE status = 'final';
