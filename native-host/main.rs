use mnemo_core::browser_bridge::{
    acknowledge, owner_uid, private_directory, read_frame, same_user, stream_deadline, write_frame,
    MAX_FRAME, MAX_REPLY, SOCKET_NAME,
};
use std::{
    fs,
    io::{self, Read},
    os::unix::fs::MetadataExt,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

fn valid_sender(origin: &str, id: &str) -> bool {
    id.len() == 32
        && id.bytes().all(|byte| (b'a'..=b'p').contains(&byte))
        && origin
            .strip_prefix("chrome-extension://")
            .is_some_and(|value| value == id || value.strip_suffix('/') == Some(id))
}

fn registered_extension(directory: &Path) -> io::Result<String> {
    let path = directory.join("browser-extension-id");
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file()
        || metadata.len() > 64
        || metadata.uid() != owner_uid()
        || metadata.mode() & 0o077 != 0
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut id = String::new();
    fs::File::open(path)?.take(65).read_to_string(&mut id)?;
    Ok(id.trim().to_owned())
}

fn forward(socket: &Path, frame: &[u8]) -> io::Result<Vec<u8>> {
    let mut stream = UnixStream::connect(socket)?;
    if !same_user(&stream) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    stream_deadline(&stream)?;
    write_frame(&mut stream, frame)?;
    read_frame(&mut stream, MAX_REPLY)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
}

fn run() -> io::Result<()> {
    let origin = std::env::args()
        .nth(1)
        .ok_or(io::ErrorKind::PermissionDenied)?;
    let home = PathBuf::from(std::env::var_os("HOME").ok_or(io::ErrorKind::PermissionDenied)?);
    let directory = home.join("Library/Application Support/com.localmemory.mnemo");
    if !private_directory(&directory) || !valid_sender(&origin, &registered_extension(&directory)?)
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let socket = directory.join(SOCKET_NAME);
    while let Some(frame) = read_frame(&mut input, MAX_FRAME)? {
        let reply = forward(&socket, &frame).unwrap_or_else(|_| acknowledge("app_unavailable"));
        write_frame(&mut output, &reply)?;
    }
    Ok(())
}

fn main() {
    if run().is_err() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_origin_must_exactly_match_registered_id() {
        let id = "abcdefghijklmnopabcdefghijklmnop";
        let origin = format!("chrome-extension://{id}/");
        assert!(valid_sender(&origin, id));
        assert!(valid_sender(origin.trim_end_matches('/'), id));
        assert!(!valid_sender(&format!("{origin}other"), id));
        assert!(!valid_sender(&origin, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
        assert!(!valid_sender(&origin, "https://example.com"));
    }
}
