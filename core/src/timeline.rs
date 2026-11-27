use crate::{store::Store, types::Result};
use rusqlite::params;
use serde::Serialize;

#[derive(Serialize)]
pub struct TimelineEvent {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub timestamp: i64,
    pub date_basis: String,
    pub conversation_id: Option<String>,
    pub item_id: Option<String>,
}

impl Store {
    pub fn board_timeline(&self, board: &str, kind: Option<&str>) -> Result<Vec<TimelineEvent>> {
        self.board(board)?;
        let mut query=self.db.prepare_cached(
            "WITH events AS (
                 SELECT 'member:'||c.id AS id,'membership' AS kind,c.title,b.added_at AS stamp,
                        'local_activity' AS basis,c.id AS chat,NULL AS item
                   FROM board_conversations b JOIN conversations c ON c.id=b.conversation_id WHERE b.board_id=?1
                 UNION ALL
                 SELECT 'chat:'||c.id,'conversation',c.title,COALESCE(c.created_at,c.captured_at),
                        CASE WHEN c.created_at IS NULL THEN 'capture_time' ELSE 'original_source' END,c.id,NULL
                   FROM board_conversations b JOIN conversations c ON c.id=b.conversation_id WHERE b.board_id=?1
                 UNION ALL
                 SELECT 'item:'||k.id,'knowledge',k.title,k.created_at,'local_activity',NULL,k.id
                   FROM board_items b JOIN knowledge_items k ON k.id=b.item_id WHERE b.board_id=?1
                     AND k.review_state='confirmed'
             )
             SELECT id,kind,title,stamp,basis,chat,item FROM events
             WHERE (?2 IS NULL OR kind=?2) ORDER BY stamp DESC,id LIMIT 150",
        )?;
        let rows = query
            .query_map(params![board, kind], |r| {
                Ok(TimelineEvent {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    title: r.get(2)?,
                    timestamp: r.get(3)?,
                    date_basis: r.get(4)?,
                    conversation_id: r.get(5)?,
                    item_id: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{conversations::tests::turn, knowledge::Kind, types::Provider};

    #[test]
    fn timeline_orders_equal_dates_and_labels_missing_original_time() {
        let mut store = Store::memory().unwrap();
        let board = store.create_board("Fixture", "", "blue").unwrap();
        for timestamp in [None, Some(40_i64)] {
            let id = store
                .create_conversation(Provider::Unknown, "Synthetic", &[turn("Fixture")])
                .unwrap();
            store
                .db
                .execute(
                    "UPDATE conversations SET captured_at=40,created_at=?2 WHERE id=?1",
                    params![id, timestamp],
                )
                .unwrap();
            store.set_board_membership(&board, &id, true).unwrap();
        }
        store
            .add_manual_item(&board, Kind::Note, "Fixture", "")
            .unwrap();
        let events = store.board_timeline(&board, Some("conversation")).unwrap();
        assert_eq!(events.len(), 2);
        assert!(events[0].id < events[1].id);
        assert!(events
            .iter()
            .any(|event| event.date_basis == "capture_time"));
        assert!(events
            .iter()
            .any(|event| event.date_basis == "original_source"));
        assert_eq!(store.board_timeline(&board, None).unwrap().len(), 5);
    }
}
