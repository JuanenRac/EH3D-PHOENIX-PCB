// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/suite_text.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts that this program adds to the ones every program of the suite says about the project
//! file and its attachments (`eh3d_project::suitetext`, `eh3d-attachpanel`): the data sheets of a
//! part and what an import replaces, in the eight languages of the suite: English, Spanish, German, French, Italian, Japanese, Chinese and
//! European Portuguese.

use eh3d_phoenix_rules::Lang;

use crate::codes::column;

/// A text of this program about the project of the suite and the data sheets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuiteMsg {
    /// The entry of the menu that opens the data sheet of the selected part.
    SheetEntry,
    /// The button that lists the data sheets of a part (`{0}` is the part).
    SheetsOf,
    /// The button that links the chosen attachment to a part (`{0}` is the part).
    LinkToPart,
    /// The line that names the selected part (`{0}`).
    PartLine,
    /// The line shown while no part is selected.
    ChoosePart,
    /// The warning before an import replaces the board of the branch.
    ReplaceBoard,
    /// The warning before an import replaces the schematic of the branch.
    ReplaceSchematic,
    /// The warning before the document of the window is replaced with changes not saved.
    UnsavedLost,
    /// What an import takes.
    ImportKinds,
    /// The entry of the menu that takes the outline, cutouts and keep-outs of an outline file.
    TakeOutline,
    /// What was taken when the outline of the board changed: `{0}` cutouts added, `{1}` only on
    /// the board, `{2}` keep-outs added, `{3}` only on the board.
    OutlineReplaced,
    /// The same when the outline of the board stayed as it was.
    OutlineKept,
}

impl SuiteMsg {
    /// Every text, in the order of the table.
    pub const ALL: [SuiteMsg; 12] = [
        SuiteMsg::SheetEntry,
        SuiteMsg::SheetsOf,
        SuiteMsg::LinkToPart,
        SuiteMsg::PartLine,
        SuiteMsg::ChoosePart,
        SuiteMsg::ReplaceBoard,
        SuiteMsg::ReplaceSchematic,
        SuiteMsg::UnsavedLost,
        SuiteMsg::ImportKinds,
        SuiteMsg::TakeOutline,
        SuiteMsg::OutlineReplaced,
        SuiteMsg::OutlineKept,
    ];

