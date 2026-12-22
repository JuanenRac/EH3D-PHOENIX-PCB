// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/relink_text.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The facts a footprint relink reports, said in the eight languages of the suite.
//!
//! The relink keeps each fact as data; the English text is stored in the item as before and
//! [`RelinkFact::text`] gives the same fact in any other language.

use crate::error::Language;

/// One thing the relink says about a footprint: why it was refused, or what it did besides the
/// replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelinkFact {
    /// The master is drawn on the bottom side.
    MasterOnBottom,
    /// The master and the board use different list names (`footprint` and `module`).
    OtherFormat,
    /// The master is of a newer file version than the board.
    NewerMaster {
        /// The version of the master.
        master: u64,
        /// The version of the board.
        board: u64,
    },
    /// Two pads with the same number are on different nets.
    DifferentNets {
        /// The pad number.
        number: String,
    },
    /// The master lacks pads that carry a net in the board.
    MissingPads {
        /// The pad numbers, joined by commas.
        numbers: String,
    },
    /// The pad counts before and after.
    PadCounts {
        /// Pads of the footprint in the board.
        before: usize,
        /// Pads of the master.
        after: usize,
    },
    /// A group of the footprint lost every member.
    GroupLeftOut {
        /// The name of the group.
        name: String,
    },
    /// A group of the footprint lost some members.
    GroupLost {
        /// The name of the group.
        name: String,
        /// How many members.
        lost: usize,
    },
    /// The master was mirrored for the bottom side.
    Mirrored,
    /// Zones of the footprint kept as drawn.
    ZonesKept(usize),
    /// Zones of the master that were not copied.
    MasterZonesNotCopied(usize),
    /// Groups of the master that were not copied.
    MasterGroupsNotCopied(usize),
    /// The 3D model of the master was not flipped.
    ModelNotFlipped,
}

