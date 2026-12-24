// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/gui/toolbox.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The window of all the tools: every command of the program with its usage, a line for its
//! arguments and what it answers, and the list of what does not exist yet, shown off. A command runs
//! the program itself, apart from the window. This file has not been seen on a screen.

use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use eframe::egui;
use eh3d_dock::controls::NOT_AVAILABLE;
use eh3d_dock::style;

use super::ribbon::{Words, NOT_YET};
use super::{dim, App};
use crate::cfg_edit::CfgEditor;
use crate::cfg_kinds::KINDS;
use crate::command_notices::{notices_of, CommandNotices, NET_LIMIT_FILE};
use crate::commandform::{fields_of, FieldKind, Form};
use crate::commandlist::{parse_listing, split_arguments, Entry};
use crate::panels;

const TITLE: Words = Words([
    "All tools",
    "Todas las herramientas",
    "Alle Werkzeuge",
    "Tous les outils",
    "Tutti gli strumenti",
    "すべてのツール",
    "全部工具",
    "Todas as ferramentas",
]);
const COMMANDS: Words = Words([
    "Commands",
    "Órdenes",
    "Befehle",
    "Commandes",
    "Comandi",
    "コマンド",
    "命令",
    "Comandos",
]);
const ARGUMENTS: Words = Words([
    "Arguments (as in the usage; quotes keep spaces)",
    "Argumentos (como en el uso; las comillas conservan los espacios)",
    "Argumente (wie im Aufruf; Anführungszeichen halten Leerzeichen)",
    "Arguments (comme dans l'usage ; les guillemets gardent les espaces)",
    "Argomenti (come nell'uso; le virgolette tengono gli spazi)",
    "引数（使い方のとおり。引用符で空白を保持）",
    "参数（按用法填写；引号保留空格）",
    "Argumentos (como na utilização; as aspas mantêm os espaços)",
]);
const NO_RUN: Words = Words([
    "The window does not start commands: run_commands_in_window is false in config/viewer.cfg",
    "La ventana no ejecuta órdenes: run_commands_in_window es false en config/viewer.cfg",
    "Das Fenster startet keine Befehle: run_commands_in_window ist in config/viewer.cfg false",
    "La fenêtre ne lance aucune commande : run_commands_in_window vaut false dans config/viewer.cfg",
    "La finestra non avvia comandi: run_commands_in_window è false in config/viewer.cfg",
    "ウィンドウはコマンドを起動しません：config/viewer.cfg の run_commands_in_window が false です",
    "窗口不启动命令：config/viewer.cfg 中 run_commands_in_window 为 false",
    "A janela não inicia comandos: run_commands_in_window é false em config/viewer.cfg",
]);
const FIELDS: Words = Words([
    "Fields of the command (* is required)",
    "Campos de la orden (* es obligatorio)",
    "Felder des Befehls (* ist erforderlich)",
    "Champs de la commande (* est obligatoire)",
    "Campi del comando (* è obbligatorio)",
    "コマンドの項目（* は必須）",
    "命令的字段（* 为必填）",
    "Campos do comando (* é obrigatório)",
]);
const MISSING: Words = Words([
    "Still empty",
    "Falta rellenar",
    "Noch leer",
    "Encore vide",
    "Ancora vuoto",
    "未入力",
    "尚未填写",
    "Ainda vazio",
]);
const RUN: Words = Words([
    "Run",
    "Ejecutar",
    "Ausführen",
    "Exécuter",
    "Esegui",
    "実行",
    "运行",
    "Executar",
]);
const RUNNING: Words = Words([
    "Running...",
    "Ejecutando...",
    "Läuft...",
    "En cours...",
    "In esecuzione...",
    "実行中...",
    "运行中...",
    "A executar...",
]);
const COPY: Words = Words([
    "Copy the answer",
    "Copiar la respuesta",
    "Antwort kopieren",
    "Copier la réponse",
    "Copia la risposta",
    "結果をコピー",
    "复制结果",
    "Copiar a resposta",
]);
const EXIT: Words = Words([
    "Exit code",
    "Código de salida",
    "Rückgabewert",
    "Code de sortie",
    "Codice di uscita",
    "終了コード",
    "退出码",
    "Código de saída",
]);
const QUOTE: Words = Words([
    "A quote is not closed",
    "Falta cerrar una comilla",
    "Ein Anführungszeichen fehlt",
    "Un guillemet n'est pas fermé",
    "Una virgoletta non è chiusa",
    "引用符が閉じていません",
    "引号未闭合",
    "Falta fechar uma aspa",
]);
const UNSAVED: Words = Words([
    "Changes not saved are not seen by the command",
    "La orden no ve los cambios sin guardar",
    "Ungespeichertes sieht der Befehl nicht",
    "La commande ne voit pas les changements non enregistrés",
    "Il comando non vede le modifiche non salvate",
    "未保存の変更は反映されません",
    "命令看不到未保存的更改",
    "O comando não vê as alterações não guardadas",
]);
const NO_PROGRAM: Words = Words([
    "The commands are listed when the window is run by the program phoenix",
    "Las órdenes se listan cuando la ventana la abre el programa phoenix",
    "Die Befehle erscheinen, wenn das Programm phoenix das Fenster öffnet",
    "Les commandes sont listées quand le programme phoenix ouvre la fenêtre",
    "I comandi sono elencati quando la finestra è aperta dal programma phoenix",
    "phoenix プログラムが開いたウィンドウでコマンドが表示されます",
    "由 phoenix 程序打开窗口时才列出命令",
    "Os comandos são listados quando a janela é aberta pelo programa phoenix",
]);

