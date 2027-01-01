// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/board_gui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The board editor in the window (built with the `gui` feature). It draws the state of
//! [`EditState`] with egui and passes on the pointer and the keys; every decision is taken in
//! `eh3d-phoenix-boardedit`, in code that is tested. After each change the board is handed to the
//! workspace (`Workspace::replace_board`) so that the findings, the ratsnest and the saving work
//! on what was edited. This file has not been seen on a screen and has not been used with a mouse.

use crate::measure_field::Exact;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use eh3d_dock::controls::{self, Big, Tint};
use eh3d_dock::icons::Icon;
use eh3d_phoenix_board::connectivity::pad_position;
use eh3d_phoenix_board::{Board, DimensionKind, Id, PadRef, PadShape, StackFunction};
use eh3d_phoenix_boardedit::selection::all_items;
use eh3d_phoenix_boardedit::{
    item_bounds, AlignMode, BoardEdit, BoardEditSettings, BoardMeasure, EditOp, EditState, Item,
    MeasurePoint, Picked, RectMode, RouteMode, Selection, Tool,
};
use eh3d_phoenix_model::Point;
use eh3d_phoenix_route::copper_layers;
use eh3d_phoenix_rules::{Lang, Severity};

use crate::board_actions_text::ActionMsg;
use crate::board_analysis::AnalysisTool;
use crate::board_analysis_text::AnalysisMsg;
use crate::board_autoroute::AutorouteTool;
use crate::board_pair::PairTool;
use crate::board_select::{self, Group, GroupCommand, GroupKeys};
use crate::board_select_text::SelectMsg;
use crate::board_shove::ShoveTool;
use crate::board_text::BoardMsg;
use crate::board_zone::ZoneTool;
use crate::edit_assist::{self, AssistMsg, DragCheck, DragVerdict, MeasureTool, RoutePreview};
use crate::editmsg::EditMsg;
use crate::gui::glyphs::{self, Glyph};
use crate::gui::ribbon::{big, labelled, rows_width, width_of, SELECTION};
use crate::gui::{ui_accent, ui_danger, ui_dim, ui_text};
use crate::measure_set::Unit;
use crate::settings_file::{read_settings, MAX_SETTINGS_BYTES};
use crate::workspace::Workspace;
use eh3d_phoenix_boardedit::actions::EditAction;

// the colours of the theme Forge, as in the window of the viewer
const TOP_COPPER: Color32 = Color32::from_rgb(0xd8, 0x4a, 0x4a);
const BOTTOM_COPPER: Color32 = Color32::from_rgb(0x4a, 0x7a, 0xd8);
const INNER_COPPER: Color32 = Color32::from_rgb(0x9b, 0xe3, 0x4a);
const PAD: Color32 = Color32::from_rgb(0xe0, 0xc0, 0x60);
const ZONE: Color32 = Color32::from_rgb(0x60, 0x50, 0x40);
const RAT: Color32 = Color32::from_rgb(0xb8, 0xb0, 0xa4);
const GRID: Color32 = Color32::from_rgb(0x40, 0x38, 0x30);
const WOULD_MOVE: Color32 = Color32::from_rgb(0x5f, 0xd0, 0xb0);
/// How near the pointer must be to a notable point for the measure to take it, in pixels.
const MEASURE_SNAP_PIXELS: f64 = 10.0;

/// The smallest and the largest zoom, in pixels per millimetre.
const SCALE_MIN: f64 = 0.2;
const SCALE_MAX: f64 = 400.0;

/// The board editor of the window: the editor with its tools, and how it is looked at.
pub struct BoardEditUi {
    state: EditState,
    center: (f64, f64),
    scale: f64,
    fitted: bool,
    synced: u64,
    rat_revision: u64,
    rat: Vec<(Point, Point)>,
    length_key: Option<(u64, Id)>,
    length_mm: Option<f64>,
    target_mm: f64,
    pair: PairTool,
    analysis: AnalysisTool,
    shove: ShoveTool,
    zone: ZoneTool,
    autoroute: AutorouteTool,
    /// The zones and silkscreen items that are selected besides what `state.selection` holds.
    group: Group,
    /// The rectangle of a drag with a modifier: its corners and whether it also takes what it
    /// touches.
    rect: Option<(Point, Point, bool)>,
    /// The drag of the whole selection with the mouse: where the pointer went down and where it
    /// is now, in nanometres.
    group_drag: Option<((i64, i64), (i64, i64))>,
    /// The preview of the route that follows the pointer, and what a click of the route does.
    route: RoutePreview,
    /// The rule check of the drag in progress.
    drag_check: DragCheck,
    /// The measure with the snap.
    measure: MeasureTool,
}

/// The first component of the selection of the editor, for its data sheet.
pub fn picked_part(st: &BoardEditUi) -> Option<crate::part_datasheet::PartRef> {
    st.state.selection.iter().find_map(|picked| match picked {
        eh3d_phoenix_boardedit::Picked::Component(id) => {
            crate::part_datasheet::of_component(st.state.board(), *id)
        }
        _ => None,
    })
}

/// Whether the editor has a step to undo and one to redo.
pub fn history_state(st: &BoardEditUi) -> (bool, bool) {
    (st.state.edit.can_undo(), st.state.edit.can_redo())
}

/// Takes the last step of the editor back and hands the board to the workspace.
pub fn undo(st: &mut BoardEditUi, workspace: &mut Workspace) {
    st.state.undo();
    st.group.prune(st.state.board());
    finish(st, workspace);
}

/// Does the last step that was taken back again and hands the board to the workspace.
pub fn redo(st: &mut BoardEditUi, workspace: &mut Workspace) {
    st.state.redo();
    st.group.prune(st.state.board());
    finish(st, workspace);
}

/// Where a point of the drawing is on the screen, and back.
#[derive(Clone, Copy)]
struct View {
    origin: Pos2,
    cx: f64,
    cy: f64,
    scale: f64,
}

impl View {
    fn xy(&self, x_mm: f64, y_mm: f64) -> Pos2 {
        Pos2::new(
            self.origin.x + ((x_mm - self.cx) * self.scale) as f32,
            self.origin.y - ((y_mm - self.cy) * self.scale) as f32,
        )
    }

    fn at(&self, p: Point) -> Pos2 {
        self.xy(mm(p.x_nm.get()), mm(p.y_nm.get()))
    }

    fn world_at(&self, p: Pos2) -> (f64, f64) {
        (
            self.cx + f64::from(p.x - self.origin.x) / self.scale,
            self.cy - f64::from(p.y - self.origin.y) / self.scale,
        )
    }
}

fn mm(nm: i64) -> f64 {
    nm as f64 / 1_000_000.0
}

/// True when `at` is on the drawing that `ui` painted in `rect`: inside it and with no window,
/// menu or floating panel on top.
pub(crate) fn on_drawing(ui: &egui::Ui, rect: Rect, at: Pos2) -> bool {
    rect.contains(at)
        && ui
            .ctx()
            .layer_id_at(at)
            .is_none_or(|top| top == ui.layer_id())
}

fn point_at(x_mm: f64, y_mm: f64) -> Option<Point> {
    if !x_mm.is_finite() || !y_mm.is_finite() {
        return None;
    }
    Point::from_nm(
        (x_mm * 1_000_000.0).round() as i64,
        (y_mm * 1_000_000.0).round() as i64,
    )
    .ok()
}

fn heading(text: &str) -> egui::RichText {
    egui::RichText::new(text).strong().color(ui_accent())
}

fn dim(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).color(ui_dim())
}

/// The settings of the editor: `config/boardedit.cfg` when it is there and good, else the built-in
/// ones.
fn load_settings() -> BoardEditSettings {
    read_settings("config/boardedit.cfg", MAX_SETTINGS_BYTES, |text| {
        BoardEditSettings::parse(text).map_err(|e| e.to_string())
    })
}

