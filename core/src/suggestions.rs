use crate::centroids::{cosine, normalize, ConversationCentroid};
use crate::types::{CoreError, Result};
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct ClusterSuggestion {
    pub title: String,
    pub members: Vec<(String, f64)>,
}

pub const BOARD_SIMILARITY: f64 = 0.78;

pub fn cluster_suggestions(
    input: &[ConversationCentroid],
    threshold: f64,
) -> Result<Vec<ClusterSuggestion>> {
    if !(0.0..=1.0).contains(&threshold) {
        return Err(CoreError::InvalidInput);
    }
    struct Cluster<'a> {
        sum: Vec<f64>,
        center: Vec<f64>,
        rows: Vec<&'a ConversationCentroid>,
    }
    let mut ordered: Vec<_> = input.iter().collect();
    ordered.sort_by(|a, b| a.id.cmp(&b.id));
    ordered.dedup_by(|a, b| a.id == b.id);
    let mut clusters: Vec<Cluster<'_>> = Vec::new();
    for row in ordered {
        let best = clusters
            .iter()
            .enumerate()
            .map(|(index, cluster)| (index, cosine(&cluster.center, &row.values)))
            .filter(|(_, score)| *score >= threshold)
            .max_by(|(ai, a), (bi, b)| a.total_cmp(b).then_with(|| bi.cmp(ai)));
        if let Some((index, _)) = best {
            let cluster = &mut clusters[index];
            for (value, component) in cluster.sum.iter_mut().zip(&row.values) {
                *value += component;
            }
            cluster.center.clone_from(&cluster.sum);
            normalize(&mut cluster.center);
            cluster.rows.push(row);
        } else {
            clusters.push(Cluster {
                sum: row.values.clone(),
                center: row.values.clone(),
                rows: vec![row],
            });
        }
    }
    Ok(clusters
        .into_iter()
        .filter(|cluster| cluster.rows.len() >= 3)
        .take(20)
        .map(|cluster| {
            let mut terms = BTreeMap::new();
            for row in &cluster.rows {
                for term in row
                    .title
                    .split(|ch: char| !ch.is_alphanumeric())
                    .map(str::to_lowercase)
                {
                    if term.chars().count() > 3
                        && !["with", "from", "this", "that", "chat", "conversation"]
                            .contains(&term.as_str())
                    {
                        *terms.entry(term).or_insert(0) += 1;
                    }
                }
            }
            let mut terms: Vec<_> = terms.into_iter().collect();
            terms.sort_by(|(at, an), (bt, bn)| bn.cmp(an).then_with(|| at.cmp(bt)));
            let title: Vec<_> = terms.into_iter().take(3).map(|(term, _)| term).collect();
            let title = if title.is_empty() {
                "Related conversations".to_owned()
            } else {
                title.join(" ")
            };
            ClusterSuggestion {
                title,
                members: cluster
                    .rows
                    .into_iter()
                    .map(|row| (row.id.clone(), cosine(&cluster.center, &row.values)))
                    .collect(),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greedy_clusters_group_three_related_conversations() {
        let input: Vec<_> = (0..4)
            .map(|n| ConversationCentroid {
                id: n.to_string(),
                title: if n < 3 { "Swift packaging" } else { "Invoice" }.into(),
                values: if n < 3 {
                    vec![1.0, 0.0]
                } else {
                    vec![0.0, 1.0]
                },
            })
            .rev()
            .collect();
        let candidates = cluster_suggestions(&input, BOARD_SIMILARITY).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0]
                .members
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            ["0", "1", "2"]
        );
        assert!(candidates[0].title.contains("swift"));
        assert!(cluster_suggestions(&input, 3.0).is_err());
    }
}

use crate::boards::{
    create_board_on, exists, link_conversation_on, require_active_board, touch_board,
};
use crate::store::Store;
use crate::types::{hash, now};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};
use uuid::Uuid;

#[derive(Serialize)]
pub struct BoardSuggestion {
    pub id: String,
    pub title: String,
    pub members: Vec<(String, String)>,
}

