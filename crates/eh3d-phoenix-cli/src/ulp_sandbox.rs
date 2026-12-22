// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/ulp_sandbox.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The sandbox of `phoenix ulp run --sandbox`: the evaluator runs in a child process of its own,
//! started from this same program, with an empty environment, a private folder as its working
//! folder and as the only folder where it may read and write files, and with its three pipes as the
//! only channels. The parent copies the files of the folder the person named into the private folder
//! before the run (flat, regular files only, within limits) and copies back only the files that are
//! new or changed after a child that ended with an exit code of 0 or 2 (a run that passed or not), then removes the private
//! folder. The parent stops the child when it goes over the time on the wall clock or writes more
//! than the output limit, and writes one line of JSON to a log (the hash of the program, the
//! parameters and the result).
//!
//! What this is not: a full operating system boundary. On Windows the child is put under a job
//! object (`eh3d-phoenix-jail`: no other process, no window or clipboard, a memory ceiling, killed
//! with the parent); it still has the rights of the person who runs it, because a restricted token
//! or a profile of system calls is not applied, and on other systems no limit of the system is set
//! (`sandbox_os_limits`). The evaluator in the
//! child cannot start a program, open a socket, read the environment or reach a file outside the
//! private folder, and the tests try each one; that is a limit of the evaluator, and the child
//! process adds the time limit, the output limit and a crash that cannot take the parent with it.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eh3d_phoenix_ulp::codes::{
    INPUT_UNREADABLE, SANDBOX_CHILD, SANDBOX_FOLDER, SANDBOX_OUTPUT, SANDBOX_TIMEOUT,
};
use eh3d_phoenix_ulp::{Diag, UlpSettings};
use serde_json::json;
use sha2::{Digest, Sha256};

/// The first line of what the parent writes to the child.
pub(crate) const FRAME_MAGIC: &str = "PHOENIX-ULP-SANDBOX 1";

/// The most bytes of messages that the child may write to its standard error.
const STDERR_LIMIT: usize = 64 * 1024;

/// Room over `max_output_bytes` for the child's own text on its standard output (none today: the
/// evaluator prints only what the program prints), so that a program that fills the limit exactly
/// is not mistaken for one that goes over.
const OUTPUT_MARGIN: usize = 4096;

/// What a sandboxed run asks for.
pub(crate) struct Request<'a> {
    pub settings: &'a UlpSettings,
    pub source: &'a str,
    pub program: &'a str,
    pub board: Option<&'a str>,
    pub schematic: Option<&'a str>,
    pub expect: Option<&'a str>,
    pub user_dir: Option<&'a str>,
    pub time: Option<i64>,
    pub args: &'a [String],
    pub lang_tag: &'a str,
    pub log: Option<&'a str>,
}

