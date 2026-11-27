use crate::api::{json, MnemoCore};
use crate::board_search::BoardSearch;
use crate::boards::{Board, BoardPin};
use crate::conversations::Conversation;
use crate::evidence::EvidenceSpan;
use crate::knowledge::{Kind, KnowledgeItem, TaskState};
use crate::overview::BoardOverview;
use crate::rediscover::{Rediscovery, Suppression, DORMANT_DAYS};
use crate::store::Store;
use crate::suggestions::{BoardSuggestion, BOARD_SIMILARITY};
use crate::timeline::TimelineEvent;
use crate::types::{now, CoreError, Result};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct BoardLibrary {
    boards: Vec<Board>,
    suggestions: Vec<BoardSuggestion>,
}

#[derive(Serialize)]
struct BoardDetail {
    board: Board,
    conversations: Vec<Conversation>,
    pins: Vec<BoardPin>,
    items: Vec<KnowledgeItem>,
    tasks: Vec<KnowledgeItem>,
    overview: BoardOverview,
    timeline: Vec<TimelineEvent>,
}

#[derive(Serialize)]
struct RediscoveryView {
    items: Rediscovery,
    suppressed: Vec<Suppression>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Create {
        title: String,
        description: String,
        color: String,
    },
    Edit {
        id: String,
        title: String,
        description: String,
        color: String,
    },
    Archive {
        id: String,
        archived: bool,
    },
    Delete {
        id: String,
        confirmed: bool,
    },
    Merge {
        source: String,
        target: String,
        confirmed: bool,
    },
    Membership {
        board: String,
        conversation: String,
        included: bool,
    },
    Pin {
        board: String,
        span: EvidenceSpan,
    },
    Unpin {
        board: String,
        pin: String,
    },
    AddItem {
        board: String,
        kind: Kind,
        title: String,
        body: String,
    },
    EditItem {
        board: String,
        item: String,
        title: String,
        body: String,
    },
    RemoveItem {
        board: String,
        item: String,
    },
    OrderItems {
        board: String,
        items: Vec<String>,
    },
    AddEvidence {
        board: String,
        item: String,
        span: EvidenceSpan,
    },
    Review {
        board: String,
        item: String,
        confirmed: bool,
    },
    ConvertToNote {
        board: String,
        item: String,
    },
    Task {
        board: String,
        item: String,
        state: TaskState,
        due: Option<i64>,
    },
    SuggestionRefresh,
    SuggestionAccept {
        id: String,
        title: Option<String>,
        target: Option<String>,
        selected: Vec<String>,
    },
    SuggestionDismiss {
        id: String,
    },
    Suppress {
        fingerprint: String,
        days: Option<u8>,
    },
    Restore {
        fingerprint: String,
    },
}

#[uniffi::export]
impl MnemoCore {
    pub fn board_library(&self, archived: bool) -> Result<String> {
        self.worker.call(move |db, _| {
            json(&BoardLibrary {
                boards: db.list_boards(archived)?,
                suggestions: if archived {
                    Vec::new()
                } else {
                    db.board_suggestions()?
                },
            })
        })
    }

    pub fn board_detail(&self, id: String) -> Result<String> {
        self.worker.call(move |db, _| {
            json(&BoardDetail {
                board: db.board(&id)?,
                conversations: db.board_conversations(&id)?,
                pins: db.board_pins(&id)?,
                items: db.board_items(&id)?,
                tasks: db.board_tasks(&id, false)?,
                overview: db.board_overview(&id)?,
                timeline: db.board_timeline(&id, None)?,
            })
        })
    }

    pub fn board_search(&self, id: String, text: String) -> Result<String> {
        self.worker.call(move |db, model| {
            let vector = model
                .as_ref()
                .filter(|_| !text.trim().is_empty() && text.len() <= 4096)
                .and_then(|model| model.embed_query(&text).ok());
            let results: BoardSearch = db.search_board(&id, &text, vector.as_deref())?;
            json(&results)
        })
    }

    pub fn knowledge_evidence(&self, board: String, item: String) -> Result<String> {
        self.worker
            .call(move |db, _| json(&db.board_item_sources(&board, &item)?))
    }

    pub fn rediscover(&self) -> Result<String> {
        self.worker.call(|db, _| {
            let time = now();
            json(&RediscoveryView {
                items: db.rediscovery(time, DORMANT_DAYS)?,
                suppressed: db.rediscovery_suppression(time)?,
            })
        })
    }

    pub fn workspace_action(&self, payload: String) -> Result<String> {
        if payload.len() > 512 * 1024 {
            return Err(CoreError::InvalidInput);
        }
        let action = serde_json::from_str(&payload).map_err(|_| CoreError::InvalidInput)?;
        self.worker.call(move |db, _| json(&apply(db, action)?))
    }
}

fn apply(db: &mut Store, action: Action) -> Result<Option<String>> {
    match action {
        Action::Create {
            title,
            description,
            color,
        } => return Ok(Some(db.create_board(&title, &description, &color)?)),
        Action::Edit {
            id,
            title,
            description,
            color,
        } => db.edit_board(&id, &title, &description, &color)?,
        Action::Archive { id, archived } => db.archive_board(&id, archived)?,
        Action::Delete {
            id,
            confirmed: true,
        } => db.delete_board(&id)?,
        Action::Delete {
            confirmed: false, ..
        } => return Err(CoreError::InvalidInput),
        Action::Merge {
            source,
            target,
            confirmed,
        } => db.merge_boards(&source, &target, confirmed)?,
        Action::Membership {
            board,
            conversation,
            included,
        } => db.set_board_membership(&board, &conversation, included)?,
        Action::Pin { board, span } => return Ok(Some(db.pin_excerpt(&board, &span)?)),
        Action::Unpin { board, pin } => db.unpin_excerpt(&board, &pin)?,
        Action::AddItem {
            board,
            kind,
            title,
            body,
        } => return Ok(Some(db.add_manual_item(&board, kind, &title, &body)?)),
        Action::EditItem {
            board,
            item,
            title,
            body,
        } => db.edit_item(&board, &item, &title, &body)?,
        Action::RemoveItem { board, item } => db.remove_item_from_board(&board, &item)?,
        Action::OrderItems { board, items } => db.order_items(&board, &items)?,
        Action::AddEvidence { board, item, span } => db.add_item_source(&board, &item, &span)?,
        Action::Review {
            board,
            item,
            confirmed,
        } => db.review_item(&board, &item, confirmed)?,
        Action::ConvertToNote { board, item } => db.convert_item_to_note(&board, &item)?,
        Action::Task {
            board,
            item,
            state,
            due,
        } => db.set_task_state(&board, &item, state, due)?,
        Action::SuggestionRefresh => db.refresh_board_suggestions(BOARD_SIMILARITY)?,
        Action::SuggestionAccept {
            id,
            title,
            target,
            selected,
        } => {
            return Ok(Some(db.accept_suggestion(
                &id,
                title.as_deref(),
                target.as_deref(),
                &selected,
            )?))
        }
        Action::SuggestionDismiss { id } => db.dismiss_suggestion(&id)?,
        Action::Suppress { fingerprint, days } => {
            db.suppress_rediscovery(&fingerprint, days, now())?
        }
        Action::Restore { fingerprint } => db.restore_rediscovery(&fingerprint)?,
    }
    Ok(None)
}
