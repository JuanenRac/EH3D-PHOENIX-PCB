// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/ai.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `ai`: the bounded assistance. It is off. The settings choose a provider (`off`,
//! `simulated` or `command`) and while the provider is `off` nothing is ever sent. `phoenix ai
//! preview` shows, without sending anything, exactly the data of one operation and a confirmation
//! code that belongs to that data and to that provider; `phoenix ai ask` sends them only when it
//! is given that code, so each operation is confirmed one by one and a change of the data or of
//! the provider invalidates the code. What comes back is a proposal to review: notes and changes
//! of rule values that are only written down, never applied, and never anything that creates or
//! starts a machine job. Every failure closes: no reply is used when anything is wrong with it.
//!
//! The data that can leave: the text of the task, and, when a board is given, counts of its
//! layers, nets, footprints, components, tracks, vias and zones. Never names, coordinates,
//! file names or file contents. The key is read from a file that the settings name, only to
//! start the provider, is handed to it as a variable of its environment and is never printed or
//! logged.
//!
//! Exit codes: 0 done, 1 not done (off, not confirmed, provider failed, reply refused, files),
//! 2 wrong use.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use eh3d_phoenix_rules::Lang;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::ai_bridge::{self, BridgeError};
use crate::ai_codes::{self as codes, title};

/// The settings file that is read when `--config` is not given and the file exists.
const DEFAULT_CONFIG: &str = "config/ai.cfg";
/// The format of what is sent.
const REQUEST_FORMAT: &str = "phoenix-ai-request/1";
/// The format of the reply that is accepted.
const REPLY_FORMAT: &str = "phoenix-ai-reply/1";
/// The format of the proposal that is written.
const PROPOSAL_FORMAT: &str = "phoenix-ai-proposal/1";
/// The longest text of a task, in characters.
const MAX_TASK_CHARS: usize = 2000;
/// The largest file of a key, in bytes.
const MAX_KEY_BYTES: u64 = 4096;
/// The rule values that a suggestion may name.
const RULES: [&str; 4] = [
    "min_track_width",
    "min_clearance",
    "min_via_diameter",
    "min_via_drill",
];
/// The largest value of a rule that a suggestion may give, in nanometres (100 mm).
const MAX_RULE_NM: i64 = 100_000_000;

pub(crate) const USAGE: &str = "phoenix ai status [--config FILE] [--lang CODE]
phoenix ai preview --task TEXT [--board FILE] [--config FILE] [--lang CODE]
phoenix ai ask --task TEXT [--board FILE] --confirm CODE [--out FILE] [--config FILE] [--lang CODE]

  ai status     the provider, the limits and whether a key and a log are set; nothing is sent
  ai preview    the exact data of one operation, the provider and the confirmation code of both;
                nothing is sent and nothing is written
  ai ask        sends that data to the provider, only when --confirm is the code that `preview`
                gave for the same task, board and provider, and only when the provider of the
                settings is not `off`; prints the proposal for review and, with --out, writes it as
                JSON to a file that must not exist. The proposal is never applied: it holds notes
                and values of rules, and nothing that creates or starts a machine job
  --task TEXT   what is asked (up to 2000 characters)
  --board FILE  adds counts of the layers, nets, footprints, components, tracks, vias and zones of
                this board (a .json of the model, an EAGLE .brd or a KiCad .kicad_pcb); names,
                coordinates and files are never sent
  --config      the settings (default: config/ai.cfg when it exists). The assistance is off unless
                they say `provider = simulated` (answers on this computer) or `provider = command`
                (the program named there receives the data); the key is in a file named by
                `key_file`, outside any repository. Codes PHOENIX-AI-<NNN>
  --lang CODE   the words in en, es, de, fr, it, ja, zh or pt
  Exit code 0 done, 1 not done, 2 wrong use. A prototype; nothing was tried against a real service.
";

/// Which provider answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProviderKind {
    Off,
    Simulated,
    Command,
}

impl ProviderKind {
    fn label(self) -> &'static str {
        match self {
            ProviderKind::Off => "off",
            ProviderKind::Simulated => "simulated",
            ProviderKind::Command => "command",
        }
    }
}

/// The settings of the command.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Settings {
    provider: ProviderKind,
    command: String,
    args: Vec<String>,
    key_file: String,
    log_file: String,
    max_payload_bytes: usize,
    max_reply_bytes: usize,
    timeout_ms: u64,
    max_suggestions: usize,
    max_text_chars: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            provider: ProviderKind::Off,
            command: String::new(),
            args: Vec::new(),
            key_file: String::new(),
            log_file: String::new(),
            max_payload_bytes: 16_384,
            max_reply_bytes: 65_536,
            timeout_ms: 20_000,
            max_suggestions: 50,
            max_text_chars: 500,
        }
    }
}

/// A failure: a code and what is wrong. The detail never holds the key or the data sent.
#[derive(Debug)]
struct Fault {
    code: &'static str,
    detail: String,
}

fn fault(code: &'static str, detail: impl Into<String>) -> Fault {
    Fault {
        code,
        detail: detail.into(),
    }
}

/// The key: it prints as stars wherever it is formatted.
struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

