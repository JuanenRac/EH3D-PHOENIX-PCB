// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/ai_bridge.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The bridge to the external provider of the bounded assistance (`phoenix ai ask`): the program
//! that the person names in the settings is started with an empty environment (only the key, when
//! there is one, and on Windows the folder of the system), receives the confirmed data on its
//! standard input, and its standard output is the reply. This program opens no connection of its
//! own: if the bridge talks to a service, that is the bridge's doing, and it is the person who
//! chose it. The bridge is stopped when it goes over the time limit or the limit of the reply; its
//! standard error is read and dropped, never shown and never logged, so that nothing it prints can
//! carry the key to the screen or to a file.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How a run of the bridge went wrong.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BridgeError {
    /// The program could not be started.
    Start,
    /// It went over the time limit.
    Timeout,
    /// Its reply went over the limit.
    TooMuch,
    /// It ended with an exit code that is not 0.
    Exit(Option<i32>),
}

/// Reads a pipe until it closes, keeping at most `cap` bytes; `flag` is raised the moment more
/// than `cap` bytes arrive (the rest is still read and dropped so that the program never blocks
/// on a full pipe while it is being stopped).
fn drain(
    mut pipe: impl Read + Send + 'static,
    cap: usize,
    flag: Option<Arc<AtomicBool>>,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if kept.len() + n > cap {
                        if let Some(f) = &flag {
                            f.store(true, Ordering::SeqCst);
                        }
                        let room = cap.saturating_sub(kept.len());
                        kept.extend_from_slice(&buffer[..room]);
                    } else {
                        kept.extend_from_slice(&buffer[..n]);
                    }
                }
            }
        }
        kept
    })
}

/// Runs the bridge: `command` with `args`, the payload on its input and `key` (when there is one)
/// as the variable `PHOENIX_AI_KEY`, and gives back what it wrote to its output.
pub(crate) fn run(
    command: &str,
    args: &[String],
    payload: &[u8],
    key: Option<&str>,
    max_reply: usize,
    wall: Duration,
) -> Result<Vec<u8>, BridgeError> {
    let mut child_command = Command::new(command);
    child_command
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(key) = key {
        child_command.env("PHOENIX_AI_KEY", key);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Some(root) = std::env::var_os("SystemRoot") {
            child_command.env("SystemRoot", root);
        }
        // CREATE_NO_WINDOW
        child_command.creation_flags(0x0800_0000);
    }
    let mut child = child_command.spawn().map_err(|_| BridgeError::Start)?;
    let over = Arc::new(AtomicBool::new(false));
    let stdout = child
        .stdout
        .take()
        .map(|p| drain(p, max_reply.saturating_add(1), Some(over.clone())));
    // what the bridge writes to its error output is read so that it never blocks, and dropped
    let stderr = child.stderr.take().map(|p| drain(p, 0, None));
    let input = payload.to_vec();
    let writer = child.stdin.take().map(|mut stdin| {
        std::thread::spawn(move || {
            // a bridge that ends before it has read everything closes the pipe: not an error here
            let _ = stdin.write_all(&input);
        })
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status.code()),
            Ok(None) => {}
            Err(_) => break Err(BridgeError::Start),
        }
        if over.load(Ordering::SeqCst) {
            break Err(BridgeError::TooMuch);
        }
        if started.elapsed() >= wall {
            break Err(BridgeError::Timeout);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    if status.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(w) = writer {
        let _ = w.join();
    }
    let reply = stdout
        .map(|h| h.join().unwrap_or_default())
        .unwrap_or_default();
    if let Some(h) = stderr {
        let _ = h.join();
    }
    let code = status?;
    if over.load(Ordering::SeqCst) {
        return Err(BridgeError::TooMuch);
    }
    if code != Some(0) {
        return Err(BridgeError::Exit(code));
    }
    Ok(reply)
}
