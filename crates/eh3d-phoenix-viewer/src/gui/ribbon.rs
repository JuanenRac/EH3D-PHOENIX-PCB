// SPDX-License-Identifier: GPL-3.0-or-later
//! The ribbon of the window: the files, the mode, the tools of what is open, the checks, the
//! manufacturing, all the commands, what does not exist yet (shown off) and the view. A button does
//! what the entry of the menus or of the panel does. This file has not been seen on a screen.

use eframe::egui::{self, Vec2};
use eh3d_dock::controls::{self, Big, Tint, NOT_AVAILABLE};
use eh3d_dock::icons::Icon;
use eh3d_dock::menu::StdAction;
use eh3d_dock::sectors::titles;
use eh3d_dock::style;
use eh3d_dock::texts::Text8;
use eh3d_dock::tokens::{ThemeMode, SMALL, TOOL};
use eh3d_phoenix_route::Mode;
use eh3d_view::texts::Lang as ViewLang;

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

// the words of the ribbon, in the order English, Spanish, Italian, German, French, Portuguese, Chinese, Japanese
const FILE: Text8 = Text8([
    "File",
    "Archivo",
    "File",
    "Datei",
    "Fichier",
    "Ficheiro",
    "文件",
    "ファイル",
]);
const MODE: Text8 = Text8([
    "Mode",
    "Modo",
    "Modo",
    "Modus",
    "Mode",
    "Modo",
    "模式",
    "モード",
]);
const TOOLS: Text8 = Text8([
    "Tools",
    "Herramientas",
    "Strumenti",
    "Werkzeuge",
    "Outils",
    "Ferramentas",
    "工具",
    "ツール",
]);
const INSPECT: Text8 = Text8([
    "Inspect",
    "Revisar",
    "Controlla",
    "Prüfen",
    "Contrôler",
    "Verificar",
    "检查",
    "確認",
]);
const FAB: Text8 = Text8([
    "Manufacture",
    "Fabricación",
    "Produzione",
    "Fertigung",
    "Fabrication",
    "Fabrico",
    "制造",
    "製造",
]);
const ALL_TOOLS: Text8 = Text8([
    "All tools",
    "Todo",
    "Tutto",
    "Alles",
    "Tout",
    "Tudo",
    "全部工具",
    "全ツール",
]);
const VIEW: Text8 = Text8([
    "View",
    "Vista",
    "Vista",
    "Ansicht",
    "Affichage",
    "Vista",
    "视图",
    "表示",
]);
const OPEN_W: Text8 = Text8([
    "Open", "Abrir", "Apri", "Öffnen", "Ouvrir", "Abrir", "打开", "開く",
]);
const SAVE_W: Text8 = Text8([
    "Save",
    "Guardar",
    "Salva",
    "Speichern",
    "Enreg.",
    "Guardar",
    "保存",
    "保存",
]);
const EXPORT_W: Text8 = Text8([
    "Export", "Exportar", "Esporta", "Ausgeben", "Exporter", "Exportar", "导出", "出力",
]);
const IMPORT_W: Text8 = Text8([
    "Import", "Importar", "Importa", "Einlesen", "Importer", "Importar", "导入", "取込",
]);
const LOOK_W: Text8 = Text8([
    "View", "Ver", "Vedi", "Ansehen", "Voir", "Ver", "查看", "閲覧",
]);
const EDIT_W: Text8 = Text8([
    "Edit", "Editar", "Modifica", "Ändern", "Modifier", "Editar", "编辑", "編集",
]);
const SELECT_W: Text8 = Text8([
    "Select", "Elegir", "Scegli", "Wählen", "Choisir", "Escolher", "选择", "選択",
]);
const MEASURE_W: Text8 = Text8([
    "Measure", "Medir", "Misura", "Messen", "Mesurer", "Medir", "测量", "測定",
]);
const MOVE_W: Text8 = Text8([
    "Move",
    "Mover",
    "Sposta",
    "Schieben",
    "Déplacer",
    "Mover",
    "移动",
    "移動",
]);
const ROUTE_W: Text8 = Text8([
    "Route", "Pista", "Pista", "Route", "Piste", "Pista", "布线", "配線",
]);
const VIA_W: Text8 = Text8(["Via", "Vía", "Via", "Via", "Via", "Via", "过孔", "ビア"]);
const CHECK_W: Text8 = Text8([
    "Check",
    "Revisar",
    "Verifica",
    "Prüfen",
    "Vérifier",
    "Verificar",
    "检查",
    "検査",
]);
const PANEL_W: Text8 = Text8([
    "Panel",
    "Panel",
    "Pannello",
    "Nutzen",
    "Flan",
    "Painel",
    "拼板",
    "面付け",
]);
const CHECKS_W: Text8 = Text8([
    "Checks",
    "Controles",
    "Controlli",
    "Prüfungen",
    "Contrôles",
    "Controlos",
    "检验",
    "点検",
]);
const CALC_W: Text8 = Text8([
    "Calculate",
    "Calcular",
    "Calcola",
    "Rechnen",
    "Calculer",
    "Calcular",
    "计算",
    "計算",
]);
const COMMANDS_W: Text8 = Text8([
    "Commands",
    "Órdenes",
    "Comandi",
    "Befehle",
    "Commandes",
    "Comandos",
    "命令",
    "コマンド",
]);
const SETTINGS_W: Text8 = Text8([
    "Settings",
    "Ajustes",
    "Opzioni",
    "Optionen",
    "Réglages",
    "Definições",
    "设置",
    "設定",
]);
const VIEWER_TOOLS: Text8 = Text8([
    "Width (mm)",
    "Ancho (mm)",
    "Larghezza (mm)",
    "Breite (mm)",
    "Largeur (mm)",
    "Largura (mm)",
    "线宽 (mm)",
    "幅 (mm)",
]);

