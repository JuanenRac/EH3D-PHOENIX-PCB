// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/corpus_helper/mod.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the tests of damaged files share: the ten damaged copies of a sample (the same ten that every program of the suite is held to), the commands of the program that read a file, what each
//! of them must make of each copy, and a way to say what went wrong without naming a file.
//!
//! A copy of the table of the common helper of the suite, kept here on purpose: the tests need nothing else of the sibling folder. The behaviour is the same, variant by variant. Nothing is
//! run as a process: the commands run inside the test through `eh3d_phoenix_cli::run`, so that a panic is caught and a reading that takes too long is seen.
//!
//! What a command does with a damaged copy is what the design of its reader says. A UTF-8 byte order mark is taken off and CR LF line ends change nothing. A text in UTF-16 is refused by
//! every reader. The older text formats of KiCad and the matrix of an ODB++ job are read strictly: text in UTF-16 or Latin-1 or with any byte that is not UTF-8 is refused with a stable code.
//! The readers of Gerber, Excellon, EAGLE, KiCad 6 to 9 and IPC-2581 read text that is not UTF-8 with a note, on purpose: that is held to read or refuse, never to panic.

#![allow(dead_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A damaged copy of a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Empty,
    TruncatedHalf,
    Truncated10,
    NulFill,
    TrailingGarbage,
    BomUtf8,
    Crlf,
    Utf16Le,
    Utf16Be,
    Latin1,
}

/// The ten variants.
pub const ALL: [Variant; 10] = [
    Variant::Empty,
    Variant::TruncatedHalf,
    Variant::Truncated10,
    Variant::NulFill,
    Variant::TrailingGarbage,
    Variant::BomUtf8,
    Variant::Crlf,
    Variant::Utf16Le,
    Variant::Utf16Be,
    Variant::Latin1,
];

impl Variant {
    /// The name the variant has in the file names of the private folder.
    pub fn name(self) -> &'static str {
        match self {
            Variant::Empty => "vacio",
            Variant::TruncatedHalf => "trunc_mitad",
            Variant::Truncated10 => "trunc_10b",
            Variant::NulFill => "nul_relleno",
            Variant::TrailingGarbage => "basura_final",
            Variant::BomUtf8 => "bom_utf8",
            Variant::Crlf => "crlf",
            Variant::Utf16Le => "utf16le",
            Variant::Utf16Be => "utf16be",
            Variant::Latin1 => "latin1",
        }
    }

    /// The variant that a name of the private folder says.
    pub fn from_name(name: &str) -> Option<Variant> {
        ALL.into_iter().find(|v| v.name() == name)
    }
}

/// The sample as text: as UTF-8 when it is, otherwise each byte as the character of the same number.
fn as_text(base: &[u8]) -> String {
    match std::str::from_utf8(base) {
        Ok(text) => text.to_string(),
        Err(_) => base.iter().map(|&byte| byte as char).collect(),
    }
}

/// The damaged copy of `base` for `variant`.
pub fn mutate(base: &[u8], variant: Variant) -> Vec<u8> {
    match variant {
        Variant::Empty => Vec::new(),
        Variant::TruncatedHalf => base[..base.len() / 2].to_vec(),
        Variant::Truncated10 => base[..base.len().min(10)].to_vec(),
        Variant::NulFill => {
            let mut out = base[..base.len() / 2].to_vec();
            out.resize(out.len() + 4096, 0);
            out
        }
        Variant::TrailingGarbage => {
            let mut out = base.to_vec();
            for _ in 0..8 {
                out.extend_from_slice(b"\xff\xfe\x00garbage\x00");
            }
            out
        }
        // the mark and the line ends are changed on the bytes, so that a sample that is not UTF-8 is not recoded
        Variant::BomUtf8 => {
            let mut out = vec![0xEF, 0xBB, 0xBF];
            out.extend_from_slice(base);
            out
        }
        Variant::Crlf => {
            let mut out = Vec::with_capacity(base.len());
            for &byte in base {
                if byte == b'\n' && out.last() != Some(&b'\r') {
                    out.push(b'\r');
                }
                out.push(byte);
            }
            out
        }
        Variant::Utf16Le => {
            let mut out = vec![0xFF, 0xFE];
            for unit in as_text(base).encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            out
        }
        Variant::Utf16Be => {
            let mut out = vec![0xFE, 0xFF];
            for unit in as_text(base).encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            out
        }
        Variant::Latin1 => {
            let mut text = as_text(base);
            text.push_str("\n; caf\u{e9} \u{f1} \u{fc}\n");
            text.chars()
                .map(|c| {
                    if (c as u32) <= 0xFF {
                        c as u32 as u8
                    } else {
                        b'?'
                    }
                })
                .collect()
        }
    }
}