impl Store {
    pub fn refresh_board_suggestions(&mut self, threshold: f64) -> Result<()> {
        let candidates = cluster_suggestions(&self.conversation_centroids()?, threshold)?;
        let tx = self.db.transaction()?;
        let existing = {
            let mut query = tx.prepare(
                "SELECT 'suggestion:'||s.id,m.conversation_id FROM suggestion_members m
                 JOIN board_suggestions s ON s.id=m.suggestion_id WHERE s.state IN ('dismissed','accepted')
                 UNION ALL
                 SELECT 'board:'||b.id,m.conversation_id FROM board_conversations m
                 JOIN boards b ON b.id=m.board_id WHERE b.archived_at IS NULL",
            )?;
            let mut rows = query.query([])?;
            let mut groups: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            while let Some(row) = rows.next()? {
                groups.entry(row.get(0)?).or_default().insert(row.get(1)?);
            }
            groups
        };
        let timestamp = now();
        let mut refreshed = HashSet::new();
        for candidate in candidates {
            let members: BTreeSet<_> = candidate.members.iter().map(|(id, _)| id.clone()).collect();
            if existing.values().any(|previous| {
                let intersection = members.intersection(previous).count();
                (intersection as f64) / ((members.len() + previous.len() - intersection) as f64)
                    >= 0.8
            }) {
                continue;
            }
            let fingerprint = hash(&members.iter().cloned().collect::<Vec<_>>().join("\n"));
            let id = Uuid::new_v4().to_string();
            let updated: Option<String> = tx.query_row(
                "INSERT INTO board_suggestions(id,fingerprint,title,state,created_at,updated_at)
                 VALUES(?1,?2,?3,'suggested',?4,?4)
                 ON CONFLICT(fingerprint) DO UPDATE SET updated_at=?4,title=?3
                   WHERE board_suggestions.state='suggested' RETURNING id",
                params![id,fingerprint,candidate.title,timestamp], |row| row.get(0),
            ).optional()?;
            let Some(id) = updated else {
                continue;
            };
            for (conversation, score) in candidate.members {
                tx.execute(
                    "INSERT INTO suggestion_members VALUES(?1,?2,?3)
                     ON CONFLICT(suggestion_id,conversation_id) DO UPDATE SET score=excluded.score",
                    params![id, conversation, score],
                )?;
            }
            refreshed.insert(id);
        }
        let stale = {
            let mut query =
                tx.prepare("SELECT id FROM board_suggestions WHERE state='suggested'")?;
            let rows = query
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for id in stale {
            if !refreshed.contains(&id) {
                tx.execute("DELETE FROM board_suggestions WHERE id=?1", [id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn board_suggestions(&self) -> Result<Vec<BoardSuggestion>> {
        let mut query = self.db.prepare_cached(
            "SELECT s.id,s.title,c.id,c.title FROM board_suggestions s
             JOIN suggestion_members m ON m.suggestion_id=s.id JOIN conversations c ON c.id=m.conversation_id
             WHERE s.state='suggested' ORDER BY s.id,c.id",
        )?;
        let mut rows = query.query([])?;
        let mut suggestions = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let title: String = row.get(1)?;
            suggestions
                .entry(id.clone())
                .or_insert_with(|| BoardSuggestion {
                    id,
                    title,
                    members: Vec::new(),
                })
                .members
                .push((row.get(2)?, row.get(3)?));
        }
        Ok(suggestions.into_values().collect())
    }

    pub fn dismiss_suggestion(&mut self, id: &str) -> Result<()> {
        exists(self.db.execute(
            "UPDATE board_suggestions SET state='dismissed',updated_at=?2 WHERE id=?1 AND state='suggested'",
            params![id,now()],
        )?)
    }

    pub fn accept_suggestion(
        &mut self,
        id: &str,
        title: Option<&str>,
        target: Option<&str>,
        selected: &[String],
    ) -> Result<String> {
        let tx = self.db.transaction()?;
        let (state, proposed, accepted): (String, String, Option<String>) = tx
            .query_row(
                "SELECT state,title,accepted_board_id FROM board_suggestions WHERE id=?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or(CoreError::NotFound)?;
        if state == "accepted" {
            return accepted.ok_or(CoreError::NotFound);
        }
        if state != "suggested" || selected.is_empty() {
            return Err(CoreError::InvalidInput);
        }
        for conversation in selected {
            let member: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM suggestion_members
                WHERE suggestion_id=?1 AND conversation_id=?2)",
                params![id, conversation],
                |r| r.get(0),
            )?;
            if !member {
                return Err(CoreError::InvalidInput);
            }
        }
        let timestamp = now();
        let board = if let Some(target) = target {
            require_active_board(&tx, target)?;
            target.to_owned()
        } else {
            create_board_on(&tx, title.unwrap_or(&proposed), "", "blue", timestamp)?
        };
        for conversation in selected {
            link_conversation_on(&tx, &board, conversation, "suggested", timestamp)?;
        }
        touch_board(&tx, &board, timestamp)?;
        tx.execute("UPDATE board_suggestions SET state='accepted',accepted_board_id=?2,updated_at=?3 WHERE id=?1",
            params![id,board,timestamp])?;
        tx.commit()?;
        Ok(board)
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    use crate::centroids::tests::seeded_chat;
    use crate::embeddings::MODEL_ID;
    use crate::store::tests::TestDirectory;

    fn cluster(store: &mut Store, axis: usize, size: usize) {
        for _ in 0..size {
            seeded_chat(store, "Synthetic Swift planning", &[(axis, MODEL_ID)]);
        }
    }

    #[test]
    fn suggestions_dismiss_near_duplicates_and_accept_only_once() {
        let dir = TestDirectory::new();
        let mut store = Store::open(&dir.db()).unwrap();
        cluster(&mut store, 0, 4);
        store.refresh_board_suggestions(BOARD_SIMILARITY).unwrap();
        let suggestion = store.board_suggestions().unwrap().remove(0);
        store.dismiss_suggestion(&suggestion.id).unwrap();
        cluster(&mut store, 0, 1);
        drop(store);

        let mut store = Store::open(&dir.db()).unwrap();
        store.refresh_board_suggestions(BOARD_SIMILARITY).unwrap();
        assert!(store.board_suggestions().unwrap().is_empty());
        cluster(&mut store, 1, 3);
        store.refresh_board_suggestions(BOARD_SIMILARITY).unwrap();
        let suggestion = store.board_suggestions().unwrap().remove(0);
        let selected: Vec<_> = suggestion.members.into_iter().map(|(id, _)| id).collect();
        let accepted = store
            .accept_suggestion(&suggestion.id, Some("Approved planning"), None, &selected)
            .unwrap();
        assert_eq!(
            store
                .accept_suggestion(&suggestion.id, None, None, &selected)
                .unwrap(),
            accepted
        );
        assert_eq!(store.list_boards(false).unwrap().len(), 1);
        assert_eq!(store.board_conversations(&accepted).unwrap().len(), 3);
    }
}