fn parse_settings(text: &str) -> Result<Settings, Fault> {
    let mut settings = Settings::default();
    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || {
            fault(
                codes::OPTION_INVALID,
                format!(
                    "line {}: {}",
                    number + 1,
                    line.split('=').next().unwrap_or("").trim()
                ),
            )
        };
        let (key, value) = line.split_once('=').ok_or_else(bad)?;
        let (key, value) = (key.trim(), value.trim());
        let count = |least: u64, most: u64| -> Result<u64, Fault> {
            value
                .parse::<u64>()
                .ok()
                .filter(|n| (least..=most).contains(n))
                .ok_or_else(bad)
        };
        match key {
            "provider" => {
                settings.provider = match value {
                    "off" => ProviderKind::Off,
                    "simulated" => ProviderKind::Simulated,
                    "command" => ProviderKind::Command,
                    _ => return Err(bad()),
                }
            }
            "command" => {
                if !value.is_empty() && !Path::new(value).is_absolute() {
                    return Err(bad());
                }
                settings.command = value.to_owned();
            }
            "arg" => {
                if value.chars().any(char::is_control) {
                    return Err(bad());
                }
                if settings.args.len() >= 32 {
                    return Err(bad());
                }
                settings.args.push(value.to_owned());
            }
            "key_file" => settings.key_file = value.to_owned(),
            "log_file" => settings.log_file = value.to_owned(),
            "max_payload_bytes" => {
                settings.max_payload_bytes =
                    usize::try_from(count(256, 1_048_576)?).map_err(|_| bad())?;
            }
            "max_reply_bytes" => {
                settings.max_reply_bytes =
                    usize::try_from(count(256, 4_194_304)?).map_err(|_| bad())?;
            }
            "timeout_ms" => settings.timeout_ms = count(100, 120_000)?,
            "max_suggestions" => {
                settings.max_suggestions = usize::try_from(count(1, 1000)?).map_err(|_| bad())?;
            }
            "max_text_chars" => {
                settings.max_text_chars = usize::try_from(count(20, 5000)?).map_err(|_| bad())?;
            }
            _ => return Err(bad()),
        }
    }
    if settings.provider == ProviderKind::Command && settings.command.is_empty() {
        return Err(fault(
            codes::OPTION_INVALID,
            "provider = command needs `command` with an absolute path",
        ));
    }
    Ok(settings)
}

fn load_settings(path: Option<&str>) -> Result<Settings, Fault> {
    let path = path.or_else(|| {
        Path::new(DEFAULT_CONFIG)
            .is_file()
            .then_some(DEFAULT_CONFIG)
    });
    match path {
        None => Ok(Settings::default()),
        Some(path) => {
            let text = crate::bounded::read_config_text(path)
                .map_err(|e| fault(codes::OPTION_INVALID, format!("{path}: {e}")))
                .map_err(crate::exit::not_done)?;
            parse_settings(&text)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Status,
    Preview,
    Ask,
}

struct Options {
    mode: Mode,
    config: Option<String>,
    board: Option<String>,
    task: Option<String>,
    confirm: Option<String>,
    out: Option<String>,
    lang: Lang,
}

fn parse_options(args: &[&str]) -> Result<Options, Fault> {
    let bad = |what: &str| fault(codes::OPTION_INVALID, what.to_owned());
    let mut iter = args.iter();
    let mode = match iter.next() {
        Some(&"status") => Mode::Status,
        Some(&"preview") => Mode::Preview,
        Some(&"ask") => Mode::Ask,
        _ => return Err(bad("the first word is `status`, `preview` or `ask`")),
    };
    let mut options = Options {
        mode,
        config: None,
        board: None,
        task: None,
        confirm: None,
        out: None,
        lang: Lang::En,
    };
    while let Some(arg) = iter.next() {
        let mut value = || -> Result<String, Fault> {
            iter.next().map(|v| (*v).to_owned()).ok_or_else(|| bad(arg))
        };
        match *arg {
            "--config" => options.config = Some(value()?),
            "--task" if mode != Mode::Status => options.task = Some(value()?),
            "--board" if mode != Mode::Status => options.board = Some(value()?),
            "--confirm" if mode == Mode::Ask => options.confirm = Some(value()?),
            "--out" if mode == Mode::Ask => options.out = Some(value()?),
            "--lang" => {
                let tag = value()?;
                options.lang = Lang::from_tag(&tag).ok_or_else(|| bad("unknown language code"))?;
            }
            other => return Err(bad(other)),
        }
    }
    if mode != Mode::Status {
        let task = options
            .task
            .as_deref()
            .ok_or_else(|| bad("--task TEXT is needed"))?;
        if task.trim().is_empty()
            || task.chars().count() > MAX_TASK_CHARS
            || task
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err(bad("--task is empty, too long or holds control characters"));
        }
    }
    Ok(options)
}

/// What a board gives to the data: counts, nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Summary {
    layers: usize,
    nets: usize,
    footprints: usize,
    components: usize,
    tracks: usize,
    vias: usize,
    zones: usize,
}

fn summary_of(path: &str) -> Result<Summary, Fault> {
    let unreadable =
        |message: String| crate::exit::not_done(fault(codes::INPUT_UNREADABLE, message));
    let mut new_id = crate::check::id_source().map_err(unreadable)?;
    let board = crate::design::load_board(path, &mut new_id).map_err(unreadable)?;
    Ok(Summary {
        layers: board.layers.len(),
        nets: board.nets.len(),
        footprints: board.footprints.len(),
        components: board.components.len(),
        tracks: board.tracks.len(),
        vias: board.vias.len(),
        zones: board.zones.len(),
    })
}

