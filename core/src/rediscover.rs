use crate::store::Store;
use crate::types::{hash, Result};
use rusqlite::params;
use serde::Serialize;

pub const DAY_MS: i64 = 86_400_000;
pub const DORMANT_DAYS: i64 = 14;

#[derive(Serialize)]
pub struct RediscoveryItem {
    pub fingerprint: String,
    pub board_id: String,
    pub board_title: String,
    pub item_id: Option<String>,
    pub conversation_id: Option<String>,
    pub title: String,
    pub reason: &'static str,
    pub activity: i64,
    pub due_at: Option<i64>,
}

impl Store {
    pub fn dormant_items(&self, timestamp: i64, days: i64) -> Result<Vec<RediscoveryItem>> {
        let cutoff = timestamp.saturating_sub(days.clamp(1, 3650) * DAY_MS);
        let mut query=self.db.prepare_cached(
            "WITH eligible AS (
               SELECT b.id AS board,b.title AS board_title,k.id,k.title,MAX(b.updated_at,k.updated_at) AS activity,
                      ROW_NUMBER() OVER (PARTITION BY k.id ORDER BY b.updated_at DESC,b.id) AS position
               FROM knowledge_items k JOIN board_items bi ON bi.item_id=k.id JOIN boards b ON b.id=bi.board_id
               WHERE k.kind IN ('idea','plan') AND k.review_state='confirmed' AND k.superseded_by IS NULL
                 AND b.archived_at IS NULL
             )
             SELECT board,board_title,id,title,activity FROM eligible
             WHERE position=1 AND activity<=?1 ORDER BY activity,id LIMIT 10",
        )?;
        let items = query
            .query_map(params![cutoff], |r| {
                let id: String = r.get(2)?;
                Ok(RediscoveryItem {
                    fingerprint: hash(&format!("dormant:{id}")),
                    board_id: r.get(0)?,
                    board_title: r.get(1)?,
                    item_id: Some(id),
                    conversation_id: None,
                    title: r.get(3)?,
                    reason: "Saved idea or plan without recent activity",
                    activity: r.get(4)?,
                    due_at: None,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::Kind;

    #[test]
    fn dormant_cutoff_uses_board_and_item_activity_and_skips_archived() {
        let mut store = Store::memory().unwrap();
        let now = 100 * DAY_MS;
        let mut expected = Vec::new();
        for days in [13, 14, 15, 16] {
            let board = store
                .create_board(&format!("Board {days}"), "", "blue")
                .unwrap();
            let item = store
                .add_manual_item(&board, Kind::Plan, &format!("Plan {days}"), "")
                .unwrap();
            store
                .db
                .execute(
                    "UPDATE boards SET updated_at=?2,archived_at=?3 WHERE id=?1",
                    params![board, now - days * DAY_MS, (days == 16).then_some(now)],
                )
                .unwrap();
            store
                .db
                .execute(
                    "UPDATE knowledge_items SET updated_at=?2 WHERE id=?1",
                    params![item, now - 20 * DAY_MS],
                )
                .unwrap();
            if days == 14 || days == 15 {
                expected.push(item);
            }
        }
        let items = store.dormant_items(now, DORMANT_DAYS).unwrap();
        expected.reverse();
        assert_eq!(
            items
                .iter()
                .filter_map(|item| item.item_id.clone())
                .collect::<Vec<_>>(),
            expected
        );
    }
}
