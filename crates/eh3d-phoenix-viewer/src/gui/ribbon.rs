// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/gui/ribbon.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The ribbon of the window: the files, the mode, the tools of what is open, the checks, the
//! manufacturing, all the commands, what does not exist yet (shown off) and the view. A button does
//! what the entry of the menus or of the panel does. This file has not been seen on a screen.

use crate::measure_field::Exact;
use eframe::egui::{self, Vec2};
use eh3d_dock::controls::{self, Big, Tint, NOT_AVAILABLE};
use eh3d_dock::icons::Icon;
use eh3d_dock::menu::StdAction;
use eh3d_dock::sectors::titles;
use eh3d_dock::style;
use eh3d_dock::tokens::{ThemeMode, BODY, ICON, SMALL, TOOL};
use eh3d_phoenix_route::Mode;
use eh3d_view::texts::Lang as ViewLang;

use super::glyphs::{self, Glyph};
use super::ribbon_views::{Group, RibbonView, TASKS};
use super::toolbox::Tab;
use super::App;
use crate::appearance::Theme;
use crate::board_gui;
use crate::cfg_edit::CfgEditor;
use crate::cfg_text::CfgMsg;
use crate::commandlist::{ANALYSIS_COMMANDS, EXPORT_COMMANDS, FAB_COMMANDS, IMPORT_COMMANDS};
use crate::editmsg::EditMsg;
use crate::launcher_session::Launch;
use crate::launcher_text::LauncherText;
use crate::msg::Msg;
use crate::panel_text::PanelText;
use crate::panels::{self, Cmd};
use crate::print_text::PrintMsg;
use crate::schematic_gui;
use crate::shot::ShotWindow;
use crate::suite_text::SuiteMsg;
use crate::view3d_text::View3dText;
use crate::viewer::Tool;
use crate::window_text::WinText;
use crate::workspace::Note;