/// The most characters of an answer that are shown.
const MAX_ANSWER: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Commands,
    NotYet,
}

/// What the window of the tools holds.
pub(super) struct Toolbox {
    tab: Tab,
    commands: Vec<Entry>,
    chosen: Option<String>,
    usage: String,
    arguments: String,
    /// The fields of the command, read from its usage; no fields: the line of arguments is used.
    form: Form,
    /// Whether the window may start `phoenix` (`run_commands_in_window`).
    allowed: bool,
    running: Option<Receiver<String>>,
    answer: String,
    notices: CommandNotices,
    /// The button that opens the settings of a limit was pressed.
    ask_limit: bool,
}

/// The program that is running, when it is `phoenix` (a test or another host is never started).
fn program(allowed: bool) -> Option<Command> {
    if !allowed {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    if exe.file_stem()?.to_str()? != "phoenix" {
        return None;
    }
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // no console window of its own
        command.creation_flags(0x0800_0000);
    }
    Some(command)
}

/// The exit code and what was written, cut to what is shown.
fn answer_of(mut command: Command) -> (String, String) {
    match command.stdin(Stdio::null()).output() {
        Ok(output) => {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            if text.chars().count() > MAX_ANSWER {
                text = text.chars().take(MAX_ANSWER).collect();
                text.push_str("\n...");
            }
            let code = output
                .status
                .code()
                .map_or_else(|| "-".to_string(), |c| c.to_string());
            (code, text)
        }
        Err(e) => ("-".to_string(), e.to_string()),
    }
}

fn help(words: &[&str], lang: &str, allowed: bool) -> Option<String> {
    let mut command = program(allowed)?;
    command.arg("help").args(words).args(["--lang", lang]);
    Some(answer_of(command).1)
}

impl Toolbox {
    fn choose(&mut self, name: &str, lang: &str) {
        self.chosen = Some(name.to_string());
        self.usage = help(&[name], lang, self.allowed).unwrap_or_default();
        self.form = Form::new(fields_of(&self.usage, name));
        self.arguments.clear();
        self.answer.clear();
        self.notices = CommandNotices::default();
        self.running = None;
        self.tab = Tab::Commands;
    }
}

impl App {
    /// Opens the window of the tools at a command, or at the list of what does not exist yet.
    pub(super) fn open_toolbox(&mut self, command: Option<&str>, tab: Tab) {
        let lang = panels::view_lang(self.lang).code();
        let allowed = self.settings.run_commands_in_window;
        let listing = help(&[], lang, allowed).unwrap_or_default();
        let mut toolbox = Toolbox {
            tab,
            commands: parse_listing(&listing),
            chosen: None,
            usage: String::new(),
            arguments: String::new(),
            form: Form::default(),
            allowed,
            running: None,
            answer: String::new(),
            notices: CommandNotices::default(),
            ask_limit: false,
        };
        if let Some(name) = command {
            toolbox.choose(name, lang);
        }
        self.toolbox = Some(toolbox);
    }

