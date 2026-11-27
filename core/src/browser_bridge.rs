use crate::api::MnemoCore;
use crate::types::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const SOCKET_NAME: &str = "capture.sock";
pub const MAX_FRAME: usize = crate::capture::MAX_CAPTURE_BYTES + 1024;
pub const MAX_REPLY: usize = 2048;

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Policy {
        provider: String,
    },
    Capture {
        generation: u64,
        snapshot: serde_json::Value,
    },
}

#[derive(Serialize)]
struct Response {
    ok: bool,
    code: &'static str,
    generation: Option<u64>,
}

pub fn acknowledge(code: &'static str) -> Vec<u8> {
    reply(false, code, None)
}

fn reply(ok: bool, code: &'static str, generation: Option<u64>) -> Vec<u8> {
    serde_json::to_vec(&Response {
        ok,
        code,
        generation,
    })
    .unwrap_or_else(|_| br#"{"ok":false,"code":"internal_error"}"#.to_vec())
}

pub fn read_frame(reader: &mut impl Read, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut header = [0; 4];
    if reader.read(&mut header[..1])? == 0 {
        return Ok(None);
    }
    reader.read_exact(&mut header[1..])?;
    let length = u32::from_le_bytes(header) as usize;
    if length == 0 || length > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid frame length",
        ));
    }
    let mut buffer = vec![0; length];
    reader.read_exact(&mut buffer)?;
    Ok(Some(buffer))
}

pub fn write_frame(writer: &mut impl Write, frame: &[u8]) -> io::Result<()> {
    let length = u32::try_from(frame.len()).map_err(|_| io::ErrorKind::InvalidData)?;
    writer.write_all(&length.to_le_bytes())?;
    writer.write_all(frame)?;
    writer.flush()
}

pub fn owner_uid() -> u32 {
    // geteuid takes no arguments and reads only the current process identity.
    unsafe { libc::geteuid() }
}

pub fn private_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_dir() && metadata.uid() == owner_uid() && metadata.mode() & 0o077 == 0
    })
}

pub fn same_user(stream: &UnixStream) -> bool {
    let mut uid = 0;
    let mut gid = 0;
    // getpeereid writes the peer credentials to two initialized scalars.
    let status = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    status == 0 && uid == owner_uid()
}

pub fn stream_deadline(stream: &UnixStream) -> io::Result<()> {
    let deadline = Some(Duration::from_secs(2));
    stream.set_read_timeout(deadline)?;
    stream.set_write_timeout(deadline)
}

pub struct BrowserBridge {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl BrowserBridge {
    pub(crate) fn start(directory: &Path, core: Arc<MnemoCore>) -> Result<Self> {
        if !private_directory(directory) {
            return Err(CoreError::Storage);
        }
        let path = directory.join(SOCKET_NAME);
        if let Ok(metadata) = fs::symlink_metadata(&path) {
            if !metadata.file_type().is_socket() || metadata.uid() != owner_uid() {
                return Err(CoreError::Storage);
            }
            match UnixStream::connect(&path) {
                Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                    fs::remove_file(&path).map_err(|_| CoreError::Storage)?;
                }
                _ => return Err(CoreError::Storage),
            }
        }
        let listener = UnixListener::bind(&path).map_err(|_| CoreError::Storage)?;
        let socket = SocketGuard(path);
        fs::set_permissions(&socket.0, fs::Permissions::from_mode(0o600))
            .map_err(|_| CoreError::Storage)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| CoreError::Storage)?;
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("mnemo-browser".into())
            .spawn(move || {
                let _socket = socket;
                let mut started = Instant::now();
                let mut requests = 0;
                while !cancelled.load(Ordering::Acquire) {
                    let mut stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            thread::park_timeout(Duration::from_millis(100));
                            continue;
                        }
                        Err(_) => break,
                    };
                    if !same_user(&stream) || stream_deadline(&stream).is_err() {
                        continue;
                    }
                    if started.elapsed() >= Duration::from_secs(1) {
                        started = Instant::now();
                        requests = 0;
                    }
                    requests += 1;
                    if requests > 12 {
                        let _ = write_frame(&mut stream, &acknowledge("rate_limited"));
                        continue;
                    }
                    let response = match read_frame(&mut stream, MAX_FRAME) {
                        Ok(Some(bytes)) => handle(&core, &bytes),
                        Ok(None) => continue,
                        Err(_) => acknowledge("invalid_frame"),
                    };
                    let _ = write_frame(&mut stream, &response);
                }
            })
            .map_err(|_| CoreError::Storage)?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for BrowserBridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

