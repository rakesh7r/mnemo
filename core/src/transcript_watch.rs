use crate::store::Store;
use crate::transcripts::{CliKind, Transcript, MAX_TRANSCRIPT};
use crate::types::{CoreError, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const MAX_FILES: usize = 128;
const MAX_ENTRIES: usize = 4096;

pub struct TranscriptWatch {
    root: PathBuf,
    kind: CliKind,
    project_metadata: bool,
    generation: u64,
    files: HashMap<PathBuf, Cursor>,
}

struct Cursor {
    identity: (u64, u64),
    offset: u64,
    prefix: Vec<u8>,
    observed_len: u64,
    transcript: Transcript,
}

impl TranscriptWatch {
    pub fn new(
        root: &Path,
        kind: CliKind,
        project_metadata: bool,
        generation: u64,
    ) -> Result<Self> {
        let canonical = fs::canonicalize(root).map_err(|_| CoreError::InvalidInput)?;
        let limit = match kind {
            CliKind::Codex => "sessions",
            CliKind::ClaudeCode => "projects",
        };
        let appropriate = canonical.file_name().is_some_and(|name| name == limit)
            || (kind == CliKind::ClaudeCode
                && canonical
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|name| name == limit));
        if !appropriate || !owned_regular(root, false) || !canonical.is_dir() {
            return Err(CoreError::InvalidInput);
        }
        Ok(Self {
            root: canonical,
            kind,
            project_metadata,
            generation,
            files: HashMap::new(),
        })
    }

    pub fn scan(&mut self, store: &mut Store) -> Result<usize> {
        self.scan_cancellable(store, &AtomicBool::new(false))
    }

    pub(crate) fn scan_cancellable(
        &mut self,
        store: &mut Store,
        stop: &AtomicBool,
    ) -> Result<usize> {
        if stop.load(Ordering::Acquire) {
            return Err(CoreError::Cancelled);
        }
        let consent = store.capture_consent()?;
        if consent.paused || consent.generation != self.generation {
            return Err(CoreError::ConsentRequired);
        }
        let mut paths = Vec::new();
        let mut directories = vec![(self.root.clone(), 0)];
        let mut visited = 0;
        while let Some((directory, depth)) = directories.pop() {
            if stop.load(Ordering::Acquire) {
                return Err(CoreError::Cancelled);
            }
            if !owned_regular(&directory, false) {
                continue;
            }
            let Ok(entries) = fs::read_dir(directory) else {
                continue;
            };
            for entry in entries.flatten() {
                visited += 1;
                if visited > MAX_ENTRIES {
                    break;
                }
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() && depth < 6 {
                    directories.push((path, depth + 1));
                } else if kind.is_file() && appropriate_file(&path, self.kind) {
                    paths.push(path);
                }
            }
            if visited > MAX_ENTRIES {
                break;
            }
        }
        paths.sort();
        paths.truncate(MAX_FILES);
        self.files
            .retain(|path, _| paths.binary_search(path).is_ok());
        let mut count = 0;
        for path in paths {
            if stop.load(Ordering::Acquire) {
                return Err(CoreError::Cancelled);
            }
            if fs::canonicalize(&path).is_ok_and(|canonical| canonical.starts_with(&self.root))
                && self.update_file(store, &path, stop).unwrap_or(false)
            {
                count += 1;
            }
        }
        Ok(count)
    }

    fn update_file(&mut self, store: &mut Store, path: &Path, stop: &AtomicBool) -> Result<bool> {
        let mut file = open_transcript(path)?;
        let info = file.metadata().map_err(|_| CoreError::InvalidInput)?;
        let current = info.len();
        let identity = (info.dev(), info.ino());
        if current > MAX_TRANSCRIPT as u64 {
            return Err(CoreError::InvalidInput);
        }
        let mut prefix = [0u8; 256];
        let length = file.read(&mut prefix).map_err(|_| CoreError::Storage)?;
        let prefix = prefix[..length].to_vec();
        let cursor = self.files.entry(path.to_owned()).or_insert_with(|| Cursor {
            identity,
            offset: 0,
            prefix: prefix.clone(),
            observed_len: 0,
            transcript: Transcript::new(self.kind, self.project_metadata),
        });
        if cursor.identity != identity
            || current < cursor.observed_len
            || !prefix.starts_with(&cursor.prefix)
        {
            *cursor = Cursor {
                identity,
                offset: 0,
                prefix: prefix.clone(),
                observed_len: 0,
                transcript: Transcript::new(self.kind, self.project_metadata),
            };
        }
        if current == cursor.observed_len {
            return Ok(false);
        }
        file.seek(SeekFrom::Start(cursor.offset))
            .map_err(|_| CoreError::Storage)?;
        let mut added = Vec::new();
        file.take((MAX_TRANSCRIPT as u64).saturating_sub(cursor.offset) + 1)
            .read_to_end(&mut added)
            .map_err(|_| CoreError::Storage)?;
        if cursor.offset + added.len() as u64 > MAX_TRANSCRIPT as u64 {
            return Err(CoreError::InvalidInput);
        }
        let mut next = cursor.transcript.clone();
        let mut consumed = 0;
        for line in added.split_inclusive(|byte| *byte == b'\n') {
            if !line.ends_with(b"\n") {
                break;
            }
            next.push(line)?;
            consumed += line.len() as u64;
        }
        let changed = consumed > 0 && next.preview().is_ok();
        if changed {
            if stop.load(Ordering::Acquire) {
                return Err(CoreError::Cancelled);
            }
            next.commit(store)?;
        }
        cursor.transcript = next;
        cursor.prefix = prefix;
        cursor.observed_len = current;
        cursor.offset += consumed;
        Ok(changed)
    }
}