    pub(super) fn toolbox_window(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.toolbox.take() else {
            return;
        };
        let words = panels::view_lang(self.lang);
        let unsaved = self.workspace.as_ref().is_some_and(|w| w.dirty());
        if let Some(receive) = &form.running {
            match receive.try_recv() {
                Ok(text) => {
                    form.notices = notices_of(&text);
                    form.answer = text;
                    form.running = None;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Err(TryRecvError::Disconnected) => form.running = None,
            }
        }
        let mut open = true;
        egui::Window::new(TITLE.get(words))
            .id(egui::Id::unique("all_tools"))
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size([920.0, 560.0])
            .show(ctx, |ui| {
                let not_yet = NOT_AVAILABLE.get(words);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut form.tab, Tab::Commands, COMMANDS.get(words));
                    ui.selectable_value(&mut form.tab, Tab::NotYet, not_yet);
                });
                ui.separator();
                match form.tab {
                    Tab::NotYet => {
                        ui.horizontal_wrapped(|ui| {
                            for (_, name) in NOT_YET {
                                ui.add_enabled(false, egui::Button::new(name.get(words)))
                                    .on_disabled_hover_text(not_yet);
                            }
                        });
                        ui.allocate_space(ui.available_size());
                    }
                    Tab::Commands => commands_tab(ui, &mut form, words, unsaved),
                }
            });
        if std::mem::take(&mut form.ask_limit) {
            // the window of the settings, on the file that holds the limit
            let mut editor = CfgEditor::new(&self.settings);
            if let Some(index) = KINDS.iter().position(|k| k.file == NET_LIMIT_FILE) {
                editor.select(index);
            }
            self.rules = Some(editor);
            open = false;
        }
        if open {
            self.toolbox = Some(form);
        }
    }
}

/// The pads with an approximated shape and the limit that stopped the nets, above the answer.
fn notices_box(ui: &mut egui::Ui, form: &mut Toolbox, words: eh3d_view::texts::Lang) {
    if form.notices.is_empty() {
        return;
    }
    let warn = ui.visuals().warn_fg_color;
    if form.notices.approximated > 0 {
        ui.colored_label(warn, form.notices.approximated_text(words));
        egui::ScrollArea::vertical()
            .id_salt("all_tools_pads")
            .max_height(60.0)
            .show(ui, |ui| {
                for pad in &form.notices.pads {
                    ui.label(egui::RichText::new(pad).monospace());
                }
            });
    }
    if form.notices.net_limit.is_some() {
        ui.colored_label(warn, form.notices.net_limit_text(words));
        if ui
            .button(CommandNotices::open_settings_text(words))
            .clicked()
        {
            form.ask_limit = true;
        }
    }
}

/// The mark of the field of the actions: what the usage writes before the options.
fn form_action(choices: &[String]) -> &'static str {
    if choices.iter().any(|c| c.contains(' ')) {
        "<action ...>"
    } else {
        "<action>"
    }
}

/// A box for each field of the command: a list for the action, a check box for a flag, a text box
/// for an option with a value and for an argument that stands alone.
fn fields_form(ui: &mut egui::Ui, form: &mut Form, words: eh3d_view::texts::Lang) {
    ui.label(dim(FIELDS.get(words)));
    egui::ScrollArea::vertical()
        .id_salt("all_tools_fields")
        .max_height(150.0)
        .show(ui, |ui| {
            egui::Grid::new("all_tools_form")
                .num_columns(2)
                .spacing([8.0, 3.0])
                .show(ui, |ui| {
                    for (field, value) in form.fields.iter().zip(form.values.iter_mut()) {
                        let star = if field.required { " *" } else { "" };
                        match &field.kind {
                            FieldKind::Action(choices) => {
                                ui.label(
                                    egui::RichText::new(format!("{}{star}", form_action(choices)))
                                        .monospace(),
                                );
                                egui::ComboBox::from_id_salt("all_tools_action")
                                    .selected_text(value.as_str())
                                    .width(380.0)
                                    .show_ui(ui, |ui| {
                                        if !field.required {
                                            ui.selectable_value(value, String::new(), "-");
                                        }
                                        for choice in choices {
                                            ui.selectable_value(value, choice.clone(), choice);
                                        }
                                    });
                            }
                            FieldKind::Flag => {
                                ui.label(
                                    egui::RichText::new(format!("{}{star}", field.name))
                                        .monospace(),
                                );
                                let mut on = value == "1";
                                if ui.checkbox(&mut on, "").changed() {
                                    *value = if on { "1" } else { "0" }.to_owned();
                                }
                            }
                            FieldKind::Value(what) => {
                                ui.label(
                                    egui::RichText::new(format!("{} {what}{star}", field.name))
                                        .monospace(),
                                );
                                ui.add(egui::TextEdit::singleline(value).desired_width(380.0));
                            }
                            FieldKind::Positional => {
                                ui.label(
                                    egui::RichText::new(format!("<{}>{star}", field.name))
                                        .monospace(),
                                );
                                ui.add(egui::TextEdit::singleline(value).desired_width(380.0));
                            }
                        }
                        ui.end_row();
                    }
                });
        });
}

