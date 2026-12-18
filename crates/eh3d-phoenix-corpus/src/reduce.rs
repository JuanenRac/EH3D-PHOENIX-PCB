// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-corpus/src/reduce.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The case reducer: from a file on which a command fails, a smaller file on which it fails in
//! the same way, with the names that identify a real project taken out.
//!
//! The reducer knows nothing about formats. It is given a test, a function of the bytes of a
//! candidate that says whether the failure is still the same, and it works on text in three
//! stages, each of which keeps a change only when the test still says "the same":
//!
//! 1. lines are taken out in chunks, halving the chunk until single lines (delta debugging);
//! 2. every quoted text is replaced by a neutral one (`s1`, `s2`, ...), first all at once and, if
//!    that changes the failure, one text at a time;
//! 3. every number is cut to its integer part, first all at once and then not at all (a number
//!    that the failure needs stays as it is).
//!
//! The test runs at most `max_runs` times. A file that is not UTF-8 is not reduced (the lines of a
//! binary file mean nothing). The result is a candidate for a person to read before it is given to
//! anyone: the reducer cannot know that a line it kept is free of what it should not tell, so the
//! geometry that the failure needs is kept, and the report says how many texts and numbers are
//! still in the file.

use std::collections::{BTreeMap, BTreeSet};

/// What a reduction did, in counts only: no text of the file is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reduction {
    /// The reduced file.
    pub bytes: Vec<u8>,
    /// How many times the test was run.
    pub runs: usize,
    /// The lines before and after.
    pub lines: (usize, usize),
    /// The bytes before and after.
    pub sizes: (usize, usize),
    /// Quoted texts that were replaced and quoted texts that were kept.
    pub texts: (usize, usize),
    /// True when every number was cut to its integer part.
    pub numbers_cut: bool,
    /// True when the budget of runs ended the work before it was done.
    pub out_of_runs: bool,
    /// True when the file was not text and so was returned as it is.
    pub not_text: bool,
}

/// The diagnostic codes in a text (`PHOENIX-<AREA>-<NNN>`), without repeats, in order.
pub fn codes_in(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    while let Some(found) = text[start..].find("PHOENIX-") {
        let at = start + found;
        let mut end = at + "PHOENIX-".len();
        while end < bytes.len() && (bytes[end].is_ascii_uppercase() || bytes[end] == b'-') {
            end += 1;
        }
        let digits_from = end;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end > digits_from && bytes[digits_from - 1] == b'-' {
            out.insert(text[at..end].to_owned());
        }
        start = end.max(at + 1);
    }
    out
}

struct Budget<F: FnMut(&[u8]) -> bool> {
    still: F,
    runs: usize,
    max: usize,
}

impl<F: FnMut(&[u8]) -> bool> Budget<F> {
    fn spent(&self) -> bool {
        self.runs >= self.max
    }
    fn test(&mut self, bytes: &[u8]) -> bool {
        if self.spent() {
            return false;
        }
        self.runs += 1;
        (self.still)(bytes)
    }
}

fn join(lines: &[&str]) -> Vec<u8> {
    lines.concat().into_bytes()
}

/// Stage 1: takes lines out while the failure stays the same.
fn reduce_lines<F: FnMut(&[u8]) -> bool>(text: &str, budget: &mut Budget<F>) -> String {
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut chunk = lines.len().div_ceil(2).max(1);
    loop {
        let mut index = 0;
        let mut removed_any = false;
        while index < lines.len() && !budget.spent() {
            let end = (index + chunk).min(lines.len());
            let mut candidate: Vec<&str> = Vec::with_capacity(lines.len());
            candidate.extend_from_slice(&lines[..index]);
            candidate.extend_from_slice(&lines[end..]);
            if !candidate.is_empty() && budget.test(&join(&candidate)) {
                lines = candidate;
                removed_any = true;
            } else {
                index = end;
            }
        }
        if chunk == 1 && !removed_any || budget.spent() {
            break;
        }
        if chunk > 1 {
            chunk = chunk.div_ceil(2);
        }
    }
    lines.concat()
}

