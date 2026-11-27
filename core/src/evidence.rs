use crate::types::{CoreError, Result};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EvidenceSpan {
    pub message_id: String,
    pub revision: u32,
    pub start_offset: usize,
    pub end_offset: usize,
}

pub(crate) fn resolve(db: &Connection, span: &EvidenceSpan) -> Result<String> {
    let message: Option<(String, u32)> = db
        .query_row(
            "SELECT content,revision FROM messages WHERE id=?1",
            [&span.message_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (text, revision) = message.ok_or(CoreError::NotFound)?;
    if revision != span.revision || span.start_offset >= span.end_offset {
        return Err(CoreError::InvalidInput);
    }
    let mut scalars = text
        .char_indices()
        .map(|(position, _)| position)
        .chain([text.len()]);
    let start = scalars
        .nth(span.start_offset)
        .ok_or(CoreError::InvalidInput)?;
    let end = scalars
        .nth(span.end_offset - span.start_offset - 1)
        .ok_or(CoreError::InvalidInput)?;
    Ok(text[start..end].to_owned())
}

#[derive(Debug, Serialize)]
pub struct ResolvedEvidence {
    pub span: EvidenceSpan,
    pub conversation_id: String,
    pub quote: Option<String>,
}

pub(crate) fn link_source(db: &Connection, item: &str, span: &EvidenceSpan) -> Result<()> {
    resolve(db, span)?;
    db.execute(
        "INSERT INTO knowledge_sources(item_id,message_id,revision,start_offset,end_offset)
         VALUES(?1,?2,?3,?4,?5) ON CONFLICT DO NOTHING",
        rusqlite::params![
            item,
            span.message_id,
            span.revision,
            span.start_offset,
            span.end_offset
        ],
    )?;
    Ok(())
}

pub(crate) fn item_sources(db: &Connection, item: &str) -> Result<Vec<ResolvedEvidence>> {
    let mut query = db.prepare_cached(
        "SELECT s.message_id,s.revision,s.start_offset,s.end_offset,m.conversation_id
         FROM knowledge_sources s JOIN messages m ON m.id=s.message_id
         WHERE s.item_id=?1 ORDER BY m.conversation_id,s.message_id,s.start_offset",
    )?;
    let sources = query
        .query_map([item], |row| {
            Ok((
                EvidenceSpan {
                    message_id: row.get(0)?,
                    revision: row.get(1)?,
                    start_offset: row.get(2)?,
                    end_offset: row.get(3)?,
                },
                row.get(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    sources
        .into_iter()
        .map(|(span, conversation_id)| {
            let quote = match resolve(db, &span) {
                Ok(quote) => Some(quote),
                Err(CoreError::InvalidInput | CoreError::NotFound) => None,
                Err(error) => return Err(error),
            };
            Ok(ResolvedEvidence {
                span,
                conversation_id,
                quote,
            })
        })
        .collect()
}