/// The data of one operation, as text. The same text is shown, hashed and sent.
fn payload_of(task: &str, summary: Option<&Summary>) -> String {
    let board = summary.map_or(serde_json::Value::Null, |s| {
        json!({
            "layers": s.layers,
            "nets": s.nets,
            "footprints": s.footprints,
            "components": s.components,
            "tracks": s.tracks,
            "vias": s.vias,
            "zones": s.zones,
        })
    });
    let value = json!({"format": REQUEST_FORMAT, "task": task, "board": board});
    serde_json::to_string(&value).unwrap_or_default()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The confirmation code of an operation: the start of the SHA-256 of the provider, the program,
/// each of its arguments and the data.
fn confirmation_code(settings: &Settings, payload: &str) -> String {
    // the list is written as JSON, so that no two lists of arguments read the same
    let args = serde_json::to_string(&settings.args).unwrap_or_default();
    let basis = format!(
        "{}\n{}\n{args}\n{payload}",
        settings.provider.label(),
        settings.command
    );
    sha256_hex(basis.as_bytes())[..12].to_owned()
}

/// A provider: gives back the bytes of a reply to the data.
trait Provider {
    fn ask(&self, payload: &str) -> Result<Vec<u8>, Fault>;
}

/// The provider that answers on this computer with a fixed note: nothing leaves it.
struct Simulated;

impl Provider for Simulated {
    fn ask(&self, payload: &str) -> Result<Vec<u8>, Fault> {
        let task_chars = serde_json::from_str::<serde_json::Value>(payload)
            .ok()
            .and_then(|v| v["task"].as_str().map(|t| t.chars().count()))
            .unwrap_or(0);
        let reply = json!({
            "format": REPLY_FORMAT,
            "suggestions": [{
                "kind": "note",
                "text": format!("Simulated provider: no model was asked; the task has {task_chars} characters."),
            }],
        });
        Ok(reply.to_string().into_bytes())
    }
}

/// The program of the settings.
struct Bridge<'a> {
    settings: &'a Settings,
}

impl Provider for Bridge<'_> {
    fn ask(&self, payload: &str) -> Result<Vec<u8>, Fault> {
        let key = if self.settings.key_file.is_empty() {
            None
        } else {
            Some(read_key(&self.settings.key_file)?)
        };
        ai_bridge::run(
            &self.settings.command,
            &self.settings.args,
            payload.as_bytes(),
            key.as_ref().map(|k| k.0.as_str()),
            self.settings.max_reply_bytes,
            Duration::from_millis(self.settings.timeout_ms),
        )
        .map_err(|e| match e {
            BridgeError::Timeout => fault(codes::PROVIDER_TIMEOUT, "the time limit was reached"),
            BridgeError::TooMuch => fault(
                codes::REPLY_REFUSED,
                "the reply is larger than max_reply_bytes",
            ),
            BridgeError::Start => fault(codes::PROVIDER_FAILED, "the program cannot be started"),
            BridgeError::Exit(code) => fault(
                codes::PROVIDER_FAILED,
                format!("the program ended with the exit code {code:?}"),
            ),
        })
    }
}

/// Reads the key from its file: a plain file of one line, not larger than its limit and not inside
/// a repository.
fn read_key(path: &str) -> Result<Secret, Fault> {
    let unusable = |what: &str| fault(codes::KEY_UNUSABLE, what.to_owned());
    let metadata = fs::symlink_metadata(path).map_err(|_| unusable("the file cannot be read"))?;
    if !metadata.is_file() || metadata.len() > MAX_KEY_BYTES {
        return Err(unusable("not a plain file, or larger than its limit"));
    }
    let real = fs::canonicalize(path).map_err(|_| unusable("the file cannot be read"))?;
    if real
        .ancestors()
        .skip(1)
        .any(|folder| folder.join(".git").exists())
    {
        return Err(unusable("the file is inside a repository"));
    }
    let mut text = String::new();
    fs::File::open(&real)
        .and_then(|file| file.take(MAX_KEY_BYTES).read_to_string(&mut text))
        .map_err(|_| unusable("the file cannot be read"))?;
    let key = text.trim();
    if key.is_empty() || key.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(unusable(
            "the key is empty or is not one line without spaces",
        ));
    }
    Ok(Secret(key.to_owned()))
}

/// What the person gets back: a proposal to review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Suggestion {
    kind: String,
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to_nm: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    format: String,
    suggestions: Vec<Suggestion>,
}

/// Reads a reply and checks it; anything that is not exactly what is allowed refuses the reply.
fn check_reply(bytes: &[u8], settings: &Settings) -> Result<Vec<Suggestion>, Fault> {
    let refused = |what: &str| fault(codes::REPLY_REFUSED, what.to_owned());
    if bytes.len() > settings.max_reply_bytes {
        return Err(refused("the reply is larger than max_reply_bytes"));
    }
    let reply: Reply = serde_json::from_slice(bytes)
        .map_err(|_| refused("the reply is not in the format of a reply"))?;
    if reply.format != REPLY_FORMAT {
        return Err(refused(
            "the format of the reply is not the one that is accepted",
        ));
    }
    if reply.suggestions.len() > settings.max_suggestions {
        return Err(refused(
            "the reply has more suggestions than max_suggestions",
        ));
    }
    for s in &reply.suggestions {
        if s.text.trim().is_empty()
            || s.text.chars().count() > settings.max_text_chars
            || s.text.chars().any(char::is_control)
        {
            return Err(refused(
                "a text is empty, too long or holds control characters",
            ));
        }
        match s.kind.as_str() {
            "note" => {
                if s.rule.is_some() || s.to_nm.is_some() {
                    return Err(refused("a note carries no rule"));
                }
            }
            "rule" => {
                let named = s.rule.as_deref().is_some_and(|r| RULES.contains(&r));
                let valued = s.to_nm.is_some_and(|n| (0..=MAX_RULE_NM).contains(&n));
                if !named || !valued {
                    return Err(refused(
                        "a rule suggestion names an unknown rule or a value out of range",
                    ));
                }
            }
            _ => return Err(refused("a suggestion is neither a note nor a rule")),
        }
    }
    Ok(reply.suggestions)
}