/// The quoted texts of `text` (between two `"`, no newline inside), as byte ranges of the inner
/// text.
fn quoted(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let from = i + 1;
            let mut j = from;
            while j < bytes.len() && bytes[j] != b'"' && bytes[j] != b'\n' {
                if bytes[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'"' {
                out.push((from, j));
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Replaces the quoted texts for which `chosen(text)` is true by their neutral names.
fn rename(text: &str, names: &BTreeMap<String, String>, chosen: &BTreeSet<&str>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (from, to) in quoted(text) {
        let inner = &text[from..to];
        out.push_str(&text[last..from]);
        match names.get(inner) {
            Some(neutral) if chosen.contains(inner) => out.push_str(neutral),
            _ => out.push_str(inner),
        }
        last = to;
    }
    out.push_str(&text[last..]);
    out
}

/// Stage 2: neutral names for the quoted texts. Returns the text and how many were replaced and
/// kept.
fn reduce_texts<F: FnMut(&[u8]) -> bool>(
    text: &str,
    budget: &mut Budget<F>,
) -> (String, usize, usize) {
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (from, to) in quoted(text) {
        let inner = &text[from..to];
        if inner.is_empty() || names.contains_key(inner) {
            continue;
        }
        let neutral = format!("s{}", names.len() + 1);
        names.insert(inner.to_owned(), neutral);
    }
    // a text that is already one of the neutral names is not a name of a project
    names.retain(|k, v| k != v);
    let all: BTreeSet<&str> = names.keys().map(String::as_str).collect();
    let everything = rename(text, &names, &all);
    if everything != text && budget.test(everything.as_bytes()) {
        return (everything, names.len(), 0);
    }
    let mut current = text.to_owned();
    let mut done = 0;
    for key in names.keys() {
        let one: BTreeSet<&str> = std::iter::once(key.as_str()).collect();
        let candidate = rename(&current, &names, &one);
        if candidate != current && budget.test(candidate.as_bytes()) {
            current = candidate;
            done += 1;
        }
    }
    let kept = names.len() - done;
    (current, done, kept)
}

/// Stage 3: every number cut to its integer part (`12.345` becomes `12`).
fn cut_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let starts_number = c.is_ascii_digit()
            && (i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_'));
        if starts_number {
            let mut j = i;
            while j < chars.len() && chars[j].is_ascii_digit() {
                out.push(chars[j]);
                j += 1;
            }
            if j + 1 < chars.len() && chars[j] == '.' && chars[j + 1].is_ascii_digit() {
                j += 1;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
            }
            i = j;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// Reduces `input`. `still` says whether a candidate fails in the same way as the input (it is
/// run first on the input itself: when it says no, nothing is reduced and `None` is returned).
/// `max_runs` is the most runs of `still` after that first one.
pub fn reduce<F: FnMut(&[u8]) -> bool>(
    input: &[u8],
    max_runs: usize,
    still: F,
) -> Option<Reduction> {
    let mut budget = Budget {
        still,
        runs: 0,
        max: max_runs.saturating_add(1),
    };
    if !budget.test(input) {
        return None;
    }
    let Ok(text) = std::str::from_utf8(input) else {
        return Some(Reduction {
            bytes: input.to_vec(),
            runs: budget.runs,
            lines: (0, 0),
            sizes: (input.len(), input.len()),
            texts: (0, 0),
            numbers_cut: false,
            out_of_runs: false,
            not_text: true,
        });
    };
    let lines_before = text.split_inclusive('\n').count();
    let smaller = reduce_lines(text, &mut budget);
    let (named, replaced, kept) = reduce_texts(&smaller, &mut budget);
    let cut = cut_numbers(&named);
    let numbers_cut = cut != named && budget.test(cut.as_bytes());
    let result = if numbers_cut { cut } else { named };
    Some(Reduction {
        lines: (lines_before, result.split_inclusive('\n').count()),
        sizes: (input.len(), result.len()),
        bytes: result.into_bytes(),
        runs: budget.runs,
        texts: (replaced, kept),
        numbers_cut,
        out_of_runs: budget.spent(),
        not_text: false,
    })
}

/// The words of the report, in the order of `Lang::ALL`: English, Spanish, German, French,
/// Italian, Japanese, Chinese and European Portuguese. Without review by native speakers.
const WORDS: [[&str; 8]; 7] = [
    [
        "reduced",
        "reducido",
        "reduziert",
        "réduit",
        "ridotto",
        "縮小しました",
        "已缩小",
        "reduzido",
    ],
    [
        "lines", "líneas", "Zeilen", "lignes", "righe", "行", "行", "linhas",
    ],
    [
        "bytes",
        "bytes",
        "Bytes",
        "octets",
        "byte",
        "バイト",
        "字节",
        "bytes",
    ],
    [
        "texts replaced / kept",
        "textos sustituidos / conservados",
        "Texte ersetzt / behalten",
        "textes remplacés / conservés",
        "testi sostituiti / conservati",
        "置換 / 保持したテキスト",
        "已替换 / 保留的文本",
        "textos substituídos / conservados",
    ],
    [
        "numbers cut to their integer part",
        "números cortados a su parte entera",
        "Zahlen auf den ganzzahligen Teil gekürzt",
        "nombres réduits à leur partie entière",
        "numeri ridotti alla parte intera",
        "数値を整数部に切り詰め",
        "数字已截为整数部分",
        "números cortados à parte inteira",
    ],
    [
        "runs of the command",
        "ejecuciones de la orden",
        "Läufe des Befehls",
        "exécutions de la commande",
        "esecuzioni del comando",
        "コマンドの実行回数",
        "命令运行次数",
        "execuções da ordem",
    ],
    [
        "the command does not fail in the same way on this file: nothing was reduced",
        "la orden no falla de la misma forma con este archivo: no se redujo nada",
        "Der Befehl scheitert mit dieser Datei nicht auf dieselbe Weise: nichts wurde reduziert",
        "la commande n'échoue pas de la même façon sur ce fichier : rien n'a été réduit",
        "il comando non fallisce allo stesso modo con questo file: nulla è stato ridotto",
        "このファイルではコマンドが同じ失敗をしません。何も縮小していません",
        "该命令在此文件上不会以同样方式失败：未做任何缩小",
        "a ordem não falha da mesma forma com este ficheiro: nada foi reduzido",
    ],
];

/// The second table of words: the notes at the end of a report.
const NOTES: [[&str; 8]; 3] = [
    [
        "the budget of runs ended before the work was done",
        "el presupuesto de ejecuciones se acabó antes de terminar",
        "das Laufbudget war zu Ende, bevor die Arbeit fertig war",
        "le budget d'exécutions s'est épuisé avant la fin",
        "il budget di esecuzioni è finito prima del termine",
        "処理が終わる前に実行回数の上限に達しました",
        "运行次数预算在完成前已用完",
        "o orçamento de execuções acabou antes de terminar",
    ],
    [
        "the file is not text: it was kept as it is",
        "el archivo no es texto: se conservó tal cual",
        "die Datei ist kein Text: sie blieb unverändert",
        "le fichier n'est pas du texte : il a été gardé tel quel",
        "il file non è testo: è stato lasciato com'è",
        "ファイルはテキストではないため、そのまま残しました",
        "文件不是文本：保持原样",
        "o ficheiro não é texto: ficou como estava",
    ],
    [
        "read the file before you give it to anyone: the geometry that the failure needs is kept",
        "lee el archivo antes de dárselo a nadie: la geometría que necesita el fallo se conserva",
        "Lies die Datei, bevor du sie weitergibst: die Geometrie, die der Fehler braucht, bleibt",
        "lis le fichier avant de le donner : la géométrie dont l'échec a besoin est conservée",
        "leggi il file prima di darlo a qualcuno: la geometria che serve al guasto è conservata",
        "誰かに渡す前にファイルを確認してください。失敗に必要な形状は残してあります",
        "交给他人前请先阅读文件：故障所需的几何数据已保留",
        "lê o ficheiro antes de o dares a alguém: a geometria de que a falha precisa é conservada",
    ],
];

fn column(lang: eh3d_phoenix_rules::Lang) -> usize {
    eh3d_phoenix_rules::Lang::ALL
        .iter()
        .position(|l| *l == lang)
        .unwrap_or(0)
}

/// The report of a reduction in `lang`: counts only, nothing of the file.
pub fn report(r: &Reduction, lang: eh3d_phoenix_rules::Lang) -> String {
    let c = column(lang);
    let mut out = format!(
        "{}: {} {} -> {}, {} {} -> {}\n",
        WORDS[0][c], WORDS[1][c], r.lines.0, r.lines.1, WORDS[2][c], r.sizes.0, r.sizes.1
    );
    out.push_str(&format!("{}: {} / {}\n", WORDS[3][c], r.texts.0, r.texts.1));
    out.push_str(&format!("{}: {}\n", WORDS[4][c], r.numbers_cut));
    out.push_str(&format!("{}: {}\n", WORDS[5][c], r.runs));
    if r.out_of_runs {
        out.push_str(&format!("{}\n", NOTES[0][c]));
    }
    if r.not_text {
        out.push_str(&format!("{}\n", NOTES[1][c]));
    }
    out.push_str(&format!("{}\n", NOTES[2][c]));
    out
}

/// The line that says the command does not fail in the same way on the input.
pub fn not_reproduced(lang: eh3d_phoenix_rules::Lang) -> String {
    format!("{}\n", WORDS[6][column(lang)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_has_counts_and_no_text_of_the_file_in_every_language() {
        let reduced = reduce(b"(net \"SECRET\" 1.5)\n(x)\n", 100, |b| {
            String::from_utf8_lossy(b).contains("(net ")
        })
        .unwrap();
        let mut seen = BTreeSet::new();
        for lang in eh3d_phoenix_rules::Lang::ALL.iter().copied() {
            let text = report(&reduced, lang);
            assert!(!text.contains("SECRET"));
            assert!(text.contains("2 -> 1"), "{text}");
            assert!(!not_reproduced(lang).is_empty());
            seen.insert(text);
        }
        assert_eq!(seen.len(), 8);
    }

    #[test]
    fn codes_are_found_once_each() {
        let text = "error PHOENIX-IO-006: x\nnote PHOENIX-GBR-027 and PHOENIX-IO-006 PHOENIX-X";
        let codes: Vec<String> = codes_in(text).into_iter().collect();
        assert_eq!(codes, ["PHOENIX-GBR-027", "PHOENIX-IO-006"]);
        assert!(codes_in("PHOENIX- 12 phoenix-io-001").is_empty());
    }

    #[test]
    fn the_lines_that_the_failure_does_not_need_go() {
        let input = "a\nb\nBAD\nc\nd\ne\nf\ng\n";
        let reduced = reduce(input.as_bytes(), 200, |bytes| {
            String::from_utf8_lossy(bytes).contains("BAD")
        })
        .unwrap();
        assert_eq!(reduced.bytes, b"BAD\n");
        assert_eq!(reduced.lines, (8, 1));
        assert!(!reduced.out_of_runs);
    }

    #[test]
    fn two_lines_that_are_needed_together_stay_together() {
        let input = "x\nOPEN\ny\nz\nCLOSE\nw\n";
        let reduced = reduce(input.as_bytes(), 200, |b| {
            let t = String::from_utf8_lossy(b);
            t.contains("OPEN") && t.contains("CLOSE")
        })
        .unwrap();
        assert_eq!(reduced.bytes, b"OPEN\nCLOSE\n");
    }

    #[test]
    fn names_and_numbers_are_neutral_when_the_failure_does_not_need_them() {
        let input = "(net \"SECRET_NET\" 12.375)\n(part \"R_ACME\" 4)\n";
        let reduced = reduce(input.as_bytes(), 200, |b| {
            String::from_utf8_lossy(b).contains("(net ")
        })
        .unwrap();
        let text = String::from_utf8(reduced.bytes).unwrap();
        assert_eq!(text, "(net \"s1\" 12)\n");
        assert!(!text.contains("SECRET"));
        assert_eq!(reduced.texts, (1, 0));
        assert!(reduced.numbers_cut);
    }

    #[test]
    fn a_text_or_a_number_that_the_failure_needs_stays() {
        let input = "(net \"KEEP\" 1.5)\n(part \"OTHER\" 7.25)\n";
        let reduced = reduce(input.as_bytes(), 200, |b| {
            let t = String::from_utf8_lossy(b);
            t.contains("\"KEEP\"") && t.contains("1.5")
        })
        .unwrap();
        let text = String::from_utf8(reduced.bytes).unwrap();
        assert_eq!(text, "(net \"KEEP\" 1.5)\n");
        assert_eq!(reduced.texts, (0, 1));
        assert!(!reduced.numbers_cut);
    }

    #[test]
    fn an_input_that_does_not_fail_is_not_reduced() {
        assert!(reduce(b"fine\n", 10, |_| false).is_none());
    }

    #[test]
    fn the_budget_of_runs_stops_the_work() {
        let input: String = (0..64).map(|n| format!("line{n}\n")).collect();
        let reduced = reduce(input.as_bytes(), 3, |b| {
            String::from_utf8_lossy(b).contains("line63")
        })
        .unwrap();
        assert!(reduced.out_of_runs);
        assert!(reduced.runs <= 4);
        assert!(String::from_utf8_lossy(&reduced.bytes).contains("line63"));
    }

    #[test]
    fn a_file_that_is_not_text_is_returned_as_it_is() {
        let input = [0xff, 0xfe, 0x00, 0x10];
        let reduced = reduce(&input, 10, |_| true).unwrap();
        assert!(reduced.not_text);
        assert_eq!(reduced.bytes, input);
    }

    #[test]
    fn the_result_is_the_same_every_time() {
        let input: String = (0..40)
            .map(|n| format!("(item \"n{n}\" {n}.5)\n"))
            .collect();
        let run = || {
            reduce(input.as_bytes(), 500, |b| {
                String::from_utf8_lossy(b).contains("(item \"n17\"")
            })
            .unwrap()
        };
        assert_eq!(run(), run());
    }
}
