use crate::store::Store;
use crate::types::{hash, CoreError, Result};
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
             WHERE position=1 AND activity<=?1 ORDER BY activity,id",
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
        self.visible_items(items, timestamp)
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

use crate::centroids::{cosine, normalize};
use crate::suggestions::BOARD_SIMILARITY;
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Serialize)]
pub struct Rediscovery {
    pub dormant: Vec<RediscoveryItem>,
    pub tasks: Vec<RediscoveryItem>,
    pub related: Vec<RediscoveryItem>,
}

impl Store {
    pub fn rediscovery(&self, timestamp: i64, days: i64) -> Result<Rediscovery> {
        Ok(Rediscovery {
            dormant: self.dormant_items(timestamp, days)?,
            tasks: self.open_rediscovery_tasks(timestamp)?,
            related: self.related_rediscovery_conversations(BOARD_SIMILARITY, timestamp)?,
        })
    }

    pub fn open_rediscovery_tasks(&self, timestamp: i64) -> Result<Vec<RediscoveryItem>> {
        let mut query=self.db.prepare_cached(
            "WITH eligible AS (
              SELECT b.id AS board,b.title AS board_title,k.id,k.title,k.updated_at,k.due_at,k.created_at,
                     ROW_NUMBER() OVER(PARTITION BY k.id ORDER BY b.updated_at DESC,b.id) AS position
              FROM knowledge_items k JOIN board_items bi ON bi.item_id=k.id JOIN boards b ON b.id=bi.board_id
              WHERE b.archived_at IS NULL AND k.kind='task' AND k.review_state='confirmed'
               AND k.task_state='open' AND k.superseded_by IS NULL
            )
            SELECT board,board_title,id,title,updated_at,due_at FROM eligible WHERE position=1
              ORDER BY due_at IS NULL,due_at,created_at,id",
        )?;
        let tasks = query
            .query_map([], |r| {
                let id: String = r.get(2)?;
                Ok(RediscoveryItem {
                    fingerprint: hash(&format!("task:{id}")),
                    board_id: r.get(0)?,
                    board_title: r.get(1)?,
                    item_id: Some(id),
                    conversation_id: None,
                    title: r.get(3)?,
                    reason: "Confirmed open task",
                    activity: r.get(4)?,
                    due_at: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.visible_items(tasks, timestamp)
    }

    pub fn related_rediscovery_conversations(
        &self,
        threshold: f64,
        timestamp: i64,
    ) -> Result<Vec<RediscoveryItem>> {
        if !(0.0..=1.0).contains(&threshold) {
            return Err(crate::types::CoreError::InvalidInput);
        }
        let centroids = self.conversation_centroids()?;
        if centroids.is_empty() {
            return Ok(Vec::new());
        }
        let vectors: BTreeMap<_, _> = centroids
            .iter()
            .map(|entry| (entry.id.as_str(), entry.values.as_slice()))
            .collect();
        let mut query=self.db.prepare_cached(
            "SELECT board_id,conversation_id FROM board_conversations bc JOIN boards b ON b.id=bc.board_id
               WHERE b.archived_at IS NULL
             UNION
             SELECT p.board_id,m.conversation_id FROM board_pins p JOIN messages m ON m.id=p.message_id
              AND m.revision=p.revision JOIN boards b ON b.id=p.board_id WHERE b.archived_at IS NULL",
        )?;
        let mut memberships: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            memberships
                .entry(row.get(0)?)
                .or_default()
                .insert(row.get(1)?);
        }
        let mut candidates = BTreeMap::new();
        for (board, excluded) in memberships {
            let mut center = vec![0.0; crate::vectors::DIMENSIONS];
            for id in &excluded {
                if let Some(values) = vectors.get(id.as_str()) {
                    for (element, value) in center.iter_mut().zip(*values) {
                        *element += value;
                    }
                }
            }
            if !normalize(&mut center) {
                continue;
            }
            for conversation in &centroids {
                if excluded.contains(&conversation.id) {
                    continue;
                }
                let score = cosine(&center, &conversation.values);
                if score < threshold {
                    continue;
                }
                let rank = candidates.entry(conversation.id.as_str()).or_insert((
                    0.0,
                    String::new(),
                    conversation.title.as_str(),
                ));
                if rank.1.is_empty() || score > rank.0 {
                    *rank = (score, board.clone(), conversation.title.as_str());
                }
            }
        }
        let mut ranked: Vec<_> = candidates.into_iter().collect();
        ranked.sort_by(|(ai, (a, ..)), (bi, (b, ..))| b.total_cmp(a).then_with(|| ai.cmp(bi)));
        let suppressed = self.suppressed_at(timestamp)?;
        ranked.into_iter()
            .filter(|(id,(_,board,_))| !suppressed.contains(&hash(&format!("related:{board}:{id}"))))
            .take(10).map(|(id,(_,board,title))| {
            let (board_title, activity)=self.db.query_row(
                "SELECT b.title,c.updated_at FROM boards b CROSS JOIN conversations c WHERE b.id=?1 AND c.id=?2",
                params![board,id],|r|Ok((r.get(0)?,r.get(1)?)),
            )?;
            Ok(RediscoveryItem {
                fingerprint:hash(&format!("related:{board}:{id}")),board_id:board,board_title,item_id:None,
                conversation_id:Some(id.to_owned()),title:title.to_owned(),reason:"Similar to conversations on this board",
                activity,due_at:None,
            })
        }).collect()
    }
}

#[cfg(test)]
mod related_tests {
    use super::*;
    use crate::{
        centroids::tests::seeded_chat,
        embeddings::MODEL_ID,
        evidence::EvidenceSpan,
        knowledge::{Kind, TaskState},
    };

    #[test]
    fn rediscover_only_open_confirmed_tasks_and_unpinned_related_conversations() {
        let mut store = Store::memory().unwrap();
        let board = store.create_board("Fixture", "", "blue").unwrap();
        let open = store
            .add_manual_item(&board, Kind::Task, "Open", "")
            .unwrap();
        let closed = store
            .add_manual_item(&board, Kind::Task, "Closed", "")
            .unwrap();
        store
            .set_task_state(&board, &closed, TaskState::Done, None)
            .unwrap();
        let anchor = seeded_chat(&mut store, "Anchor", &[(0, MODEL_ID)]);
        let related = seeded_chat(&mut store, "Related", &[(0, MODEL_ID)]);
        let pinned = seeded_chat(&mut store, "Pinned", &[(0, MODEL_ID)]);
        seeded_chat(&mut store, "Unrelated", &[(1, MODEL_ID)]);
        store.set_board_membership(&board, &anchor, true).unwrap();
        let span = EvidenceSpan {
            message_id: store.conversation(&pinned).unwrap().messages.remove(0).id,
            revision: 1,
            start_offset: 0,
            end_offset: 5,
        };
        store.pin_excerpt(&board, &span).unwrap();
        let result = store.rediscovery(0, DORMANT_DAYS).unwrap();
        assert_eq!(result.tasks.len(), 1);
        assert_eq!(result.tasks[0].item_id.as_deref(), Some(open.as_str()));
        assert_eq!(result.related.len(), 1);
        assert_eq!(
            result.related[0].conversation_id.as_deref(),
            Some(related.as_str())
        );
    }
}

#[derive(Serialize)]
pub struct Suppression {
    pub fingerprint: String,
    pub state: String,
    pub snoozed_until: Option<i64>,
}

impl Store {
    pub fn suppress_rediscovery(
        &mut self,
        fingerprint: &str,
        days: Option<u8>,
        timestamp: i64,
    ) -> Result<()> {
        if fingerprint.len() != 64
            || !fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit())
            || days.is_some_and(|days| days != 7 && days != 30)
        {
            return Err(CoreError::InvalidInput);
        }
        let state = if days.is_some() {
            "snoozed"
        } else {
            "dismissed"
        };
        let until = days.map(|days| timestamp.saturating_add(i64::from(days) * DAY_MS));
        self.db.execute(
            "INSERT INTO rediscovery_state(id,fingerprint,state,snoozed_until,updated_at) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(fingerprint) DO UPDATE SET state=?3,snoozed_until=?4,updated_at=?5",
            params![uuid::Uuid::new_v4().to_string(),fingerprint,state,until,timestamp],
        )?;
        Ok(())
    }

    pub fn restore_rediscovery(&mut self, fingerprint: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM rediscovery_state WHERE fingerprint=?1",
            [fingerprint],
        )?;
        Ok(())
    }