/// What an operation that was sent gave.
struct Sent {
    payload_bytes: usize,
    suggestions: Vec<Suggestion>,
    payload_sha256: String,
}

/// One line of the log of what was sent: the hash and the size of the data, never the data.
fn log_line(label: &str, payload: &str, outcome: &str, reply_bytes: usize) -> String {
    let line = json!({
        "provider": label,
        "payload_sha256": sha256_hex(payload.as_bytes()),
        "payload_bytes": payload.len(),
        "outcome": outcome,
        "reply_bytes": reply_bytes,
    });
    format!("{line}\n")
}

fn open_log(path: &str) -> Result<Option<fs::File>, Fault> {
    if path.is_empty() {
        return Ok(None);
    }
    let failed = |what: String| fault(codes::OUTPUT_FAILED, what);
    if eh3d_phoenix_model::output_path_problem(path).is_some() {
        return Err(failed("the path of the log is refused".to_owned()));
    }
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .map(Some)
        .map_err(|e| failed(format!("{path}: {e}")))
}

/// Sends one confirmed operation to `provider` and checks the reply. Nothing is sent when the data
/// is too large or `confirm` is not the code of this data; the log is opened before anything is
/// sent, so a log that cannot be written stops the operation.
fn ask_with(
    settings: &Settings,
    provider: &dyn Provider,
    payload: &str,
    confirm: Option<&str>,
) -> Result<Sent, Fault> {
    if payload.len() > settings.max_payload_bytes {
        return Err(fault(
            codes::PAYLOAD_TOO_LARGE,
            format!(
                "{} bytes, the limit is {}",
                payload.len(),
                settings.max_payload_bytes
            ),
        ));
    }
    let code = confirmation_code(settings, payload);
    if confirm != Some(code.as_str()) {
        return Err(fault(
            codes::NOT_CONFIRMED,
            "run `phoenix ai preview` with the same task and board, and give its code with --confirm",
        ));
    }
    let mut log = open_log(&settings.log_file)?;
    let label = settings.provider.label();
    let result = provider
        .ask(payload)
        .and_then(|bytes| check_reply(&bytes, settings).map(|s| (bytes.len(), s)));
    let (outcome, reply_bytes) = match &result {
        Ok((n, _)) => ("ok", *n),
        Err(f) => (f.code, 0),
    };
    if let Some(file) = log.as_mut() {
        let written = file.write_all(log_line(label, payload, outcome, reply_bytes).as_bytes());
        if written.is_err() && result.is_ok() {
            return Err(fault(codes::OUTPUT_FAILED, "the log cannot be written"));
        }
    }
    let (_, suggestions) = result?;
    Ok(Sent {
        payload_bytes: payload.len(),
        suggestions,
        payload_sha256: sha256_hex(payload.as_bytes()),
    })
}

fn column(lang: Lang) -> usize {
    Lang::ALL.iter().position(|l| *l == lang).unwrap_or(0)
}

const NOTHING_SENT: [&str; 8] = [
    "Nothing was sent.",
    "No se envió nada.",
    "Es wurde nichts gesendet.",
    "Rien n'a été envoyé.",
    "Non è stato inviato nulla.",
    "何も送信されていません。",
    "未发送任何内容。",
    "Nada foi enviado.",
];
const LEAVES: [&str; 8] = [
    "This is exactly what would leave this computer if you confirm:",
    "Esto es exactamente lo que saldría de este ordenador si lo confirma:",
    "Genau das würde diesen Computer verlassen, wenn Sie bestätigen:",
    "Voici exactement ce qui quitterait cet ordinateur si vous confirmez :",
    "Questo è esattamente ciò che lascerebbe questo computer se confermi:",
    "確認した場合、このコンピューターから送信される内容は次のとおりです：",
    "如果您确认，将从此计算机发出的内容正是：",
    "Isto é exatamente o que sairia deste computador se confirmar:",
];
const TO_SEND: [&str; 8] = [
    "To send it, repeat the command as `ask` with this confirmation code:",
    "Para enviarlo, repita la orden como `ask` con este código de confirmación:",
    "Zum Senden wiederholen Sie den Befehl als `ask` mit diesem Bestätigungscode:",
    "Pour l'envoyer, répétez la commande en `ask` avec ce code de confirmation :",
    "Per inviarlo, ripeti il comando come `ask` con questo codice di conferma:",
    "送信するには、次の確認コードを付けて `ask` でコマンドを繰り返してください：",
    "要发送，请以 `ask` 重复该命令并附上此确认码：",
    "Para o enviar, repita o comando como `ask` com este código de confirmação:",
];
const PROPOSAL: [&str; 8] = [
    "Proposal to review (nothing was changed in your design):",
    "Propuesta para revisar (no se cambió nada en su diseño):",
    "Vorschlag zur Prüfung (an Ihrem Entwurf wurde nichts geändert):",
    "Proposition à examiner (rien n'a été modifié dans votre conception) :",
    "Proposta da rivedere (nel tuo progetto non è stato cambiato nulla):",
    "確認用の提案（設計は何も変更されていません）：",
    "待审阅的建议（您的设计未作任何更改）：",
    "Proposta a rever (nada foi alterado no seu projeto):",
];
const STATUS_OFF: [&str; 8] = [
    "The assistance is off: nothing leaves this computer.",
    "La asistencia está apagada: nada sale de este ordenador.",
    "Die Assistenz ist aus: Nichts verlässt diesen Computer.",
    "L'assistance est désactivée : rien ne quitte cet ordinateur.",
    "L'assistenza è spenta: nulla lascia questo computer.",
    "アシスタンスはオフです。このコンピューターから何も送信されません。",
    "辅助功能已关闭：不会有任何内容离开此计算机。",
    "A assistência está desligada: nada sai deste computador.",
];
const STATUS_SIMULATED: [&str; 8] = [
    "The provider is the simulated one: it answers on this computer and nothing leaves it.",
    "El proveedor es el simulado: responde en este ordenador y nada sale de él.",
    "Der Anbieter ist der simulierte: Er antwortet auf diesem Computer und nichts verlässt ihn.",
    "Le fournisseur est le simulé : il répond sur cet ordinateur et rien n'en sort.",
    "Il fornitore è quello simulato: risponde su questo computer e nulla ne esce.",
    "プロバイダーは模擬のものです。このコンピューター上で応答し、何も外へ出ません。",
    "提供方为模拟方：它在本机上回答，不会有任何内容离开本机。",
    "O fornecedor é o simulado: responde neste computador e nada sai dele.",
];
const STATUS_COMMAND: [&str; 8] = [
    "The provider is the program of the settings: it receives the data only after you confirm each operation.",
    "El proveedor es el programa de los ajustes: recibe los datos solo después de que usted confirme cada operación.",
    "Der Anbieter ist das Programm aus den Einstellungen: Es erhält die Daten erst, nachdem Sie jeden Vorgang bestätigt haben.",
    "Le fournisseur est le programme des réglages : il ne reçoit les données qu'après votre confirmation de chaque opération.",
    "Il fornitore è il programma delle impostazioni: riceve i dati solo dopo che confermi ogni operazione.",
    "プロバイダーは設定に指定されたプログラムです。操作ごとに確認した後にだけデータを受け取ります。",
    "提供方是设置中指定的程序：只有在您逐次确认每项操作后才会收到数据。",
    "O fornecedor é o programa das definições: só recebe os dados depois de confirmar cada operação.",
];
const BYTES_SENT: [&str; 8] = [
    "bytes sent",
    "bytes enviados",
    "Bytes gesendet",
    "octets envoyés",
    "byte inviati",
    "バイト送信",
    "字节已发送",
    "bytes enviados",
];

