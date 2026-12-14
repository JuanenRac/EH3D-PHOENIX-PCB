// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/command_notices.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What must not be missed in the answer of a command run from the window: the pads of an ODB++
//! board whose shape is approximated (`PHOENIX-GBR-021`, with their list) and the limit of the
//! settings that stopped the deduction of the nets (`PHOENIX-GBR-027`). The answer of a command is
//! long and the window shows a few lines of it, so these two are shown apart, in the language of
//! the window. Only the text answer is read, not the JSON of `--json`.

use eh3d_view::texts::Lang;

/// The line that opens the list of approximated pads in the answer of `odb-import`.
const LIST_HEAD: &str = "approximated pads ";
/// The start of every key of the settings that can stop the deduction of the nets.
const NET_LIMIT: &str = "odb_board_net_max_";
/// The code of the deduction of nets that stopped.
const NET_STOPPED: &str = "PHOENIX-GBR-027";
/// The settings file that holds the limits of the ODB++ import.
pub const NET_LIMIT_FILE: &str = "gerber_import.cfg";
/// The most pads of the list that are kept.
const MAX_LIST: usize = 1000;

/// What a command answered that has to be seen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandNotices {
    /// How many pads have an approximated shape.
    pub approximated: usize,
    /// The pads, as the answer lists them, at most a thousand.
    pub pads: Vec<String>,
    /// The key of the limit that stopped the deduction of the nets.
    pub net_limit: Option<String>,
}

impl CommandNotices {
    /// Nothing to show.
    pub fn is_empty(&self) -> bool {
        self.approximated == 0 && self.net_limit.is_none()
    }

    /// The warning of the approximated pads.
    pub fn approximated_text(&self, lang: Lang) -> String {
        let words = match lang {
            Lang::En => "Pads with an approximated shape (PHOENIX-GBR-021), check them before manufacturing",
            Lang::Es => "Pads con forma aproximada (PHOENIX-GBR-021), revíselos antes de fabricar",
            Lang::De => "Pads mit angenäherter Form (PHOENIX-GBR-021), vor der Fertigung prüfen",
            Lang::Fr => "Pastilles à la forme approchée (PHOENIX-GBR-021), à vérifier avant fabrication",
            Lang::It => "Piazzole con forma approssimata (PHOENIX-GBR-021), da controllare prima della produzione",
            Lang::Ja => "形状を近似したパッド (PHOENIX-GBR-021)。製造前に確認してください",
            Lang::Zh => "形状为近似的焊盘 (PHOENIX-GBR-021)，制造前请检查",
            Lang::Pt => "Pastilhas com forma aproximada (PHOENIX-GBR-021), verifique-as antes do fabrico",
        };
        format!("{words}: {}", self.approximated)
    }

    /// The warning of the nets that were not deduced, with the key of the limit; empty when the
    /// deduction did not stop.
    pub fn net_limit_text(&self, lang: Lang) -> String {
        let Some(key) = &self.net_limit else {
            return String::new();
        };
        let words = match lang {
            Lang::En => "No track, via or zone was given a net (PHOENIX-GBR-027). Raise this limit in the settings and run the command again",
            Lang::Es => "Ninguna pista, vía ni zona recibió red (PHOENIX-GBR-027). Suba este límite en los ajustes y ejecute de nuevo la orden",
            Lang::De => "Keine Leiterbahn, Durchkontaktierung oder Zone erhielt ein Netz (PHOENIX-GBR-027). Diese Grenze in den Optionen erhöhen und den Befehl erneut ausführen",
            Lang::Fr => "Aucune piste, aucun via ni aucune zone n'a reçu de net (PHOENIX-GBR-027). Augmentez cette limite dans les réglages et relancez la commande",
            Lang::It => "Nessuna pista, via o zona ha ricevuto una net (PHOENIX-GBR-027). Aumentare questo limite nelle opzioni ed eseguire di nuovo il comando",
            Lang::Ja => "どの配線、ビア、ゾーンにもネットが付きませんでした (PHOENIX-GBR-027)。設定でこの上限を上げて、もう一度実行してください",
            Lang::Zh => "没有任何走线、过孔或覆铜获得网络 (PHOENIX-GBR-027)。请在设置中提高此上限，然后重新运行命令",
            Lang::Pt => "Nenhuma pista, via ou zona recebeu uma rede (PHOENIX-GBR-027). Aumente este limite nas definições e execute de novo o comando",
        };
        format!("{words}: {key}")
    }

