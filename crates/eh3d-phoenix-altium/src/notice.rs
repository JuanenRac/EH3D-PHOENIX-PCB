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

/// The same for a schematic sheet (`.SchDoc`).
pub const NOT_READ_SCHEMATIC: [[&str; 8]; 7] = [
    [
        "drawings, shapes and free texts",
        "dibujos, formas y textos sueltos",
        "Zeichnungen, Formen und freie Texte",
        "dessins, formes et textes libres",
        "disegni, forme e testi liberi",
        "図形、形状、自由テキスト",
        "绘图、图形和自由文本",
        "desenhos, formas e textos soltos",
    ],
    [
        "the look of the symbols (only their pins are kept)",
        "el aspecto de los símbolos (solo se conservan sus pines)",
        "das Aussehen der Symbole (nur ihre Pins bleiben)",
        "l'apparence des symboles (seules leurs broches sont conservées)",
        "l'aspetto dei simboli (restano solo i pin)",
        "シンボルの外観（ピンのみ保持されます）",
        "元件符号的外观（仅保留引脚）",
        "o aspeto dos símbolos (só se mantêm os pinos)",
    ],
    [
        "parameters other than the value and the comment",
        "parámetros que no sean el valor y el comentario",
        "Parameter außer Wert und Kommentar",
        "paramètres autres que la valeur et le commentaire",
        "parametri diversi dal valore e dal commento",
        "値とコメント以外のパラメータ",
        "除数值和注释以外的参数",
        "parâmetros que não sejam o valor e o comentário",
    ],
    [
        "the names of the footprints and other models of the parts",
        "los nombres de las huellas y de otros modelos de las piezas",
        "die Namen der Footprints und anderer Modelle der Bauteile",
        "les noms des empreintes et des autres modèles des composants",
        "i nomi delle impronte e degli altri modelli dei componenti",
        "部品のフットプリントなどのモデル名",
        "元件的封装及其他模型名称",
        "os nomes das pegadas e de outros modelos das peças",
    ],
    [
        "sheet symbols and the sheets they show",
        "los símbolos de hoja y las hojas que muestran",
        "Blattsymbole und die von ihnen gezeigten Blätter",
        "les symboles de feuille et les feuilles qu'ils montrent",
        "i simboli di foglio e i fogli che mostrano",
        "シートシンボルとその参照先シート",
        "图纸符号及其所示图纸",
        "os símbolos de folha e as folhas que mostram",
    ],
    [
        "buses and signal harnesses",
        "buses y mazos de señales",
        "Busse und Signalbündel",
        "bus et faisceaux de signaux",
        "bus e fasci di segnali",
        "バスと信号ハーネス",
        "总线和信号线束",
        "barramentos e feixes de sinais",
    ],
    [
        "rules, directives and the marks of pins without a connection",
        "reglas, directivas y las marcas de pines sin conexión",
        "Regeln, Direktiven und die Markierungen unverbundener Pins",
        "règles, directives et marques des broches non connectées",
        "regole, direttive e i contrassegni dei pin non collegati",
        "ルール、ディレクティブ、未接続ピンのマーク",
        "规则、指示以及不连接引脚的标记",
        "regras, diretivas e as marcas de pinos sem ligação",
    ],
];

/// The same for a footprint library (`.PcbLib`).
pub const NOT_READ_LIBRARY: [[&str; 8]; 3] = [
    [
        "everything of a footprint that is not a pad: lines, arcs, fills, areas, texts and vias",
        "todo lo de una huella que no sea un pad: líneas, arcos, rellenos, áreas, textos y vías",
        "alles an einem Footprint außer den Pads: Linien, Bögen, Füllungen, Flächen, Texte und Durchkontaktierungen",
        "tout ce qui n'est pas une pastille dans une empreinte : lignes, arcs, remplissages, zones, textes et vias",
        "tutto ciò che in un'impronta non è una piazzola: linee, archi, riempimenti, aree, testi e via",
        "フットプリントのパッド以外のすべて：線、円弧、塗り、領域、テキスト、ビア",
        "封装中焊盘以外的一切：线、圆弧、填充、区域、文本和过孔",
        "tudo o que numa pegada não é um pad: linhas, arcos, preenchimentos, áreas, textos e vias",
    ],
    [
        "3D bodies and models of the footprints",
        "cuerpos y modelos 3D de las huellas",
        "3D-Körper und Modelle der Footprints",
        "corps et modèles 3D des empreintes",
        "corpi e modelli 3D delle impronte",
        "フットプリントの 3D ボディとモデル",
        "封装的 3D 实体和模型",
        "corpos e modelos 3D das pegadas",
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
];

/// The line that comes before the list, in the eight languages.
pub const NOT_READ_TITLE: [&str; 8] = [
    "What the reader of Altium files does not read:",
    "Lo que el lector de ficheros de Altium no lee:",
    "Was der Leser für Altium-Dateien nicht liest:",
    "Ce que le lecteur de fichiers Altium ne lit pas :",
    "Ciò che il lettore dei file Altium non legge:",
    "Altium ファイルリーダが読み込まないもの:",
    "Altium 文件读取器不读取的内容：",
    "O que o leitor de ficheiros do Altium não lê:",
];

/// The list of what is not read, in the language of column `column` of the tables (0 is English,
/// a column past the last is English too).
pub fn not_read_lines(column: usize) -> Vec<&'static str> {
    lines_of(&NOT_READ, column)
}

/// [`not_read_lines`] of a schematic sheet.
pub fn schematic_not_read_lines(column: usize) -> Vec<&'static str> {
    lines_of(&NOT_READ_SCHEMATIC, column)
}

/// [`not_read_lines`] of a footprint library.
pub fn library_not_read_lines(column: usize) -> Vec<&'static str> {
    lines_of(&NOT_READ_LIBRARY, column)
}

fn lines_of(table: &[[&'static str; 8]], column: usize) -> Vec<&'static str> {
    let column = if column < 8 { column } else { 0 };
    table.iter().map(|row| row[column]).collect()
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
        for row in NOT_READ
            .into_iter()
            .chain(NOT_READ_SCHEMATIC)
            .chain(NOT_READ_LIBRARY)
        {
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
        for row in NOT_READ
            .into_iter()
            .chain(NOT_READ_SCHEMATIC)
            .chain(NOT_READ_LIBRARY)
        {
            assert!(doc.contains(&format!("- {}\n", row[0])), "{}", row[0]);
        }
    }
}