/// What a child that ended with an exit code of its own left.
pub(crate) struct Finished {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// The hash of some bytes as lowercase hexadecimal.
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The private folder of one run; it is removed when this goes out of scope.
struct Private {
    path: PathBuf,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

impl Private {
    fn create() -> Result<Private, Diag> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let name = format!(
            "phoenix-ulp-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).map_err(|e| {
            Diag::new(
                SANDBOX_FOLDER,
                format!("the private folder cannot be made: {e}"),
            )
        })?;
        Ok(Private { path })
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// A file name that is one plain component: no separator, no drive, not `.` or `..`, no control
/// character, not empty and not long.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
}

/// Reads a flat folder: regular files only, within the limits of the settings. A link, a folder or
/// a name that is not plain is refused. Returns the name and the bytes of each file.
fn read_flat(dir: &Path, s: &UlpSettings) -> Result<BTreeMap<String, Vec<u8>>, Diag> {
    let refuse = |what: String| Diag::new(SANDBOX_FOLDER, what);
    let entries = std::fs::read_dir(dir)
        .map_err(|e| Diag::new(INPUT_UNREADABLE, format!("{}: {e}", dir.display())))?;
    let mut files = BTreeMap::new();
    let mut total: usize = 0;
    for entry in entries {
        let entry = entry.map_err(|e| Diag::new(INPUT_UNREADABLE, e.to_string()))?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| refuse("a file name that is not text".to_owned()))?;
        if !plain_name(&name) {
            return Err(refuse(format!("the name {name:?} is not plain")));
        }
        let meta = std::fs::symlink_metadata(entry.path())
            .map_err(|e| Diag::new(INPUT_UNREADABLE, format!("{name}: {e}")))?;
        if !meta.file_type().is_file() {
            return Err(refuse(format!("{name} is not a regular file")));
        }
        if files.len() >= s.max_files {
            return Err(refuse(format!("more than {} files", s.max_files)));
        }
        if meta.len() > s.max_file_bytes as u64 {
            return Err(refuse(format!(
                "{name} is larger than {} bytes",
                s.max_file_bytes
            )));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(entry.path())
            .and_then(|f| f.take(s.max_file_bytes as u64 + 1).read_to_end(&mut bytes))
            .map_err(|e| Diag::new(INPUT_UNREADABLE, format!("{name}: {e}")))?;
        if bytes.len() > s.max_file_bytes {
            return Err(refuse(format!(
                "{name} is larger than {} bytes",
                s.max_file_bytes
            )));
        }
        total += bytes.len();
        if total > s.sandbox_folder_bytes {
            return Err(refuse(format!(
                "more than {} bytes in all",
                s.sandbox_folder_bytes
            )));
        }
        files.insert(name, bytes);
    }
    Ok(files)
}

/// A path that does not depend on the working folder, which is the private folder for the child.
fn absolute(path: &str) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path))
}

/// What the child's pipes gave, and whether the output went over its limit.
struct Pipes {
    stdout: std::thread::JoinHandle<Vec<u8>>,
    stderr: std::thread::JoinHandle<Vec<u8>>,
    over: Arc<AtomicBool>,
}

/// Reads a pipe until it closes, keeping at most `cap` bytes; `flag` is raised the moment more
/// than `cap` bytes arrive (the rest is still read and dropped so that the child never blocks on a
/// full pipe while it is being stopped).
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

/// What the parent knows once the child is over.
enum End {
    Exited(Option<i32>),
    TimedOut,
    TooMuchOutput,
}