/// Starts editing the board that is open; `None` when the open document is a schematic.
pub fn start(workspace: &Workspace) -> Option<BoardEditUi> {
    let session = workspace.board_session()?;
    let mut edit =
        BoardEdit::new(session.board.clone(), session.ctx.clone(), load_settings()).ok()?;
    edit.set_pair_config(crate::board_pair_gui::load_config());
    Some(BoardEditUi {
        state: EditState::new(edit),
        center: (30.0, 20.0),
        scale: 3.0,
        fitted: false,
        synced: 0,
        rat_revision: u64::MAX,
        rat: Vec::new(),
        length_key: None,
        length_mm: None,
        target_mm: 0.0,
        pair: PairTool::default(),
        analysis: AnalysisTool::default(),
        shove: ShoveTool::default(),
        zone: ZoneTool::default(),
        autoroute: AutorouteTool::with_config(crate::board_autoroute::load_config()),
        group: Group::new(),
        rect: None,
        group_drag: None,
        route: RoutePreview::default(),
        drag_check: DragCheck::default(),
        measure: MeasureTool::default(),
    })
}

/// Hands the board as it is now to the workspace, when it changed since the last time.
pub fn finish(st: &mut BoardEditUi, workspace: &mut Workspace) {
    let revision = st.state.edit.revision();
    if revision != st.synced {
        st.synced = revision;
        workspace.replace_board(st.state.board().clone());
    }
}

/// The box that holds the outline of the board, or a default box: `(min x, min y, max x, max y)`
/// in millimetres.
fn bounds(board: &Board) -> (f64, f64, f64, f64) {
    let mut found: Option<(f64, f64, f64, f64)> = None;
    for p in &board.outline {
        let (x, y) = (mm(p.x_nm.get()), mm(p.y_nm.get()));
        found = Some(match found {
            None => (x, y, x, y),
            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
        });
    }
    found.unwrap_or((0.0, 0.0, 60.0, 40.0))
}

impl BoardEditUi {
    fn view(&self, rect: Rect) -> View {
        View {
            origin: rect.center(),
            cx: self.center.0,
            cy: self.center.1,
            scale: self.scale,
        }
    }

    fn fit(&mut self, rect: Rect) {
        let (x0, y0, x1, y1) = bounds(self.state.board());
        let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        self.center = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let sx = f64::from(rect.width()) / (w * 1.1);
        let sy = f64::from(rect.height()) / (h * 1.1);
        self.scale = sx.min(sy).clamp(SCALE_MIN, SCALE_MAX);
    }

    fn zoom_at(&mut self, rect: Rect, cursor: Pos2, scroll: f32, pinch: f32) {
        let (wx, wy) = self.view(rect).world_at(cursor);
        let factor = (f64::from(scroll) * 0.0015).exp() * f64::from(pinch);
        self.scale = (self.scale * factor).clamp(SCALE_MIN, SCALE_MAX);
        self.center.0 = wx - f64::from(cursor.x - rect.center().x) / self.scale;
        self.center.1 = wy + f64::from(cursor.y - rect.center().y) / self.scale;
    }

    /// The ratsnest and the length of the lit net, made again only when the board changed.
    fn refresh(&mut self) {
        let revision = self.state.edit.revision();
        if self.rat_revision != revision {
            self.rat_revision = revision;
            self.rat = self
                .state
                .ratsnest()
                .iter()
                .map(|line| (line.from_at, line.to_at))
                .collect();
        }
        let key = self.state.highlight_net.map(|net| (revision, net));
        if key != self.length_key {
            self.length_key = key;
            self.length_mm = key
                .and_then(|(_, net)| self.state.edit.net_length_nm(net))
                .map(mm);
        }
    }
}

/// The keys the editor answers to, read once per frame.
#[derive(Default)]
struct Keys {
    a: bool,
    v: bool,
    p: bool,
    t: bool,
    i: bool,
    d: bool,
    l: bool,
    r: bool,
    x: bool,
    k: bool,
    z: bool,
    y: bool,
    delete: bool,
    escape: bool,
    space: bool,
    enter: bool,
    command: bool,
    shift: bool,
    alt: bool,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    c: bool,
    m: bool,
    n: bool,
    h: bool,
    s: bool,
    u: bool,
}

fn read_keys(ctx: &egui::Context) -> Keys {
    if ctx.egui_wants_keyboard_input() {
        return Keys::default();
    }
    ctx.input(|i| Keys {
        a: i.key_pressed(egui::Key::A),
        v: i.key_pressed(egui::Key::V),
        p: i.key_pressed(egui::Key::P),
        t: i.key_pressed(egui::Key::T),
        i: i.key_pressed(egui::Key::I),
        d: i.key_pressed(egui::Key::D),
        l: i.key_pressed(egui::Key::L),
        r: i.key_pressed(egui::Key::R),
        x: i.key_pressed(egui::Key::X),
        k: i.key_pressed(egui::Key::K),
        z: i.key_pressed(egui::Key::Z),
        y: i.key_pressed(egui::Key::Y),
        delete: i.key_pressed(egui::Key::Delete),
        escape: i.key_pressed(egui::Key::Escape),
        space: i.key_pressed(egui::Key::Space),
        enter: i.key_pressed(egui::Key::Enter),
        command: i.modifiers.command,
        shift: i.modifiers.shift,
        alt: i.modifiers.alt,
        left: i.key_pressed(egui::Key::ArrowLeft),
        right: i.key_pressed(egui::Key::ArrowRight),
        up: i.key_pressed(egui::Key::ArrowUp),
        down: i.key_pressed(egui::Key::ArrowDown),
        c: i.key_pressed(egui::Key::C),
        m: i.key_pressed(egui::Key::M),
        n: i.key_pressed(egui::Key::N),
        h: i.key_pressed(egui::Key::H),
        s: i.key_pressed(egui::Key::S),
        u: i.key_pressed(egui::Key::U),
    })
}

/// The keys of the selection of several objects, from the keys of the frame.
fn group_keys(keys: &Keys) -> GroupKeys {
    GroupKeys {
        left: keys.left,
        right: keys.right,
        up: keys.up,
        down: keys.down,
        a: keys.a,
        c: keys.c,
        m: keys.m,
        n: keys.n,
        i: keys.i,
        h: keys.h,
        v: keys.v,
        escape: keys.escape,
        shift: keys.shift,
        command: keys.command,
        alt: keys.alt,
    }
}

/// Runs an operation on the selection as one step of the history: the objects of the picked set
/// and of the group are handed to the editor, which plans the whole operation or refuses it.
fn run_group_op(st: &mut BoardEditUi, op: &EditOp) {
    let selection = st.group.selection(&st.state.selection);
    st.state.edit.set_selection(selection);
    st.state.run(op);
    st.group.prune(st.state.board());
}

/// Deletes the selection: the usual way when only components, tracks and vias are selected, else
/// the operation on the group.
fn delete_group(st: &mut BoardEditUi) {
    if st.group.extra().is_empty() {
        st.state.delete_selection();
    } else {
        run_group_op(st, &EditOp::DeleteSelection);
    }
}

/// Selects every object of the net under the pointer, else of the net that is lit, and lights it.
fn select_net_at(st: &mut BoardEditUi, pointer: Option<Point>) {
    let net = pointer
        .and_then(|at| st.state.net_at(at))
        .or(st.state.highlight_net);
    if let Some(net) = net {
        let items = Selection::net_items(st.state.board(), net);
        st.group.add_items(&mut st.state.selection, &items);
        st.state.set_highlight(Some(net));
    }
}

