// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/ai_codes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The diagnostic codes of the bounded assistance, `PHOENIX-AI-<NNN>`, with their titles in the
//! eight languages of the suite.

use eh3d_phoenix_rules::Lang;

/// The assistance is off: the provider of the settings is `off`, so nothing is sent.
pub const ASSISTANCE_OFF: &str = "PHOENIX-AI-001";
/// The operation was not confirmed with the code of its payload, so nothing is sent.
pub const NOT_CONFIRMED: &str = "PHOENIX-AI-002";
/// The payload is larger than its limit.
pub const PAYLOAD_TOO_LARGE: &str = "PHOENIX-AI-003";
/// The provider could not be started, or it ended with an error.
pub const PROVIDER_FAILED: &str = "PHOENIX-AI-004";
/// The provider took longer than its time limit.
pub const PROVIDER_TIMEOUT: &str = "PHOENIX-AI-005";
/// The reply is too large, is not in the format or asks for something that is not allowed.
pub const REPLY_REFUSED: &str = "PHOENIX-AI-006";
/// An option or a line of the settings is not valid.
pub const OPTION_INVALID: &str = "PHOENIX-AI-007";
/// The file of the key cannot be used.
pub const KEY_UNUSABLE: &str = "PHOENIX-AI-008";
/// The board to summarise cannot be read.
pub const INPUT_UNREADABLE: &str = "PHOENIX-AI-009";
/// The proposal or the log cannot be written.
pub const OUTPUT_FAILED: &str = "PHOENIX-AI-010";

/// Code, then the title in English, Spanish, German, French, Italian, Japanese, Chinese and
/// European Portuguese.
pub const TITLES: &[(&str, [&str; 8])] = &[
    (
        ASSISTANCE_OFF,
        [
            "The assistance is off; nothing is sent",
            "La asistencia está apagada; no se envía nada",
            "Die Assistenz ist aus; es wird nichts gesendet",
            "L'assistance est désactivée ; rien n'est envoyé",
            "L'assistenza è spenta; non viene inviato nulla",
            "アシスタンスはオフです。何も送信されません",
            "辅助功能已关闭；不会发送任何内容",
            "A assistência está desligada; nada é enviado",
        ],
    ),
    (
        NOT_CONFIRMED,
        [
            "The operation is not confirmed; nothing is sent",
            "La operación no está confirmada; no se envía nada",
            "Der Vorgang ist nicht bestätigt; es wird nichts gesendet",
            "L'opération n'est pas confirmée ; rien n'est envoyé",
            "L'operazione non è confermata; non viene inviato nulla",
            "操作が確認されていません。何も送信されません",
            "操作未确认；不会发送任何内容",
            "A operação não está confirmada; nada é enviado",
        ],
    ),
    (
        PAYLOAD_TOO_LARGE,
        [
            "The data to send is larger than its limit",
            "Los datos a enviar superan su límite",
            "Die zu sendenden Daten sind größer als ihr Grenzwert",
            "Les données à envoyer dépassent leur limite",
            "I dati da inviare superano il loro limite",
            "送信するデータが上限を超えています",
            "要发送的数据超过其限制",
            "Os dados a enviar excedem o seu limite",
        ],
    ),
    (
        PROVIDER_FAILED,
        [
            "The provider could not be used",
            "No se pudo usar el proveedor",
            "Der Anbieter konnte nicht verwendet werden",
            "Le fournisseur n'a pas pu être utilisé",
            "Non è stato possibile usare il fornitore",
            "プロバイダーを使用できませんでした",
            "无法使用提供方",
            "Não foi possível usar o fornecedor",
        ],
    ),
    (
        PROVIDER_TIMEOUT,
        [
            "The provider took longer than its time limit",
            "El proveedor tardó más que su límite de tiempo",
            "Der Anbieter hat länger als sein Zeitlimit gebraucht",
            "Le fournisseur a dépassé sa limite de temps",
            "Il fornitore ha superato il suo limite di tempo",
            "プロバイダーが制限時間を超えました",
            "提供方超过了时间限制",
            "O fornecedor excedeu o seu limite de tempo",
        ],
    ),
    (
        REPLY_REFUSED,
        [
            "The reply is refused",
            "Se rechaza la respuesta",
            "Die Antwort wird abgelehnt",
            "La réponse est refusée",
            "La risposta è rifiutata",
            "応答は拒否されました",
            "回复被拒绝",
            "A resposta é recusada",
        ],
    ),
    (
        OPTION_INVALID,
        [
            "An option or a setting of the assistance is not valid",
            "Una opción o un ajuste de la asistencia no es válido",
            "Eine Option oder Einstellung der Assistenz ist ungültig",
            "Une option ou un réglage de l'assistance n'est pas valide",
            "Un'opzione o un'impostazione dell'assistenza non è valida",
            "アシスタンスのオプションまたは設定が不正です",
            "辅助功能的某个选项或设置无效",
            "Uma opção ou definição da assistência não é válida",
        ],
    ),
    (
        KEY_UNUSABLE,
        [
            "The file of the key cannot be used",
            "No se puede usar el archivo de la clave",
            "Die Schlüsseldatei kann nicht verwendet werden",
            "Le fichier de la clé ne peut pas être utilisé",
            "Il file della chiave non può essere usato",
            "キーのファイルを使用できません",
            "无法使用密钥文件",
            "Não é possível usar o ficheiro da chave",
        ],
    ),
    (
        INPUT_UNREADABLE,
        [
            "The board to summarise cannot be read",
            "No se puede leer la placa que se resume",
            "Die zusammenzufassende Platine kann nicht gelesen werden",
            "La carte à résumer ne peut pas être lue",
            "La scheda da riassumere non può essere letta",
            "要要約する基板を読み取れません",
            "无法读取要汇总的电路板",
            "Não é possível ler a placa a resumir",
        ],
    ),
    (
        OUTPUT_FAILED,
        [
            "The proposal or the log could not be written",
            "No se pudo escribir la propuesta o el registro",
            "Der Vorschlag oder das Protokoll konnte nicht geschrieben werden",
            "La proposition ou le journal n'a pas pu être écrit",
            "Non è stato possibile scrivere la proposta o il registro",
            "提案またはログを書き込めませんでした",
            "无法写入建议或日志",
            "Não foi possível escrever a proposta ou o registo",
        ],
    ),
];

/// The title of a code in a language; empty for a code that is not in the table.
pub fn title(code: &str, lang: Lang) -> &'static str {
    let column = Lang::ALL.iter().position(|l| *l == lang).unwrap_or(0);
    TITLES
        .iter()
        .find(|(c, _)| *c == code)
        .map_or("", |(_, row)| row[column])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_is_numbered_in_order_and_has_a_title_in_each_language() {
        for (i, (code, row)) in TITLES.iter().enumerate() {
            assert_eq!(*code, format!("PHOENIX-AI-{:03}", i + 1));
            for text in &row[1..] {
                assert!(!text.is_empty(), "{code}");
                assert_ne!(*text, row[0], "{code}");
            }
        }
        assert_eq!(title("PHOENIX-AI-999", Lang::En), "");
    }

    #[test]
    fn the_documented_table_has_every_code_of_this_module() {
        let doc = include_str!("../../../docs/ERROR_CODES.md");
        for (code, row) in TITLES {
            let translated = doc
                .lines()
                .filter(|l| l.starts_with(&format!("| {code} |")))
                .any(|l| row.iter().all(|t| l.contains(t)));
            assert!(translated, "{code} is not in the table of the languages");
        }
    }
}