fn commands_tab(
    ui: &mut egui::Ui,
    form: &mut Toolbox,
    words: eh3d_view::texts::Lang,
    unsaved: bool,
) {
    if !form.allowed {
        ui.label(dim(NO_RUN.get(words)));
    } else if form.commands.is_empty() {
        ui.label(dim(NO_PROGRAM.get(words)));
    }
    ui.horizontal_top(|ui| {
        let mut chosen = None;
        ui.vertical(|ui| {
            ui.set_width(210.0);
            egui::ScrollArea::vertical()
                .id_salt("all_tools_list")
                .max_height(500.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for entry in &form.commands {
                        let on = form.chosen.as_deref() == Some(entry.name.as_str());
                        if ui
                            .selectable_label(on, &entry.name)
                            .on_hover_text(&entry.summary)
                            .clicked()
                        {
                            chosen = Some(entry.name.clone());
                        }
                    }
                });
        });
        if let Some(name) = chosen {
            form.choose(&name, words.code());
        }
        ui.separator();
        ui.vertical(|ui| {
            ui.set_width(670.0);
            let Some(name) = form.chosen.clone() else {
                return;
            };
            style::section(ui, &name);
            if let Some(entry) = form.commands.iter().find(|e| e.name == name) {
                ui.add(egui::Label::new(&entry.summary).wrap());
            }
            egui::ScrollArea::both()
                .id_salt("all_tools_usage")
                .max_height(190.0)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&form.usage).monospace()).extend());
                });
            let by_field = !form.form.fields.is_empty();
            if by_field {
                fields_form(ui, &mut form.form, words);
            } else {
                ui.label(dim(ARGUMENTS.get(words)));
                ui.add(egui::TextEdit::singleline(&mut form.arguments).desired_width(660.0));
            }
            if unsaved {
                ui.colored_label(ui.visuals().warn_fg_color, UNSAVED.get(words));
            }
            let arguments = if by_field {
                form.form.ready().then(|| form.form.arguments())
            } else {
                split_arguments(&form.arguments)
            };
            ui.horizontal(|ui| {
                let ready = arguments.is_some() && form.running.is_none();
                if ui
                    .add_enabled(ready, egui::Button::new(RUN.get(words)))
                    .clicked()
                {
                    if let (Some(arguments), Some(mut command)) =
                        (&arguments, program(form.allowed))
                    {
                        command.arg(&name).args(arguments);
                        let (send, receive) = channel();
                        let exit = EXIT.get(words);
                        std::thread::spawn(move || {
                            let (code, text) = answer_of(command);
                            // the window may be gone: then nobody waits
                            drop(send.send(format!("{exit}: {code}\n{text}")));
                        });
                        form.answer.clear();
                        form.notices = CommandNotices::default();
                        form.running = Some(receive);
                    }
                }
                if arguments.is_none() && !by_field {
                    ui.label(dim(QUOTE.get(words)));
                }
                if by_field && !form.form.ready() {
                    ui.label(dim(format!(
                        "{}: {}",
                        MISSING.get(words),
                        form.form.missing().join(", ")
                    )));
                }
                if form.running.is_some() {
                    ui.spinner();
                    ui.label(RUNNING.get(words));
                }
                if !form.answer.is_empty() && ui.button(COPY.get(words)).clicked() {
                    ui.ctx().copy_text(form.answer.clone());
                }
            });
            notices_box(ui, form, words);
            egui::ScrollArea::both()
                .id_salt("all_tools_answer")
                .auto_shrink([false, false])
                .max_height(150.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(&form.answer).monospace()).extend(),
                    );
                });
        });
    });
}
