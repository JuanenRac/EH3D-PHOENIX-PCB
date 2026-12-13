// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/notice.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What the reader never reads, in the eight languages (en, es, de, fr, it, ja, zh, pt), so that
//! the command and the window can say it every time a board is opened. The English column is the
//! list of `docs/ALTIUM.md`; a test keeps the two together.

/// What a `.PcbDoc` can hold that is never carried into the board, in the order of the document.
/// Each row has the eight languages.
pub const NOT_READ: [[&str; 8]; 9] = [
    [
        "texts other than the reference and the comment of each part",
        "textos que no sean la referencia y el comentario de cada pieza",
        "Texte außer der Referenz und dem Kommentar jedes Bauteils",
        "textes autres que la référence et le commentaire de chaque composant",
        "testi diversi dal riferimento e dal commento di ogni componente",
        "各部品の参照名とコメント以外のテキスト",
        "除各元件的位号和注释以外的文本",
        "textos que não sejam a referência e o comentário de cada peça",
    ],
    [
        "dimensions",
        "cotas",
        "Bemaßungen",
        "cotes",
        "quote",
        "寸法",
        "尺寸标注",
        "cotas",
    ],
    [
        "design rules (every pour gets a clearance of 0.254 mm)",
        "reglas de diseño (cada zona recibe una separación de 0.254 mm)",
        "Entwurfsregeln (jede Fläche erhält einen Abstand von 0.254 mm)",
        "règles de conception (chaque zone reçoit un dégagement de 0.254 mm)",
        "regole di progetto (ogni zona riceve una distanza di 0.254 mm)",
        "設計ルール（各ゾーンのクリアランスは 0.254 mm になります）",
        "设计规则（每个铜区的间距都设为 0.254 mm）",
        "regras de projeto (cada zona recebe um afastamento de 0.254 mm)",
    ],
    [
        "net classes and differential pairs",
        "clases de redes y pares diferenciales",
        "Netzklassen und Differenzialpaare",
        "classes de réseaux et paires différentielles",
        "classi di reti e coppie differenziali",
        "ネットクラスと差動ペア",
        "网络类和差分对",
        "classes de redes e pares diferenciais",
    ],
    [
        "solder mask and paste layers and their expansions",
        "capas de máscara y de pasta y sus expansiones",
        "Lötstopp- und Pastenlagen und ihre Erweiterungen",
        "couches de vernis épargne et de pâte et leurs expansions",
        "strati di solder mask e di pasta e le loro espansioni",
        "ソルダーマスク層とペースト層、およびそれらの拡張量",
        "阻焊层和锡膏层及其扩展量",
        "camadas de máscara e de pasta e as suas expansões",
    ],
    [
        "the negative copper of internal planes",
        "el cobre negativo de los planos internos",
        "das negative Kupfer der Innenlagen-Ebenen",
        "le cuivre négatif des plans internes",
        "il rame negativo dei piani interni",
        "内層プレーンのネガティブ銅箔",
        "内电层的负片铜",
        "o cobre negativo dos planos internos",
    ],
    [
        "mechanical layers and keep-outs",
        "capas mecánicas y zonas de exclusión",
        "mechanische Lagen und Sperrbereiche",
        "couches mécaniques et zones d'exclusion",
        "strati meccanici e aree di esclusione",
        "メカニカル層と禁止領域",
        "机械层和禁布区",
        "camadas mecânicas e zonas de exclusão",
    ],
    [
        "3D bodies and models of the parts",
        "cuerpos y modelos 3D de las piezas",
        "3D-Körper und Modelle der Bauteile",
        "corps et modèles 3D des composants",
        "corpi e modelli 3D dei componenti",
        "部品の 3D ボディとモデル",
        "元件的 3D 实体和模型",
        "corpos e modelos 3D das peças",
    ],
    [
        "the filled copper of the pours and their thermal reliefs (the pours are filled again)",
        "el cobre relleno de las zonas y sus alivios térmicos (las zonas se rellenan de nuevo)",
        "das gefüllte Kupfer der Flächen und ihre Wärmefallen (die Flächen werden neu gefüllt)",
        "le cuivre rempli des zones et leurs thermiques (les zones sont remplies de nouveau)",
        "il rame riempito delle zone e i loro relief termici (le zone vengono riempite di nuovo)",
        "ゾーンの塗りつぶし銅箔とサーマルリリーフ（ゾーンは再度塗りつぶされます）",
        "铜区的填充铜箔及其热焊盘（铜区会重新填充）",
        "o cobre preenchido das zonas e os seus alívios térmicos (as zonas são preenchidas de novo)",
    ],
];

/// The line that comes before the list, in the eight languages.
pub const NOT_READ_TITLE: [&str; 8] = [
    "What the reader of Altium boards does not read:",
    "Lo que el lector de placas de Altium no lee:",
    "Was der Leser für Altium-Platinen nicht liest:",
    "Ce que le lecteur de cartes Altium ne lit pas :",
    "Ciò che il lettore delle schede Altium non legge:",
    "Altium 基板リーダが読み込まないもの:",
    "Altium 电路板读取器不读取的内容：",
    "O que o leitor de placas do Altium não lê:",
];

/// The list of what is not read, in the language of column `column` of the tables (0 is English,
/// a column past the last is English too).
pub fn not_read_lines(column: usize) -> Vec<&'static str> {
    let column = if column < 8 { column } else { 0 };
    NOT_READ.iter().map(|row| row[column]).collect()
}

/// The line before the list, in the language of column `column`.
pub fn not_read_title(column: usize) -> &'static str {
    NOT_READ_TITLE[if column < 8 { column } else { 0 }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_is_in_the_eight_languages_and_is_not_a_copy_of_the_english_one() {
        for row in NOT_READ {
            for (column, text) in row.iter().enumerate() {
                assert!(!text.is_empty() && *text == text.trim());
                // short words such as "dimensions" may be written alike
                if column > 0 && row[0].len() > 12 {
                    assert_ne!(*text, row[0]);
                }
            }
        }
        assert_eq!(not_read_lines(1).len(), NOT_READ.len());
        assert_eq!(not_read_lines(99), not_read_lines(0));
        assert_eq!(not_read_title(99), NOT_READ_TITLE[0]);
    }

    #[test]
    fn the_document_lists_what_the_reader_does_not_read_in_the_same_words() {
        // a checkout with CRLF line ends must read the same as one with LF
        let doc = include_str!("../../../docs/ALTIUM.md").replace("\r\n", "\n");
        for row in NOT_READ {
            assert!(doc.contains(&format!("- {}\n", row[0])), "{}", row[0]);
        }
    }
}