/// A text of the ribbon or of the window of the tools in the eight languages, in the order of the
/// languages of the program: English, Spanish, German, French, Italian, Japanese, Chinese and
/// Portuguese of Portugal.
pub(crate) struct Words(pub [&'static str; 8]);

impl Words {
    /// The text in a language.
    pub(crate) fn get(&self, lang: ViewLang) -> &'static str {
        let [en, es, de, fr, it, ja, zh, pt] = self.0;
        match lang {
            ViewLang::En => en,
            ViewLang::Es => es,
            ViewLang::De => de,
            ViewLang::Fr => fr,
            ViewLang::It => it,
            ViewLang::Ja => ja,
            ViewLang::Zh => zh,
            ViewLang::Pt => pt,
        }
    }
}

// the words of the ribbon
pub(crate) const SELECTION: Words = Words([
    "Selection",
    "Selección",
    "Auswahl",
    "Sélection",
    "Selezione",
    "選択範囲",
    "所选对象",
    "Seleção",
]);
const FILE: Words = Words([
    "File",
    "Archivo",
    "Datei",
    "Fichier",
    "File",
    "ファイル",
    "文件",
    "Ficheiro",
]);
const MODE: Words = Words([
    "Mode",
    "Modo",
    "Modus",
    "Mode",
    "Modo",
    "モード",
    "模式",
    "Modo",
]);
const TOOLS: Words = Words([
    "Tools",
    "Herramientas",
    "Werkzeuge",
    "Outils",
    "Strumenti",
    "ツール",
    "工具",
    "Ferramentas",
]);
const INSPECT: Words = Words([
    "Inspect",
    "Revisar",
    "Prüfen",
    "Contrôler",
    "Controlla",
    "確認",
    "检查",
    "Verificar",
]);
const FAB: Words = Words([
    "Manufacture",
    "Fabricación",
    "Fertigung",
    "Fabrication",
    "Produzione",
    "製造",
    "制造",
    "Fabrico",
]);
const ALL_TOOLS: Words = Words([
    "All tools",
    "Todo",
    "Alles",
    "Tout",
    "Tutto",
    "全ツール",
    "全部工具",
    "Tudo",
]);
const VIEW: Words = Words([
    "View",
    "Vista",
    "Ansicht",
    "Affichage",
    "Vista",
    "表示",
    "视图",
    "Vista",
]);
const OPEN_W: Words = Words([
    "Open", "Abrir", "Öffnen", "Ouvrir", "Apri", "開く", "打开", "Abrir",
]);
const SAVE_W: Words = Words([
    "Save",
    "Guardar",
    "Speichern",
    "Enreg.",
    "Salva",
    "保存",
    "保存",
    "Guardar",
]);
const EXPORT_W: Words = Words([
    "Export", "Exportar", "Ausgeben", "Exporter", "Esporta", "出力", "导出", "Exportar",
]);
const IMPORT_W: Words = Words([
    "Import", "Importar", "Einlesen", "Importer", "Importa", "取込", "导入", "Importar",
]);
const LOOK_W: Words = Words([
    "View", "Ver", "Ansehen", "Voir", "Vedi", "閲覧", "查看", "Ver",
]);
const EDIT_W: Words = Words([
    "Edit", "Editar", "Ändern", "Modifier", "Modifica", "編集", "编辑", "Editar",
]);
const SELECT_W: Words = Words([
    "Select", "Elegir", "Wählen", "Choisir", "Scegli", "選択", "选择", "Escolher",
]);
const MEASURE_W: Words = Words([
    "Measure", "Medir", "Messen", "Mesurer", "Misura", "測定", "测量", "Medir",
]);
const MOVE_W: Words = Words([
    "Move",
    "Mover",
    "Schieben",
    "Déplacer",
    "Sposta",
    "移動",
    "移动",
    "Mover",
]);
const ROUTE_W: Words = Words([
    "Route", "Pista", "Route", "Piste", "Pista", "配線", "布线", "Pista",
]);
const VIA_W: Words = Words(["Via", "Vía", "Via", "Via", "Via", "ビア", "过孔", "Via"]);
const CHECK_W: Words = Words([
    "Check",
    "Revisar",
    "Prüfen",
    "Vérifier",
    "Verifica",
    "検査",
    "检查",
    "Verificar",
]);
const PANEL_W: Words = Words([
    "Panel",
    "Panel",
    "Nutzen",
    "Flan",
    "Pannello",
    "面付け",
    "拼板",
    "Painel",
]);
const CHECKS_W: Words = Words([
    "Checks",
    "Controles",
    "Prüfungen",
    "Contrôles",
    "Controlli",
    "点検",
    "检验",
    "Controlos",
]);
const CALC_W: Words = Words([
    "Calculate",
    "Calcular",
    "Rechnen",
    "Calculer",
    "Calcola",
    "計算",
    "计算",
    "Calcular",
]);
const COMMANDS_W: Words = Words([
    "Commands",
    "Órdenes",
    "Befehle",
    "Commandes",
    "Comandi",
    "コマンド",
    "命令",
    "Comandos",
]);
const SETTINGS_W: Words = Words([
    "Settings",
    "Ajustes",
    "Optionen",
    "Réglages",
    "Opzioni",
    "設定",
    "设置",
    "Definições",
]);
const VIEWER_TOOLS: Words = Words([
    "Width (mm)",
    "Ancho (mm)",
    "Breite (mm)",
    "Largeur (mm)",
    "Larghezza (mm)",
    "幅 (mm)",
    "线宽 (mm)",
    "Largura (mm)",
]);

/// What does not exist yet in the window, each with its drawing.
pub(super) const NOT_YET: [(Icon, Words); 5] = [
    (
        Icon::Part,
        Words([
            "Draw sheet symbols",
            "Dibujar símbolos de hoja",
            "Blattsymbole zeichnen",
            "Dessiner des symboles de feuille",
            "Disegnare simboli di foglio",
            "シート記号を描く",
            "绘制图纸符号",
            "Desenhar símbolos de folha",
        ]),
    ),
    (
        Icon::Offset,
        Words([
            "Drag a part with its tracks",
            "Arrastrar un componente con sus pistas",
            "Bauteil mit Leiterbahnen ziehen",
            "Déplacer un composant avec ses pistes",
            "Trascinare un componente con le piste",
            "配線ごと部品を移動",
            "带走线拖动元件",
            "Arrastar um componente com as pistas",
        ]),
    ),
    (
        Icon::Layers,
        Words([
            "Gerber layers over the board",
            "Capas Gerber sobre la placa",
            "Gerber-Lagen über der Platine",
            "Couches Gerber sur la carte",
            "Strati Gerber sopra la scheda",
            "基板に Gerber 層を重ねる",
            "在电路板上叠加 Gerber 层",
            "Camadas Gerber sobre a placa",
        ]),
    ),
    (
        Icon::Export,
        Words([
            "Write the panel files from the window",
            "Escribir los archivos del panel desde la ventana",
            "Nutzendateien aus dem Fenster schreiben",
            "Écrire les fichiers du flan depuis la fenêtre",
            "Scrivere i file del pannello dalla finestra",
            "画面から面付けファイルを書き出す",
            "在窗口中写出拼板文件",
            "Escrever os ficheiros do painel pela janela",
        ]),
    ),
    (
        Icon::Settings,
        Words([
            "Change the shortcuts",
            "Cambiar los atajos",
            "Tastenkürzel ändern",
            "Modifier les raccourcis",
            "Cambiare le scorciatoie",
            "ショートカットを変更",
            "更改快捷键",
            "Alterar os atalhos",
        ]),
    ),
];

/// The width of a group of big buttons with these words and `columns` of small tools.
pub(crate) fn width_of(ui: &egui::Ui, big: &[&str], columns: usize) -> f32 {
    let wide: f32 = big
        .iter()
        .map(|w| {
            let font = egui::FontId::proportional(SMALL);
            let words =
                ui.painter()
                    .layout_no_wrap((*w).to_string(), font, egui::Color32::PLACEHOLDER);
            (words.size().x + 8.0).max(controls::BIG_WIDTH) + 2.0
        })
        .sum();
    wide + columns as f32 * (TOOL + 2.0)
}

/// A small tool with its drawing and its words, the drawing and the words in the colour of its
/// family.
pub(crate) fn labelled(
    ui: &mut egui::Ui,
    icon: Icon,
    words: &str,
    tint: Tint,
    on: bool,
    enabled: bool,
) -> bool {
    let colour = tint.colour(ui.visuals());
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.fg_stroke.color = colour;
        style::tool_button_labelled(ui, icon, words, on, enabled)
    })
    .inner
}