/// Whether the bytes are a file of the binary form of EAGLE (it starts with `0x10` and holds NUL bytes). A byte order mark or other line ends are not a change of text in such a file:
/// they damage it, so its copies cannot be held to what the sample got.
pub fn is_binary_eagle(bytes: &[u8]) -> bool {
    bytes.first() == Some(&0x10) && bytes.contains(&0)
}

/// A short stable hash of some bytes (FNV-1a, eight hex digits) to name a sample in a message without naming its file.
pub fn short_hash(bytes: &[u8]) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for &byte in bytes {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{hash:08x}")
}

/// The words of a failure that may be shown in public: the variant, a stable code and the hash of the sample.
pub fn label(variant: Variant, code: &str, base: &[u8]) -> String {
    format!("{}: {} ({})", variant.name(), code, short_hash(base))
}

/// The stable code that a message carries: its first `PHOENIX-...-nnn` word, or `other` when it has none.
pub fn code_of(message: &str) -> String {
    match message.find("PHOENIX-") {
        Some(at) => message[at..]
            .chars()
            .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '-')
            .collect(),
        None => "other".to_string(),
    }
}

/// The longest a reading of one copy may take.
pub const TIME_LIMIT: Duration = Duration::from_secs(10);

/// A file in the temporary folder of the tests that is removed when it goes out of scope; its name is its own, so tests that run together never share one.
pub struct Temp(PathBuf);

static COUNTER: AtomicUsize = AtomicUsize::new(0);

impl Temp {
    /// Writes `bytes` to a new file with the extension `ext`.
    pub fn new(ext: &str, bytes: &[u8]) -> Temp {
        // the time of the start of the test run keeps two runs that share the folder apart
        static STAMP: OnceLock<u128> = OnceLock::new();
        let stamp = *STAMP.get_or_init(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        });
        let name = format!(
            "corpus-{stamp}-{}.{ext}",
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::write(&path, bytes).expect("a file of the temporary folder is written");
        Temp(path)
    }

    /// Where the file is, as text.
    pub fn text(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A command of the program that reads a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// `gerber-import` (Gerber RS-274X and Excellon).
    GerberImport,
    /// `kicad-read` (KiCad 6 to 9).
    KicadRead,
    /// `kicad-import` (KiCad 6 to 9 into the model).
    KicadImport,
    /// `kicad-legacy-import` (KiCad 4 and 5).
    LegacyImport,
    /// `eagle-check` (EAGLE XML).
    EagleCheck,
    /// `ipc2581 --read`.
    Ipc2581,
    /// `odb-import` (an ODB++ job in an archive).
    OdbImport,
}

impl Cmd {
    /// The arguments that follow the program name.
    pub fn args(self, file: &str) -> Vec<String> {
        let words: Vec<&str> = match self {
            Cmd::GerberImport => vec!["gerber-import", file],
            Cmd::KicadRead => vec!["kicad-read", file],
            Cmd::KicadImport => vec!["kicad-import", file],
            Cmd::LegacyImport => vec!["kicad-legacy-import", file],
            Cmd::EagleCheck => vec!["eagle-check", file],
            Cmd::Ipc2581 => vec!["ipc2581", "--read", file],
            Cmd::OdbImport => vec!["odb-import", file],
        };
        words.into_iter().map(str::to_string).collect()
    }

    /// Whether an exit code of the command says that the file was refused (the commands do not all use the code 1 in the same way).
    pub fn refuses(self, exit: i32, errors: &str) -> bool {
        match self {
            Cmd::GerberImport | Cmd::KicadRead | Cmd::KicadImport => exit != 0,
            Cmd::LegacyImport | Cmd::EagleCheck | Cmd::Ipc2581 | Cmd::OdbImport => {
                exit == 2 || (exit == 1 && errors.starts_with("error"))
            }
        }
    }
}

/// What a command did with a file: it read it (with its exit code), refused it with a code, panicked or took too long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Read(i32),
    Refused(String),
    Panic,
    Slow,
}

impl Outcome {
    /// The words of the outcome that may be shown in public.
    pub fn shown(&self) -> String {
        match self {
            Outcome::Read(exit) => format!("read ({exit})"),
            Outcome::Refused(code) => format!("refused {code}"),
            Outcome::Panic => "panic".to_string(),
            Outcome::Slow => "slow".to_string(),
        }
    }
}