/// Runs the child and waits for it, with the limits.
fn run_child(
    private: &Path,
    frame: Vec<u8>,
    request: &Request<'_>,
    max_output: usize,
    wall: Duration,
) -> Result<(End, Vec<u8>, Vec<u8>), Diag> {
    let exe = std::env::current_exe()
        .map_err(|e| Diag::new(SANDBOX_CHILD, format!("the program cannot be found: {e}")))?;
    let mut command = Command::new(exe);
    command
        .arg("ulp")
        .arg("sandbox-child")
        .arg("--dir")
        .arg(private)
        .arg("--lang")
        .arg(request.lang_tag);
    if let Some(board) = request.board {
        command.arg("--board").arg(absolute(board));
    }
    if let Some(schematic) = request.schematic {
        command.arg("--schematic").arg(absolute(schematic));
    }
    if let Some(expect) = request.expect {
        command.arg("--expect").arg(absolute(expect));
    }
    if let Some(time) = request.time {
        command.arg("--time").arg(time.to_string());
    }
    command.arg(request.program);
    if !request.args.is_empty() {
        command.arg("--");
        command.args(request.args);
    }
    command
        .env_clear()
        .current_dir(private)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        command.creation_flags(0x0800_0000);
    }
    if request.settings.sandbox_os_limits == 1 && !eh3d_phoenix_jail::supported() {
        // fail closed: no limit of the system exists here, so nothing is run under the name of a
        // sandbox unless the person turned the limits off on purpose
        return Err(Diag::new(
            SANDBOX_CHILD,
            "this system has no limits of the operating system for the child; set \
             sandbox_os_limits = 0 to run with the limits of the evaluator only"
                .to_string(),
        ));
    }
    let mut child = command
        .spawn()
        .map_err(|e| Diag::new(SANDBOX_CHILD, format!("the child cannot be started: {e}")))?;
    // the limits of the operating system, before the child is given anything to run; kept until
    // the child is over (on Windows, letting go of them kills it)
    let _jail = if request.settings.sandbox_os_limits == 1 {
        let memory = request.settings.sandbox_os_memory_bytes as u64;
        match eh3d_phoenix_jail::contain(&child, memory) {
            Ok(jail) => Some(jail),
            // Linux and macOS: the child limits itself (see `enter_with`), nothing to hold here
            Err(eh3d_phoenix_jail::JailError::Unavailable) => None,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Diag::new(
                    SANDBOX_CHILD,
                    format!("the limits of the system could not be set on the child: {e}"),
                ));
            }
        }
    } else {
        None
    };
    let over = Arc::new(AtomicBool::new(false));
    let stdout = child.stdout.take().map(|p| {
        drain(
            p,
            max_output.saturating_add(OUTPUT_MARGIN),
            Some(over.clone()),
        )
    });
    let stderr = child.stderr.take().map(|p| drain(p, STDERR_LIMIT, None));
    let writer = child.stdin.take().map(|mut stdin| {
        std::thread::spawn(move || {
            // a child that ends before it has read everything closes the pipe: not an error here
            let _ = stdin.write_all(&frame);
        })
    });
    let pipes = Pipes {
        stdout: stdout.ok_or_else(|| Diag::new(SANDBOX_CHILD, "no standard output"))?,
        stderr: stderr.ok_or_else(|| Diag::new(SANDBOX_CHILD, "no standard error"))?,
        over,
    };
    let started = Instant::now();
    let end = loop {
        match child.try_wait() {
            Ok(Some(status)) => break End::Exited(status.code()),
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Diag::new(SANDBOX_CHILD, format!("the child is lost: {e}")));
            }
        }
        if pipes.over.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            break End::TooMuchOutput;
        }
        if started.elapsed() >= wall {
            let _ = child.kill();
            let _ = child.wait();
            break End::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    if let Some(w) = writer {
        let _ = w.join();
    }
    let out = pipes.stdout.join().unwrap_or_default();
    let err = pipes.stderr.join().unwrap_or_default();
    // the child ended on its own but went over the limit in its last bytes
    let end = match end {
        End::Exited(_) if pipes.over.load(Ordering::SeqCst) => End::TooMuchOutput,
        other => other,
    };
    Ok((end, out, err))
}

/// Copies the files that the run made or changed from the private folder into the folder of the
/// person. Returns their names.
fn copy_out(
    private: &Path,
    user: &Path,
    before: &BTreeMap<String, [u8; 32]>,
    s: &UlpSettings,
) -> Result<Vec<String>, Diag> {
    let after = read_flat(private, s)?;
    let mut written = Vec::new();
    let changed: Vec<(&String, &Vec<u8>)> = after
        .iter()
        .filter(|(name, bytes)| {
            before
                .get(*name)
                .is_none_or(|hash| hash.as_slice() != Sha256::digest(bytes).as_slice())
        })
        .collect();
    // every target is checked before the first one is written
    for (name, _) in &changed {
        let target = user.join(name);
        if let Ok(meta) = std::fs::symlink_metadata(&target) {
            if !meta.file_type().is_file() {
                return Err(Diag::new(
                    SANDBOX_FOLDER,
                    format!("{name} exists in the folder and is not a regular file"),
                ));
            }
        }
    }
    for (name, bytes) in changed {
        std::fs::write(user.join(name), bytes)
            .map_err(|e| Diag::new(INPUT_UNREADABLE, format!("{name}: {e}")))?;
        written.push(name.clone());
    }
    Ok(written)
}