/// A point in nanometres.
/// The groups of the ribbon while the board is edited: the tools, what is done with the selection
/// and the options of the drawing.
pub(crate) fn ribbon(ui: &mut egui::Ui, st: &mut BoardEditUi, lang: Lang) {
    let words = crate::panels::view_lang(lang);
    let now = st.state.tool;
    let mut tool = now;
    let big_tools = [
        (
            Tool::Select,
            Icon::Select,
            BoardMsg::ToolSelect,
            Tint::Plain,
        ),
        (Tool::Place, Icon::Part, BoardMsg::ToolPlace, Tint::Violet),
        (
            Tool::Route,
            Icon::Polyline,
            BoardMsg::ToolRoute,
            Tint::Green,
        ),
        (Tool::Via, Icon::Concentric, BoardMsg::ToolVia, Tint::Green),
        (Tool::Delete, Icon::Delete, BoardMsg::ToolDelete, Tint::Red),
    ];
    let names: Vec<&str> = big_tools.iter().map(|t| t.2.tr(lang)).collect();
    let tune = BoardMsg::ToolTune.tr(lang);
    let test = BoardMsg::ToolTestPad.tr(lang);
    let dimension = BoardMsg::ToolDimension.tr(lang);
    let swap = ActionMsg::Swap.tr(lang);
    let tie = ActionMsg::NetTie.tr(lang);
    let arc = BoardMsg::ToolArc.tr(lang);
    let width =
        width_of(ui, &names, 0) + rows_width(ui, &[tune, test, arc], &[dimension, swap, tie]);
    controls::tall_group(ui, BoardMsg::EditingTitle.tr(lang), width, |ui| {
        for (value, icon, msg, tint) in big_tools {
            let words = msg.tr(lang);
            let clicked = if value == Tool::Via {
                glyphs::big(ui, Glyph::Via, words, tint, now == value, true)
                    .on_hover_text(words)
                    .clicked()
            } else {
                let mut button = Big::new(icon, words, tint);
                button.on = now == value;
                big(ui, button, words)
            };
            if clicked {
                tool = value;
            }
        }
        let small = |ui: &mut egui::Ui, tool: &mut Tool, value: Tool, icon: Icon, words: &str| {
            if labelled(ui, icon, words, Tint::Blue, now == value, true) {
                *tool = value;
            }
        };
        let mut below = now;
        controls::two_rows(
            ui,
            |ui| {
                small(ui, &mut tool, Tool::Tune, Icon::Spline, tune);
                small(ui, &mut tool, Tool::TestPad, Icon::Point, test);
                small(ui, &mut tool, Tool::Arc, Icon::Arc, arc);
            },
            |ui| {
                small(
                    ui,
                    &mut below,
                    Tool::Dimension,
                    Icon::DimDistance,
                    dimension,
                );
                small(ui, &mut below, Tool::SwapPads, Icon::Symmetric, swap);
                small(ui, &mut below, Tool::NetTie, Icon::Coincident, tie);
            },
        );
        if below != now {
            tool = below;
        }
    });
    if tool != now {
        st.state.set_tool(tool);
    }
    let available = st.state.available_actions();
    let of_selection = [
        BoardMsg::Rotate,
        BoardMsg::Mirror,
        BoardMsg::LockToggle,
        BoardMsg::TestPointToggle,
        BoardMsg::Delete,
    ]
    .map(|m| m.tr(lang));
    let of_actions: Vec<&str> = EditAction::ALL
        .iter()
        .filter(|a| !matches!(a, EditAction::SwapPads))
        .map(|a| ActionMsg::of(*a).tr(lang))
        .collect();
    let measure = AssistMsg::Measure.tr(lang);
    // the check box of the measure is its words and a square beside them
    let top = rows_width(ui, &of_selection, &[]) + rows_width(ui, &[measure], &[]);
    let selection_width = top.max(rows_width(ui, &of_actions, &[]));
    controls::tall_group(ui, SELECTION.get(words), selection_width, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::splat(2.0);
            ui.horizontal(|ui| {
                let tinted = |ui: &mut egui::Ui, icon: Icon, tip: &str, tint: Tint| {
                    labelled(ui, icon, tip, tint, false, true)
                };
                if tinted(ui, Icon::Reset, BoardMsg::Rotate.tr(lang), Tint::Violet) {
                    st.state.rotate_selection(1);
                }
                if tinted(ui, Icon::Mirror, BoardMsg::Mirror.tr(lang), Tint::Violet) {
                    st.state.mirror_selection();
                }
                if tinted(ui, Icon::Fixed, BoardMsg::LockToggle.tr(lang), Tint::Amber) {
                    st.state.toggle_lock_selection();
                }
                let test = BoardMsg::TestPointToggle.tr(lang);
                if tinted(ui, Icon::Midpoint, test, Tint::Green) {
                    st.state.toggle_test_points_selection();
                }
                if tinted(ui, Icon::Delete, BoardMsg::Delete.tr(lang), Tint::Red) {
                    delete_group(st);
                }
                ui.checkbox(&mut st.measure.on, measure);
                if !st.measure.on {
                    st.measure.measure.clear();
                }
            });
            ui.horizontal(|ui| {
                for action in EditAction::ALL {
                    let icon = match action {
                        EditAction::TidyTracks => Icon::Offset,
                        EditAction::JoinTracks => Icon::Segment,
                        EditAction::SnapToGrid => Icon::Grid,
                        EditAction::WidenTracks => Icon::DimY,
                        EditAction::NarrowTracks => Icon::DimX,
                        // the swap is a tool of the group before
                        EditAction::SwapPads => continue,
                    };
                    let tip = ActionMsg::of(action).tr(lang);
                    let enabled = available.contains(&action);
                    if labelled(ui, icon, tip, Tint::Blue, false, enabled) {
                        st.state.run_action(action);
                    }
                }
            });
        });
    });
    let layers: Vec<(Id, String)> = copper_layers(st.state.board())
        .into_iter()
        .map(|id| {
            let name = st
                .state
                .board()
                .layers
                .get(&id)
                .map(|l| l.name.clone())
                .unwrap_or_default();
            (id, name)
        })
        .collect();
    let mut layer = st.state.active_layer;
    controls::tall_group(ui, BoardMsg::LayerLabel.tr(lang), 330.0, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::splat(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let name = layers
                    .iter()
                    .find(|(id, _)| Some(*id) == layer)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt("board-layer")
                    .width(110.0)
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (id, name) in &layers {
                            ui.selectable_value(&mut layer, Some(*id), name.as_str());
                        }
                    });
                ui.label(BoardMsg::GridLabel.tr(lang));
                let mut grid_mm = mm(st.state.edit.settings.grid_nm);
                if ui
                    .add(
                        egui::DragValue::new(&mut grid_mm)
                            .speed(0.01)
                            .range(0.01..=25.4)
                            .exact(3),
                    )
                    .changed()
                {
                    st.state.edit.settings.grid_nm = (grid_mm * 1_000_000.0).round() as i64;
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.checkbox(
                    &mut st.state.edit.settings.snap,
                    BoardMsg::SnapToGrid.tr(lang),
                );
                let live = ui.checkbox(
                    &mut st.state.edit.settings.live_drc,
                    BoardMsg::LiveDrc.tr(lang),
                );
                if live.changed()
                    && st.state.edit.settings.live_drc
                    && !st.state.edit.rules_checked()
                {
                    st.state.edit.check_now();
                }
            });
        });
    });
    if layer != st.state.active_layer {
        if let Some(id) = layer {
            st.state.set_active_layer(id);
        }
    }
}

/// The actions of the Edit menu that can be chosen now, as the bits of their places in
/// `EditAction::ALL`.
pub fn actions_mask(st: &BoardEditUi) -> u16 {
    let available = st.state.available_actions();
    EditAction::ALL
        .iter()
        .enumerate()
        .filter(|(_, a)| available.contains(a))
        .fold(0, |mask, (i, _)| mask | (1 << i))
}

/// Does an action of the Edit menu.
pub fn run_action(st: &mut BoardEditUi, action: EditAction) {
    st.state.run_action(action);
}

fn point_nm(p: Point) -> (i64, i64) {
    (p.x_nm.get(), p.y_nm.get())
}

