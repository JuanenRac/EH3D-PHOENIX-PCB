// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/kicad_relink_text.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines of the report of `phoenix kicad-relink`, said in the eight languages of the suite.

use eh3d_phoenix_kicad::Language;

fn pick(language: Language, t: [&str; 8]) -> String {
    let index = match language {
        Language::En => 0,
        Language::Es => 1,
        Language::De => 2,
        Language::Fr => 3,
        Language::It => 4,
        Language::Ja => 5,
        Language::Zh => 6,
        Language::Pt => 7,
    };
    t[index].to_owned()
}

/// The summary line: footprints replaced, refused and without a master.
pub(crate) fn summary(
    language: Language,
    replaced: usize,
    refused: usize,
    without: usize,
) -> String {
    match language {
        Language::En => format!(
            "{replaced} footprint(s) replaced, {refused} refused, {without} without a master of the same name"
        ),
        Language::Es => format!(
            "{replaced} huella(s) sustituida(s), {refused} rechazada(s), {without} sin maestro del mismo nombre"
        ),
        Language::De => format!(
            "{replaced} Footprint(s) ersetzt, {refused} abgelehnt, {without} ohne Vorlage gleichen Namens"
        ),
        Language::Fr => format!(
            "{replaced} empreinte(s) remplacée(s), {refused} refusée(s), {without} sans modèle du même nom"
        ),
        Language::It => format!(
            "{replaced} impronta/e sostituita/e, {refused} rifiutata/e, {without} senza modello con lo stesso nome"
        ),
        Language::Ja => format!(
            "置換 {replaced} 件、拒否 {refused} 件、同名のマスターなし {without} 件"
        ),
        Language::Zh => format!("已替换 {replaced} 个封装,拒绝 {refused} 个,{without} 个没有同名主库封装"),
        Language::Pt => format!(
            "{replaced} pegada(s) substituída(s), {refused} recusada(s), {without} sem mestre com o mesmo nome"
        ),
    }
}

/// The line of one replaced footprint.
pub(crate) fn replaced_line(language: Language, what: &str, detail: &str) -> String {
    let word = pick(
        language,
        [
            "replaced",
            "sustituida",
            "ersetzt",
            "remplacée",
            "sostituita",
            "置換",
            "已替换",
            "substituída",
        ],
    );
    format!("{word} {what}: {detail}")
}

/// The line with the rule errors before and after.
pub(crate) fn rules_line(language: Language, before: usize, after: usize) -> String {
    match language {
        Language::En => format!("rule errors: {before} before, {after} after"),
        Language::Es => format!("errores de reglas: {before} antes, {after} después"),
        Language::De => format!("Regelfehler: {before} vorher, {after} nachher"),
        Language::Fr => format!("erreurs de règles : {before} avant, {after} après"),
        Language::It => format!("errori di regole: {before} prima, {after} dopo"),
        Language::Ja => format!("ルールエラー: 変更前 {before} 件、変更後 {after} 件"),
        Language::Zh => format!("规则错误:之前 {before} 个,之后 {after} 个"),
        Language::Pt => format!("erros de regras: {before} antes, {after} depois"),
    }
}

/// The detail of a rule that gets worse.
pub(crate) fn worse_detail(language: Language, code: &str, after: usize, before: usize) -> String {
    match language {
        Language::En => format!("{code}: {after} after, {before} before"),
        Language::Es => format!("{code}: {after} después, {before} antes"),
        Language::De => format!("{code}: {after} nachher, {before} vorher"),
        Language::Fr => format!("{code} : {after} après, {before} avant"),
        Language::It => format!("{code}: {after} dopo, {before} prima"),
        Language::Ja => format!("{code}: 変更後 {after} 件、変更前 {before} 件"),
        Language::Zh => format!("{code}:之后 {after} 个,之前 {before} 个"),
        Language::Pt => format!("{code}: {after} depois, {before} antes"),
    }
}

/// The line that says which file was written.
pub(crate) fn written_line(language: Language, target: &str) -> String {
    let word = pick(
        language,
        [
            "written",
            "escrito",
            "geschrieben",
            "écrit",
            "scritto",
            "書き込み",
            "已写入",
            "escrito",
        ],
    );
    format!("{word}: {target}")
}

/// The line that says nothing was written.
pub(crate) fn nothing_written(language: Language) -> String {
    pick(
        language,
        [
            "nothing was written",
            "no se escribió nada",
            "es wurde nichts geschrieben",
            "rien n'a été écrit",
            "non è stato scritto nulla",
            "何も書き込まれませんでした",
            "未写入任何内容",
            "não foi escrito nada",
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_keeps_the_text_of_the_command() {
        assert_eq!(
            summary(Language::En, 1, 2, 3),
            "1 footprint(s) replaced, 2 refused, 3 without a master of the same name"
        );
        assert_eq!(
            rules_line(Language::En, 4, 5),
            "rule errors: 4 before, 5 after"
        );
        assert_eq!(
            worse_detail(Language::En, "C", 2, 1),
            "C: 2 after, 1 before"
        );
        assert_eq!(written_line(Language::En, "x"), "written: x");
        assert_eq!(nothing_written(Language::En), "nothing was written");
        assert_eq!(replaced_line(Language::En, "R1 F", "d"), "replaced R1 F: d");
    }

    #[test]
    fn every_line_differs_from_english_in_the_other_languages_and_keeps_its_numbers() {
        for language in Language::ALL {
            let all = [
                summary(language, 11, 22, 33),
                rules_line(language, 44, 55),
                worse_detail(language, "CODE", 66, 77),
                written_line(language, "out.kicad_pcb"),
                nothing_written(language),
                replaced_line(language, "R1 F", "d"),
            ];
            if language != Language::En {
                let english = [
                    summary(Language::En, 11, 22, 33),
                    rules_line(Language::En, 44, 55),
                    worse_detail(Language::En, "CODE", 66, 77),
                    written_line(Language::En, "out.kicad_pcb"),
                    nothing_written(Language::En),
                    replaced_line(Language::En, "R1 F", "d"),
                ];
                for (text, base) in all.iter().zip(english.iter()) {
                    assert_ne!(text, base, "{language:?}");
                }
            }
            for n in ["11", "22", "33"] {
                assert!(all[0].contains(n), "{language:?} {n}");
            }
            for n in ["44", "55"] {
                assert!(all[1].contains(n));
            }
            assert!(all[3].contains("out.kicad_pcb"));
        }
    }
}
