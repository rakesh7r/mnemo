CREATE VIRTUAL TABLE chunk_vectors USING vec0(embedding float[384] distance_metric=cosine);
CREATE TRIGGER chunks_delete_vectors AFTER DELETE ON chunks BEGIN
    DELETE FROM chunk_vectors WHERE rowid = OLD.rowid;
END;