/// A click on a zone border or a silkscreen item: with shift or ctrl it toggles the object, else
/// it becomes the whole selection (unless it is selected already, so that it can be dragged with
/// the rest), and a press on a selected object begins the drag of the selection.
fn press_extra(st: &mut BoardEditUi, item: Item, toggle: bool, at: Point) {
    if toggle {
        st.group.toggle_items(&mut st.state.selection, &[item]);
        return;
    }
    if !st.group.items(&st.state.selection).contains(&item) {
        st.group.clear(&mut st.state.selection);
        st.group.add_items(&mut st.state.selection, &[item]);
    }
    st.group_drag = Some((point_nm(at), point_nm(at)));
}

/// Does what a command of the group asks for.
fn run_group_command(st: &mut BoardEditUi, command: GroupCommand, pointer: Option<Point>) {
    match command {
        GroupCommand::Clear => {
            st.group.clear(&mut st.state.selection);
            st.rect = None;
            st.group_drag = None;
        }
        GroupCommand::SelectAll => {
            let items = all_items(st.state.board());
            st.group.add_items(&mut st.state.selection, &items);
        }
        GroupCommand::Invert => {
            st.group
                .invert(&mut st.state.selection, st.state.edit.board());
        }
        GroupCommand::SelectNet => select_net_at(st, pointer),
        GroupCommand::Move { .. } | GroupCommand::Align(_) => {
            if let Some(op) = board_select::op_of(command, st.state.edit.settings.grid_nm) {
                run_group_op(st, &op);
            }
        }
    }
}

fn apply_keys(st: &mut BoardEditUi, keys: &Keys, pointer: Option<Point>) {
    let has_selection = !st.group.is_empty(&st.state.selection);
    if let Some(command) = board_select::command_of(&group_keys(keys), has_selection) {
        let usable = st.state.tool == Tool::Select || matches!(command, GroupCommand::Clear);
        if usable {
            run_group_command(st, command, pointer);
            if command != GroupCommand::Clear {
                return;
            }
        }
    }
    if keys.command {
        if keys.z {
            if keys.shift {
                st.state.redo();
            } else {
                st.state.undo();
            }
        } else if keys.y {
            st.state.redo();
        }
        return;
    }
    if keys.escape {
        st.state.cancel();
        st.autoroute.clear();
        st.measure.measure.clear();
    }
    if keys.s && st.state.tool == Tool::Route {
        st.route.next_mode();
    }
    if keys.u {
        st.measure.toggle();
    }
    if keys.a {
        st.autoroute.key(&mut st.state, keys.shift);
    }
    if keys.space {
        st.state.horizontal_first = !st.state.horizontal_first;
    }
    if keys.enter {
        st.state.finish_route();
    }
    for (pressed, tool) in [
        (keys.v, Tool::Select),
        (keys.p, Tool::Place),
        (keys.t, Tool::Route),
        (keys.i, Tool::Via),
        (keys.d, Tool::Delete),
        (keys.l, Tool::Tune),
    ] {
        if pressed {
            st.state.set_tool(tool);
        }
    }
    if keys.r {
        st.state.rotate_selection(if keys.shift { -1 } else { 1 });
    }
    if keys.x {
        st.state.mirror_selection();
    }
    if keys.k {
        st.state.toggle_lock_selection();
    }
    if keys.delete {
        delete_group(st);
    }
}

/// What the pointer did in this frame.
struct Frame {
    pressed: bool,
    released: bool,
    latest: Option<Pos2>,
    shift: bool,
    command: bool,
    alt: bool,
    scroll: f32,
    pinch: f32,
}