/// The width of two rows of small tools with these words: the wider of the two.
pub(crate) fn rows_width(ui: &egui::Ui, top: &[&str], bottom: &[&str]) -> f32 {
    let row = |words: &[&str]| -> f32 {
        words
            .iter()
            .map(|w| {
                let font = egui::FontId::proportional(BODY);
                let galley =
                    ui.painter()
                        .layout_no_wrap((*w).to_string(), font, egui::Color32::PLACEHOLDER);
                // the drawing, the margins of the button and the space after it
                ICON + galley.size().x + 18.0 + 2.0
            })
            .sum()
    };
    row(top).max(row(bottom))
}

/// A big button, greyed when it cannot be pressed, with `tip` under the pointer.
pub(crate) fn big(ui: &mut egui::Ui, button: Big<'_>, tip: &str) -> bool {
    button.show(ui).on_hover_text(tip).clicked()
}

/// A list under a big button; `held` keeps it unfolded for a picture.
fn big_list(ui: &mut egui::Ui, button: Big<'_>, held: bool, add: impl FnOnce(&mut egui::Ui)) {
    let response = button.show(ui);
    let popup = egui::Popup::menu(&response);
    if held {
        popup.open(true).show(add);
    } else if response.enabled() {
        popup.show(add);
    }
}

