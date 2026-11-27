use crate::index_queue::IndexJob;
use crate::store::Store;
use crate::types::{normalize, CoreError, Provider, Result, Source};
use crate::vectors::vector_bytes;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Serialize)]
pub struct SearchResult {
    pub conversation_id: String,
    pub message_id: String,
    pub provider: String,
    pub source_kind: String,
    pub title: String,
    pub date: i64,
    pub snippet: String,
}

impl Store {
    pub fn index_keyword_job(&mut self, job: &IndexJob) -> Result<()> {
        self.finish_index_job(job, |db| {
            db.execute(
                "DELETE FROM chunks WHERE message_id = ?1",
                [&job.message_id],
            )?;
            let title: String = db.query_row(
                "SELECT c.title FROM conversations c JOIN messages m ON m.conversation_id = c.id
                 WHERE m.id = ?1",
                [&job.message_id],
                |row| row.get(0),
            )?;
            let mut offsets: Vec<_> = job
                .content
                .char_indices()
                .map(|(offset, _)| offset)
                .collect();
            offsets.push(job.content.len());
            let mut start = 0;
            for index in 0.. {
                let end = (start + 1536).min(offsets.len() - 1);
                if start == end {
                    break;
                }
                let text = &job.content[offsets[start]..offsets[end]];
                insert_search_chunk(db, job, index, "keyword", start, end, text, &title)?;
                if end == offsets.len() - 1 {
                    break;
                }
                start = end - 256;
            }
            db.execute(
                "UPDATE index_jobs SET state = 'waiting_model' WHERE id = ?1",
                [&job.id],
            )?;
            Ok(())
        })
    }

