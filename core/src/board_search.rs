use crate::boards::BoardPin;
use crate::evidence::{item_sources, ResolvedEvidence};
use crate::knowledge::{item_from_row, KnowledgeItem};
use crate::search::{fts_expression, SearchFilter, SearchResult};
use crate::store::Store;
use crate::types::{normalize, CoreError, Result};
use rusqlite::params;
use serde::Serialize;

#[derive(Serialize)]
pub struct BoardSearch {
    pub conversations: Vec<SearchResult>,
    pub notes: Vec<BoardSearchNote>,
    pub excerpts: Vec<BoardPin>,
}

#[derive(Serialize)]
pub struct BoardSearchNote {
    pub item: KnowledgeItem,
    pub evidence: Vec<ResolvedEvidence>,
}

impl Store {
    pub fn search_board(
        &self,
        board: &str,
        text: &str,
        vector: Option<&[f32]>,
    ) -> Result<BoardSearch> {
        self.board(board)?;
        let filter = SearchFilter {
            board: Some(board.to_owned()),
            ..SearchFilter::default()
        };
        let conversations = self.search(text, vector, &filter, 0, 20)?;
        let expression = fts_expression(text);
        let mut query = self.db.prepare_cached(
            "SELECT k.id,k.kind,k.title,k.body,k.origin,k.review_state,k.task_state,k.created_at,
                    k.updated_at,k.due_at,k.superseded_by,b.position
             FROM board_items b JOIN knowledge_items k ON k.id=b.item_id
             WHERE b.board_id=?1 AND k.review_state='confirmed' AND k.superseded_by IS NULL
             AND (?2='' OR k.rowid IN(SELECT rowid FROM knowledge_fts WHERE knowledge_fts MATCH ?2))
             ORDER BY b.position,k.id LIMIT 20",
        )?;
        let notes = query
            .query_map(params![board, expression], item_from_row)?
            .map(|row| -> Result<_> {
                let item = row.map_err(CoreError::from)?;
                let evidence = item_sources(&self.db, &item.id)?;
                Ok(BoardSearchNote { item, evidence })
            })
            .collect::<Result<Vec<_>>>()?;
        let needle = normalize(text.trim()).to_lowercase();
        let excerpts = self
            .board_pins(board)?
            .into_iter()
            .filter(|pin| {
                pin.text
                    .as_ref()
                    .is_some_and(|quote| normalize(quote).to_lowercase().contains(&needle))
            })
            .take(20)
            .collect();
        Ok(BoardSearch {
            conversations,
            notes,
            excerpts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversations::tests::turn;
    use crate::evidence::EvidenceSpan;
    use crate::knowledge::Kind;
    use crate::types::Provider;

    #[test]
    fn board_scoped_search_does_not_leak_chats_cards_or_chunks() {
        let mut store = Store::memory().unwrap();
        let a = store.create_board("A", "", "blue").unwrap();
        let b = store.create_board("B", "", "blue").unwrap();
        for board in [&a, &b] {
            let chat = store
                .create_conversation(Provider::Chatgpt, "Fixture", &[turn("keyword hidden")])
                .unwrap();
            store.set_board_membership(board, &chat, true).unwrap();
            let job = store.claim_index_job(0).unwrap().unwrap();
            store.index_keyword_job(&job).unwrap();
            store
                .add_manual_item(board, Kind::Note, "keyword note", "")
                .unwrap();
        }
        let chat = store
            .create_conversation(Provider::Claude, "Outside", &[turn("hidden keyword")])
            .unwrap();
        let turn = store.conversation(&chat).unwrap().messages.remove(0);
        store
            .pin_excerpt(
                &a,
                &EvidenceSpan {
                    message_id: turn.id,
                    revision: 1,
                    start_offset: 7,
                    end_offset: 14,
                },
            )
            .unwrap();
        let hit = store.search_board(&a, "keyword", None).unwrap();
        assert_eq!(hit.conversations.len(), 1);
        assert_eq!(hit.notes.len(), 1);
        assert_eq!(hit.excerpts.len(), 1);
        assert!(store
            .search_board(&a, "hidden", None)
            .unwrap()
            .excerpts
            .is_empty());
        let other = store.search_board(&b, "keyword", None).unwrap();
        assert_ne!(
            hit.conversations[0].conversation_id,
            other.conversations[0].conversation_id
        );
        assert_ne!(hit.notes[0].item.id, other.notes[0].item.id);
        assert!(other.excerpts.is_empty());
    }
}
