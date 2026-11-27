use crate::{
    embeddings::MODEL_ID,
    store::Store,
    types::{CoreError, Result},
    vectors::DIMENSIONS,
};
use std::collections::BTreeMap;

#[derive(Clone)]
pub struct ConversationCentroid {
    pub id: String,
    pub title: String,
    pub values: Vec<f64>,
}

pub(crate) fn normalize(values: &mut [f64]) -> bool {
    let norm = values.iter().map(|value| value * value).sum::<f64>().sqrt();
    if !norm.is_finite() || norm == 0.0 {
        return false;
    }
    for value in values {
        *value /= norm;
    }
    true
}

pub(crate) fn cosine(left: &[f64], right: &[f64]) -> f64 {
    left.iter()
        .zip(right)
        .map(|(a, b)| a * b)
        .sum::<f64>()
        .clamp(-1.0, 1.0)
}

impl Store {
    pub fn conversation_centroids(&self) -> Result<Vec<ConversationCentroid>> {
        let mut query = self.db.prepare_cached(
            "SELECT c.id,c.title,v.embedding FROM chunk_vectors v JOIN chunks ch ON ch.rowid=v.rowid
             JOIN messages m ON m.id=ch.message_id JOIN conversations c ON c.id=m.conversation_id
             WHERE ch.model_id=?1 AND ch.revision=m.revision AND m.status='final'
               AND (NOT EXISTS(SELECT 1 FROM board_conversations WHERE conversation_id=c.id)
                 OR EXISTS(SELECT 1 FROM board_conversations bc JOIN boards b ON b.id=bc.board_id
                           WHERE bc.conversation_id=c.id AND b.archived_at IS NULL))
             ORDER BY c.id,ch.rowid",
        )?;
        let mut centroids = BTreeMap::new();
        let mut rows = query.query([MODEL_ID])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let title: String = row.get(1)?;
            let bytes: Vec<u8> = row.get(2)?;
            if bytes.len() != DIMENSIONS * 4 {
                return Err(CoreError::Storage);
            }
            let mut chunk: Vec<_> = bytes
                .chunks_exact(4)
                .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f64)
                .collect();
            if !normalize(&mut chunk) {
                continue;
            }
            let (_, sum) = centroids
                .entry(id)
                .or_insert_with(|| (title, vec![0.0; DIMENSIONS]));
            for (value, component) in sum.iter_mut().zip(chunk) {
                *value += component;
            }
        }
        Ok(centroids
            .into_iter()
            .filter_map(|(id, (title, mut values))| {
                normalize(&mut values).then_some(ConversationCentroid { id, title, values })
            })
            .collect())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{conversations::tests::turn, types::Provider, vectors::write_vector};

    pub fn seeded_chat(store: &mut Store, title: &str, embeddings: &[(usize, &str)]) -> String {
        let turns = vec![turn("Synthetic"); embeddings.len()];
        let id = store
            .create_conversation(Provider::Claude, title, &turns)
            .unwrap();
        for (axis, model) in embeddings {
            let job = store.claim_index_job(0).unwrap().unwrap();
            store.index_keyword_job(&job).unwrap();
            let chunk = store
                .db
                .query_row(
                    "UPDATE chunks SET model_id=?2 WHERE message_id=?1 RETURNING rowid",
                    rusqlite::params![job.message_id, model],
                    |r| r.get(0),
                )
                .unwrap();
            let mut vector = [0.0; DIMENSIONS];
            vector[*axis] = 1.0;
            write_vector(&store.db, chunk, &vector).unwrap();
        }
        id
    }

    #[test]
    fn centroid_normalizes_and_excludes_other_models() {
        let mut store = Store::memory().unwrap();
        let id = seeded_chat(
            &mut store,
            "Fixture",
            &[(0, MODEL_ID), (1, MODEL_ID), (2, "other")],
        );
        let result = store.conversation_centroids().unwrap();
        assert_eq!(result[0].id, id);
        assert_eq!(result[0].values[0], result[0].values[1]);
        assert_eq!(result[0].values[2], 0.0);
        assert!((cosine(&result[0].values, &result[0].values) - 1.0).abs() < 1e-9);
        assert_eq!(
            store.conversation_centroids().unwrap()[0].values,
            result[0].values
        );
    }
}