/// The drawing area: pointer, keys, and the drawing of the board with what is in progress.
pub fn canvas(
    ui: &mut egui::Ui,
    st: &mut BoardEditUi,
    workspace: &mut Workspace,
    lang: Lang,
    background: Color32,
    fit_pending: &mut bool,
    units: (Unit, usize),
) {
    let size = ui.available_size();
    let (response, painter) = ui.allocate_painter(size, egui::Sense::click_and_drag());
    let rect = response.rect;
    painter.rect_filled(rect, 0.0, background);
    let painter = painter.with_clip_rect(rect);
    if (!st.fitted || *fit_pending) && rect.width() > 40.0 && rect.height() > 40.0 {
        st.fit(rect);
        st.fitted = true;
        *fit_pending = false;
    }
    if response.dragged_by(egui::PointerButton::Secondary)
        || response.dragged_by(egui::PointerButton::Middle)
    {
        let d = response.drag_delta();
        st.center.0 -= f64::from(d.x) / st.scale;
        st.center.1 += f64::from(d.y) / st.scale;
    }
    let frame = ui.input(|i| Frame {
        pressed: i.pointer.primary_pressed(),
        released: i.pointer.primary_released(),
        latest: i.pointer.latest_pos(),
        shift: i.modifiers.shift,
        command: i.modifiers.command,
        alt: i.modifiers.alt,
        scroll: i.smooth_scroll_delta.y,
        pinch: i.zoom_delta(),
    });
    // a press or a turn of the wheel over a window or a menu on top of the drawing is theirs
    let inside = frame.latest.filter(|p| on_drawing(ui, rect, *p));
    if let Some(cursor) = inside {
        if frame.scroll.abs() > f32::EPSILON || (frame.pinch - 1.0).abs() > 1e-6 {
            st.zoom_at(rect, cursor, frame.scroll, frame.pinch);
        }
    }
    let view = st.view(rect);
    let pointer = frame.latest.and_then(|p| {
        let (x, y) = view.world_at(p);
        point_at(x, y)
    });
    // the radius of the snap of the measure on the screen, as a length of the board
    let snap_nm = (MEASURE_SNAP_PIXELS / st.scale * 1_000_000.0).round() as i64;
    if let Some(at) = pointer.filter(|_| st.measure.on) {
        if frame.pressed && inside.is_some() {
            st.measure.click(&st.state, at, snap_nm);
        }
    }
    // the measure has the clicks while it is on
    let drawing = pointer.filter(|_| !st.measure.on);
    if let Some(at) = drawing.filter(|_| st.zone.on) {
        if frame.pressed && inside.is_some() {
            st.zone.press(&st.state, at);
        } else if st.zone.dragging.is_some() {
            st.zone.drag_to(&st.state, at);
        }
        if frame.released {
            st.zone.release();
        }
    }
    if let Some(at) = drawing.filter(|_| st.shove.on && !st.zone.on) {
        if frame.pressed && inside.is_some() {
            st.shove.click(&mut st.state, at);
        }
    }
    if let Some(at) = drawing.filter(|_| st.pair.on && !st.shove.on && !st.zone.on) {
        if frame.pressed && inside.is_some() {
            st.pair.click(&st.state, at);
        }
    }
    if let Some(at) = drawing.filter(|_| !st.pair.on && !st.shove.on && !st.zone.on) {
        let select = st.state.tool == Tool::Select;
        if frame.pressed && inside.is_some() {
            let hit = st.state.pick_at(at);
            // a zone border or a silkscreen item, only where nothing else is under the pointer
            let extra = if select && hit.is_none() {
                board_select::pick_extra(
                    st.state.board(),
                    at,
                    st.state.edit.settings.pick_tolerance_nm,
                )
            } else {
                None
            };
            let toggle = board_select::toggles(frame.shift, frame.command);
            if select
                && board_select::starts_rectangle(
                    frame.shift,
                    frame.command,
                    frame.alt,
                    hit.is_some() || extra.is_some(),
                )
            {
                st.rect = Some((
                    at,
                    at,
                    board_select::rect_mode(frame.alt) == RectMode::Crossed,
                ));
            } else if let Some(item) = extra {
                press_extra(st, item, toggle, at);
            } else {
                // a plain click on something that is not selected starts a new selection
                if select && !toggle && hit.is_none_or(|p| !st.state.selection.contains(&p)) {
                    st.group.drop_extra();
                }
                if st.state.tool == Tool::Route && st.route.mode != RouteMode::Free {
                    st.state.route_click(at, st.route.mode);
                } else {
                    st.state.pointer_pressed(at, toggle);
                }
                if let Some(picked) = hit.filter(|_| select && !toggle) {
                    let items = st.group.items(&st.state.selection);
                    if board_select::uses_group_drag(&items, board_select::item_of(picked)) {
                        st.state.drag = None;
                        st.group_drag = Some((point_nm(at), point_nm(at)));
                    }
                }
            }
        } else {
            st.state.pointer_moved(at);
            if let Some((_, to, _)) = st.rect.as_mut() {
                *to = at;
            }
            if let Some((_, to)) = st.group_drag.as_mut() {
                *to = point_nm(at);
            }
        }
        if frame.released {
            if let Some((from, to)) = st.group_drag.take() {
                if let Some(op) = board_select::drag_op(from, to, st.state.edit.settings.grid_nm) {
                    run_group_op(st, &op);
                }
            }
            st.state.pointer_released(at);
            if let Some((a, b, crossed)) = st.rect.take() {
                let mode = if crossed {
                    RectMode::Crossed
                } else {
                    RectMode::Contained
                };
                let items = Selection::rect_items(st.state.board(), a, b, mode);
                st.group.add_items(&mut st.state.selection, &items);
                st.state.highlight_selected_net();
            }
        }
    }
    if frame.released {
        st.rect = None;
        st.group_drag = None;
    }
    let keys = read_keys(ui.ctx());
    apply_keys(st, &keys, pointer);
    st.group.prune(st.state.board());
    finish(st, workspace);
    st.refresh();
    let dragged = drag_line(st, lang);

    // the drawing: the board as the drag in progress would leave it, or as it is
    let preview = st.state.drag_preview();
    let shown: &Board = preview.as_ref().unwrap_or_else(|| st.state.board());
    draw_board(
        &painter,
        &view,
        rect,
        shown,
        &st.state,
        &st.rat,
        st.state.edit.settings.grid_nm,
    );
    if let Some(at) = pointer.filter(|_| inside.is_some() && !st.measure.on) {
        if st.route.mode == RouteMode::Free || st.state.tool != Tool::Route {
            let path = st.state.route_preview(at);
            if path.len() >= 2 {
                let points: Vec<Pos2> = path.iter().map(|p| view.at(*p)).collect();
                painter.add(egui::Shape::line(points, Stroke::new(1.5, ui_accent())));
            }
        } else {
            let assist = &mut st.route;
            draw_route_assist(&painter, &view, rect, (assist, &st.state), at, lang);
        }
        let target = st.state.snap(at);
        painter.circle_stroke(view.at(target), 5.0, Stroke::new(1.0, ui_accent()));
    }
    if let Some((text, colour)) = dragged {
        painter.text(
            rect.center_top() + egui::vec2(0.0, 28.0),
            egui::Align2::CENTER_TOP,
            text,
            egui::FontId::proportional(14.0),
            colour,
        );
    }
    if st.measure.on {
        let hover = pointer
            .filter(|_| inside.is_some())
            .map(|at| BoardMeasure::snap(&st.state, at, snap_nm));
        draw_measure(&painter, &view, rect, &st.measure, hover, units, lang);
    }
    // the next step of undo and of redo, always in sight
    let steps = edit_assist::history(&st.state, lang, 1);
    let mut line = String::new();
    if let Some(step) = steps.next_undo() {
        line = format!("{}: {step}", AssistMsg::NextUndo.tr(lang));
    }
    if let Some(step) = steps.next_redo() {
        let gap = if line.is_empty() { "" } else { "   " };
        line = format!("{line}{gap}{}: {step}", AssistMsg::NextRedo.tr(lang));
    }
    painter.text(
        rect.left_top() + egui::vec2(8.0, 8.0),
        egui::Align2::LEFT_TOP,
        line,
        egui::FontId::proportional(13.0),
        ui_dim(),
    );
    // the points of the dimension in progress, joined in the order they were given
    let pending: Vec<Pos2> = st
        .state
        .dimension_points
        .iter()
        .map(|p| view.at(*p))
        .collect();
    for at in &pending {
        painter.circle_filled(*at, 3.0, ui_accent());
    }
    if pending.len() >= 2 {
        painter.add(egui::Shape::line(pending, Stroke::new(1.0, ui_dim())));
    }
    crate::board_dimension_gui::draw(&painter, &st.state, pointer, &|p: Point| view.at(p));
    crate::board_arc_gui::draw(&painter, &st.state, pointer, &|p: Point| view.at(p));
    crate::board_pair_gui::draw(&painter, &st.pair, &|p: Point| view.at(p));
    crate::board_shove_gui::draw(&painter, &st.shove, &|p: Point| view.at(p));
    crate::board_autoroute_gui::draw(&painter, &st.autoroute, &st.state, &|p: Point| view.at(p));
    crate::board_zone_gui::draw(&painter, &st.zone, &|p: Point| view.at(p));
    if let Some((a, b)) = st.state.marquee {
        let corners = vec![
            view.xy(mm(a.x_nm.get()), mm(a.y_nm.get())),
            view.xy(mm(b.x_nm.get()), mm(a.y_nm.get())),
            view.xy(mm(b.x_nm.get()), mm(b.y_nm.get())),
            view.xy(mm(a.x_nm.get()), mm(b.y_nm.get())),
        ];
        painter.add(egui::Shape::closed_line(
            corners,
            Stroke::new(1.0, ui_accent()),
        ));
    }
    for item in st.group.extra() {
        if let Some(b) = item_bounds(shown, *item) {
            let corners = vec![
                view.xy(mm(b.min_x), mm(b.min_y)),
                view.xy(mm(b.max_x), mm(b.min_y)),
                view.xy(mm(b.max_x), mm(b.max_y)),
                view.xy(mm(b.min_x), mm(b.max_y)),
            ];
            painter.add(egui::Shape::closed_line(
                corners,
                Stroke::new(1.5, ui_accent()),
            ));
        }
    }
    if let Some((a, b, crossed)) = st.rect {
        let corners = vec![
            view.xy(mm(a.x_nm.get()), mm(a.y_nm.get())),
            view.xy(mm(b.x_nm.get()), mm(a.y_nm.get())),
            view.xy(mm(b.x_nm.get()), mm(b.y_nm.get())),
            view.xy(mm(a.x_nm.get()), mm(b.y_nm.get())),
        ];
        let colour = if crossed { ui_text() } else { ui_accent() };
        painter.add(egui::Shape::closed_line(corners, Stroke::new(1.0, colour)));
    }
    let count = st.group.len(&st.state.selection);
    let items = st.group.items(&st.state.selection);
    let bounds = board_select::selection_box(shown, &items);
    if let (Some(b), Some((from, to))) = (bounds, st.group_drag) {
        let (dx, dy) = board_select::drag_offset(from, to, st.state.edit.settings.grid_nm);
        if (dx, dy) != (0, 0) {
            let corners = vec![
                view.xy(
                    mm(b.min_x.saturating_add(dx)),
                    mm(b.min_y.saturating_add(dy)),
                ),
                view.xy(
                    mm(b.max_x.saturating_add(dx)),
                    mm(b.min_y.saturating_add(dy)),
                ),
                view.xy(
                    mm(b.max_x.saturating_add(dx)),
                    mm(b.max_y.saturating_add(dy)),
                ),
                view.xy(
                    mm(b.min_x.saturating_add(dx)),
                    mm(b.max_y.saturating_add(dy)),
                ),
            ];
            painter.add(egui::Shape::closed_line(
                corners,
                Stroke::new(1.0, ui_text()),
            ));
        }
    }
    if count > 0 {
        let words = board_select::StatusWords {
            selected: SelectMsg::StatusSelected.tr(lang),
            extent: SelectMsg::StatusBox.tr(lang),
            size: SelectMsg::StatusSize.tr(lang),
        };
        painter.text(
            rect.right_bottom() + egui::vec2(-8.0, -8.0),
            egui::Align2::RIGHT_BOTTOM,
            board_select::status_line(count, bounds.as_ref(), &words),
            egui::FontId::proportional(13.0),
            ui_accent(),
        );
    }
    let hint = match st.state.tool {
        Tool::Select => BoardMsg::HintSelect,
        Tool::Place => BoardMsg::HintPlace,
        Tool::Route => BoardMsg::HintRoute,
        Tool::Via => BoardMsg::HintVia,
        Tool::Delete => BoardMsg::HintDelete,
        Tool::Tune => BoardMsg::HintTune,
        Tool::TestPad => BoardMsg::HintTestPad,
        Tool::Dimension => BoardMsg::HintDimension,
        Tool::SwapPads | Tool::NetTie => BoardMsg::HintSelect,
        Tool::Arc => BoardMsg::HintArc,
    };
    let hint_text = match (st.state.tool, st.state.swap_first) {
        (Tool::SwapPads, Some(_)) => ActionMsg::SwapFirst.tr(lang),
        (Tool::SwapPads, None) => ActionMsg::HintSwap.tr(lang),
        (Tool::NetTie, _) if st.state.tie_first.is_some() => ActionMsg::NetTieFirst.tr(lang),
        (Tool::NetTie, _) => ActionMsg::HintNetTie.tr(lang),
        _ => hint.tr(lang),
    };
    painter.text(
        rect.left_bottom() + egui::vec2(8.0, -8.0),
        egui::Align2::LEFT_BOTTOM,
        hint_text,
        egui::FontId::proportional(13.0),
        ui_dim(),
    );
}