/// Runs the request in a child process. `Ok` is a child that ended with an exit code of its own
/// (0, 1 or 2 mean what they mean for `phoenix ulp run`); `Err` is a stop by the sandbox.
pub(crate) fn run_sandboxed(request: &Request<'_>) -> Result<Finished, Diag> {
    let s = request.settings;
    let private = Private::create()?;
    let user_dir = request.user_dir.filter(|d| !d.is_empty()).map(Path::new);
    let mut before: BTreeMap<String, [u8; 32]> = BTreeMap::new();
    if let Some(user) = user_dir {
        let inputs = read_flat(user, s)?;
        for (name, bytes) in &inputs {
            std::fs::write(private.path.join(name), bytes)
                .map_err(|e| Diag::new(SANDBOX_FOLDER, format!("{name}: {e}")))?;
            before.insert(name.clone(), Sha256::digest(bytes).into());
        }
    }
    let settings_text = {
        let mut child_settings = s.clone();
        child_settings.file_dir = private.path.to_string_lossy().into_owned();
        child_settings.sandbox_log = String::new();
        // the child cannot hand a list of commands back to the parent, so inside the sandbox the
        // call that asks for a change of the design stays refused whatever the settings say
        child_settings.allow_design_changes = 0;
        child_settings.to_text()
    };
    let mut frame = format!("{FRAME_MAGIC}\n{}\n", settings_text.len()).into_bytes();
    frame.extend_from_slice(settings_text.as_bytes());
    frame.extend_from_slice(request.source.as_bytes());
    let wall = Duration::from_millis(s.sandbox_wall_ms as u64);
    let started = Instant::now();
    let ran = run_child(&private.path, frame, request, s.max_output_bytes, wall);
    let wall_ms = started.elapsed().as_millis() as u64;
    let mut written: Vec<String> = Vec::new();
    let result: Result<Finished, Diag> = match ran {
        Err(d) => Err(d),
        Ok((End::TimedOut, _, _)) => Err(Diag::new(
            SANDBOX_TIMEOUT,
            format!("more than {} ms on the wall clock", s.sandbox_wall_ms),
        )),
        Ok((End::TooMuchOutput, _, _)) => Err(Diag::new(
            SANDBOX_OUTPUT,
            format!("more than {} bytes", s.max_output_bytes),
        )),
        Ok((End::Exited(None), _, _)) => Err(Diag::new(
            SANDBOX_CHILD,
            "the child ended without an exit code",
        )),
        Ok((End::Exited(Some(code)), stdout, stderr)) => {
            if !(0..=2).contains(&code) {
                Err(Diag::new(
                    SANDBOX_CHILD,
                    format!("the child ended with the exit code {code}"),
                ))
            } else {
                let copied = match (user_dir, code) {
                    (Some(user), 0 | 2) => copy_out(&private.path, user, &before, s),
                    _ => Ok(Vec::new()),
                };
                match copied {
                    Ok(names) => {
                        written = names;
                        Ok(Finished {
                            code,
                            stdout,
                            stderr: String::from_utf8_lossy(&stderr).into_owned(),
                        })
                    }
                    Err(d) => Err(d),
                }
            }
        }
    };
    if let Some(log) = request.log.filter(|l| !l.is_empty()) {
        let (result_text, exit, out_hash, out_bytes) = match &result {
            Ok(f) => (
                "finished".to_owned(),
                json!(f.code),
                sha256_hex(&f.stdout),
                f.stdout.len(),
            ),
            Err(d) => (d.code.to_owned(), serde_json::Value::Null, String::new(), 0),
        };
        let line = json!({
            "format": "phoenix-ulp-sandbox-log/1",
            "program": request.program,
            "program_sha256": sha256_hex(request.source.as_bytes()),
            "arguments": request.args,
            "time": request.time,
            "board": request.board.is_some(),
            "schematic": request.schematic.is_some(),
            "limits": {
                "max_steps": s.max_steps,
                "max_memory_bytes": s.max_memory_bytes,
                "max_eval_depth": s.max_eval_depth,
                "max_output_bytes": s.max_output_bytes,
                "max_files": s.max_files,
                "max_file_bytes": s.max_file_bytes,
                "sandbox_wall_ms": s.sandbox_wall_ms,
                "sandbox_folder_bytes": s.sandbox_folder_bytes,
                "sandbox_os_limits": s.sandbox_os_limits,
                "sandbox_os_memory_bytes": s.sandbox_os_memory_bytes,
                "sandbox_os_max_file_bytes": s.sandbox_os_max_file_bytes,
                "sandbox_os_max_open_files": s.sandbox_os_max_open_files,
                "sandbox_os_cpu_seconds": s.sandbox_os_cpu_seconds,
            },
            "result": result_text,
            "exit_code": exit,
            "wall_ms": wall_ms,
            "output_bytes": out_bytes,
            "output_sha256": out_hash,
            "files_written": written,
        });
        let appended = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = appended {
            return Err(Diag::new(INPUT_UNREADABLE, format!("{log}: {e}")));
        }
    }
    result
}