/// What does not exist yet in the window, each with its drawing.
pub(super) const NOT_YET: [(Icon, Text8); 5] = [
    (
        Icon::Part,
        Text8([
            "Draw sheet symbols",
            "Dibujar símbolos de hoja",
            "Disegnare simboli di foglio",
            "Blattsymbole zeichnen",
            "Dessiner des symboles de feuille",
            "Desenhar símbolos de folha",
            "绘制图纸符号",
            "シート記号を描く",
        ]),
    ),
    (
        Icon::Offset,
        Text8([
            "Drag a part with its tracks",
            "Arrastrar un componente con sus pistas",
            "Trascinare un componente con le piste",
            "Bauteil mit Leiterbahnen ziehen",
            "Déplacer un composant avec ses pistes",
            "Arrastar um componente com as pistas",
            "带走线拖动元件",
            "配線ごと部品を移動",
        ]),
    ),
    (
        Icon::Layers,
        Text8([
            "Gerber layers over the board",
            "Capas Gerber sobre la placa",
            "Strati Gerber sopra la scheda",
            "Gerber-Lagen über der Platine",
            "Couches Gerber sur la carte",
            "Camadas Gerber sobre a placa",
            "在电路板上叠加 Gerber 层",
            "基板に Gerber 層を重ねる",
        ]),
    ),
    (
        Icon::Export,
        Text8([
            "Write the panel files from the window",
            "Escribir los ficheros del panel desde la ventana",
            "Scrivere i file del pannello dalla finestra",
            "Nutzendateien aus dem Fenster schreiben",
            "Écrire les fichiers du flan depuis la fenêtre",
            "Escrever os ficheiros do painel pela janela",
            "在窗口中写出拼板文件",
            "画面から面付けファイルを書き出す",
        ]),
    ),
    (
        Icon::Settings,
        Text8([
            "Change the shortcuts",
            "Cambiar los atajos",
            "Cambiare le scorciatoie",
            "Tastenkürzel ändern",
            "Modifier les raccourcis",
            "Alterar os atalhos",
            "更改快捷键",
            "ショートカットを変更",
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
        controls::ribbon(ui, "tools", |ui| {
            self.file_groups(ui, words, &mut cmd, &mut command);
            self.mode_group(ui, words);
            if let Some(brd) = self.brd.as_mut() {
                board_gui::ribbon(ui, brd, self.lang);
            } else if let Some(sch) = self.sch.as_mut() {
                schematic_gui::ribbon(ui, sch, self.lang);
            } else {
                self.viewer_group(ui, words);
            }
            self.inspect_group(ui, words, &mut cmd);
            self.fab_group(ui, words, &mut command);
            self.last_groups(ui, words, &mut cmd);
        });
        if let Some(name) = command {
            self.open_toolbox(Some(name), Tab::Commands);
        }
        cmd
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
        let width = width_of(ui, &[open, save, export, import], 2);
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
            let mut below = None;
            controls::two_rows(
                ui,
                |ui| {
                    let new = LauncherText::NewLibrary.tr(lang);
                    if style::tool_button(ui, Icon::New, new, false, true) {
                        *cmd = Some(Cmd::Std(StdAction::New));
                    }
                    let name = eh3d_project::suitetext::S::Menu.tr(words.code());
                    controls::tool_menu(ui, Icon::Suite, name, true, |ui| {
                        for (id, word, entry) in panels::SUITE_ENTRIES {
                            let button = egui::Button::new(word.tr(words.code()));
                            if ui.add_enabled(can(id), button).clicked() {
                                *cmd = Some(entry);
                                ui.close();
                            }
                        }
                    });
                },
                |ui| {
                    let undo = EditMsg::Undo.tr(lang);
                    if style::tool_button(ui, Icon::Undo, undo, false, can("edit.undo")) {
                        below = Some(Cmd::Std(StdAction::Undo));
                    }
                    let redo = EditMsg::Redo.tr(lang);
                    if style::tool_button(ui, Icon::Redo, redo, false, can("edit.redo")) {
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
        self.show_panel(panels::id::BOARD_VIEW);
    }

    fn leave_editor(&mut self) {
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
        let width = width_of(ui, &names, if board { 2 } else { 0 });
        controls::tall_group(ui, TOOLS.get(words), width, |ui| {
            for (tool, icon, name, tip, tint) in big_tools.into_iter().take(shown) {
                let mut button = Big::new(icon, name, tint);
                button.on = now == Some(tool);
                button.enabled = has;
                if big(ui, button, tip) {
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
                if controls::tinted_tool(ui, icon, tip.tr(lang), tint, on, has) {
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
                            .fixed_decimals(3),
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
        let width = width_of(ui, &[check, three], 3);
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
                    let search = WinText::SearchTitle.tr(lang);
                    if style::tool_button(ui, Icon::Point, search, false, true) {
                        *cmd = Some(Cmd::Search);
                    }
                    let measures = WinText::MeasureTitle.tr(lang);
                    if style::tool_button(ui, Icon::DimLength, measures, false, has) {
                        *cmd = Some(Cmd::Measures);
                    }
                    let history = WinText::HistoryTitle.tr(lang);
                    if style::tool_button(ui, Icon::Reset, history, false, has) {
                        *cmd = Some(Cmd::History);
                    }
                },
                |ui| {
                    let report = titles::REPORT.get(words);
                    if style::tool_button(ui, Icon::Report, report, false, has) {
                        self.show_panel(panels::id::REPORT);
                    }
                    let sheet = SuiteMsg::SheetEntry.tr(lang);
                    if style::tool_button(ui, Icon::Info, sheet, false, facts.has_part) {
                        below = Some(Cmd::DataSheet);
                    }
                    let clear = Msg::ClearSelection.tr(lang);
                    if style::tool_button(ui, Icon::Delete, clear, false, has) {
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
        let layout_of = self
            .workspace
            .as_ref()
            .filter(|w| w.is_board())
            .and_then(|w| w.input.as_ref())
            .map(|p| p.display().to_string());
        let (panel, checks, calc) = (PANEL_W.get(words), CHECKS_W.get(words), CALC_W.get(words));
        let mut lay_out = false;
        let mut library = false;
        let width = width_of(ui, &[panel, checks, calc], 1);
        controls::tall_group(ui, FAB.get(words), width, |ui| {
            let mut button = Big::new(Icon::Grid, panel, Tint::Amber);
            button.enabled = layout_of.is_some();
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
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(2.0);
                let new = LauncherText::NewLibrary.tr(lang);
                if controls::tinted_tool(ui, Icon::Folder, new, Tint::Violet, false, true) {
                    library = true;
                }
            });
        });
        if lay_out {
            if let Some(path) = layout_of {
                self.launch(Launch::OpenPanel(path));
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
        let width = width_of(ui, &[commands, settings], 0);
        controls::tall_group(ui, ALL_TOOLS.get(words), width, |ui| {
            if big(ui, Big::new(Icon::Suite, commands, Tint::Accent), commands) {
                tools = Some(Tab::Commands);
            }
            let button = Big::new(Icon::Settings, settings, Tint::Plain);
            if big(ui, button, CfgMsg::Title.tr(lang)) {
                files = true;
            }
        });
        let not_yet = NOT_AVAILABLE.get(words);
        controls::tall_group(ui, not_yet, width_of(ui, &[], 3), |ui| {
            let (top, bottom) = NOT_YET.split_at(3);
            controls::two_rows(
                ui,
                |ui| {
                    for (icon, name) in top {
                        controls::unavailable_tool(ui, *icon, name.get(words), not_yet);
                    }
                },
                |ui| {
                    for (icon, name) in bottom {
                        controls::unavailable_tool(ui, *icon, name.get(words), not_yet);
                    }
                    if style::tool_button(ui, Icon::Add, not_yet, false, true) {
                        tools = Some(Tab::NotYet);
                    }
                },
            );
        });
        let other = match self.settings.theme {
            Theme::Light => Theme::Dark,
            _ => Theme::Light,
        };
        let mut look = false;
        controls::tall_group(ui, VIEW.get(words), width_of(ui, &[], 3), |ui| {
            let mut below = None;
            controls::two_rows(
                ui,
                |ui| {
                    let fit = Msg::Fit.tr(lang);
                    if controls::tinted_tool(ui, Icon::Fit, fit, Tint::Blue, false, has) {
                        *cmd = Some(Cmd::Fit);
                    }
                    let layers = WinText::PresetsTitle.tr(lang);
                    if controls::tinted_tool(ui, Icon::Layers, layers, Tint::Violet, false, has) {
                        *cmd = Some(Cmd::LayerPresets);
                    }
                    let appearance = WinText::AppearanceTitle.tr(lang);
                    if style::tool_button(ui, Icon::Settings, appearance, false, true) {
                        *cmd = Some(Cmd::Std(StdAction::Preferences));
                    }
                },
                |ui| {
                    let mode = if other == Theme::Light {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    look =
                        style::tool_button(ui, Icon::Theme, mode.label().get(words), false, true);
                    let keys = WinText::ShortcutsTitle.tr(lang);
                    if style::tool_button(ui, Icon::Report, keys, false, true) {
                        below = Some(Cmd::Shortcuts);
                    }
                    let help = WinText::HelpTitle.tr(lang);
                    if style::tool_button(ui, Icon::Help, help, false, true) {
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