fn status_text(settings: &Settings, lang: Lang) -> String {
    let c = column(lang);
    let says = match settings.provider {
        ProviderKind::Off => STATUS_OFF[c],
        ProviderKind::Simulated => STATUS_SIMULATED[c],
        ProviderKind::Command => STATUS_COMMAND[c],
    };
    format!(
        "{says}\nprovider = {}\nkey_file = {}\nlog_file = {}\nmax_payload_bytes = {}\nmax_reply_bytes = {}\ntimeout_ms = {}\nmax_suggestions = {}\nmax_text_chars = {}\n",
        settings.provider.label(),
        if settings.key_file.is_empty() { "not set" } else { "set" },
        if settings.log_file.is_empty() { "not set" } else { "set" },
        settings.max_payload_bytes,
        settings.max_reply_bytes,
        settings.timeout_ms,
        settings.max_suggestions,
        settings.max_text_chars,
    )
}

fn preview_text(settings: &Settings, payload: &str, lang: Lang) -> String {
    let c = column(lang);
    // the program and its arguments decide where the data goes: they are shown with it
    let mut program = String::new();
    if settings.provider == ProviderKind::Command {
        program.push_str(&format!("command = {}\n", settings.command));
        for arg in &settings.args {
            program.push_str(&format!("arg = {arg}\n"));
        }
    }
    format!(
        "{}\n{}\n\nprovider = {}\n{program}{payload}\n\n{}\n{}\n",
        NOTHING_SENT[c],
        LEAVES[c],
        settings.provider.label(),
        TO_SEND[c],
        confirmation_code(settings, payload),
    )
}

fn proposal_text(sent: &Sent, lang: Lang) -> String {
    let c = column(lang);
    let mut text = format!(
        "{}\n{} {}\n",
        PROPOSAL[c], sent.payload_bytes, BYTES_SENT[c]
    );
    for s in &sent.suggestions {
        match (&s.rule, s.to_nm) {
            (Some(rule), Some(nm)) => {
                text.push_str(&format!("- {rule} = {nm} nm: {}\n", s.text));
            }
            _ => text.push_str(&format!("- {}\n", s.text)),
        }
    }
    text
}

fn proposal_json(settings: &Settings, sent: &Sent) -> String {
    let value = json!({
        "format": PROPOSAL_FORMAT,
        "provider": settings.provider.label(),
        "applied": false,
        "payload_sha256": sent.payload_sha256,
        "suggestions": sent.suggestions,
    });
    let mut text = serde_json::to_string_pretty(&value).unwrap_or_default();
    text.push('\n');
    text
}

fn run(options: &Options) -> Result<String, Fault> {
    let settings = load_settings(options.config.as_deref())?;
    if options.mode == Mode::Status {
        return Ok(status_text(&settings, options.lang));
    }
    if options.mode == Mode::Ask && settings.provider == ProviderKind::Off {
        return Err(fault(
            codes::ASSISTANCE_OFF,
            "provider = off in the settings",
        ));
    }
    let task = options.task.as_deref().unwrap_or_default();
    let summary = options.board.as_deref().map(summary_of).transpose()?;
    let payload = payload_of(task, summary.as_ref());
    if options.mode == Mode::Preview {
        if payload.len() > settings.max_payload_bytes {
            return Err(fault(
                codes::PAYLOAD_TOO_LARGE,
                format!(
                    "{} bytes, the limit is {}",
                    payload.len(),
                    settings.max_payload_bytes
                ),
            ));
        }
        return Ok(preview_text(&settings, &payload, options.lang));
    }
    let provider: Box<dyn Provider + '_> = match settings.provider {
        ProviderKind::Off => {
            return Err(fault(
                codes::ASSISTANCE_OFF,
                "provider = off in the settings",
            ))
        }
        ProviderKind::Simulated => Box::new(Simulated),
        ProviderKind::Command => Box::new(Bridge {
            settings: &settings,
        }),
    };
    let sent = ask_with(
        &settings,
        provider.as_ref(),
        &payload,
        options.confirm.as_deref(),
    )?;
    if let Some(path) = options.out.as_deref() {
        if eh3d_phoenix_model::output_path_problem(path).is_some() {
            return Err(fault(
                codes::OUTPUT_FAILED,
                "the path of the proposal is refused",
            ));
        }
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .and_then(|mut file| file.write_all(proposal_json(&settings, &sent).as_bytes()))
            .map_err(|e| fault(codes::OUTPUT_FAILED, format!("{path}: {e}")))?;
    }
    Ok(proposal_text(&sent, options.lang))
}