/// The commands of a list; the one that is clicked is given back.
fn command_entries(ui: &mut egui::Ui, names: &[&'static str], chosen: &mut Option<&'static str>) {
    for name in names {
        if ui.button(*name).clicked() {
            *chosen = Some(name);
            ui.close();
        }
    }
}

impl App {
    /// Draws the ribbon and gives the command of the menus that was asked for.
    pub(super) fn ribbon(&mut self, ui: &mut egui::Ui) -> Option<Cmd> {
        let words = panels::view_lang(self.lang);
        let mut cmd = None;
        let mut command = None;
        // a group that works on a document is drawn only while one is open, and only in the views of its task
        let view = self.ribbon_view;
        let has_document = self.workspace.is_some();
        let drawn =
            move |group: Group| view.shows(group) && (has_document || !group.needs_document());
        controls::ribbon(ui, "tools", |ui| {
            self.view_group(ui, words);
            self.file_groups(ui, words, &mut cmd, &mut command);
            if drawn(Group::Mode) {
                self.mode_group(ui, words);
            }
            if drawn(Group::Tools) {
                if let Some(brd) = self.brd.as_mut() {
                    board_gui::ribbon(ui, brd, self.lang);
                } else if let Some(sch) = self.sch.as_mut() {
                    schematic_gui::ribbon(ui, sch, self.lang);
                } else {
                    self.viewer_group(ui, words);
                }
            }
            if drawn(Group::Inspect) {
                self.inspect_group(ui, words, &mut cmd);
            }
            if drawn(Group::Fab) {
                self.fab_group(ui, words, &mut command);
            }
            self.last_groups(ui, words, &mut cmd);
        });
        if let Some(name) = command {
            self.open_toolbox(Some(name), Tab::Commands);
        }
        cmd
    }

    /// The task whose groups the ribbon draws: all of them, drawing, checking or manufacturing.
    fn view_group(&mut self, ui: &mut egui::Ui, words: ViewLang) {
        let now = self.ribbon_view;
        let names: Vec<&str> = RibbonView::ALL
            .iter()
            .map(|v| v.words().get(words))
            .collect();
        let width = width_of(ui, &names, 0);
        let mut picked = None;
        controls::tall_group(ui, TASKS.get(words), width, |ui| {
            for view in RibbonView::ALL {
                let mut button = Big::new(view.icon(), view.words().get(words), Tint::Accent);
                button.on = now == view;
                if big(ui, button, view.tip().get(words)) {
                    picked = Some(view);
                }
            }
        });
        if let Some(view) = picked {
            self.ribbon_view = view;
        }
    }

    fn file_groups(
        &mut self,
        ui: &mut egui::Ui,
        words: ViewLang,
        cmd: &mut Option<Cmd>,
        command: &mut Option<&'static str>,
    ) {
        let lang = self.lang;
        let facts = self.menu_facts();
        let off = panels::disabled_entries(&facts);
        let can = |id: &str| !off.iter().any(|x| x == id);
        let (open, save) = (OPEN_W.get(words), SAVE_W.get(words));
        let (export, import) = (EXPORT_W.get(words), IMPORT_W.get(words));
        let held = self.hold_export_list;
        let suite = eh3d_project::suitetext::S::Menu.tr(words.code());
        let new = LauncherText::NewLibrary.tr(lang);
        let (undo, redo) = (EditMsg::Undo.tr(lang), EditMsg::Redo.tr(lang));
        let width = width_of(ui, &[open, save, export, import, suite], 0)
            + rows_width(ui, &[new], &[undo, redo]);
        let mut sheets = false;
        controls::tall_group(ui, FILE.get(words), width, |ui| {
            if big(ui, Big::new(Icon::Open, open, Tint::Amber), open) {
                *cmd = Some(Cmd::Std(StdAction::Open));
            }
            let mut keep = Big::new(Icon::Save, save, Tint::Blue);
            keep.enabled = can("file.save");
            if big(ui, keep, save) {
                *cmd = Some(Cmd::Std(StdAction::Save));
            }
            // the main action: getting the work out
            let mut out = Big::new(Icon::Export, export, Tint::Accent);
            out.primary = true;
            big_list(ui, out, held, |ui| {
                let pictures = egui::Button::new(PrintMsg::Export.tr(lang));
                if ui.add_enabled(facts.has_document, pictures).clicked() {
                    sheets = true;
                    ui.close();
                }
                ui.separator();
                command_entries(ui, &EXPORT_COMMANDS, command);
            });
            let bring = Big::new(Icon::Folder, import, Tint::Amber);
            big_list(ui, bring, false, |ui| {
                command_entries(ui, &IMPORT_COMMANDS, command);
            });
            big_list(
                ui,
                Big::new(Icon::Suite, suite, Tint::Violet),
                false,
                |ui| {
                    for (id, word, entry) in panels::SUITE_ENTRIES {
                        let button = egui::Button::new(word.tr(words.code()));
                        if ui.add_enabled(can(id), button).clicked() {
                            *cmd = Some(entry);
                            ui.close();
                        }
                    }
                    ui.separator();
                    let take = egui::Button::new(SuiteMsg::TakeOutline.tr(lang));
                    if ui.add_enabled(can("file.take_outline"), take).clicked() {
                        *cmd = Some(Cmd::TakeOutline);
                        ui.close();
                    }
                },
            );
            let mut below = None;
            controls::two_rows(
                ui,
                |ui| {
                    if style::tool_button_labelled(ui, Icon::New, new, false, true) {
                        *cmd = Some(Cmd::Std(StdAction::New));
                    }
                },
                |ui| {
                    if style::tool_button_labelled(ui, Icon::Undo, undo, false, can("edit.undo")) {
                        below = Some(Cmd::Std(StdAction::Undo));
                    }
                    if style::tool_button_labelled(ui, Icon::Redo, redo, false, can("edit.redo")) {
                        below = Some(Cmd::Std(StdAction::Redo));
                    }
                },
            );
            if below.is_some() {
                *cmd = below;
            }
        });
        if sheets {
            self.show_panel(panels::id::TASKS);
        }
    }

    /// Looking at the document or editing it.
    fn mode_group(&mut self, ui: &mut egui::Ui, words: ViewLang) {
        let editing = self.brd.is_some() || self.sch.is_some();
        let has = self.workspace.is_some();
        let (look, edit) = (LOOK_W.get(words), EDIT_W.get(words));
        let mut ask = None;
        let width = width_of(ui, &[look, edit], 0);
        controls::tall_group(ui, MODE.get(words), width, |ui| {
            let mut first = Big::new(Icon::Info, look, Tint::Blue);
            first.on = has && !editing;
            first.enabled = has;
            if big(ui, first, look) {
                ask = Some(false);
            }
            let mut second = Big::new(Icon::Sketch, edit, Tint::Green);
            second.on = editing;
            second.enabled = has;
            if big(ui, second, edit) {
                ask = Some(true);
            }
        });
        match ask {
            Some(true) if !editing => self.start_editor(),
            Some(false) if editing => self.leave_editor(),
            _ => {}
        }
    }

    /// Gives the document to the editor of its kind.
    pub(super) fn start_editor(&mut self) {
        let Some(workspace) = self.workspace.as_ref() else {
            return;
        };
        if workspace.is_board() {
            self.brd = board_gui::start(workspace);
        } else {
            self.sch = schematic_gui::start(workspace);
        }
        self.fit_pending = true;
        // the groups of an editor and the other groups do not fit in one row at 1920 pixels
        let now = self.ribbon_view;
        if now.while_editing() != now {
            self.ribbon_view_before_editor = Some(now);
            self.ribbon_view = now.while_editing();
        }
        self.show_panel(panels::id::BOARD_VIEW);
    }

    pub(super) fn leave_editor(&mut self) {
        if let Some(workspace) = self.workspace.as_mut() {
            if let Some(brd) = self.brd.as_mut() {
                board_gui::finish(brd, workspace);
            }
            if let Some(sch) = self.sch.as_mut() {
                schematic_gui::finish(sch, workspace);
            }
        }
        self.brd = None;
        self.sch = None;
        self.fit_pending = true;
        if let Some(before) = self.ribbon_view_before_editor.take() {
            // only when the person did not choose another view meanwhile
            if self.ribbon_view == before.while_editing() {
                self.ribbon_view = before;
            }
        }
    }

    /// The tools of the document while no editor has it.
    fn viewer_group(&mut self, ui: &mut egui::Ui, words: ViewLang) {
        let lang = self.lang;
        let has = self.workspace.is_some();
        let board = self.workspace.as_ref().is_none_or(|w| w.is_board());
        let now = self.workspace.as_ref().map(|w| w.viewer.tool);
        let mut picked = None;
        let big_tools: [(Tool, Icon, &str, &str, Tint); 5] = [
            (
                Tool::Select,
                Icon::Select,
                SELECT_W.get(words),
                Msg::ToolSelect.tr(lang),
                Tint::Plain,
            ),
            (
                Tool::Measure,
                Icon::Measure,
                MEASURE_W.get(words),
                Msg::ToolMeasure.tr(lang),
                Tint::Blue,
            ),
            (
                Tool::MoveComponent,
                Icon::Part,
                MOVE_W.get(words),
                EditMsg::ToolMove.tr(lang),
                Tint::Violet,
            ),
            (
                Tool::Route,
                Icon::Polyline,
                ROUTE_W.get(words),
                EditMsg::ToolRoute.tr(lang),
                Tint::Green,
            ),
            (
                Tool::AddVia,
                Icon::Concentric,
                VIA_W.get(words),
                EditMsg::ToolVia.tr(lang),
                Tint::Green,
            ),
        ];
        let shown = if board { 5 } else { 2 };
        let names: Vec<&str> = big_tools.iter().take(shown).map(|t| t.2).collect();
        let small_words = [
            EditMsg::ToolRotate,
            EditMsg::ToolMoveVertex,
            EditMsg::ToolDeleteTrack,
            EditMsg::ToolWidth,
        ]
        .map(|m| m.tr(lang));
        let [rotate, vertex, delete, wide] = small_words;
        let small_width = if board {
            rows_width(ui, &[rotate, vertex], &[delete, wide])
        } else {
            0.0
        };
        let width = width_of(ui, &names, 0) + small_width;
        controls::tall_group(ui, TOOLS.get(words), width, |ui| {
            for (tool, icon, name, tip, tint) in big_tools.into_iter().take(shown) {
                let on = now == Some(tool);
                let clicked = if tool == Tool::AddVia {
                    glyphs::big(ui, Glyph::Via, name, tint, on, has)
                        .on_hover_text(tip)
                        .clicked()
                } else {
                    let mut button = Big::new(icon, name, tint);
                    button.on = on;
                    button.enabled = has;
                    big(ui, button, tip)
                };
                if clicked {
                    picked = Some(tool);
                }
            }
            if !board {
                return;
            }
            let small = |ui: &mut egui::Ui,
                         picked: &mut Option<Tool>,
                         tool: Tool,
                         icon: Icon,
                         tip: EditMsg,
                         tint: Tint| {
                let on = now == Some(tool);
                if labelled(ui, icon, tip.tr(lang), tint, on, has) {
                    *picked = Some(tool);
                }
            };
            let mut below = None;
            controls::two_rows(
                ui,
                |ui| {
                    let p = &mut picked;
                    small(
                        ui,
                        p,
                        Tool::RotateComponent,
                        Icon::Reset,
                        EditMsg::ToolRotate,
                        Tint::Violet,
                    );
                    small(
                        ui,
                        p,
                        Tool::MoveVertex,
                        Icon::Point,
                        EditMsg::ToolMoveVertex,
                        Tint::Blue,
                    );
                },
                |ui| {
                    let p = &mut below;
                    small(
                        ui,
                        p,
                        Tool::DeleteTrack,
                        Icon::Delete,
                        EditMsg::ToolDeleteTrack,
                        Tint::Red,
                    );
                    small(
                        ui,
                        p,
                        Tool::SetWidth,
                        Icon::DimDiameter,
                        EditMsg::ToolWidth,
                        Tint::Blue,
                    );
                },
            );
            picked = picked.or(below);
        });
        let Some(workspace) = self.workspace.as_mut() else {
            return;
        };
        if let Some(tool) = picked {
            workspace.set_tool(tool);
        }
        if !workspace.is_board() {
            return;
        }
        controls::tall_group(ui, VIEWER_TOOLS.get(words), 190.0, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut workspace.active_width_mm)
                            .speed(0.01)
                            .range(0.02..=10.0)
                            .exact(3),
                    )
                    .on_hover_text(EditMsg::ActiveWidth.tr(lang));
                    ui.checkbox(&mut workspace.show_ratsnest, EditMsg::ShowRatsnest.tr(lang));
                });
                let name = |mode: Mode| match mode {
                    Mode::Around => EditMsg::ModeAround.tr(lang),
                    Mode::Stop => EditMsg::ModeStop.tr(lang),
                };
                egui::ComboBox::from_id_salt("ribbon_route_mode")
                    .width(170.0)
                    .selected_text(name(workspace.route_mode))
                    .show_ui(ui, |ui| {
                        for mode in [Mode::Around, Mode::Stop] {
                            ui.selectable_value(&mut workspace.route_mode, mode, name(mode));
                        }
                    });
            });
        });
    }

    fn inspect_group(&mut self, ui: &mut egui::Ui, words: ViewLang, cmd: &mut Option<Cmd>) {
        let lang = self.lang;
        let facts = self.menu_facts();
        let has = facts.has_document;
        let board = has && facts.is_board;
        let (check, three) = (CHECK_W.get(words), "3D");
        let mut run_check = false;
        let search = WinText::SearchTitle.tr(lang);
        let measures = WinText::MeasureTitle.tr(lang);
        let history = WinText::HistoryTitle.tr(lang);
        let report = titles::REPORT.get(words);
        let sheet = SuiteMsg::SheetEntry.tr(lang);
        let clear = Msg::ClearSelection.tr(lang);
        let width = width_of(ui, &[check, three], 0)
            + rows_width(ui, &[search, measures, history], &[report, sheet, clear]);
        controls::tall_group(ui, INSPECT.get(words), width, |ui| {
            let mut button = Big::new(Icon::Warning, check, Tint::Green);
            button.enabled = has && !facts.editing;
            let tip = if board {
                EditMsg::RuleFindings.tr(lang)
            } else {
                EditMsg::RunErc.tr(lang)
            };
            if big(ui, button, tip) {
                run_check = true;
            }
            let mut solid = Big::new(Icon::Cube, three, Tint::Violet);
            solid.enabled = board;
            if big(ui, solid, View3dText::Show3d.tr(lang)) {
                *cmd = Some(Cmd::View3d);
            }
            let mut below = None;
            controls::two_rows(
                ui,
                |ui| {
                    if glyphs::labelled(ui, Glyph::Magnifier, search, true) {
                        *cmd = Some(Cmd::Search);
                    }
                    if style::tool_button_labelled(ui, Icon::DimLength, measures, false, has) {
                        *cmd = Some(Cmd::Measures);
                    }
                    if style::tool_button_labelled(ui, Icon::Reset, history, false, has) {
                        *cmd = Some(Cmd::History);
                    }
                },
                |ui| {
                    if style::tool_button_labelled(ui, Icon::Report, report, false, has) {
                        self.show_panel(panels::id::REPORT);
                    }
                    if style::tool_button_labelled(ui, Icon::Info, sheet, false, facts.has_part) {
                        below = Some(Cmd::DataSheet);
                    }
                    if style::tool_button_labelled(ui, Icon::Delete, clear, false, has) {
                        below = Some(Cmd::ClearSelection);
                    }
                },
            );
            if below.is_some() {
                *cmd = below;
            }
        });
        if run_check {
            if board {
                self.show_panel(panels::id::DRC);
            } else {
                *cmd = Some(Cmd::RunErc);
            }
        }
    }

    fn fab_group(
        &mut self,
        ui: &mut egui::Ui,
        words: ViewLang,
        command: &mut Option<&'static str>,
    ) {
        let lang = self.lang;
        // the panel window reads the board from disk: it must be the board on the screen
        let board = self.workspace.as_ref().filter(|w| w.is_board());
        let layout_of = board
            .and_then(|w| w.file_of_the_screen())
            .map(|p| p.display().to_string());
        let can_lay_out = layout_of.is_some() || board.is_some_and(|w| w.dirty());
        let (panel, checks, calc) = (PANEL_W.get(words), CHECKS_W.get(words), CALC_W.get(words));
        let mut lay_out = false;
        let mut library = false;
        let new = LauncherText::NewLibrary.tr(lang);
        let width = width_of(ui, &[panel, checks, calc, new], 0);
        controls::tall_group(ui, FAB.get(words), width, |ui| {
            let mut button = Big::new(Icon::Grid, panel, Tint::Amber);
            button.enabled = can_lay_out;
            if big(ui, button, PanelText::Title.tr(lang)) {
                lay_out = true;
            }
            big_list(
                ui,
                Big::new(Icon::Layers, checks, Tint::Green),
                false,
                |ui| {
                    command_entries(ui, &FAB_COMMANDS, command);
                },
            );
            big_list(ui, Big::new(Icon::Spline, calc, Tint::Blue), false, |ui| {
                command_entries(ui, &ANALYSIS_COMMANDS, command);
            });
            if big(ui, Big::new(Icon::Folder, new, Tint::Violet), new) {
                library = true;
            }
        });
        if lay_out {
            if let Some(path) = layout_of {
                self.launch(Launch::OpenPanel(path));
            } else if let Some(w) = self.workspace.as_mut() {
                w.note = Some(Note::Info(EditMsg::NotePanelNeedsSave, String::new()));
            }
        }
        if library {
            self.launch(Launch::NewLibrary);
        }
    }

    /// All the commands and the settings, what is to come and the view.
    fn last_groups(&mut self, ui: &mut egui::Ui, words: ViewLang, cmd: &mut Option<Cmd>) {
        let lang = self.lang;
        let has = self.workspace.is_some();
        let (commands, settings) = (COMMANDS_W.get(words), SETTINGS_W.get(words));
        let mut tools = None;
        let mut files = false;
        let not_yet = NOT_AVAILABLE.get(words);
        let width = width_of(ui, &[commands, settings, not_yet], 0);
        controls::tall_group(ui, ALL_TOOLS.get(words), width, |ui| {
            if big(ui, Big::new(Icon::Suite, commands, Tint::Accent), commands) {
                tools = Some(Tab::Commands);
            }
            let button = Big::new(Icon::Settings, settings, Tint::Plain);
            if big(ui, button, CfgMsg::Title.tr(lang)) {
                files = true;
            }
            // what does not exist yet is listed apart, not among the tools
            if big(ui, Big::new(Icon::Info, not_yet, Tint::Plain), not_yet) {
                tools = Some(Tab::NotYet);
            }
        });
        let other = match self.settings.theme {
            Theme::Light => Theme::Dark,
            _ => Theme::Light,
        };
        let mode = if other == Theme::Light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        let theme = mode.label().get(words);
        let fit = Msg::Fit.tr(lang);
        let layers = WinText::PresetsTitle.tr(lang);
        let appearance = WinText::AppearanceTitle.tr(lang);
        let keys = WinText::ShortcutsTitle.tr(lang);
        let help = WinText::HelpTitle.tr(lang);
        let width = rows_width(ui, &[fit, layers, appearance], &[theme, keys, help]);
        let mut look = false;
        controls::tall_group(ui, VIEW.get(words), width, |ui| {
            let mut below = None;
            controls::two_rows(
                ui,
                |ui| {
                    if labelled(ui, Icon::Fit, fit, Tint::Blue, false, has) {
                        *cmd = Some(Cmd::Fit);
                    }
                    if labelled(ui, Icon::Layers, layers, Tint::Violet, false, has) {
                        *cmd = Some(Cmd::LayerPresets);
                    }
                    if style::tool_button_labelled(ui, Icon::Settings, appearance, false, true) {
                        *cmd = Some(Cmd::Std(StdAction::Preferences));
                    }
                },
                |ui| {
                    look = style::tool_button_labelled(ui, Icon::Theme, theme, false, true);
                    if style::tool_button_labelled(ui, Icon::Report, keys, false, true) {
                        below = Some(Cmd::Shortcuts);
                    }
                    if style::tool_button_labelled(ui, Icon::Help, help, false, true) {
                        below = Some(Cmd::Std(StdAction::OnlineHelp));
                    }
                },
            );
            if below.is_some() {
                *cmd = below;
            }
        });
        if let Some(tab) = tools {
            self.open_toolbox(None, tab);
        }
        if files && self.rules.take().is_none() {
            self.rules = Some(CfgEditor::new(&self.settings));
        }
        if look {
            let ctx = ui.ctx().clone();
            self.win
                .choose_theme(&ctx, &mut self.settings, other, self.workspace.as_mut());
        }
    }

    /// What the picture mode asks of the ribbon and of the windows it opens.
    pub(super) fn show_for_picture(&mut self, window: ShotWindow) -> bool {
        match window {
            ShotWindow::Editor => self.start_editor(),
            ShotWindow::Commands => self.open_toolbox(Some("export"), Tab::Commands),
            ShotWindow::NotYet => self.open_toolbox(None, Tab::NotYet),
            ShotWindow::Rules => {
                self.rules = Some(CfgEditor::new(&self.settings));
            }
            ShotWindow::ExportList => self.hold_export_list = true,
            _ => return false,
        }
        true
    }
}
