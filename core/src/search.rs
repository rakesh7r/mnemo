use crate::index_queue::IndexJob;
use crate::store::Store;
use crate::types::{normalize, CoreError, Result};
use rusqlite::{params, Connection};
use serde::Serialize;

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
        if input.len() > 4096 || input.contains('\0') {
            return Err(CoreError::InvalidInput);
        }
        let input = normalize(input.trim());
        if input.is_empty() {
            return Ok(Vec::new());
        }
        let terms: Vec<_> = input
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|term| !term.is_empty())
            .take(32)
            .map(|term| format!("\"{term}\""))
            .collect();
        let expression = terms.join(" AND ");
        let literal = input
            .chars()
            .any(|ch| !ch.is_alphanumeric() && !ch.is_whitespace());
        let sql = if literal {
            "SELECT c.id, m.id, c.provider, c.source_kind, c.title, COALESCE(c.created_at, c.captured_at), ch.text
             FROM chunks ch JOIN messages m ON m.id = ch.message_id
             JOIN conversations c ON c.id = m.conversation_id
             WHERE instr((SELECT text FROM chunk_fts WHERE rowid = ch.rowid), ?1) > 0
             GROUP BY m.id ORDER BY max(c.updated_at) DESC, min(ch.rowid) LIMIT ?2 OFFSET ?3"
        } else if expression.is_empty() {
            return Ok(Vec::new());
        } else {
            "WITH ranked AS MATERIALIZED (
                 SELECT rowid AS chunk_id, bm25(chunk_fts) AS rank
                 FROM chunk_fts WHERE chunk_fts MATCH ?1
             ), hits AS (
                 SELECT c.id AS conversation_id, m.id AS message_id, c.provider, c.source_kind,
                        c.title, COALESCE(c.created_at, c.captured_at) AS date, ch.text,
                        ranked.rank, ch.rowid,
                        row_number() OVER (PARTITION BY m.id ORDER BY ranked.rank, ch.rowid) AS position
                 FROM ranked JOIN chunks ch ON ch.rowid = ranked.chunk_id
                 JOIN messages m ON m.id = ch.message_id JOIN conversations c ON c.id = m.conversation_id
             )
             SELECT conversation_id, message_id, provider, source_kind, title, date, text FROM hits
             WHERE position = 1 ORDER BY rank, rowid LIMIT ?2 OFFSET ?3"
        };
        let mut query = self.db.prepare_cached(sql)?;
        let needle = if literal { &input } else { &expression };
        let rows = query
            .query_map(params![needle, limit.clamp(1, 100), offset], |row| {
                Ok(SearchResult {
                    conversation_id: row.get(0)?,
                    message_id: row.get(1)?,
                    provider: row.get(2)?,
                    source_kind: row.get(3)?,
                    title: row.get(4)?,
                    date: row.get(5)?,
                    snippet: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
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
}