impl RelinkFact {
    /// The fact in the given language. English is the text the relink always used.
    pub fn text(&self, language: Language) -> String {
        use Language::{De, En, Es, Fr, It, Ja, Pt, Zh};
        let pick = |t: [&str; 8]| {
            let index = match language {
                En => 0,
                Es => 1,
                De => 2,
                Fr => 3,
                It => 4,
                Ja => 5,
                Zh => 6,
                Pt => 7,
            };
            t[index].to_owned()
        };
        match self {
            RelinkFact::MasterOnBottom => pick([
                "the master is drawn on the bottom side",
                "el maestro está dibujado en la cara inferior",
                "die Vorlage ist auf der Unterseite gezeichnet",
                "le modèle est dessiné sur la face inférieure",
                "il modello è disegnato sul lato inferiore",
                "マスターは裏面に描かれています",
                "主库封装绘制在底层",
                "o mestre está desenhado na face inferior",
            ]),
            RelinkFact::OtherFormat => pick([
                "the master is written in another format than the board",
                "el maestro está escrito en otro formato que la placa",
                "die Vorlage ist in einem anderen Format als die Platine geschrieben",
                "le modèle est écrit dans un autre format que la carte",
                "il modello è scritto in un formato diverso da quello della scheda",
                "マスターは基板と異なる形式で書かれています",
                "主库封装与电路板的格式不同",
                "o mestre está escrito num formato diferente do da placa",
            ]),
            RelinkFact::NewerMaster { master, board } => match language {
                En => format!("the master is of the newer version {master}, the board of {board}"),
                Es => format!("el maestro es de la versión más nueva {master}, la placa de la {board}"),
                De => format!("die Vorlage hat die neuere Version {master}, die Platine {board}"),
                Fr => format!("le modèle est de la version plus récente {master}, la carte de la {board}"),
                It => format!("il modello è della versione più recente {master}, la scheda della {board}"),
                Ja => format!("マスターは新しいバージョン {master} で、基板は {board} です"),
                Zh => format!("主库封装的版本 {master} 比电路板的版本 {board} 更新"),
                Pt => format!("o mestre é da versão mais recente {master}, a placa da {board}"),
            },
            RelinkFact::DifferentNets { number } => match language {
                En => format!("the pads numbered {number} are on different nets"),
                Es => format!("los pads con el número {number} están en redes distintas"),
                De => format!("die Pads mit der Nummer {number} liegen auf verschiedenen Netzen"),
                Fr => format!("les pastilles numérotées {number} sont sur des réseaux différents"),
                It => format!("i pad numerati {number} sono su reti diverse"),
                Ja => format!("番号 {number} のパッドが異なるネットに接続されています"),
                Zh => format!("编号为 {number} 的焊盘位于不同的网络上"),
                Pt => format!("as almofadas com o número {number} estão em redes diferentes"),
            },
            RelinkFact::MissingPads { numbers } => match language {
                En => format!("the master has no pad {numbers}"),
                Es => format!("el maestro no tiene el pad {numbers}"),
                De => format!("die Vorlage hat kein Pad {numbers}"),
                Fr => format!("le modèle n'a pas la pastille {numbers}"),
                It => format!("il modello non ha il pad {numbers}"),
                Ja => format!("マスターにパッド {numbers} がありません"),
                Zh => format!("主库封装没有焊盘 {numbers}"),
                Pt => format!("o mestre não tem a almofada {numbers}"),
            },
            RelinkFact::PadCounts { before, after } => match language {
                En => format!("{before} pads before, {after} after"),
                Es => format!("{before} pads antes, {after} después"),
                De => format!("{before} Pads vorher, {after} nachher"),
                Fr => format!("{before} pastilles avant, {after} après"),
                It => format!("{before} pad prima, {after} dopo"),
                Ja => format!("パッド数: 変更前 {before}、変更後 {after}"),
                Zh => format!("焊盘数:之前 {before} 个,之后 {after} 个"),
                Pt => format!("{before} almofadas antes, {after} depois"),
            },
            RelinkFact::GroupLeftOut { name } => match language {
                En => format!("the group {name} was left out: none of its members is in the new footprint"),
                Es => format!("el grupo {name} se dejó fuera: ninguno de sus miembros está en la huella nueva"),
                De => format!("die Gruppe {name} entfällt: keines ihrer Mitglieder ist im neuen Footprint"),
                Fr => format!("le groupe {name} a été écarté : aucun de ses membres n'est dans la nouvelle empreinte"),
                It => format!("il gruppo {name} è stato escluso: nessuno dei suoi membri è nella nuova impronta"),
                Ja => format!("グループ {name} は除外されました。新しいフットプリントにメンバーがありません"),
                Zh => format!("已略去组 {name}:其成员均不在新封装中"),
                Pt => format!("o grupo {name} ficou de fora: nenhum dos seus membros está na pegada nova"),
            },
            RelinkFact::GroupLost { name, lost } => match language {
                En => format!("the group {name} lost {lost} member(s)"),
                Es => format!("el grupo {name} perdió {lost} miembro(s)"),
                De => format!("die Gruppe {name} verlor {lost} Mitglied(er)"),
                Fr => format!("le groupe {name} a perdu {lost} membre(s)"),
                It => format!("il gruppo {name} ha perso {lost} membro/i"),
                Ja => format!("グループ {name} は {lost} 個のメンバーを失いました"),
                Zh => format!("组 {name} 丢失了 {lost} 个成员"),
                Pt => format!("o grupo {name} perdeu {lost} membro(s)"),
            },
            RelinkFact::Mirrored => pick([
                "mirrored for the bottom side",
                "reflejado para la cara inferior",
                "für die Unterseite gespiegelt",
                "reflété pour la face inférieure",
                "specchiato per il lato inferiore",
                "裏面用に反転しました",
                "已为底层镜像",
                "espelhado para a face inferior",
            ]),
            RelinkFact::ZonesKept(zones) => match language {
                En => format!("{zones} zone(s) of the footprint kept as drawn"),
                Es => format!("{zones} zona(s) de la huella se conservan como estaban dibujadas"),
                De => format!("{zones} Zone(n) des Footprints bleiben wie gezeichnet"),
                Fr => format!("{zones} zone(s) de l'empreinte conservée(s) telle(s) que dessinée(s)"),
                It => format!("{zones} zona/e dell'impronta mantenuta/e come disegnata/e"),
                Ja => format!("フットプリントの {zones} 個のゾーンはそのまま保持しました"),
                Zh => format!("封装的 {zones} 个区域保持原样"),
                Pt => format!("{zones} zona(s) da pegada mantida(s) como desenhada(s)"),
            },
            RelinkFact::MasterZonesNotCopied(zones) => match language {
                En => format!(
                    "{zones} zone(s) of the master not copied (their place on the board is not worked out)"
                ),
                Es => format!("{zones} zona(s) del maestro sin copiar (no se calcula su lugar en la placa)"),
                De => format!("{zones} Zone(n) der Vorlage nicht kopiert (ihre Lage auf der Platine wird nicht berechnet)"),
                Fr => format!("{zones} zone(s) du modèle non copiée(s) (leur place sur la carte n'est pas calculée)"),
                It => format!("{zones} zona/e del modello non copiata/e (la loro posizione sulla scheda non viene calcolata)"),
                Ja => format!("マスターの {zones} 個のゾーンはコピーしていません(基板上の位置を計算していません)"),
                Zh => format!("主库封装的 {zones} 个区域未复制(未计算其在电路板上的位置)"),
                Pt => format!("{zones} zona(s) do mestre não copiada(s) (o seu lugar na placa não é calculado)"),
            },
            RelinkFact::MasterGroupsNotCopied(groups) => match language {
                En => format!("{groups} group(s) of the master not copied"),
                Es => format!("{groups} grupo(s) del maestro sin copiar"),
                De => format!("{groups} Gruppe(n) der Vorlage nicht kopiert"),
                Fr => format!("{groups} groupe(s) du modèle non copié(s)"),
                It => format!("{groups} gruppo/i del modello non copiato/i"),
                Ja => format!("マスターの {groups} 個のグループはコピーしていません"),
                Zh => format!("主库封装的 {groups} 个组未复制"),
                Pt => format!("{groups} grupo(s) do mestre não copiado(s)"),
            },
            RelinkFact::ModelNotFlipped => pick([
                "the 3D model of the master was not flipped for the bottom side",
                "el modelo 3D del maestro no se volteó para la cara inferior",
                "das 3D-Modell der Vorlage wurde für die Unterseite nicht gedreht",
                "le modèle 3D du modèle n'a pas été retourné pour la face inférieure",
                "il modello 3D del modello non è stato ribaltato per il lato inferiore",
                "マスターの 3D モデルは裏面用に反転していません",
                "主库封装的 3D 模型未针对底层翻转",
                "o modelo 3D do mestre não foi virado para a face inferior",
            ]),
        }
    }
}

