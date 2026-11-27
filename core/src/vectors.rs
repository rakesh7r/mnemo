use crate::store::Store;
use crate::types::{CoreError, Result};
use rusqlite::{ffi, params, Connection};
use sqlite_vec as _;
use std::ffi::{c_char, c_int};
use std::sync::OnceLock;

pub const DIMENSIONS: usize = 384;

extern "C" {
    fn sqlite3_vec_init(
        db: *mut ffi::sqlite3,
        error: *mut *mut c_char,
        api: *const ffi::sqlite3_api_routines,
    ) -> c_int;
}

pub(crate) fn register() -> Result<()> {
    static STATUS: OnceLock<c_int> = OnceLock::new();
    // sqlite-vec 0.1.6 compiles its C entry point with SQLITE_CORE. Its three
    // parameter signature matches SQLite's auto-extension callback ABI.
    let status =
        STATUS.get_or_init(|| unsafe { ffi::sqlite3_auto_extension(Some(sqlite3_vec_init)) });
    if *status == ffi::SQLITE_OK {
        Ok(())
    } else {
        Err(CoreError::Storage)
    }
}

pub(crate) fn vector_bytes(values: &[f32]) -> Result<Vec<u8>> {
    if values.len() != DIMENSIONS
        || values.iter().any(|value| !value.is_finite())
        || values.iter().all(|value| *value == 0.0)
    {
        return Err(CoreError::InvalidInput);
    }
    Ok(values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect())
}

pub fn write_vector(db: &Connection, rowid: i64, values: &[f32]) -> Result<()> {
    let bytes = vector_bytes(values)?;
    if db.execute(
        "INSERT INTO chunk_vectors(rowid, embedding) SELECT rowid, ?2 FROM chunks WHERE rowid = ?1",
        params![rowid, bytes],
    )? == 0
    {
        return Err(CoreError::NotFound);
    }
    Ok(())
}

impl Store {
    pub fn nearest_vectors(&self, values: &[f32], limit: u32) -> Result<Vec<(i64, f64)>> {
        let bytes = vector_bytes(values)?;
        let mut query = self.db.prepare_cached(
            "SELECT rowid, distance FROM chunk_vectors WHERE embedding MATCH ?1 AND k = ?2
             ORDER BY distance",
        )?;
        let rows = query
            .query_map(params![bytes, limit.clamp(1, 100)], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversations::tests::turn;
    use crate::types::Provider;

    #[test]
    fn cosine_neighbors_and_conversation_delete() {
        let mut store = Store::memory().unwrap();
        let mut near = [0.0; DIMENSIONS];
        near[0] = 1.0;
        let mut far = [0.0; DIMENSIONS];
        far[1] = 1.0;
        let mut indexed = Vec::new();
        for vector in [&near, &far] {
            let id = store
                .create_conversation(Provider::Unknown, "Fixture", &[turn("Text")])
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
            write_vector(&store.db, chunk, vector).unwrap();
            indexed.push((id, chunk));
        }
        let hits = store.nearest_vectors(&near, 2).unwrap();
        assert_eq!(hits, vec![(indexed[0].1, 0.0), (indexed[1].1, 1.0)]);
        store.delete_conversation(&indexed[0].0).unwrap();
        assert_eq!(
            store.nearest_vectors(&near, 2).unwrap(),
            vec![(indexed[1].1, 1.0)]
        );
        assert!(store.nearest_vectors(&[f32::NAN; DIMENSIONS], 2).is_err());
    }
}
