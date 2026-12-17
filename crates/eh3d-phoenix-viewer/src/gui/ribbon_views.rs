// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/gui/ribbon_views.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The views of the ribbon, one for each task: all of it, drawing, checking and manufacturing. A view
//! only chooses which groups of the ribbon are drawn; the files, the commands, what does not exist
//! yet and the look of the window are in every view (they are not asked about). A group that works on a document is not drawn
//! while no document is open. This file has not been compiled or seen on a screen.

use eh3d_dock::icons::Icon;

use super::ribbon::Words;

/// The groups of the ribbon that depend on the task. The files, all the commands, what does not
/// exist yet and the look of the window are in every view and are not listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    /// Looking at the document or editing it.
    Mode,
    /// The tools of the document.
    Tools,
    /// The checks, the 3D view and the searches.
    Inspect,
    /// The panel, the manufacturing checks and the calculations.
    Fab,
}

impl Group {
    /// Every group that depends on the task.
    #[cfg(test)]
    pub(super) const ALL: [Group; 4] = [Group::Mode, Group::Tools, Group::Inspect, Group::Fab];

    /// The group works on the document that is open, so it has no place while there is none.
    pub(super) fn needs_document(self) -> bool {
        matches!(self, Group::Mode | Group::Tools | Group::Inspect)
    }
}

/// The task a view of the ribbon is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum RibbonView {
    /// Every group.
    #[default]
    All,
    /// Looking at the document and editing it.
    Draw,
    /// Finding the faults of the document.
    Check,
    /// Getting the board ready to be made.
    Make,
}

impl RibbonView {
    /// The views in the order of the ribbon.
    pub(super) const ALL: [RibbonView; 4] = [
        RibbonView::All,
        RibbonView::Draw,
        RibbonView::Check,
        RibbonView::Make,
    ];

    /// The view the ribbon takes while an editor has the document. The view of everything is too
    /// wide for one row at 1920 pixels once the groups of an editor are in it, so it becomes the
    /// view of drawing; the other views already show fewer groups and stay.
    pub(super) fn while_editing(self) -> RibbonView {
        match self {
            RibbonView::All => RibbonView::Draw,
            other => other,
        }
    }

    /// Whether a group is drawn in this view.
    pub(super) fn shows(self, group: Group) -> bool {
        match group {
            Group::Mode | Group::Tools => matches!(self, RibbonView::All | RibbonView::Draw),
            Group::Inspect => matches!(self, RibbonView::All | RibbonView::Check),
            Group::Fab => matches!(self, RibbonView::All | RibbonView::Make),
        }
    }

    /// The drawing of its button.
    pub(super) fn icon(self) -> Icon {
        match self {
            RibbonView::All => Icon::Suite,
            RibbonView::Draw => Icon::Sketch,
            RibbonView::Check => Icon::Warning,
            RibbonView::Make => Icon::Grid,
        }
    }

    /// The name under its button.
    pub(super) fn words(self) -> &'static Words {
        match self {
            RibbonView::All => &ALL_W,
            RibbonView::Draw => &DRAW_W,
            RibbonView::Check => &CHECK_W,
            RibbonView::Make => &MAKE_W,
        }
    }

    /// What it shows, for the help under the pointer.
    pub(super) fn tip(self) -> &'static Words {
        match self {
            RibbonView::All => &ALL_TIP,
            RibbonView::Draw => &DRAW_TIP,
            RibbonView::Check => &CHECK_TIP,
            RibbonView::Make => &MAKE_TIP,
        }
    }
}