/// The route that a click would add in the stop and push modes, with the tracks a push moves.
fn draw_route_assist(
    painter: &egui::Painter,
    view: &View,
    rect: Rect,
    (route, state): (&mut RoutePreview, &EditState),
    at: Point,
    lang: Lang,
) {
    // what is in progress already, then what the click would add
    let done: Vec<Pos2> = state.route_points.iter().map(|p| view.at(*p)).collect();
    if done.len() >= 2 {
        painter.add(egui::Shape::line(done, Stroke::new(1.5, ui_accent())));
    }
    let Some(found) = route.at(state, at) else {
        return;
    };
    for moved in &found.moves {
        for piece in &moved.after {
            painter.line_segment(
                [view.at(piece.start()), view.at(piece.end())],
                Stroke::new(2.5, WOULD_MOVE),
            );
        }
    }
    for moved in &found.via_moves {
        painter.circle_stroke(view.at(moved.after), 6.0, Stroke::new(2.5, WOULD_MOVE));
    }
    let points: Vec<Pos2> = found.points.iter().map(|p| view.at(*p)).collect();
    if let Some(last) = points.last().copied() {
        if !found.complete {
            painter.circle_stroke(last, 4.0, Stroke::new(2.0, ui_danger()));
        }
    }
    if points.len() >= 2 {
        painter.add(egui::Shape::line(points, Stroke::new(1.5, WOULD_MOVE)));
    }
    let text = match &found.refusal {
        Some(error) => Some((error.message(lang), ui_danger())),
        None if !found.via_moves.is_empty() => Some((
            format!(
                "{} {} · {} {}",
                found.moves.len(),
                AssistMsg::Moves.tr(lang),
                found.via_moves.len(),
                AssistMsg::ViaMoves.tr(lang)
            ),
            WOULD_MOVE,
        )),
        None if !found.moves.is_empty() => Some((
            format!("{} {}", found.moves.len(), AssistMsg::Moves.tr(lang)),
            WOULD_MOVE,
        )),
        None => None,
    };
    if let Some((text, colour)) = text {
        painter.text(
            rect.center_bottom() + egui::vec2(0.0, -28.0),
            egui::Align2::CENTER_BOTTOM,
            text,
            egui::FontId::proportional(13.0),
            colour,
        );
    }
}

/// What the rules would say if the drag were let go now, as a line and its colour; made before
/// the drawing, because a drag of the selection hands that selection to the editor.
fn drag_line(st: &mut BoardEditUi, lang: Lang) -> Option<(String, Color32)> {
    let op = match st.group_drag {
        Some((from, to)) => {
            let selection = st.group.selection(&st.state.selection);
            st.state.edit.set_selection(selection);
            board_select::drag_op(from, to, st.state.edit.settings.grid_nm)
        }
        None => st.state.drag_operation(),
    };
    Some(match st.drag_check.check(&st.state, op)? {
        DragVerdict::Checked(live) => {
            let colour = match live.tone {
                crate::drc_live::Tone::Worse => ui_danger(),
                crate::drc_live::Tone::Better => WOULD_MOVE,
                crate::drc_live::Tone::Same => ui_dim(),
            };
            (live.line(lang), colour)
        }
        DragVerdict::Refused => (AssistMsg::Refused.tr(lang).to_owned(), ui_danger()),
        DragVerdict::TooLarge => (AssistMsg::TooLarge.tr(lang).to_owned(), ui_dim()),
    })
}

/// The measure: its line, the point the next click would take and the reading.
fn draw_measure(
    painter: &egui::Painter,
    view: &View,
    rect: Rect,
    tool: &MeasureTool,
    hover: Option<MeasurePoint>,
    units: (Unit, usize),
    lang: Lang,
) {
    if let Some(point) = hover {
        painter.circle_stroke(view.at(point.at), 6.0, Stroke::new(1.5, WOULD_MOVE));
    }
    if let (Some(a), Some(b)) = (tool.measure.a, tool.measure.b.or(hover)) {
        painter.line_segment([view.at(a.at), view.at(b.at)], Stroke::new(1.5, WOULD_MOVE));
    }
    if let Some(line) = tool.line(hover, units.0, units.1, lang) {
        painter.text(
            rect.center_bottom() + egui::vec2(0.0, -28.0),
            egui::Align2::CENTER_BOTTOM,
            line,
            egui::FontId::proportional(14.0),
            WOULD_MOVE,
        );
    }
}

fn copper_colour(board: &Board, layer: Id) -> Color32 {
    match board.stack_position(layer) {
        Some((_, StackFunction::Top)) => TOP_COPPER,
        Some((_, StackFunction::Bottom)) => BOTTOM_COPPER,
        _ => INNER_COPPER,
    }
}

/// The size of a pad in millimetres, before the turn of its component.
fn pad_size_mm(shape: PadShape) -> (f64, f64) {
    match shape {
        PadShape::Circle { diameter } => (mm(diameter.get()), mm(diameter.get())),
        PadShape::Rect { width, height } | PadShape::Oblong { width, height } => {
            (mm(width.get()), mm(height.get()))
        }
    }
}

