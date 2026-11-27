ALTER TABLE knowledge_items ADD COLUMN intent TEXT;
ALTER TABLE knowledge_items ADD COLUMN extraction_fingerprint TEXT;
CREATE UNIQUE INDEX unique_extracted_identity ON knowledge_items(extraction_fingerprint)
WHERE extraction_fingerprint IS NOT NULL;
