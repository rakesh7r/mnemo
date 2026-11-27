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
