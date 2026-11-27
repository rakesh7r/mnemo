use crate::cli_discovery::Binary;
use crate::types::{CoreError, Result};
use std::{
    io::{Read, Write},
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub const OUTPUT_LIMIT: usize = 2 * 1024 * 1024;
const INPUT_LIMIT: usize = 32 * 1024;

pub fn run(
    binary: &Binary,
    args: &[&str],
    working_directory: &Path,
    input: &[u8],
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    if input.len() > INPUT_LIMIT || !working_directory.is_absolute() || !binary.is_unchanged() {
        return Err(CoreError::InvalidInput);
    }
    if cancel.load(Ordering::Acquire) {
        return Err(CoreError::Cancelled);
    }
    let mut process = Command::new(&binary.path)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin")
        .current_dir(working_directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|_| CoreError::Transport)?;
    let group = process.id() as i32;
    let stdout = process.stdout.take().ok_or(CoreError::Transport)?;
    let stderr = process.stderr.take().ok_or(CoreError::Transport)?;
    let mut stdin = process.stdin.take().ok_or(CoreError::Transport)?;
    let overflow = AtomicBool::new(false);
    thread::scope(|scope| {
        let output = scope.spawn(|| read_limited(stdout, &overflow));
        let errors = scope.spawn(|| read_limited(stderr, &overflow));
        let incoming = scope.spawn(move || {
            let _ = stdin.write_all(input);
        });
        let deadline = Instant::now() + timeout.min(Duration::from_secs(90));
        let outcome = loop {
            if cancel.load(Ordering::Acquire) {
                break Err(CoreError::Cancelled);
            }
            if overflow.load(Ordering::Acquire) {
                break Err(CoreError::OutputLimit);
            }
            if Instant::now() >= deadline {
                break Err(CoreError::Timeout);
            }
            match process.try_wait() {
                Ok(Some(status)) => {
                    break if status.success() {
                        Ok(())
                    } else {
                        Err(CoreError::Transport)
                    }
                }
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => break Err(CoreError::Transport),
            }
        };
        // Only the freshly created child process group is addressed.
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
        let _ = process.wait();
        let _ = incoming.join();
        let _ = errors.join();
        let output = output.join().map_err(|_| CoreError::Transport)??;
        if overflow.load(Ordering::Acquire) {
            return Err(CoreError::OutputLimit);
        }
        outcome?;
        Ok(output)
    })
}

fn read_limited(input: impl Read, overflow: &AtomicBool) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    input
        .take((OUTPUT_LIMIT + 1) as u64)
        .read_to_end(&mut output)
        .map_err(|_| CoreError::Transport)?;
    if output.len() > OUTPUT_LIMIT {
        overflow.store(true, Ordering::Release);
        return Err(CoreError::OutputLimit);
    }
    Ok(output)
}

pub fn version(binary: &Binary) -> Option<String> {
    let data = run(
        binary,
        &["--version"],
        Path::new("/"),
        &[],
        Duration::from_secs(4),
        &AtomicBool::new(false),
    )
    .ok()?;
    let text = std::str::from_utf8(&data).ok()?.lines().next()?.trim();
    (text.len() <= 128
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" ._()-+".contains(&byte)))
    .then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subprocess_limits_runtime_cancellation_output_and_preserves_literal_args() {
        let root = Path::new("/");
        let timeout = Duration::from_secs(3);
        let token = AtomicBool::new(false);
        let printf = Binary::resolve(Path::new("/usr/bin/printf")).unwrap();
        assert_eq!(
            run(
                &printf,
                &["%s", "$(printf injected); literal"],
                root,
                &[],
                timeout,
                &token
            )
            .unwrap(),
            b"$(printf injected); literal"
        );
        let sleep = Binary::resolve(Path::new("/bin/sleep")).unwrap();
        assert!(matches!(
            run(&sleep, &["2"], root, &[], Duration::from_millis(30), &token),
            Err(CoreError::Timeout)
        ));
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(30));
                token.store(true, Ordering::Release);
            });
            assert!(matches!(
                run(&sleep, &["2"], root, &[], timeout, &token),
                Err(CoreError::Cancelled)
            ));
        });
        token.store(false, Ordering::Release);
        let yes = Binary::resolve(Path::new("/usr/bin/yes")).unwrap();
        assert!(matches!(
            run(&yes, &[], root, &[], timeout, &token),
            Err(CoreError::OutputLimit)
        ));
    }
}