    /// The text in a language.
    pub fn tr(self, lang: Lang) -> &'static str {
        self.row()[column(lang)]
    }

    fn row(self) -> [&'static str; 8] {
        match self {
            SuiteMsg::SheetEntry => [
                "Data sheet of the selected part",
                "Hoja de datos de la pieza seleccionada",
                "Datenblatt des gewählten Bauteils",
                "Fiche technique du composant sélectionné",
                "Scheda tecnica del componente selezionato",
                "選択した部品のデータシート",
                "所选元件的数据手册",
                "Folha de dados do componente selecionado",
            ],
            SuiteMsg::SheetsOf => [
                "Data sheets of {0}",
                "Hojas de datos de {0}",
                "Datenblätter von {0}",
                "Fiches techniques de {0}",
                "Schede tecniche di {0}",
                "{0} のデータシート",
                "{0} 的数据手册",
                "Folhas de dados de {0}",
            ],
            SuiteMsg::LinkToPart => [
                "Link the chosen attachment to {0}",
                "Ligar el adjunto elegido a {0}",
                "Gewählten Anhang mit {0} verknüpfen",
                "Lier la pièce jointe choisie à {0}",
                "Collega l'allegato scelto a {0}",
                "選んだ添付ファイルを {0} に関連付ける",
                "将所选附件关联到 {0}",
                "Ligar o anexo escolhido a {0}",
            ],
            SuiteMsg::PartLine => [
                "Part: {0}",
                "Pieza: {0}",
                "Bauteil: {0}",
                "Composant : {0}",
                "Componente: {0}",
                "部品：{0}",
                "元件：{0}",
                "Componente: {0}",
            ],
            SuiteMsg::ChoosePart => [
                "Select a part in the drawing or in the list of components to see its data sheets.",
                "Seleccione una pieza en el dibujo o en la lista de componentes para ver sus hojas de datos.",
                "Wählen Sie ein Bauteil in der Zeichnung oder in der Bauteilliste, um seine Datenblätter zu sehen.",
                "Sélectionnez un composant dans le dessin ou dans la liste des composants pour voir ses fiches techniques.",
                "Selezionare un componente nel disegno o nell'elenco dei componenti per vederne le schede tecniche.",
                "図面または部品一覧で部品を選ぶと、そのデータシートが表示されます。",
                "在图中或元件列表中选择元件，即可查看其数据手册。",
                "Selecione um componente no desenho ou na lista de componentes para ver as suas folhas de dados.",
            ],
            SuiteMsg::ReplaceBoard => [
                "The board of the branch pcb will be replaced by the imported one",
                "La placa de la rama pcb se sustituirá por la importada",
                "Die Platine des Zweigs pcb wird durch die importierte ersetzt",
                "La carte de la branche pcb sera remplacée par la carte importée",
                "La scheda del ramo pcb sarà sostituita da quella importata",
                "pcb ブランチの基板は、取り込んだ基板に置き換えられます",
                "pcb 分支中的电路板将被导入的电路板替换",
                "A placa do ramo pcb vai ser substituída pela importada",
            ],
            SuiteMsg::ReplaceSchematic => [
                "The schematic of the branch pcb will be replaced by the imported one",
                "El esquema de la rama pcb se sustituirá por el importado",
                "Der Schaltplan des Zweigs pcb wird durch den importierten ersetzt",
                "Le schéma de la branche pcb sera remplacé par le schéma importé",
                "Lo schema del ramo pcb sarà sostituito da quello importato",
                "pcb ブランチの回路図は、取り込んだ回路図に置き換えられます",
                "pcb 分支中的原理图将被导入的原理图替换",
                "O esquema do ramo pcb vai ser substituído pelo importado",
            ],
            SuiteMsg::UnsavedLost => [
                "The changes of the document in the window that are not saved will be lost",
                "Se perderán los cambios sin guardar del documento de la ventana",
                "Nicht gespeicherte Änderungen des Dokuments im Fenster gehen verloren",
                "Les modifications non enregistrées du document de la fenêtre seront perdues",
                "Le modifiche non salvate del documento nella finestra andranno perse",
                "ウィンドウの文書の未保存の変更は失われます",
                "窗口中文档未保存的更改将丢失",
                "As alterações por guardar do documento da janela serão perdidas",
            ],
            SuiteMsg::ImportKinds => [
                "Only an EAGLE board (.brd) or schematic (.sch), or an Altium board (.PcbDoc), is imported",
                "Solo se importa una placa (.brd) o un esquema (.sch) de EAGLE, o una placa de Altium (.PcbDoc)",
                "Importiert wird nur eine EAGLE-Platine (.brd) oder ein Schaltplan (.sch) oder eine Altium-Platine (.PcbDoc)",
                "Seuls une carte (.brd) ou un schéma (.sch) EAGLE, ou une carte Altium (.PcbDoc), sont importés",
                "Si importa solo una scheda (.brd) o uno schema (.sch) di EAGLE, o una scheda Altium (.PcbDoc)",
                "取り込めるのは EAGLE の基板（.brd）または回路図（.sch）、Altium の基板（.PcbDoc）のみです",
                "只能导入 EAGLE 电路板（.brd）或原理图（.sch），或 Altium 电路板（.PcbDoc）",
                "Só se importa uma placa (.brd) ou um esquema (.sch) do EAGLE, ou uma placa do Altium (.PcbDoc)",
            ],
            SuiteMsg::TakeOutline => [
                "Take outline, cutouts and keep-outs",
                "Tomar contorno, recortes y zonas prohibidas",
                "Umriss, Ausschnitte und Sperrflächen übernehmen",
                "Reprendre le contour, les découpes et les zones interdites",
                "Prendi contorno, aperture e zone vietate",
                "外形・切り抜き・禁止領域を取り込む",
                "取入轮廓、开孔和禁布区",
                "Obter o contorno, os recortes e as zonas proibidas",
            ],
            SuiteMsg::OutlineReplaced => [
                "Outline replaced. Cutouts added: {0} (only on the board: {1}). Keep-outs added: {2} (only on the board: {3}).",
                "Contorno sustituido. Recortes añadidos: {0} (solo en la placa: {1}). Zonas prohibidas añadidas: {2} (solo en la placa: {3}).",
                "Umriss ersetzt. Ausschnitte hinzugefügt: {0} (nur auf der Platine: {1}). Sperrflächen hinzugefügt: {2} (nur auf der Platine: {3}).",
                "Contour remplacé. Découpes ajoutées : {0} (seulement sur la carte : {1}). Zones interdites ajoutées : {2} (seulement sur la carte : {3}).",
                "Contorno sostituito. Aperture aggiunte: {0} (solo sulla scheda: {1}). Zone vietate aggiunte: {2} (solo sulla scheda: {3}).",
                "外形を置き換えました。追加した切り抜き：{0}（基板のみ：{1}）。追加した禁止領域：{2}（基板のみ：{3}）。",
                "轮廓已替换。新增开孔：{0}（仅电路板上有：{1}）。新增禁布区：{2}（仅电路板上有：{3}）。",
                "Contorno substituído. Recortes adicionados: {0} (só na placa: {1}). Zonas proibidas adicionadas: {2} (só na placa: {3}).",
            ],
            SuiteMsg::OutlineKept => [
                "Outline unchanged. Cutouts added: {0} (only on the board: {1}). Keep-outs added: {2} (only on the board: {3}).",
                "Contorno sin cambios. Recortes añadidos: {0} (solo en la placa: {1}). Zonas prohibidas añadidas: {2} (solo en la placa: {3}).",
                "Umriss unverändert. Ausschnitte hinzugefügt: {0} (nur auf der Platine: {1}). Sperrflächen hinzugefügt: {2} (nur auf der Platine: {3}).",
                "Contour inchangé. Découpes ajoutées : {0} (seulement sur la carte : {1}). Zones interdites ajoutées : {2} (seulement sur la carte : {3}).",
                "Contorno invariato. Aperture aggiunte: {0} (solo sulla scheda: {1}). Zone vietate aggiunte: {2} (solo sulla scheda: {3}).",
                "外形は変わりません。追加した切り抜き：{0}（基板のみ：{1}）。追加した禁止領域：{2}（基板のみ：{3}）。",
                "轮廓未更改。新增开孔：{0}（仅电路板上有：{1}）。新增禁布区：{2}（仅电路板上有：{3}）。",
                "Contorno sem alterações. Recortes adicionados: {0} (só na placa: {1}). Zonas proibidas adicionadas: {2} (só na placa: {3}).",
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_of_the_suite_exists_in_the_eight_languages() {
        for (i, text) in SuiteMsg::ALL.iter().enumerate() {
            for lang in Lang::ALL {
                assert!(!text.tr(lang).trim().is_empty(), "{text:?} {lang:?}");
                assert_eq!(
                    text.tr(lang).contains("{0}"),
                    text.tr(Lang::En).contains("{0}"),
                    "{text:?} {lang:?}"
                );
            }
            for lang in [Lang::Ja, Lang::Zh] {
                assert!(!text.tr(lang).is_ascii(), "{text:?} {lang:?}");
            }
            assert!(!SuiteMsg::ALL[i + 1..].contains(text));
        }
    }
}
