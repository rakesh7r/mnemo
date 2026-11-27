use crate::types::{now, CoreError, Result};
use rusqlite::{Connection, OpenFlags};
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::Duration;

pub struct Store {
    pub(crate) db: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        crate::vectors::register()?;
        ensure_private_parent(path)?;
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
        {
            Ok(file) => file
                .set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(|_| CoreError::Storage)?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let metadata = fs::symlink_metadata(path).map_err(|_| CoreError::Storage)?;
                if !metadata.is_file()
                    || metadata.uid() != crate::browser_bridge::owner_uid()
                    || metadata.mode() & 0o077 != 0
                {
                    return Err(CoreError::Storage);
                }
            }
            Err(_) => return Err(CoreError::Storage),
        }
        Self::configure(Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?)
    }

    pub fn memory() -> Result<Self> {
        crate::vectors::register()?;
        Self::configure(Connection::open_in_memory()?)
    }

    fn configure(mut db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA secure_delete=ON;",
        )?;
        let migration = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: i64 = migration.pragma_query_value(None, "user_version", |row| row.get(0))?;
        const MIGRATIONS: &[&str] = &[
            include_str!("migrations/001.sql"),
            include_str!("migrations/002.sql"),
            include_str!("migrations/003.sql"),
            include_str!("migrations/004.sql"),
            include_str!("migrations/005.sql"),
            include_str!("migrations/006.sql"),
            include_str!("migrations/007.sql"),
            include_str!("migrations/008.sql"),
            include_str!("migrations/009.sql"),
            include_str!("migrations/010.sql"),
            include_str!("migrations/011.sql"),
            include_str!("migrations/012.sql"),
            include_str!("migrations/013.sql"),
            include_str!("migrations/014.sql"),
        ];
        let current: usize = version.try_into().map_err(|_| CoreError::Storage)?;
        for (index, sql) in MIGRATIONS
            .get(current..)
            .ok_or(CoreError::Storage)?
            .iter()
            .enumerate()
        {
            let next = current + index + 1;
            migration.execute_batch(sql)?;
            migration.execute(
                "INSERT INTO schema_migrations VALUES (?1, ?2)",
                rusqlite::params![next, now()],
            )?;
            migration.pragma_update(None, "user_version", next)?;
        }
        migration.execute(
            "UPDATE index_jobs
             SET state = CASE state WHEN 'embedding' THEN 'waiting_model' ELSE 'pending' END,
                 next_attempt_at = 0 WHERE state IN ('running', 'embedding')",
            [],
        )?;
        migration.execute(
            "UPDATE extraction_jobs SET state='pending',next_attempt_at=0 WHERE state='running'",
            [],
        )?;
        migration.execute(
            "UPDATE intelligence_jobs SET state='awaiting_consent' WHERE state IN ('running','queued')", [],
        )?;
        migration.commit()?;
        Ok(Self { db })
    }
}

pub(crate) fn ensure_private_parent(path: &Path) -> Result<&Path> {
    let directory = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or(CoreError::InvalidInput)?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)
        .map_err(|_| CoreError::Storage)?;
    if !crate::browser_bridge::private_directory(directory) {
        return Err(CoreError::Storage);
    }
    Ok(directory)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    pub struct TestDirectory(PathBuf);

    impl TestDirectory {
        pub fn new() -> Self {
            Self(std::env::temp_dir().join(format!("mnemo-test-{}", uuid::Uuid::new_v4())))
        }

        pub fn short() -> Self {
            Self(PathBuf::from("/tmp").join(format!("mnemo-{}", uuid::Uuid::new_v4())))
        }

        pub fn db(&self) -> PathBuf {
            self.0.join("db.sqlite")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn migration_persists_and_foreign_keys_are_enabled() {
        let directory = TestDirectory::new();
        drop(Store::open(&directory.db()).unwrap());
        let store = Store::open(&directory.db()).unwrap();
        assert_eq!(
            store
                .db
                .query_row("SELECT max(version) FROM schema_migrations", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            14
        );
        assert!(store
            .db
            .execute(
                "INSERT INTO capture_aliases VALUES ('claude','native','session','missing')",
                []
            )
            .is_err());
        assert_eq!(fs::metadata(directory.db()).unwrap().mode() & 0o777, 0o600);
    }

    #[test]
    fn workspace_migration_upgrades_version_one_without_losing_messages() {
        let directory = TestDirectory::new();
        let path = directory.db();
        ensure_private_parent(&path).unwrap();
        let db = rusqlite::Connection::open(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        db.execute_batch(include_str!("migrations/001.sql"))
            .unwrap();
        db.execute_batch(
            "PRAGMA user_version=1;
             INSERT INTO schema_migrations VALUES (1,0);
             INSERT INTO conversations VALUES ('fixture','claude','manual',NULL,'Old chat',NULL,NULL,0,0,'full');
             INSERT INTO messages VALUES ('turn','fixture',NULL,0,'assistant','Stored text','hash',1,'final',NULL,0,0);"
        ).unwrap();
        drop(db);

        let mut store = Store::open(&path).unwrap();
        assert_eq!(
            store.conversation("fixture").unwrap().messages[0].content,
            "Stored text"
        );
        assert!(store.claim_index_job(0).unwrap().is_some());
        assert_eq!(
            store
                .db
                .query_row("SELECT count(*) FROM boards", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            store
                .db
                .query_row("SELECT count(*) FROM knowledge_fts", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert!(store
            .db
            .execute(
                "INSERT INTO board_conversations VALUES ('absent','fixture',0,'manual')",
                []
            )
            .is_err());
    }
}