    pub fn search_keywords(
        &self,
        input: &str,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<SearchResult>> {
        self.search(input, None, &SearchFilter::default(), offset, limit)
    }

    pub fn search(
        &self,
        input: &str,
        vector: Option<&[f32]>,
        filter: &SearchFilter,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<SearchResult>> {
        if input.len() > 4096 || input.contains('\0') {
            return Err(CoreError::InvalidInput);
        }
        let input = normalize(input.trim());
        let provider = filter.provider.map(Provider::key);
        if input.is_empty() {
            let mut query = self.db.prepare_cached(
                "SELECT c.id, m.id, c.provider, c.source_kind, c.title,
                 COALESCE(c.created_at, c.captured_at), substr(m.content, 1, 1536)
                 FROM conversations c JOIN messages m ON m.id = (
                     SELECT id FROM messages WHERE conversation_id = c.id ORDER BY ordinal, id LIMIT 1
                 )
                 WHERE (?1 IS NULL OR c.provider = ?1)
                   AND (?2 IS NULL OR COALESCE(c.created_at, c.captured_at) >= ?2)
                   AND (?3 IS NULL OR COALESCE(c.created_at, c.captured_at) < ?3)
                   AND (?6 IS NULL OR EXISTS(SELECT 1 FROM board_conversations WHERE board_id=?6 AND conversation_id=c.id))
                   AND (?7 IS NULL OR c.source_kind=?7)
                 ORDER BY c.updated_at DESC, c.id LIMIT ?4 OFFSET ?5",
            )?;
            let rows = query
                .query_map(
                    params![
                        provider,
                        filter.from,
                        filter.before,
                        limit.clamp(1, 100),
                        offset,
                        filter.board,
                        filter.source.map(Source::key)
                    ],
                    read_result,
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            return Ok(rows);
        }

        let expression = fts_expression(&input);
        let literal = input
            .chars()
            .any(|ch| !ch.is_alphanumeric() && !ch.is_whitespace());
        let keywords = if literal {
            self.candidates(
                "SELECT rowid, 0.0 AS score FROM chunk_fts WHERE instr(text, ?1) > 0",
                &input,
                filter,
            )?
        } else if expression.is_empty() {
            Vec::new()
        } else {
            self.candidates(
                "SELECT rowid, bm25(chunk_fts) AS score FROM chunk_fts WHERE chunk_fts MATCH ?1",
                &expression,
                filter,
            )?
        };
        let vectors = match vector {
            Some(vector) => self.candidates(
                "SELECT rowid, vec_distance_cosine(embedding, ?1) AS score FROM chunk_vectors",
                &vector_bytes(vector)?,
                filter,
            )?,
            None => Vec::new(),
        };
        let mut fused = HashMap::new();
        for candidates in [&keywords, &vectors] {
            for (rank, id) in candidates.iter().enumerate() {
                *fused.entry(*id).or_insert(0.0_f64) += 1.0 / (61 + rank) as f64;
            }
        }
        let mut ranked: Vec<_> = fused.into_iter().collect();
        ranked.sort_by(|(left_id, left_score), (right_id, right_score)| {
            right_score
                .total_cmp(left_score)
                .then_with(|| left_id.cmp(right_id))
        });
        let mut query = self.db.prepare_cached(
            "SELECT c.id, m.id, c.provider, c.source_kind, c.title,
                    COALESCE(c.created_at, c.captured_at), ch.text
             FROM chunks ch JOIN messages m ON m.id = ch.message_id
             JOIN conversations c ON c.id = m.conversation_id WHERE ch.rowid = ?1",
        )?;
        let mut seen = HashSet::new();
        let mut results = Vec::new();
        for (chunk, _) in ranked {
            let hit = query.query_row([chunk], read_result)?;
            if !seen.insert(hit.message_id.clone()) || seen.len() <= offset as usize {
                continue;
            }
            results.push(hit);
            if results.len() == limit.clamp(1, 100) as usize {
                break;
            }
        }
        Ok(results)
    }

    fn candidates(
        &self,
        source_sql: &str,
        needle: &dyn rusqlite::ToSql,
        filter: &SearchFilter,
    ) -> Result<Vec<i64>> {
        let sql = format!(
            "WITH scored AS MATERIALIZED ({source_sql})
             SELECT ch.rowid FROM scored JOIN chunks ch ON ch.rowid = scored.rowid
             JOIN messages m ON m.id = ch.message_id JOIN conversations c ON c.id = m.conversation_id
             WHERE (?2 IS NULL OR c.provider = ?2)
               AND (?3 IS NULL OR COALESCE(c.created_at, c.captured_at) >= ?3)
               AND (?4 IS NULL OR COALESCE(c.created_at, c.captured_at) < ?4)
               AND (?5 IS NULL OR EXISTS(SELECT 1 FROM board_conversations WHERE board_id=?5 AND conversation_id=c.id))
               AND (?6 IS NULL OR c.source_kind=?6)
             ORDER BY scored.score, ch.rowid LIMIT 50"
        );
        let mut query = self.db.prepare_cached(&sql)?;
        let rows = query
            .query_map(
                params![
                    needle,
                    filter.provider.map(Provider::key),
                    filter.from,
                    filter.before,
                    filter.board,
                    filter.source.map(Source::key)
                ],
                |row| row.get(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[derive(Default)]
pub struct SearchFilter {
    pub provider: Option<Provider>,
    pub from: Option<i64>,
    pub before: Option<i64>,
    pub board: Option<String>,
    pub source: Option<Source>,
}

pub(crate) fn fts_expression(input: &str) -> String {
    let terms: Vec<_> = input
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .take(32)
        .map(|term| format!("\"{term}\""))
        .collect();
    terms.join(" AND ")
}

fn read_result(row: &rusqlite::Row<'_>) -> rusqlite::Result<SearchResult> {
    Ok(SearchResult {
        conversation_id: row.get(0)?,
        message_id: row.get(1)?,
        provider: row.get(2)?,
        source_kind: row.get(3)?,
        title: row.get(4)?,
        date: row.get(5)?,
        snippet: row.get(6)?,
    })
}

pub(crate) fn insert_search_chunk(
    db: &Connection,
    job: &IndexJob,
    index: usize,
    model: &str,
    start: usize,
    end: usize,
    text: &str,
    title: &str,
) -> Result<()> {
    db.execute(
        "INSERT INTO chunks(message_id, revision, chunk_index, start_offset, end_offset, text, model_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![job.message_id, job.revision, index, start, end, text, model],
    )?;
    db.execute(
        "INSERT INTO chunk_fts(rowid, text, title) VALUES (?1, ?2, ?3)",
        params![db.last_insert_rowid(), normalize(text), normalize(title)],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversations::tests::turn;
    use crate::types::Provider;

    #[test]
    fn keyword_and_literal_search_find_code_and_remove_deleted_results() {
        let mut store = Store::memory().unwrap();
        let code = "Unexpected failure: E::<'a>(42)";
        let id = store
            .create_conversation(Provider::Chatgpt, "Compiler diagnostic", &[turn(code)])
            .unwrap();
        let job = store.claim_index_job(0).unwrap().unwrap();
        store.index_keyword_job(&job).unwrap();
        for query in [
            code,
            "unexpected failure",
            "compiler diagnostic",
            "E::<'a>(42)",
        ] {
            let results = store.search_keywords(query, 0, 20).unwrap();
            assert_eq!(results.len(), 1, "{query}");
            assert_eq!(results[0].conversation_id, id);
        }
        assert!(store.search_keywords("\" OR *", 0, 20).unwrap().is_empty());
        store
            .edit_message(&job.message_id, &turn("Replaced"))
            .unwrap();
        assert!(store.search_keywords(code, 0, 20).unwrap().is_empty());
        let job = store.claim_index_job(0).unwrap().unwrap();
        store.index_keyword_job(&job).unwrap();
        assert_eq!(store.search_keywords("replaced", 0, 20).unwrap().len(), 1);
        store.delete_conversation(&id).unwrap();
        assert!(store.search_keywords("replaced", 0, 20).unwrap().is_empty());
        assert_eq!(
            store
                .db
                .query_row("SELECT count(*) FROM chunk_fts", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn hybrid_filters_precede_candidate_limits_and_ranking() {
        use crate::vectors::{write_vector, DIMENSIONS};

        let mut store = Store::memory().unwrap();
        let mut vector = vec![0.0; DIMENSIONS];
        vector[0] = 1.0;
        let mut wanted = String::new();
        for index in 0..55 {
            let provider = if index >= 53 {
                Provider::Claude
            } else {
                Provider::Chatgpt
            };
            let id = store
                .create_conversation(provider, "Fixture", &[turn("compiler message")])
                .unwrap();
            store
                .db
                .execute(
                    "UPDATE conversations SET created_at = ?2 WHERE id = ?1",
                    params![id, index],
                )
                .unwrap();
            let job = store.claim_index_job(0).unwrap().unwrap();
            store.index_keyword_job(&job).unwrap();
            let chunk = store
                .db
                .query_row(
                    "SELECT rowid FROM chunks WHERE message_id = ?1",
                    [&job.message_id],
                    |row| row.get(0),
                )
                .unwrap();
            write_vector(&store.db, chunk, &vector).unwrap();
            if index == 54 {
                wanted = id;
            }
        }
        let filter = SearchFilter {
            provider: Some(Provider::Claude),
            from: Some(54),
            before: Some(55),
            board: None,
            source: None,
        };
        for query in ["compiler", "semantic-only", ""] {
            let hits = store.search(query, Some(&vector), &filter, 0, 20).unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].conversation_id, wanted);
        }
    }

    #[test]
    fn cli_source_filters_distinguish_same_provider_sources() {
        use crate::capture::tests::snapshot;
        let mut store = Store::memory().unwrap();
        let mut event = snapshot();
        event.source_url = None;
        event.source_kind = Source::CodexCli;
        let id = store.reconcile_snapshot(event.clone()).unwrap();
        event.source_kind = Source::Browser;
        store.reconcile_snapshot(event).unwrap();
        while let Some(job) = store.claim_index_job(0).unwrap() {
            store.index_keyword_job(&job).unwrap();
        }
        let filter = SearchFilter {
            source: Some(Source::CodexCli),
            ..SearchFilter::default()
        };
        for query in ["", "Fixture"] {
            let found = store.search(query, None, &filter, 0, 20).unwrap();
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].conversation_id, id);
            assert_eq!(found[0].source_kind, "codex_cli");
        }
    }
}