struct SocketGuard(PathBuf);

impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn handle(core: &MnemoCore, bytes: &[u8]) -> Vec<u8> {
    let Ok(request) = serde_json::from_slice(bytes) else {
        return acknowledge("invalid_request");
    };
    match request {
        Request::Policy { provider } => match core.browser_policy(provider) {
            Ok(generation) => reply(true, "ready", Some(generation)),
            Err(_) => acknowledge("capture_unavailable"),
        },
        Request::Capture {
            generation,
            snapshot,
        } => {
            let Ok(snapshot) = serde_json::to_string(&snapshot) else {
                return acknowledge("invalid_request");
            };
            match core.capture_browser(snapshot, generation) {
                Ok(_) => reply(true, "saved", None),
                Err(CoreError::ConsentRequired) => acknowledge("capture_unavailable"),
                Err(CoreError::InvalidInput) => acknowledge("invalid_request"),
                Err(_) => acknowledge("storage_error"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{capture::tests::snapshot, store::tests::TestDirectory};

    #[test]
    fn local_socket_relays_valid_capture_and_rejects_bad_frames() {
        let dir = TestDirectory::short();
        let db = dir.db();
        let root = db.parent().unwrap();
        let core = MnemoCore::open(db.to_string_lossy().into_owned()).unwrap();
        core.set_capture_source("chatgpt".into(), Some("browser".into()))
            .unwrap();
        core.set_capture_paused(false).unwrap();
        let bridge = BrowserBridge::start(root, Arc::clone(&core)).unwrap();
        let path = root.join(SOCKET_NAME);
        let send = |payload: &[u8]| {
            let mut stream = UnixStream::connect(&path).unwrap();
            stream_deadline(&stream).unwrap();
            write_frame(&mut stream, payload).unwrap();
            let reply = read_frame(&mut stream, MAX_REPLY).unwrap().unwrap();
            serde_json::from_slice::<serde_json::Value>(&reply).unwrap()
        };

        let policy = send(br#"{"operation":"policy","provider":"chatgpt"}"#);
        assert_eq!(policy["ok"], true);
        let request = serde_json::json!({
            "operation": "capture", "generation": policy["generation"], "snapshot": snapshot()
        });
        let payload = serde_json::to_vec(&request).unwrap();
        assert_eq!(send(&payload)["code"], "saved");
        assert_eq!(send(&payload)["code"], "saved");
        let diagnostics: serde_json::Value =
            serde_json::from_str(&core.diagnostics().unwrap()).unwrap();
        assert_eq!(diagnostics["conversations"], 1);
        assert_eq!(diagnostics["messages"], 1);
        assert!(core
            .search("".into(), None, None, None, 0)
            .unwrap()
            .contains("Fixture"));
        assert_eq!(send(b"invalid json")["code"], "invalid_request");

        let mut bad = UnixStream::connect(&path).unwrap();
        stream_deadline(&bad).unwrap();
        bad.write_all(&((MAX_FRAME + 1) as u32).to_le_bytes())
            .unwrap();
        let response = read_frame(&mut bad, MAX_REPLY).unwrap().unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&response).unwrap()["code"],
            "invalid_frame"
        );
        core.set_capture_paused(true).unwrap();
        assert_eq!(send(&payload)["code"], "capture_unavailable");
        assert_eq!(
            send(br#"{"operation":"policy","provider":"chatgpt"}"#)["ok"],
            false
        );
        core.set_capture_source("chatgpt".into(), Some("native".into()))
            .unwrap();
        core.set_capture_paused(false).unwrap();
        assert_eq!(
            send(br#"{"operation":"policy","provider":"chatgpt"}"#)["ok"],
            false
        );
        assert_eq!(send(&payload)["code"], "capture_unavailable");
        drop(bridge);
        assert!(!path.exists());
    }
}