/// Runs a command on a file in the test and says what it did.
pub fn outcome(cmd: Cmd, file: &str) -> Outcome {
    let args = cmd.args(file);
    let started = Instant::now();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let exit = eh3d_phoenix_cli::run(&args, &mut out, &mut err);
        let errors = String::from_utf8_lossy(&err).into_owned();
        let mut said = errors.clone();
        said.push_str(&String::from_utf8_lossy(&out));
        (exit, errors, said)
    }));
    if started.elapsed() > TIME_LIMIT {
        return Outcome::Slow;
    }
    match result {
        Err(_) => Outcome::Panic,
        Ok((exit, errors, said)) if cmd.refuses(exit, &errors) => Outcome::Refused(code_of(&said)),
        Ok((exit, _, _)) => Outcome::Read(exit),
    }
}

/// Writes the bytes to a file with the extension and runs the command on it.
pub fn outcome_of_bytes(cmd: Cmd, ext: &str, bytes: &[u8]) -> Outcome {
    let file = Temp::new(ext, bytes);
    outcome(cmd, &file.text())
}

/// How a reader reads text, which says what it must make of the copies that are not UTF-8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// The text is read with a note when it is not UTF-8 (Gerber, Excellon, EAGLE, KiCad 6 to 9, IPC-2581): a copy in UTF-16 is refused.
    Lossy,
    /// The older text formats of KiCad: text in UTF-16 or Latin-1 or with a byte that is not UTF-8 or a NUL is refused with `PHOENIX-KICAD-012`.
    Legacy,
    /// The matrix of an ODB++ job inside an archive: the same, with `PHOENIX-GBR-020`.
    OdbMatrix,
    /// The archive of an ODB++ job as a whole: only an empty file is held to a refusal.
    Archive,
}

/// What a damaged copy must get, by the design of the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// The same as the sample (the same exit code, or the same refusal).
    Same,
    /// A refusal, whatever its code.
    Refuse,
    /// A refusal with this stable code.
    Code(&'static str),
    /// Read or refused, but never a panic or more than ten seconds.
    Free,
}

/// What the design says for a policy and a variant.
pub fn want(policy: Policy, variant: Variant) -> Want {
    use Variant::{
        BomUtf8, Crlf, Empty, Latin1, NulFill, TrailingGarbage, Truncated10, TruncatedHalf,
        Utf16Be, Utf16Le,
    };
    match (policy, variant) {
        (Policy::Archive, Empty) => Want::Refuse,
        (Policy::Archive, _) => Want::Free,
        (Policy::OdbMatrix, BomUtf8 | Crlf) => Want::Same,
        (Policy::OdbMatrix, Utf16Le | Utf16Be | Latin1 | TrailingGarbage) => {
            Want::Code("PHOENIX-GBR-020")
        }
        (Policy::OdbMatrix, Empty | TruncatedHalf | Truncated10 | NulFill) => Want::Free,
        (_, Empty) => Want::Refuse,
        (_, BomUtf8 | Crlf) => Want::Same,
        (Policy::Legacy, Utf16Le | Utf16Be | Latin1 | TrailingGarbage) => {
            Want::Code("PHOENIX-KICAD-012")
        }
        (Policy::Legacy, NulFill) => Want::Refuse,
        (Policy::Lossy, Utf16Le | Utf16Be) => Want::Refuse,
        _ => Want::Free,
    }
}

/// Whether the outcome of a command on a damaged copy is what it must be; the answer is `None` when it is, or the words of the failure (never the name of a file). `base` is what the sample
/// itself got, when it is at hand.
pub fn judge(
    policy: Policy,
    variant: Variant,
    base: Option<&Outcome>,
    got: &Outcome,
) -> Option<String> {
    if matches!(got, Outcome::Panic | Outcome::Slow) {
        return Some(got.shown());
    }
    match want(policy, variant) {
        Want::Free => None,
        Want::Refuse => (!matches!(got, Outcome::Refused(_)))
            .then(|| format!("expected a refusal, got {}", got.shown())),
        Want::Code(code) => (*got != Outcome::Refused(code.to_string()))
            .then(|| format!("expected {code}, got {}", got.shown())),
        Want::Same => base.and_then(|b| {
            (b != got).then(|| {
                format!(
                    "expected as the sample ({}), got {}",
                    b.shown(),
                    got.shown()
                )
            })
        }),
    }
}

// ---- the private folder of samples ----

/// The most files a walk of the private folder returns.
pub const MAX_FILES: usize = 5000;

/// The largest file a walk of the private folder returns, in bytes.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// The private folder named by `EH3D_CORPUS`, when the variable is set and names a folder with no `..` in its path.
pub fn corpus_root() -> Option<PathBuf> {
    let raw = std::env::var_os("EH3D_CORPUS")?;
    let path = Path::new(&raw);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return None;
    }
    let full = path.canonicalize().ok()?;
    full.is_dir().then_some(full)
}