/// The caption of the group of views.
pub(super) const TASKS: Words = Words([
    "Task",
    "Tarea",
    "Aufgabe",
    "Tâche",
    "Attività",
    "作業",
    "任务",
    "Tarefa",
]);
const ALL_W: Words = Words([
    "Everything",
    "Todo",
    "Alles",
    "Tout",
    "Tutto",
    "すべて",
    "全部",
    "Tudo",
]);
const DRAW_W: Words = Words([
    "Draw",
    "Dibujar",
    "Zeichnen",
    "Dessiner",
    "Disegnare",
    "作図",
    "绘制",
    "Desenhar",
]);
const CHECK_W: Words = Words([
    "Check",
    "Revisar",
    "Prüfen",
    "Contrôler",
    "Controllare",
    "確認",
    "检查",
    "Verificar",
]);
const MAKE_W: Words = Words([
    "Make",
    "Fabricar",
    "Fertigen",
    "Fabriquer",
    "Produrre",
    "製造",
    "制造",
    "Fabricar",
]);
const ALL_TIP: Words = Words([
    "Show every group of the ribbon",
    "Mostrar todos los grupos de la cinta",
    "Alle Gruppen des Menübands zeigen",
    "Afficher tous les groupes du ruban",
    "Mostrare tutti i gruppi della barra",
    "リボンのすべてのグループを表示",
    "显示功能区的所有分组",
    "Mostrar todos os grupos da faixa",
]);
const DRAW_TIP: Words = Words([
    "Show the tools for looking at the document and editing it",
    "Mostrar las herramientas para mirar el documento y editarlo",
    "Werkzeuge zum Ansehen und Bearbeiten des Dokuments zeigen",
    "Afficher les outils pour regarder le document et le modifier",
    "Mostrare gli strumenti per guardare il documento e modificarlo",
    "文書の表示と編集のツールを表示",
    "显示查看和编辑文档的工具",
    "Mostrar as ferramentas para ver o documento e editá-lo",
]);
const CHECK_TIP: Words = Words([
    "Show the checks, the 3D view and the searches",
    "Mostrar las revisiones, la vista 3D y las búsquedas",
    "Prüfungen, 3D-Ansicht und Suchen zeigen",
    "Afficher les contrôles, la vue 3D et les recherches",
    "Mostrare i controlli, la vista 3D e le ricerche",
    "確認、3D 表示、検索を表示",
    "显示检查、3D 视图和搜索",
    "Mostrar as verificações, a vista 3D e as pesquisas",
]);
const MAKE_TIP: Words = Words([
    "Show the panel, the manufacturing checks and the calculations",
    "Mostrar el panel, las revisiones de fabricación y los cálculos",
    "Nutzen, Fertigungsprüfungen und Berechnungen zeigen",
    "Afficher le flan, les contrôles de fabrication et les calculs",
    "Mostrare il pannello, i controlli di produzione e i calcoli",
    "面付け、製造チェック、計算を表示",
    "显示拼板、制造检查和计算",
    "Mostrar o painel, as verificações de fabrico e os cálculos",
]);

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;
    use eh3d_dock::controls::{Big, Tint};
    use eh3d_view::texts::Lang;

    const LANGS: [Lang; 8] = [
        Lang::En,
        Lang::Es,
        Lang::De,
        Lang::Fr,
        Lang::It,
        Lang::Ja,
        Lang::Zh,
        Lang::Pt,
    ];

    /// Each task view shows its own groups and not the ones of the other tasks.
    #[test]
    fn each_view_shows_its_own_groups() {
        assert!(RibbonView::Draw.shows(Group::Tools));
        assert!(RibbonView::Draw.shows(Group::Mode));
        assert!(!RibbonView::Draw.shows(Group::Fab));
        assert!(!RibbonView::Draw.shows(Group::Inspect));
        assert!(RibbonView::Check.shows(Group::Inspect));
        assert!(!RibbonView::Check.shows(Group::Tools));
        assert!(RibbonView::Make.shows(Group::Fab));
        assert!(!RibbonView::Make.shows(Group::Mode));
        for group in Group::ALL {
            assert!(RibbonView::All.shows(group), "{group:?}");
        }
    }

    /// No group is lost: every one shows in at least one of the task views.
    #[test]
    fn every_group_is_in_some_view() {
        for group in Group::ALL {
            assert!(RibbonView::ALL.iter().any(|v| v.shows(group)), "{group:?}");
        }
    }

    /// A group that needs a document is the ones of the document and no other.
    #[test]
    fn only_the_groups_of_the_document_need_one() {
        let needing: Vec<Group> = Group::ALL
            .into_iter()
            .filter(|g| g.needs_document())
            .collect();
        assert_eq!(needing, vec![Group::Mode, Group::Tools, Group::Inspect]);
    }

    /// While an editor has the document the view of everything gives way to drawing, and the others
    /// stay as they are.
    #[test]
    fn the_view_of_everything_gives_way_to_drawing_while_editing() {
        assert_eq!(RibbonView::All.while_editing(), RibbonView::Draw);
        for view in [RibbonView::Draw, RibbonView::Check, RibbonView::Make] {
            assert_eq!(view.while_editing(), view);
        }
        // what an editor needs is in the view it takes
        assert!(RibbonView::All.while_editing().shows(Group::Tools));
        assert!(RibbonView::All.while_editing().shows(Group::Mode));
    }

    /// The view that opens is the one that shows everything.
    #[test]
    fn the_view_that_opens_shows_everything() {
        assert_eq!(RibbonView::default(), RibbonView::All);
    }

    /// Every text is there in the eight languages and has no line break.
    #[test]
    fn every_text_is_in_the_eight_languages() {
        for view in RibbonView::ALL {
            for words in [view.words(), view.tip()] {
                for text in &words.0 {
                    assert!(!text.trim().is_empty(), "{view:?}");
                    assert!(!text.contains('\n'), "{view:?}: {text}");
                }
            }
        }
        for text in &TASKS.0 {
            assert!(!text.trim().is_empty());
        }
        // the names of the buttons differ from one view to the next in every language
        for lang in LANGS {
            let names: Vec<&str> = RibbonView::ALL
                .iter()
                .map(|v| v.words().get(lang))
                .collect();
            for (i, a) in names.iter().enumerate() {
                for b in &names[i + 1..] {
                    assert_ne!(a, b, "{lang:?}");
                }
            }
        }
    }

    /// A big button with each name is as wide as its words, in every language: a word is never cut
    /// or broken in two in the narrow room of a button.
    #[test]
    fn the_name_of_a_button_fits_whole_in_every_language() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for view in RibbonView::ALL {
                for lang in LANGS {
                    let name = view.words().get(lang);
                    let galley = ui.painter().layout_no_wrap(
                        name.to_string(),
                        egui::FontId::proportional(eh3d_dock::tokens::SMALL),
                        egui::Color32::PLACEHOLDER,
                    );
                    assert_eq!(galley.rows.len(), 1, "{view:?} {lang:?}: {name}");
                    let response = Big::new(view.icon(), name, Tint::Accent).show(ui);
                    assert!(
                        response.rect.width() >= galley.size().x,
                        "{view:?} {lang:?}: {name} is cut"
                    );
                }
            }
        })
        .drop_without_applying_deltas();
    }
}