/// The bridge of the tests: what a provider would do, from the standard input to the standard
/// output, in the modes the tests need. Not in the usage text: nobody types it.
fn selftest_bridge(mode: &str, out: &mut dyn Write) -> i32 {
    let mut input = String::new();
    let _ = std::io::stdin().take(1 << 20).read_to_string(&mut input);
    let key = std::env::var("PHOENIX_AI_KEY").ok();
    let note = |text: String| {
        json!({"format": REPLY_FORMAT, "suggestions": [{"kind": "note", "text": text}]}).to_string()
    };
    match mode {
        "reply" => {
            let text = format!(
                "received {} bytes; key {}; {} variables",
                input.len(),
                if key.is_some() { "yes" } else { "no" },
                std::env::vars().count()
            );
            let _ = writeln!(out, "{}", note(text));
            0
        }
        "rule" => {
            let reply = json!({"format": REPLY_FORMAT, "suggestions": [
                {"kind": "rule", "text": "wider gaps", "rule": "min_clearance", "to_nm": 150_000}
            ]});
            let _ = writeln!(out, "{reply}");
            0
        }
        "job" => {
            let reply = json!({"format": REPLY_FORMAT, "suggestions": [
                {"kind": "start-job", "text": "run the machine"}
            ]});
            let _ = writeln!(out, "{reply}");
            0
        }
        "invalid" => {
            let _ = writeln!(out, "this is not a reply");
            0
        }
        "leak" => {
            eprintln!("key = {}", key.unwrap_or_default());
            3
        }
        "slow" => {
            std::thread::sleep(Duration::from_secs(30));
            let _ = writeln!(out, "{}", note("late".to_owned()));
            0
        }
        "big" => {
            let block = "a".repeat(65_536);
            for _ in 0..48 {
                if out.write_all(block.as_bytes()).is_err() {
                    break;
                }
            }
            0
        }
        _ => 2,
    }
}

