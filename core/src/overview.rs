use crate::boards::require_active_board;
use crate::evidence::{resolve, EvidenceSpan};
use crate::intelligence::SourceWindow;
use crate::store::Store;
use crate::structured::{validate_quote, QuoteReference};
use crate::types::{hash, now, CoreError, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize)]
pub struct BoardOverview {
    pub conversation_count: u32,
    pub pin_count: u32,
    pub confirmed_count: u32,
    pub open_tasks: u32,
    pub recent_titles: Vec<String>,
    pub summary: Option<Vec<SummaryLine>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryBullet {
    pub text: String,
    pub evidence: Vec<QuoteReference>,
}

#[derive(Serialize, Deserialize)]
pub struct SummaryLine {
    pub text: String,
    pub evidence: Vec<EvidenceSpan>,
}

impl Store {
    pub fn board_overview(&self, board: &str) -> Result<BoardOverview> {
        self.board(board)?;
        let (conversation_count,pin_count,confirmed_count,open_tasks) = self.db.query_row(
            "SELECT
             (SELECT count(*) FROM board_conversations WHERE board_id=?1),
             (SELECT count(*) FROM board_pins p JOIN messages m ON m.id=p.message_id AND m.revision=p.revision WHERE p.board_id=?1),
             (SELECT count(*) FROM board_items b JOIN knowledge_items k ON k.id=b.item_id WHERE b.board_id=?1 AND k.review_state='confirmed'),
             (SELECT count(*) FROM board_items b JOIN knowledge_items k ON k.id=b.item_id WHERE b.board_id=?1 AND k.task_state='open')",
            [board],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        )?;
        let mut query = self.db.prepare_cached(
            "SELECT c.title FROM board_conversations bc JOIN conversations c ON c.id=bc.conversation_id
             WHERE bc.board_id=?1 ORDER BY bc.added_at DESC,c.id LIMIT 5",
        )?;
        let recent_titles = query
            .query_map([board], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let stored: Option<String> = self.db.query_row(
            "SELECT summary.text FROM board_summaries summary WHERE summary.board_id=?1 AND summary.state='current'
             AND EXISTS(SELECT 1 FROM summary_sources WHERE board_id=?1)
             AND NOT EXISTS(
                SELECT 1 FROM summary_sources ss LEFT JOIN messages m ON m.id=ss.message_id AND m.revision=ss.revision
                LEFT JOIN board_conversations bc ON bc.conversation_id=m.conversation_id AND bc.board_id=ss.board_id
                WHERE ss.board_id=?1 AND (m.id IS NULL OR bc.conversation_id IS NULL)
             )",[board],|r|r.get(0),
        ).optional()?;
        let summary = stored
            .map(|text| serde_json::from_str(&text).map_err(|_| CoreError::Storage))
            .transpose()?;
        Ok(BoardOverview {
            conversation_count,
            pin_count,
            confirmed_count,
            open_tasks,
            recent_titles,
            summary,
        })
    }

    pub fn save_board_summary(
        &mut self,
        board: &str,
        model: &str,
        bullets: Vec<SummaryBullet>,
        windows: &[SourceWindow],
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        save_summary_on(&tx, board, model, bullets, windows)?;
        tx.commit()?;
        Ok(())
    }
}

pub(crate) fn save_summary_on(
    tx: &rusqlite::Connection,
    board: &str,
    model: &str,
    bullets: Vec<SummaryBullet>,
    windows: &[SourceWindow],
) -> Result<()> {
    if bullets.is_empty() || bullets.len() > 10 || model.trim().is_empty() {
        return Err(CoreError::InvalidInput);
    }
    require_active_board(tx, board)?;
    let mut source_revisions = BTreeSet::new();
    let mut summary = Vec::new();
    for bullet in bullets {
        if bullet.text.trim().is_empty()
            || bullet.text.len() > 2_048
            || bullet.evidence.is_empty()
            || bullet.evidence.len() > 8
        {
            return Err(CoreError::InvalidInput);
        }
        let mut evidence = Vec::new();
        for citation in bullet.evidence {
            let (span, _) = validate_quote(&citation, windows)?;
            if resolve(tx, &span)? != citation.quote {
                return Err(CoreError::InvalidInput);
            }
            let member: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM messages m JOIN board_conversations b ON b.conversation_id=m.conversation_id
                     WHERE m.id=?1 AND m.status='final' AND b.board_id=?2)",
                    params![span.message_id,board],|r|r.get(0),
                )?;
            if !member {
                return Err(CoreError::InvalidInput);
            }
            source_revisions.insert((span.message_id.clone(), span.revision));
            evidence.push(span);
        }
        summary.push(SummaryLine {
            text: bullet.text,
            evidence,
        });
    }
    let fingerprint =
        hash(&serde_json::to_string(&source_revisions).map_err(|_| CoreError::InvalidInput)?);
    let text = serde_json::to_string(&summary).map_err(|_| CoreError::InvalidInput)?;
    tx.execute(
            "INSERT INTO board_summaries VALUES(?1,?2,?3,?4,'current',?5)
             ON CONFLICT(board_id) DO UPDATE SET text=?2,input_fingerprint=?3,model_id=?4,state='current',updated_at=?5",
            params![board,text,fingerprint,model,now()],
        )?;
    tx.execute("DELETE FROM summary_sources WHERE board_id=?1", [board])?;
    for (message, revision) in source_revisions {
        tx.execute(
            "INSERT INTO summary_sources VALUES(?1,?2,?3)",
            params![board, message, revision],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{conversations::tests::turn, types::Provider};

    #[test]
    fn summary_requires_citations_and_hides_edited_evidence() {
        let mut store = Store::memory().unwrap();
        let board = store.create_board("Fixture", "", "blue").unwrap();
        let chat = store
            .create_conversation(
                Provider::Unknown,
                "Local source",
                &[turn("Exact synthetic quote")],
            )
            .unwrap();
        let id = store.conversation(&chat).unwrap().messages.remove(0).id;
        store.set_board_membership(&board, &chat, true).unwrap();
        let source = SourceWindow {
            message_id: id.clone(),
            revision: 1,
            start_offset: 0,
            role: "user".into(),
            text: "Exact synthetic quote".into(),
        };
        let make = |quote: &str| SummaryBullet {
            text: "Fixture result".into(),
            evidence: vec![QuoteReference {
                message_id: id.clone(),
                revision: 1,
                quote: quote.into(),
            }],
        };
        assert!(store
            .save_board_summary(
                &board,
                "test",
                vec![make("Fabricated")],
                std::slice::from_ref(&source)
            )
            .is_err());
        store
            .save_board_summary(
                &board,
                "test",
                vec![make("Exact synthetic quote")],
                &[source],
            )
            .unwrap();
        assert_eq!(
            store.board_overview(&board).unwrap().summary.unwrap()[0].evidence[0].message_id,
            id
        );
        store.edit_message(&id, &turn("Changed")).unwrap();
        let fallback = store.board_overview(&board).unwrap();
        assert!(fallback.summary.is_none());
        assert_eq!(fallback.recent_titles, ["Local source"]);
    }
}