/// Reads what the parent wrote to the child: the settings and the program.
pub(crate) fn read_frame(
    mut input: impl Read,
    max_source: usize,
) -> Result<(String, String), Diag> {
    let bad = |what: &str| Diag::new(SANDBOX_CHILD, what.to_owned());
    let mut bytes = Vec::new();
    // the settings are at most a few kilobytes and the program has its own limit
    input
        .by_ref()
        .take(max_source as u64 + 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| bad(&format!("the frame cannot be read: {e}")))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| bad("the frame is not text"))?;
    let (magic, rest) = text.split_once('\n').ok_or_else(|| bad("no frame"))?;
    if magic != FRAME_MAGIC {
        return Err(bad("this is not a frame of the sandbox"));
    }
    let (len, rest) = rest
        .split_once('\n')
        .ok_or_else(|| bad("the frame has no length"))?;
    let len: usize = len
        .parse()
        .map_err(|_| bad("the length of the settings is not a number"))?;
    if len > 1024 * 1024 || !rest.is_char_boundary(len.min(rest.len())) || len > rest.len() {
        return Err(bad("the length of the settings does not fit the frame"));
    }
    let (settings, source) = rest.split_at(len);
    Ok((settings.to_owned(), source.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_carries_the_settings_and_the_program() {
        let settings = UlpSettings::default().to_text();
        let mut frame = format!("{FRAME_MAGIC}\n{}\n", settings.len()).into_bytes();
        frame.extend_from_slice(settings.as_bytes());
        frame.extend_from_slice("int a = 1;\n".as_bytes());
        let (s, p) = read_frame(&frame[..], 1000).unwrap();
        assert_eq!(s, settings);
        assert_eq!(p, "int a = 1;\n");
    }

    #[test]
    fn a_bad_frame_is_refused() {
        for frame in [
            "".to_owned(),
            "nothing\n".to_owned(),
            format!("{FRAME_MAGIC}\n"),
            format!("{FRAME_MAGIC}\nmany\n"),
            format!("{FRAME_MAGIC}\n99999999\nshort"),
        ] {
            let e = read_frame(frame.as_bytes(), 1000).unwrap_err();
            assert_eq!(e.code, SANDBOX_CHILD, "{frame:?}");
        }
        assert!(read_frame(&[0xff, 0xfe][..], 1000).is_err());
    }

    #[test]
    fn only_plain_names_pass() {
        for ok in ["a.txt", "report 1.csv", "x"] {
            assert!(plain_name(ok), "{ok}");
        }
        for bad in ["", ".", "..", "a/b", "a\\b", "c:x", "a\u{0}b", "a*b", "x\n"] {
            assert!(!plain_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_folder_with_a_subfolder_a_big_file_or_too_many_files_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let s = UlpSettings {
            max_files: 2,
            max_file_bytes: 10,
            sandbox_folder_bytes: 14,
            ..UlpSettings::default()
        };
        std::fs::write(dir.path().join("a"), b"12345").unwrap();
        assert_eq!(read_flat(dir.path(), &s).unwrap().len(), 1);
        std::fs::write(dir.path().join("b"), b"1234567890").unwrap();
        let e = read_flat(dir.path(), &s).unwrap_err();
        assert!(e.detail.contains("in all"), "{e}");
        std::fs::remove_file(dir.path().join("b")).unwrap();
        std::fs::write(dir.path().join("big"), b"12345678901").unwrap();
        assert!(read_flat(dir.path(), &s)
            .unwrap_err()
            .detail
            .contains("larger"));
        std::fs::remove_file(dir.path().join("big")).unwrap();
        std::fs::write(dir.path().join("b"), b"1").unwrap();
        std::fs::write(dir.path().join("c"), b"1").unwrap();
        assert!(read_flat(dir.path(), &s)
            .unwrap_err()
            .detail
            .contains("more than 2 files"));
        std::fs::remove_file(dir.path().join("c")).unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        assert!(read_flat(dir.path(), &s)
            .unwrap_err()
            .detail
            .contains("not a regular file"));
    }

    #[test]
    fn a_pipe_that_gives_more_than_the_cap_raises_the_flag_and_keeps_only_the_cap() {
        let flag = Arc::new(AtomicBool::new(false));
        let data = vec![7u8; 100_000];
        let kept = drain(std::io::Cursor::new(data.clone()), 1000, Some(flag.clone()))
            .join()
            .unwrap();
        assert_eq!(kept.len(), 1000);
        assert!(flag.load(Ordering::SeqCst));
        // exactly the cap is not over it
        let flag = Arc::new(AtomicBool::new(false));
        let kept = drain(
            std::io::Cursor::new(vec![1u8; 1000]),
            1000,
            Some(flag.clone()),
        )
        .join()
        .unwrap();
        assert_eq!(kept.len(), 1000);
        assert!(!flag.load(Ordering::SeqCst));
    }

    #[test]
    fn only_the_files_that_are_new_or_changed_are_copied_out() {
        let private = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        std::fs::write(private.path().join("same"), b"1").unwrap();
        std::fs::write(private.path().join("changed"), b"2").unwrap();
        std::fs::write(private.path().join("new"), b"3").unwrap();
        let mut before = BTreeMap::new();
        before.insert("same".to_owned(), <[u8; 32]>::from(Sha256::digest(b"1")));
        before.insert(
            "changed".to_owned(),
            <[u8; 32]>::from(Sha256::digest(b"old")),
        );
        let names = copy_out(
            private.path(),
            user.path(),
            &before,
            &UlpSettings::default(),
        )
        .unwrap();
        assert_eq!(names, ["changed", "new"]);
        assert!(!user.path().join("same").exists());
    }

    #[test]
    fn a_target_that_is_a_folder_stops_the_copy_before_anything_is_written() {
        let private = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        std::fs::write(private.path().join("a"), b"1").unwrap();
        std::fs::write(private.path().join("b"), b"2").unwrap();
        std::fs::create_dir(user.path().join("b")).unwrap();
        let e = copy_out(
            private.path(),
            user.path(),
            &BTreeMap::new(),
            &UlpSettings::default(),
        )
        .unwrap_err();
        assert_eq!(e.code, SANDBOX_FOLDER);
        assert!(!user.path().join("a").exists());
    }

    #[test]
    fn the_private_folder_is_removed_when_it_is_dropped() {
        let path = {
            let p = Private::create().unwrap();
            std::fs::write(p.path.join("x"), b"1").unwrap();
            p.path.clone()
        };
        assert!(!path.exists());
    }

    #[test]
    fn two_private_folders_never_share_a_name() {
        let a = Private::create().unwrap();
        let b = Private::create().unwrap();
        assert_ne!(a.path, b.path);
    }
}
