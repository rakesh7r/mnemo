use crate::store::Store;
use crate::types::{now, CoreError, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct Board {
    pub id: String,
    pub title: String,
    pub description: String,
    pub color: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub archived_at: Option<i64>,
}

impl Store {
    pub fn create_board(&mut self, title: &str, description: &str, color: &str) -> Result<String> {
        create_board_on(&self.db, title, description, color, now())
    }

    pub fn edit_board(
        &mut self,
        id: &str,
        title: &str,
        description: &str,
        color: &str,
    ) -> Result<()> {
        let title = validate_board(title, description, color)?;
        let changed = self.db.execute(
            "UPDATE boards SET title=?2, description=?3, color=?4, updated_at=?5 WHERE id=?1",
            params![id, title, description, color, now()],
        )?;
        exists(changed)
    }

    pub fn archive_board(&mut self, id: &str, archive: bool) -> Result<()> {
        let timestamp = now();
        let archived = archive.then_some(timestamp);
        exists(self.db.execute(
            "UPDATE boards SET archived_at=?2, updated_at=?3 WHERE id=?1",
            params![id, archived, timestamp],
        )?)
    }

    pub fn board(&self, id: &str) -> Result<Board> {
        self.db.query_row(
            "SELECT id,title,description,color,created_at,updated_at,archived_at FROM boards WHERE id=?1",
            [id], board_from_row,
        ).optional()?.ok_or(CoreError::NotFound)
    }

    pub fn list_boards(&self, archived: bool) -> Result<Vec<Board>> {
        let mut query = self.db.prepare_cached(
            "SELECT id,title,description,color,created_at,updated_at,archived_at FROM boards
             WHERE (archived_at IS NOT NULL) = ?1 ORDER BY updated_at DESC,id",
        )?;
        let boards = query
            .query_map([archived], board_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(boards)
    }
}

pub(crate) fn create_board_on(
    db: &Connection,
    title: &str,
    description: &str,
    color: &str,
    timestamp: i64,
) -> Result<String> {
    let title = validate_board(title, description, color)?;
    let id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO boards(id,title,description,color,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?5)",
        params![id, title, description, color, timestamp],
    )?;
    Ok(id)
}

fn validate_board<'a>(title: &'a str, description: &str, color: &str) -> Result<&'a str> {
    let title = title.trim();
    if title.is_empty()
        || title.len() > 512
        || description.len() > 16_384
        || color.is_empty()
        || color.len() > 32
        || !color
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        || title.contains('\0')
        || description.contains('\0')
    {
        return Err(CoreError::InvalidInput);
    }
    Ok(title)
}

fn board_from_row(row: &Row<'_>) -> rusqlite::Result<Board> {
    Ok(Board {
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        color: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
        archived_at: row.get(6)?,
    })
}

pub(crate) fn exists(changed: usize) -> Result<()> {
    if changed == 0 {
        Err(CoreError::NotFound)
    } else {
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::store::tests::TestDirectory;

    #[test]
    fn boards_persist_rename_archive_and_restore() {
        let dir = TestDirectory::new();
        let mut store = Store::open(&dir.db()).unwrap();
        assert!(store.create_board(" ", "", "blue").is_err());
        let id = store
            .create_board("Build Plan", "Plan details", "blue")
            .unwrap();
        store
            .edit_board(&id, "Release Plan", "Revised details", "green")
            .unwrap();
        store.archive_board(&id, true).unwrap();
        assert!(store.list_boards(false).unwrap().is_empty());
        drop(store);

        let mut store = Store::open(&dir.db()).unwrap();
        let archived = store.list_boards(true).unwrap();
        assert_eq!(
            (
                &archived[0].id,
                archived[0].title.as_str(),
                archived[0].description.as_str()
            ),
            (&id, "Release Plan", "Revised details")
        );
        store.archive_board(&id, false).unwrap();
        assert_eq!(store.list_boards(false).unwrap()[0].color, "green");
        assert!(store.board(&id).unwrap().archived_at.is_none());
    }
}