fn draw_board(
    painter: &egui::Painter,
    view: &View,
    rect: Rect,
    board: &Board,
    st: &EditState,
    rat: &[(Point, Point)],
    grid_nm: i64,
) {
    if !board.outline.is_empty() {
        let corners: Vec<Pos2> = board.outline.iter().map(|p| view.at(*p)).collect();
        painter.add(egui::Shape::closed_line(
            corners,
            Stroke::new(1.0, ui_dim()),
        ));
    }
    let step = mm(grid_nm);
    if step > 0.0 && step * view.scale >= 6.0 {
        let (x0, y1) = view.world_at(rect.left_top());
        let (x1, y0) = view.world_at(rect.right_bottom());
        let columns = ((x1 - x0) / step).ceil() as i64;
        let rows = ((y1 - y0) / step).ceil() as i64;
        if columns > 0 && rows > 0 && columns.saturating_mul(rows) <= 40_000 {
            let first_x = (x0 / step).floor() as i64;
            let first_y = (y0 / step).floor() as i64;
            for i in 0..=columns {
                for j in 0..=rows {
                    let x = (first_x + i) as f64 * step;
                    let y = (first_y + j) as f64 * step;
                    painter.circle_filled(view.xy(x, y), 0.7, GRID);
                }
            }
        }
    }
    for zone in board.zones.values() {
        let corners: Vec<Pos2> = zone.outline.iter().map(|p| view.at(*p)).collect();
        if corners.len() >= 3 {
            painter.add(egui::Shape::closed_line(corners, Stroke::new(1.0, ZONE)));
        }
    }
    for (a, b) in rat {
        painter.line_segment([view.at(*a), view.at(*b)], Stroke::new(1.0, RAT));
    }
    for (id, track) in &board.tracks {
        let selected = st.selection.contains(&Picked::Track(*id));
        let lit = st.highlight_net == Some(track.net);
        let colour = if selected || lit {
            ui_accent()
        } else {
            copper_colour(board, track.layer)
        };
        let width = ((mm(track.width.get()) * view.scale) as f32).max(1.0);
        let width = if selected { width + 1.5 } else { width };
        for segment in &track.path {
            painter.line_segment(
                [view.at(segment.start()), view.at(segment.end())],
                Stroke::new(width, colour),
            );
        }
    }
    for (id, via) in &board.vias {
        let selected = st.selection.contains(&Picked::Via(*id));
        let lit = st.highlight_net == Some(via.net);
        let colour = if selected || lit { ui_accent() } else { PAD };
        let radius = ((mm(via.diameter.get()) * view.scale / 2.0) as f32).max(2.0);
        painter.circle_filled(view.at(via.at), radius, colour);
        let hole = ((mm(via.drill.get()) * view.scale / 2.0) as f32).max(1.0);
        painter.circle_stroke(view.at(via.at), hole, Stroke::new(1.0, ui_dim()));
    }
    let text_shown = view.scale >= 6.0;
    for (cid, component) in &board.components {
        let selected = st.selection.contains(&Picked::Component(*cid));
        let locked = st.edit.is_locked(*cid);
        let colour = if selected {
            ui_accent()
        } else if locked {
            ui_danger()
        } else {
            PAD
        };
        let turned = (component.rotation.normalised().get() / 90_000_000) % 2 == 1;
        if let Some(footprint) = board.footprints.get(&component.footprint) {
            for (pid, pad) in &footprint.pads {
                let pad_ref = PadRef {
                    component: *cid,
                    pad: *pid,
                };
                let Some(at) = pad_position(board, pad_ref) else {
                    continue;
                };
                let centre = view.at(at);
                let lit = board
                    .net_of(pad_ref)
                    .is_some_and(|net| st.highlight_net == Some(net));
                let fill = if lit { ui_accent() } else { colour };
                let (w, h) = pad_size_mm(pad.shape);
                let (w, h) = if turned { (h, w) } else { (w, h) };
                match pad.shape {
                    PadShape::Circle { .. } => {
                        painter.circle_filled(
                            centre,
                            ((w * view.scale / 2.0) as f32).max(1.5),
                            fill,
                        );
                    }
                    _ => {
                        let size = egui::vec2(
                            ((w * view.scale) as f32).max(2.0),
                            ((h * view.scale) as f32).max(2.0),
                        );
                        painter.rect_filled(Rect::from_center_size(centre, size), 0.0, fill);
                    }
                }
            }
        }
        if text_shown {
            painter.text(
                view.at(component.at) + egui::vec2(0.0, -10.0),
                egui::Align2::CENTER_BOTTOM,
                &component.refdes,
                egui::FontId::proportional((view.scale * 1.6).clamp(7.0, 16.0) as f32),
                if selected { ui_accent() } else { ui_text() },
            );
        }
    }
}

/// The buttons of the selection of several objects: select all, the net, drop the selection and
/// the alignments.
fn selection_panel(ui: &mut egui::Ui, st: &mut BoardEditUi, lang: Lang) {
    let count = st.group.len(&st.state.selection);
    let mut command: Option<GroupCommand> = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button(SelectMsg::SelectAll.tr(lang)).clicked() {
            command = Some(GroupCommand::SelectAll);
        }
        if ui.button(SelectMsg::SelectNet.tr(lang)).clicked() {
            command = Some(GroupCommand::SelectNet);
        }
        if ui
            .button(SelectMsg::Invert.tr(lang))
            .on_hover_text("Ctrl+I")
            .clicked()
        {
            command = Some(GroupCommand::Invert);
        }
        if ui
            .add_enabled(
                count > 0,
                egui::Button::new(SelectMsg::ClearSelection.tr(lang)),
            )
            .clicked()
        {
            command = Some(GroupCommand::Clear);
        }
    });
    // the first six entries line the selection up, the last two spread it
    let entries: &[(AlignMode, &str)] = &board_select::ALIGN_ENTRIES;
    let (aligns, spreads) = entries.split_at(6);
    ui.label(dim(SelectMsg::AlignTitle.tr(lang)));
    align_row(ui, aligns, count, lang, &mut command);
    ui.label(dim(SelectMsg::DistributeTitle.tr(lang)));
    align_row(ui, spreads, count, lang, &mut command);
    ui.label(dim(SelectMsg::KeysHint.tr(lang)));
    if let Some(command) = command {
        run_group_command(st, command, None);
    }
}

/// A row of buttons that line the selection up or spread it; a button is off while fewer objects
/// are selected than its command needs.
fn align_row(
    ui: &mut egui::Ui,
    entries: &[(AlignMode, &str)],
    count: usize,
    lang: Lang,
    command: &mut Option<GroupCommand>,
) {
    ui.horizontal_wrapped(|ui| {
        for (mode, key) in entries {
            let needed = board_select::min_objects(GroupCommand::Align(*mode));
            let mut response = ui.add_enabled(
                count >= needed,
                egui::Button::new(SelectMsg::of_align(*mode).tr(lang)),
            );
            if !key.is_empty() {
                response = response.on_hover_text(*key);
            }
            if response.clicked() {
                *command = Some(GroupCommand::Align(*mode));
            }
        }
    });
}