fn appropriate_file(path: &Path, kind: CliKind) -> bool {
    let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
        return false;
    };
    if path.extension().is_none_or(|ext| ext != "jsonl") {
        return false;
    }
    match kind {
        CliKind::Codex => name.starts_with("rollout-"),
        CliKind::ClaudeCode => uuid::Uuid::parse_str(name).is_ok(),
    }
}

fn owned_regular(path: &Path, file: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.uid() == crate::browser_bridge::owner_uid() && if file { m.is_file() } else { m.is_dir() }
    })
}

fn open_transcript(path: &Path) -> Result<File> {
    if !owned_regular(path, true) || path.extension().is_none_or(|ext| ext != "jsonl") {
        return Err(CoreError::InvalidInput);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| CoreError::InvalidInput)?;
    let info = file.metadata().map_err(|_| CoreError::InvalidInput)?;
    if !info.is_file() || info.uid() != crate::browser_bridge::owner_uid() {
        return Err(CoreError::InvalidInput);
    }
    Ok(file)
}

pub fn read_transcript(path: &Path, kind: CliKind, metadata: bool) -> Result<Transcript> {
    Ok(read_with_fingerprint(path, kind, metadata)?.0)
}

pub fn read_with_fingerprint(
    path: &Path,
    kind: CliKind,
    metadata: bool,
) -> Result<(Transcript, String)> {
    use sha2::{Digest, Sha256};
    let file = open_transcript(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_TRANSCRIPT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| CoreError::InvalidInput)?;
    Ok((
        Transcript::parse(kind, &bytes, metadata)?,
        format!("{:x}", Sha256::digest(&bytes)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::TestDirectory;
    use std::io::Write;

    #[test]
    fn watch_handles_incremental_lines_rotation_and_does_not_follow_escapes() {
        let dir = TestDirectory::new();
        let db = dir.db();
        let root = db.parent().unwrap().join("sessions");
        let outside = db.parent().unwrap().join("other");
        let mut store = Store::open(&db).unwrap();
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        let file = root.join("rollout-fixture.jsonl");
        let data = include_bytes!("../../fixtures/codex-synthetic.jsonl");
        fs::write(&file, data).unwrap();
        fs::write(outside.join("rollout-outside.jsonl"), data).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
        std::os::unix::fs::symlink(
            outside.join("rollout-outside.jsonl"),
            root.join("rollout-link.jsonl"),
        )
        .unwrap();
        let consent = store.set_capture_paused(false).unwrap();
        let mut watch =
            TranscriptWatch::new(&root, CliKind::Codex, false, consent.generation).unwrap();
        assert!(matches!(
            watch.scan_cancellable(&mut store, &AtomicBool::new(true)),
            Err(CoreError::Cancelled)
        ));
        assert!(store.search_keywords("", 0, 20).unwrap().is_empty());
        assert_eq!(watch.scan(&mut store).unwrap(), 1);
        let id = store.search_keywords("", 0, 20).unwrap()[0]
            .conversation_id
            .clone();
        let completion=b",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Appended fixture\"}]}}\n";
        OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap()
            .write_all(completion)
            .unwrap();
        assert_eq!(watch.scan(&mut store).unwrap(), 1);
        assert_eq!(store.conversation(&id).unwrap().messages.len(), 3);
        let replacement = root.join("next.jsonl");
        fs::write(&replacement, data).unwrap();
        fs::rename(replacement, &file).unwrap();
        assert_eq!(watch.scan(&mut store).unwrap(), 1);
        assert_eq!(store.conversation(&id).unwrap().messages.len(), 3);
        store.set_capture_paused(true).unwrap();
        assert!(matches!(
            watch.scan(&mut store),
            Err(CoreError::ConsentRequired)
        ));
    }
}