/// The files with the extension `ext` (any case) inside the folder `sub` of `root`, sorted, at most [`MAX_FILES`], none larger than [`MAX_FILE_BYTES`]. Links are not followed.
pub fn files_in(root: &Path, sub: &str, ext: &str) -> Vec<PathBuf> {
    let relative = Path::new(sub);
    if relative.is_absolute()
        || relative.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::Prefix(_) | Component::RootDir
            )
        })
    {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut pending = vec![root.join(relative)];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let same = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext));
                let small = entry.metadata().is_ok_and(|m| m.len() <= MAX_FILE_BYTES);
                if same && small {
                    found.push(path);
                }
            }
        }
    }
    found.sort();
    found.truncate(MAX_FILES);
    found
}

/// Makes the panics of the commands silent, so that the text of a panic (which may hold a piece of a private file) never reaches a log; a panic is still caught and told as `Panic`.
pub fn quiet_panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::panic::set_hook(Box::new(|_| {})));
}

/// What the commands that read a file with this extension are, and how their copies are judged. `folder` is the folder of the private folder where the file lies: the extensions `sch`,
/// `brd` and `pro` are files of EAGLE in `eagle` and of KiCad 4 and 5 elsewhere.
pub fn routes(folder: &str, ext: &str) -> Vec<(Cmd, Policy)> {
    let lossy = Policy::Lossy;
    match ext.to_ascii_lowercase().as_str() {
        "kicad_pcb" | "kicad_sch" => vec![(Cmd::KicadRead, lossy), (Cmd::KicadImport, lossy)],
        "kicad_mod" | "kicad_sym" | "kicad_pro" => vec![(Cmd::KicadRead, lossy)],
        "sch" | "brd" | "pro" if folder == "eagle" => vec![(Cmd::EagleCheck, lossy)],
        "lbr" => vec![(Cmd::EagleCheck, lossy)],
        "sch" | "brd" | "pro" | "net" | "cmp" => vec![(Cmd::LegacyImport, Policy::Legacy)],
        "gbr" | "gtl" | "gbl" | "gts" | "gbs" | "gto" | "gbo" | "gtp" | "gbp" | "gko" | "gm1"
        | "ger" | "drl" | "xln" | "nc" => vec![(Cmd::GerberImport, lossy)],
        "xml" => vec![(Cmd::Ipc2581, lossy)],
        "zip" => vec![
            (Cmd::OdbImport, Policy::Archive),
            (Cmd::Ipc2581, Policy::Archive),
        ],
        "tgz" | "tar" => vec![(Cmd::OdbImport, Policy::Archive)],
        _ => Vec::new(),
    }
}

/// The variable that turns a missing private folder into a failure instead of a skipped test (the workflow of the private samples sets it).
#[allow(dead_code)]
pub const ENV_CORPUS_REQUIRED: &str = "EH3D_CORPUS_REQUIRED";

/// The private folder for the test `test`. When `EH3D_CORPUS` names no folder the test is skipped (it prints `SKIPPED` and gets `None`), unless `EH3D_CORPUS_REQUIRED` is set:
/// then the test fails, so a run that was meant to read the samples can never pass without them.
#[allow(dead_code)]
pub fn root_or_skip(test: &str) -> Option<PathBuf> {
    let root = corpus_root();
    if root.is_none() {
        assert!(
            std::env::var_os(ENV_CORPUS_REQUIRED).is_none(),
            "{test}: EH3D_CORPUS does not name a folder and EH3D_CORPUS_REQUIRED is set"
        );
        println!("SKIPPED: {test}: EH3D_CORPUS does not name a folder");
    }
    root
}

/// The end of a walk of the private folder: prints how many samples were read and fails when none was (the folder is named but holds nothing where the test looks: a folder
/// missing, renamed or empty) or when a file of the folder could not be read. Only counts are printed, never a name.
#[allow(dead_code)]
pub fn require_samples(test: &str, read: usize, unreadable: usize) {
    println!("CORPUS-COUNT {test} read={read} unreadable={unreadable}");
    assert_eq!(
        unreadable, 0,
        "{test}: {unreadable} files of the private folder could not be read"
    );
    assert!(
        read > 0,
        "{test}: no sample was read, the private folder holds nothing where this test looks"
    );
}

std::thread_local! {
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `run` and catches a panic without printing its message: the text of a panic of a reader may hold a piece of a private file, and the log of the tests is kept. Panics
/// outside of it (the failures of the test itself, which only carry the variant, a code and a hash) are printed as before.
#[allow(dead_code)]
pub fn quietly<T>(run: impl FnOnce() -> T) -> std::thread::Result<T> {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !QUIET.with(std::cell::Cell::get) {
                previous(info);
            }
        }));
    });
    let was = QUIET.with(|quiet| quiet.replace(true));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
    QUIET.with(|quiet| quiet.set(was));
    result
}