    pub fn rediscovery_suppression(&self, timestamp: i64) -> Result<Vec<Suppression>> {
        let mut query = self.db.prepare_cached(
            "SELECT fingerprint,state,snoozed_until FROM rediscovery_state
             WHERE state='dismissed' OR snoozed_until>?1 ORDER BY updated_at DESC,fingerprint",
        )?;
        let rows = query
            .query_map([timestamp], |r| {
                Ok(Suppression {
                    fingerprint: r.get(0)?,
                    state: r.get(1)?,
                    snoozed_until: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    fn suppressed_at(&self, timestamp: i64) -> Result<HashSet<String>> {
        Ok(self
            .rediscovery_suppression(timestamp)?
            .into_iter()
            .map(|entry| entry.fingerprint)
            .collect())
    }

    fn visible_items(
        &self,
        items: Vec<RediscoveryItem>,
        timestamp: i64,
    ) -> Result<Vec<RediscoveryItem>> {
        let suppressed = self.suppressed_at(timestamp)?;
        Ok(items
            .into_iter()
            .filter(|item| !suppressed.contains(&item.fingerprint))
            .take(10)
            .collect())
    }
}

#[cfg(test)]
mod suppression_tests {
    use super::*;
    use crate::{knowledge::Kind, store::tests::TestDirectory};

    #[test]
    fn snooze_expires_and_dismissal_restores_across_restart() {
        let dir = TestDirectory::new();
        let mut store = Store::open(&dir.db()).unwrap();
        let board = store.create_board("Fixture", "", "blue").unwrap();
        store
            .add_manual_item(&board, Kind::Task, "Task", "")
            .unwrap();
        let fingerprint = store
            .open_rediscovery_tasks(0)
            .unwrap()
            .remove(0)
            .fingerprint;
        let time = 10 * DAY_MS;
        store
            .suppress_rediscovery(&fingerprint, Some(7), time)
            .unwrap();
        assert!(store
            .open_rediscovery_tasks(time + 7 * DAY_MS - 1)
            .unwrap()
            .is_empty());
        drop(store);
        let mut store = Store::open(&dir.db()).unwrap();
        assert_eq!(
            store
                .open_rediscovery_tasks(time + 7 * DAY_MS)
                .unwrap()
                .len(),
            1
        );
        store
            .suppress_rediscovery(&fingerprint, None, time)
            .unwrap();
        assert!(store.open_rediscovery_tasks(i64::MAX).unwrap().is_empty());
        store.restore_rediscovery(&fingerprint).unwrap();
        assert_eq!(store.open_rediscovery_tasks(time).unwrap().len(), 1);
    }
}