    /// The name of the button that opens the settings file of the limit.
    pub fn open_settings_text(lang: Lang) -> &'static str {
        match lang {
            Lang::En => "Open the settings of the limit",
            Lang::Es => "Abrir los ajustes del límite",
            Lang::De => "Optionen der Grenze öffnen",
            Lang::Fr => "Ouvrir les réglages de la limite",
            Lang::It => "Apri le opzioni del limite",
            Lang::Ja => "上限の設定を開く",
            Lang::Zh => "打开该上限的设置",
            Lang::Pt => "Abrir as definições do limite",
        }
    }
}

/// Reads the answer of a command.
pub fn notices_of(answer: &str) -> CommandNotices {
    let mut found = CommandNotices::default();
    let mut lines = answer.lines().peekable();
    while let Some(line) = lines.next() {
        if line.contains(NET_STOPPED) {
            if let Some(at) = line.find(NET_LIMIT) {
                let key: String = line[at..]
                    .chars()
                    .take_while(|c| c.is_ascii_lowercase() || *c == '_')
                    .collect();
                found.net_limit = Some(key);
            }
        }
        let count = line
            .strip_prefix(LIST_HEAD)
            .and_then(|rest| rest.strip_suffix(':'))
            .and_then(|n| n.parse::<usize>().ok());
        if let Some(count) = count {
            found.approximated = count;
            while let Some(pad) = lines.peek().and_then(|l| l.strip_prefix("  ")) {
                if found.pads.len() < MAX_LIST {
                    found.pads.push(pad.to_owned());
                }
                lines.next();
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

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

    const ANSWER: &str = "Exit code: 1\nboard written to b.json: 2 layers\nboard notes 2:\n  warning PHOENIX-GBR-021 a symbol has no shape: pads with an approximated shape: 2\n  warning PHOENIX-GBR-027 the nets stopped: more steps than odb_board_net_max_steps; no track, via or zone was given a net\napproximated pads 2:\n  U1.1 (symbol hex120): rectangle\n  U1.2 (symbol hex120): rectangle\n";

    #[test]
    fn the_list_of_approximated_pads_and_the_limit_are_found() {
        let found = notices_of(ANSWER);
        assert_eq!(found.approximated, 2);
        assert_eq!(found.pads.len(), 2);
        assert_eq!(found.pads[0], "U1.1 (symbol hex120): rectangle");
        assert_eq!(found.net_limit.as_deref(), Some("odb_board_net_max_steps"));
        assert!(!found.is_empty());
    }

    #[test]
    fn an_answer_with_neither_has_nothing_to_show() {
        let found = notices_of("Exit code: 0\nboard notes 0:\nodb_board_net_max_steps = 5\n");
        assert!(found.is_empty());
        assert!(found.net_limit_text(Lang::En).is_empty());
    }

    #[test]
    fn a_long_list_is_cut_but_counted_whole() {
        let mut answer = String::from("approximated pads 1500:\n");
        for n in 0..1500 {
            answer.push_str(&format!("  U1.{n} (symbol a): b\n"));
        }
        let found = notices_of(&answer);
        assert_eq!(found.approximated, 1500);
        assert_eq!(found.pads.len(), MAX_LIST);
    }

    #[test]
    fn every_notice_is_in_the_eight_languages() {
        let found = notices_of(ANSWER);
        let mut texts = std::collections::BTreeSet::new();
        for lang in LANGS {
            let pads = found.approximated_text(lang);
            assert!(
                pads.contains("PHOENIX-GBR-021") && pads.ends_with(": 2"),
                "{lang:?}"
            );
            let nets = found.net_limit_text(lang);
            assert!(nets.contains("PHOENIX-GBR-027"), "{lang:?}");
            assert!(nets.ends_with("odb_board_net_max_steps"), "{lang:?}");
            texts.insert(pads);
            texts.insert(nets);
            assert!(!CommandNotices::open_settings_text(lang).is_empty());
        }
        assert_eq!(texts.len(), 16);
    }
}