pub(crate) fn ai_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if args.first() == Some(&"selftest-bridge") {
        if args.len() > 2 {
            let _ = writeln!(err, "error: selftest-bridge takes one mode");
            return 2;
        }
        return selftest_bridge(args.get(1).copied().unwrap_or(""), out);
    }
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(f) => {
            let _ = err.write_all(USAGE.as_bytes());
            if !args.is_empty() {
                let _ = writeln!(
                    err,
                    "error: {}: {}: {}",
                    f.code,
                    title(f.code, Lang::En),
                    f.detail
                );
            }
            return 2;
        }
    };
    match run(&options) {
        Ok(text) => {
            let _ = out.write_all(text.as_bytes());
            0
        }
        Err(f) => {
            let _ = writeln!(
                err,
                "error: {}: {}: {}",
                f.code,
                title(f.code, options.lang),
                f.detail
            );
            if f.code == codes::NOT_CONFIRMED || f.code == codes::ASSISTANCE_OFF {
                let _ = writeln!(err, "{}", NOTHING_SENT[column(options.lang)]);
            }
            crate::exit::of_code(f.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A provider that gives a fixed reply and counts how often it was asked.
    struct Scripted {
        reply: Vec<u8>,
        calls: Cell<usize>,
    }

    impl Scripted {
        fn new(reply: &str) -> Scripted {
            Scripted {
                reply: reply.as_bytes().to_vec(),
                calls: Cell::new(0),
            }
        }
    }

    impl Provider for Scripted {
        fn ask(&self, _payload: &str) -> Result<Vec<u8>, Fault> {
            self.calls.set(self.calls.get() + 1);
            Ok(self.reply.clone())
        }
    }

    fn good_reply() -> String {
        json!({"format": REPLY_FORMAT, "suggestions": [
            {"kind": "note", "text": "check the gap"},
            {"kind": "rule", "text": "more room", "rule": "min_clearance", "to_nm": 200_000}
        ]})
        .to_string()
    }

    fn command_settings() -> Settings {
        Settings {
            provider: ProviderKind::Command,
            command: "/bin/bridge".to_owned(),
            ..Settings::default()
        }
    }

    #[test]
    fn the_settings_that_ship_are_the_defaults_and_the_assistance_is_off() {
        let shipped = parse_settings(include_str!("../../../config/ai.cfg")).unwrap();
        assert_eq!(shipped, Settings::default());
        assert_eq!(shipped.provider, ProviderKind::Off);
    }

    #[test]
    fn a_bad_line_a_key_in_the_settings_and_a_relative_program_are_refused() {
        for bad in [
            "provider = cloud",
            "provider = command",
            "command = bridge",
            "api_key = secret",
            "key = secret",
            "timeout_ms = 5",
            "max_suggestions = 0",
            "arg = a\u{7}b",
            "alone",
            "confirm_each = false",
        ] {
            let found = parse_settings(bad);
            assert!(found.is_err(), "{bad}");
        }
        let message = parse_settings("api_key = sk-secret-value")
            .unwrap_err()
            .detail;
        assert!(!message.contains("sk-secret-value"), "{message}");
        assert!(parse_settings("provider = simulated").is_ok());
    }

    #[test]
    fn the_data_holds_the_task_and_counts_and_nothing_else() {
        let summary = Summary {
            layers: 2,
            nets: 5,
            footprints: 3,
            components: 3,
            tracks: 9,
            vias: 1,
            zones: 0,
        };
        let payload = payload_of("check my gaps", Some(&summary));
        let value: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(value["format"], REQUEST_FORMAT);
        assert_eq!(value["task"], "check my gaps");
        let keys: Vec<&String> = value["board"].as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 7);
        assert_eq!(value["board"]["tracks"], 9);
        assert!(payload_of("x", None).contains("\"board\":null"));
        assert_eq!(payload_of("x", None), payload_of("x", None));
    }

    #[test]
    fn the_code_belongs_to_the_data_and_to_the_provider() {
        let off = Settings::default();
        let simulated = Settings {
            provider: ProviderKind::Simulated,
            ..Settings::default()
        };
        let a = confirmation_code(&simulated, &payload_of("one", None));
        assert_eq!(a.len(), 12);
        assert_eq!(a, confirmation_code(&simulated, &payload_of("one", None)));
        assert_ne!(a, confirmation_code(&simulated, &payload_of("two", None)));
        assert_ne!(a, confirmation_code(&off, &payload_of("one", None)));
        assert_ne!(
            a,
            confirmation_code(&command_settings(), &payload_of("one", None))
        );
    }

    #[test]
    fn the_code_changes_with_the_arguments_and_the_preview_shows_them() {
        let settings = command_settings();
        let mut other = command_settings();
        other.args.push("--url=elsewhere".to_owned());
        let payload = payload_of("one", None);
        assert_ne!(
            confirmation_code(&settings, &payload),
            confirmation_code(&other, &payload)
        );
        let text = preview_text(&other, &payload, Lang::En);
        assert!(text.contains("arg = --url=elsewhere\n"), "{text}");
    }

    #[test]
    fn nothing_is_asked_without_the_code_of_this_data() {
        let settings = command_settings();
        let provider = Scripted::new(&good_reply());
        let payload = payload_of("task", None);
        let code = confirmation_code(&settings, &payload);
        for confirm in [None, Some(""), Some("000000000000"), Some(&code[..11])] {
            let found = ask_with(&settings, &provider, &payload, confirm);
            assert_eq!(found.err().unwrap().code, codes::NOT_CONFIRMED);
        }
        // the code of other data does not do
        let other = confirmation_code(&settings, &payload_of("another", None));
        let found = ask_with(&settings, &provider, &payload, Some(&other));
        assert_eq!(found.err().unwrap().code, codes::NOT_CONFIRMED);
        assert_eq!(provider.calls.get(), 0);
        let sent = ask_with(&settings, &provider, &payload, Some(&code)).unwrap();
        assert_eq!(provider.calls.get(), 1);
        assert_eq!(sent.suggestions.len(), 2);
        assert_eq!(sent.payload_bytes, payload.len());
    }

    #[test]
    fn data_over_the_limit_is_not_sent() {
        let settings = Settings {
            max_payload_bytes: 256,
            ..command_settings()
        };
        let provider = Scripted::new(&good_reply());
        let payload = payload_of(&"a".repeat(400), None);
        let code = confirmation_code(&settings, &payload);
        let found = ask_with(&settings, &provider, &payload, Some(&code));
        assert_eq!(found.err().unwrap().code, codes::PAYLOAD_TOO_LARGE);
        assert_eq!(provider.calls.get(), 0);
    }

    #[test]
    fn a_reply_that_is_not_exactly_what_is_allowed_is_refused() {
        let settings = Settings::default();
        let note = |extra: &str| {
            format!(
                "{{\"format\":\"{REPLY_FORMAT}\",\"suggestions\":[{{\"kind\":\"note\",\"text\":\"ok\"{extra}}}]}}"
            )
        };
        assert!(check_reply(note("").as_bytes(), &settings).is_ok());
        let refused = [
            "not json".to_owned(),
            "{}".to_owned(),
            note(",\"job\":\"print\""),
            note(",\"rule\":\"min_clearance\""),
            "{\"format\":\"other/1\",\"suggestions\":[]}".to_owned(),
            note("").replace("\"ok\"", "\"\""),
            note("").replace("\"ok\"", "\"a\\u0007b\""),
            note("").replace("note", "start-job"),
            note("").replace("note", "rule"),
            note("")
                .replace("note", "rule")
                .replace("\"ok\"", "\"x\",\"rule\":\"max_speed\",\"to_nm\":1"),
            note("")
                .replace("note", "rule")
                .replace("\"ok\"", "\"x\",\"rule\":\"min_clearance\",\"to_nm\":-1"),
            note("").replace("note", "rule").replace(
                "\"ok\"",
                "\"x\",\"rule\":\"min_clearance\",\"to_nm\":999999999999",
            ),
        ];
        for text in &refused {
            let found = check_reply(text.as_bytes(), &settings);
            assert_eq!(
                found.err().map(|f| f.code),
                Some(codes::REPLY_REFUSED),
                "{text}"
            );
        }
        let few = Settings {
            max_suggestions: 1,
            ..Settings::default()
        };
        assert!(check_reply(good_reply().as_bytes(), &few).is_err());
        let short = Settings {
            max_text_chars: 20,
            ..Settings::default()
        };
        let long = note("").replace("\"ok\"", &format!("\"{}\"", "a".repeat(21)));
        assert!(check_reply(long.as_bytes(), &short).is_err());
        let small = Settings {
            max_reply_bytes: 256,
            ..Settings::default()
        };
        assert!(check_reply(&vec![b' '; 300], &small).is_err());
    }

    #[test]
    fn a_failed_provider_gives_nothing_and_is_logged_without_the_data() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log.jsonl");
        let settings = Settings {
            log_file: log.to_str().unwrap().to_owned(),
            ..command_settings()
        };
        let payload = payload_of("a secret task", None);
        let code = confirmation_code(&settings, &payload);
        let provider = Scripted::new("this is not a reply");
        let found = ask_with(&settings, &provider, &payload, Some(&code));
        assert_eq!(found.err().unwrap().code, codes::REPLY_REFUSED);
        let good = Scripted::new(&good_reply());
        assert!(ask_with(&settings, &good, &payload, Some(&code)).is_ok());
        let text = fs::read_to_string(&log).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains(codes::REPLY_REFUSED));
        assert!(text.contains(&sha256_hex(payload.as_bytes())));
        assert!(!text.contains("secret"));
    }

    #[test]
    fn a_log_that_cannot_be_opened_stops_the_operation_before_anything_is_sent() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            log_file: dir.path().to_str().unwrap().to_owned(),
            ..command_settings()
        };
        let payload = payload_of("task", None);
        let code = confirmation_code(&settings, &payload);
        let provider = Scripted::new(&good_reply());
        let found = ask_with(&settings, &provider, &payload, Some(&code));
        assert_eq!(found.err().unwrap().code, codes::OUTPUT_FAILED);
        assert_eq!(provider.calls.get(), 0);
    }

    #[test]
    fn the_key_is_read_from_a_plain_file_outside_a_repository_and_never_prints() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key.txt");
        fs::write(&file, "sk-test-123\n").unwrap();
        let key = read_key(file.to_str().unwrap()).unwrap();
        assert_eq!(key.0, "sk-test-123");
        assert_eq!(format!("{key:?}"), "Secret(***)");
        let big = "k".repeat(5000);
        for (name, content) in [
            ("empty.txt", ""),
            ("two.txt", "a b"),
            ("lines.txt", "a\nb"),
            ("big.txt", big.as_str()),
        ] {
            let path = dir.path().join(name);
            fs::write(&path, content).unwrap();
            let found = read_key(path.to_str().unwrap());
            assert_eq!(found.err().unwrap().code, codes::KEY_UNUSABLE, "{name}");
        }
        assert!(read_key(dir.path().to_str().unwrap()).is_err());
        assert!(read_key(dir.path().join("none").to_str().unwrap()).is_err());
        // inside a repository
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let inside = repo.join("key.txt");
        fs::write(&inside, "sk-test-123").unwrap();
        let found = read_key(inside.to_str().unwrap());
        assert_eq!(found.err().unwrap().code, codes::KEY_UNUSABLE);
    }

    #[test]
    fn the_simulated_provider_answers_with_a_reply_that_passes_the_check() {
        let payload = payload_of("hello", None);
        let bytes = Simulated.ask(&payload).unwrap();
        let found = check_reply(&bytes, &Settings::default()).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].text.contains("5 characters"));
    }

    #[test]
    fn the_options_need_a_task_and_refuse_what_does_not_belong() {
        assert!(parse_options(&["status"]).is_ok());
        assert!(parse_options(&["preview", "--task", "x"]).is_ok());
        assert!(parse_options(&["ask", "--task", "x", "--confirm", "abc"]).is_ok());
        for bad in [
            &["preview"][..],
            &["preview", "--task", ""],
            &["preview", "--task", "a\u{7}"],
            &["preview", "--task", "x", "--confirm", "abc"],
            &["status", "--task", "x"],
            &["ask", "--task"],
            &["ask", "--task", "x", "--lang", "xx"],
            &["send"],
            &[],
        ] {
            assert!(parse_options(bad).is_err(), "{bad:?}");
        }
        let long = "a".repeat(MAX_TASK_CHARS + 1);
        assert!(parse_options(&["preview", "--task", long.as_str()]).is_err());
    }

    #[test]
    fn the_texts_exist_in_the_eight_languages() {
        for table in [
            &NOTHING_SENT,
            &LEAVES,
            &TO_SEND,
            &PROPOSAL,
            &STATUS_OFF,
            &STATUS_SIMULATED,
            &STATUS_COMMAND,
            &BYTES_SENT,
        ] {
            for text in &table[1..] {
                assert!(!text.is_empty());
            }
            assert_ne!(table[0], table[1]);
            assert_ne!(table[0], table[5]);
        }
        let settings = Settings::default();
        let payload = payload_of("t", None);
        for lang in Lang::ALL {
            let text = preview_text(&settings, &payload, lang);
            assert!(text.contains(&confirmation_code(&settings, &payload)));
            assert!(text.contains(&payload));
        }
        assert!(status_text(&settings, Lang::Pt).contains("desligada"));
    }

    #[test]
    fn the_proposal_is_marked_as_not_applied() {
        let sent = Sent {
            payload_bytes: 10,
            payload_sha256: "00".to_owned(),
            suggestions: check_reply(good_reply().as_bytes(), &Settings::default()).unwrap(),
        };
        let json: serde_json::Value =
            serde_json::from_str(&proposal_json(&Settings::default(), &sent)).unwrap();
        assert_eq!(json["applied"], false);
        assert_eq!(json["format"], PROPOSAL_FORMAT);
        assert!(proposal_text(&sent, Lang::En).contains("min_clearance = 200000 nm"));
    }
}