/// Joins facts into the detail line of an item, in the given language.
pub fn detail_text(facts: &[RelinkFact], language: Language) -> String {
    facts
        .iter()
        .map(|f| f.text(language))
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_fact() -> Vec<RelinkFact> {
        vec![
            RelinkFact::MasterOnBottom,
            RelinkFact::OtherFormat,
            RelinkFact::NewerMaster {
                master: 9,
                board: 8,
            },
            RelinkFact::DifferentNets { number: "7".into() },
            RelinkFact::MissingPads {
                numbers: "1, 2".into(),
            },
            RelinkFact::PadCounts {
                before: 4,
                after: 5,
            },
            RelinkFact::GroupLeftOut { name: "G".into() },
            RelinkFact::GroupLost {
                name: "G".into(),
                lost: 3,
            },
            RelinkFact::Mirrored,
            RelinkFact::ZonesKept(2),
            RelinkFact::MasterZonesNotCopied(2),
            RelinkFact::MasterGroupsNotCopied(2),
            RelinkFact::ModelNotFlipped,
        ]
    }

    #[test]
    fn every_fact_is_said_in_every_language_and_the_data_survives() {
        for fact in every_fact() {
            let english = fact.text(Language::En);
            for language in Language::ALL {
                let text = fact.text(language);
                assert!(!text.is_empty());
                if language != Language::En {
                    assert_ne!(text, english, "{fact:?} {language:?}");
                }
                // every number or name given to the fact is in the text
                match &fact {
                    RelinkFact::NewerMaster { .. } => {
                        assert!(text.contains('9') && text.contains('8'))
                    }
                    RelinkFact::DifferentNets { number } => assert!(text.contains(number.as_str())),
                    RelinkFact::MissingPads { numbers } => assert!(text.contains(numbers.as_str())),
                    RelinkFact::PadCounts { .. } => {
                        assert!(text.contains('4') && text.contains('5'))
                    }
                    RelinkFact::GroupLeftOut { name } => assert!(text.contains(name.as_str())),
                    RelinkFact::GroupLost { name, .. } => assert!(text.contains(name.as_str())),
                    RelinkFact::ZonesKept(_)
                    | RelinkFact::MasterZonesNotCopied(_)
                    | RelinkFact::MasterGroupsNotCopied(_) => assert!(text.contains('2')),
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn the_english_text_is_the_one_the_relink_always_used() {
        assert_eq!(
            RelinkFact::PadCounts {
                before: 2,
                after: 3
            }
            .text(Language::En),
            "2 pads before, 3 after"
        );
        assert_eq!(
            detail_text(
                &[RelinkFact::Mirrored, RelinkFact::ZonesKept(1)],
                Language::En
            ),
            "mirrored for the bottom side; 1 zone(s) of the footprint kept as drawn"
        );
    }
}