/// The panel of the tools. Returns true when the person asked to stop editing.
pub fn tools_panel(
    ui: &mut egui::Ui,
    st: &mut BoardEditUi,
    lang: Lang,
    history_shown: usize,
) -> bool {
    let mut leave = false;
    ui.label(heading(BoardMsg::EditingTitle.tr(lang)));
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                st.state.edit.can_undo(),
                egui::Button::new(EditMsg::Undo.tr(lang)),
            )
            .clicked()
        {
            st.state.undo();
        }
        if ui
            .add_enabled(
                st.state.edit.can_redo(),
                egui::Button::new(EditMsg::Redo.tr(lang)),
            )
            .clicked()
        {
            st.state.redo();
        }
        if ui.button(BoardMsg::StopEditing.tr(lang)).clicked() {
            leave = true;
        }
    });
    let steps = edit_assist::history(&st.state, lang, history_shown);
    ui.collapsing(AssistMsg::History.tr(lang), |ui| {
        let mut chosen = None;
        for (row, step) in steps.rows.iter().enumerate() {
            let text = if step.done {
                egui::RichText::new(&step.label).color(ui_text())
            } else {
                dim(step.label.clone())
            };
            if ui.selectable_label(false, text).clicked() {
                chosen = Some(steps.go_to(row));
            }
        }
        if let Some(movement) = chosen {
            edit_assist::go(&mut st.state, movement);
        }
    });
    if let Some(outcome) = &st.state.last {
        let live = crate::drc_live::summarise(&outcome.drc);
        let colour = match live.tone {
            crate::drc_live::Tone::Worse => Color32::from_rgb(0xe0, 0x60, 0x50),
            crate::drc_live::Tone::Better => Color32::from_rgb(0x5f, 0xd0, 0xb0),
            crate::drc_live::Tone::Same => ui_dim(),
        };
        ui.label(egui::RichText::new(live.line(lang)).color(colour));
    }
    match st.state.tool {
        Tool::Place => {
            let footprints: Vec<(Id, String)> = st
                .state
                .board()
                .footprints
                .iter()
                .map(|(id, f)| (*id, f.name.clone()))
                .collect();
            let mut chosen = st.state.place_footprint;
            let chosen_name = footprints
                .iter()
                .find(|(id, _)| Some(*id) == chosen)
                .map(|(_, name)| name.clone())
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(dim(BoardMsg::FootprintLabel.tr(lang)));
                egui::ComboBox::from_id_salt("board-footprint")
                    .selected_text(chosen_name)
                    .show_ui(ui, |ui| {
                        for (id, name) in &footprints {
                            ui.selectable_value(&mut chosen, Some(*id), name.as_str());
                        }
                    });
            });
            st.state.place_footprint = chosen;
            ui.horizontal(|ui| {
                ui.label(dim(BoardMsg::RefLabel.tr(lang)));
                ui.add(egui::TextEdit::singleline(&mut st.state.place_refdes).desired_width(80.0));
                ui.label(dim(BoardMsg::ValueLabel.tr(lang)));
                ui.add(egui::TextEdit::singleline(&mut st.state.place_value).desired_width(80.0));
            });
        }
        Tool::Route => {
            let mut mode = st.route.mode;
            ui.horizontal_wrapped(|ui| {
                ui.label(dim(AssistMsg::RouteMode.tr(lang)));
                for value in RouteMode::ALL {
                    ui.selectable_value(&mut mode, value, AssistMsg::of_mode(value).tr(lang));
                }
            });
            while mode != st.route.mode {
                st.route.next_mode();
            }
            ui.label(dim(AssistMsg::ModeKey.tr(lang)));
            ui.checkbox(&mut st.state.diagonal, BoardMsg::Diagonal.tr(lang));
            ui.checkbox(
                &mut st.state.horizontal_first,
                BoardMsg::CornerFirst.tr(lang),
            );
            if ui.button(BoardMsg::FinishRoute.tr(lang)).clicked() {
                st.state.finish_route();
            }
        }
        Tool::Via => {
            let choices = st.state.via_choices();
            if !choices.is_empty() {
                let copper = copper_layers(st.state.edit.board());
                let name = |pair: Option<(usize, usize)>| match pair {
                    None => BoardMsg::ViaThrough.tr(lang).to_string(),
                    Some((from, to)) => {
                        let layer = |n: usize| {
                            copper
                                .get(n - 1)
                                .and_then(|id| st.state.edit.board().layers.get(id))
                                .map_or(String::new(), |l| l.name.clone())
                        };
                        format!("{from}-{to}: {} / {}", layer(from), layer(to))
                    }
                };
                let mut chosen = st.state.via_pair.filter(|p| choices.contains(p));
                ui.horizontal(|ui| {
                    ui.label(dim(BoardMsg::ViaLayers.tr(lang)));
                    egui::ComboBox::from_id_salt("board-via-pair")
                        .selected_text(name(chosen))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut chosen, None, name(None));
                            for pair in &choices {
                                ui.selectable_value(&mut chosen, Some(*pair), name(Some(*pair)));
                            }
                        });
                });
                st.state.via_pair = chosen;
            }
        }
        Tool::Tune => {
            ui.horizontal(|ui| {
                ui.label(dim(BoardMsg::TargetLength.tr(lang)));
                if ui
                    .add(
                        egui::DragValue::new(&mut st.target_mm)
                            .speed(0.1)
                            .range(0.0..=5000.0)
                            .exact(3),
                    )
                    .changed()
                {
                    st.state.tune_target_nm = (st.target_mm * 1_000_000.0).round() as i64;
                }
            });
        }
        Tool::Dimension => {
            ui.horizontal_wrapped(|ui| {
                let mut kind = st.state.dimension_kind;
                for (value, text) in [
                    (DimensionKind::Aligned, AnalysisMsg::KindAligned),
                    (DimensionKind::Horizontal, AnalysisMsg::KindHorizontal),
                    (DimensionKind::Vertical, AnalysisMsg::KindVertical),
                    (DimensionKind::Radius, AnalysisMsg::KindRadius),
                    (DimensionKind::Diameter, AnalysisMsg::KindDiameter),
                    (DimensionKind::Angle, AnalysisMsg::KindAngle),
                ] {
                    ui.selectable_value(&mut kind, value, text.tr(lang));
                }
                let mut editing = st.state.dimension_edit_mode;
                if ui
                    .toggle_value(&mut editing, BoardMsg::EditDimension.tr(lang))
                    .changed()
                {
                    st.state.set_dimension_edit_mode(editing);
                }
                if kind != st.state.dimension_kind {
                    st.state.set_dimension_kind(kind);
                    // a dimension that was taken changes to the kind chosen, when it can
                    if let Some(taken) = st.state.selected_dimension {
                        st.state.change_dimension_kind(taken, kind);
                    }
                }
            });
        }
        _ => {}
    }
    if let Some(error) = &st.state.error {
        ui.label(
            egui::RichText::new(format!(
                "{}: {}",
                BoardMsg::Refused.tr(lang),
                error.message(lang)
            ))
            .color(ui_danger()),
        );
    }
    ui.label(dim(BoardMsg::KeysHint.tr(lang)));

    ui.separator();
    ui.label(dim(format!(
        "{} {} · {} {}",
        st.group.len(&st.state.selection),
        BoardMsg::SelectedCount.tr(lang),
        st.state.edit.locked().len(),
        BoardMsg::LockedCount.tr(lang)
    )));
    selection_panel(ui, st, lang);
    let errors = st
        .state
        .edit
        .findings()
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .count();
    let rules = if st.state.edit.rules_checked() {
        format!("{errors} {}", BoardMsg::RuleErrors.tr(lang))
    } else {
        BoardMsg::RulesNotChecked.tr(lang).to_string()
    };
    ui.label(dim(format!(
        "{rules} · {} {}",
        st.rat.len(),
        BoardMsg::Unrouted.tr(lang)
    )));
    if let Some(length) = st.length_mm {
        ui.label(dim(format!(
            "{}: {length:.3}",
            BoardMsg::NetLength.tr(lang)
        )));
    }
    crate::board_pair_gui::panel(ui, &mut st.pair, &mut st.state, lang);
    crate::board_shove_gui::panel(ui, &mut st.shove, &mut st.state, lang);
    crate::board_autoroute_gui::panel(ui, &mut st.autoroute, &mut st.state, lang);
    crate::board_zone_gui::panel(ui, &mut st.zone, &mut st.state, lang);
    crate::board_analysis_gui::panel(ui, &mut st.analysis, st.state.edit.board(), lang);

    leave
}

#[cfg(test)]
mod pointer_tests {
    use super::*;

    #[test]
    fn a_pointer_over_a_floating_window_is_not_on_the_drawing() {
        let ctx = egui::Context::default();
        let mut seen = (false, true);
        // the place of a window is known from the frame after the one that first shows it
        for _ in 0..3 {
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let drawing = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
                let ctx = ui.ctx().clone();
                egui::Window::new("over")
                    .fixed_pos(Pos2::new(100.0, 100.0))
                    .show(&ctx, |ui| {
                        ui.allocate_space(egui::vec2(200.0, 100.0));
                    });
                seen = (
                    on_drawing(ui, drawing, Pos2::new(600.0, 500.0)),
                    on_drawing(ui, drawing, Pos2::new(160.0, 160.0)),
                );
            });
            // nothing paints here: the texture changes of the frame are dropped on purpose
            output.drop_without_applying_deltas();
        }
        assert_eq!(seen, (true, false));
    }
}
