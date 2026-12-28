// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/libnote.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What a conversion of footprint and symbol libraries changes or leaves out, each with its code and
//! its sentence in the eight languages of the suite (en, es, de, fr, it, ja, zh, pt).

use crate::codes::{APPROXIMATED, LEFT_OUT};

/// Declares the notes: the name, whether the thing is lost or changed and the eight sentences.
macro_rules! notes {
    ($($name:ident, $code:ident, [$($text:literal),+ $(,)?];)+) => {
        /// One kind of change or loss.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        pub enum LibNote {
            $(#[doc = concat!("`", stringify!($name), "`: see its English sentence.")] $name,)+
        }

        impl LibNote {
            /// Every kind, in order.
            pub const ALL: &'static [LibNote] = &[$(LibNote::$name,)+];

            /// [`LEFT_OUT`] or [`APPROXIMATED`].
            pub fn code(self) -> &'static str {
                match self {
                    $(LibNote::$name => $code,)+
                }
            }

            /// The sentences in the order of the languages.
            pub fn texts(self) -> [&'static str; 8] {
                match self {
                    $(LibNote::$name => [$($text),+],)+
                }
            }
        }
    };
}

impl LibNote {
    /// The sentence in the language of a column (0 to 7); English for any other number.
    pub fn text(self, column: usize) -> &'static str {
        let texts = self.texts();
        texts.get(column).copied().unwrap_or(texts[0])
    }
}

notes! {
    Via, LEFT_OUT, ["vias of a footprint are not converted", "no se convierten las vías de una huella", "Vias eines Footprints werden nicht umgewandelt", "les vias d’une empreinte ne sont pas convertis", "i via di un’impronta non vengono convertiti", "フットプリントのビアは変換されません", "不转换封装中的过孔", "os vias de uma pegada não são convertidos"];
    Body3d, LEFT_OUT, ["3D bodies and embedded 3D models are not converted", "no se convierten los cuerpos 3D ni los modelos 3D incrustados", "3D-Körper und eingebettete 3D-Modelle werden nicht umgewandelt", "les corps 3D et les modèles 3D intégrés ne sont pas convertis", "i corpi 3D e i modelli 3D incorporati non vengono convertiti", "3Dボディと埋め込み3Dモデルは変換されません", "不转换3D实体和嵌入的3D模型", "os corpos 3D e os modelos 3D incorporados não são convertidos"];
    Unreadable, LEFT_OUT, ["objects whose record could not be read", "objetos cuyo registro no se pudo leer", "Objekte, deren Datensatz nicht gelesen werden konnte", "objets dont l’enregistrement n’a pas pu être lu", "oggetti il cui record non è stato letto", "レコードを読み取れなかったオブジェクト", "无法读取记录的对象", "objetos cujo registo não pôde ser lido"];
    LayerLeft, LEFT_OUT, ["objects on layers that a footprint has no place for", "objetos en capas que una huella no admite", "Objekte auf Lagen, für die ein Footprint keinen Platz hat", "objets sur des couches sans équivalent dans une empreinte", "oggetti su strati senza posto in un’impronta", "フットプリントに対応する層がないオブジェクト", "位于封装无对应层上的对象", "objetos em camadas sem lugar numa pegada"];
    Mechanical, APPROXIMATED, ["drawing of mechanical layers placed on tDocu", "el dibujo de las capas mecánicas va a tDocu", "Zeichnung der mechanischen Lagen auf tDocu gelegt", "le dessin des couches mécaniques est placé sur tDocu", "il disegno degli strati meccanici va su tDocu", "機械層の図形は tDocu に配置されます", "机械层图形放到 tDocu", "o desenho das camadas mecânicas vai para tDocu"];
    CopperDrawing, APPROXIMATED, ["copper lines or areas of a footprint that are not pads", "líneas o zonas de cobre de una huella que no son pads", "Kupferlinien oder -flächen eines Footprints, die keine Pads sind", "pistes ou zones de cuivre d’une empreinte qui ne sont pas des pastilles", "linee o aree di rame di un’impronta che non sono piazzole", "パッドではないフットプリントの銅パターン", "封装中非焊盘的铜线或铜区", "linhas ou zonas de cobre de uma pegada que não são pads"];
    RegionHoles, LEFT_OUT, ["holes of solid areas are not converted", "no se convierten los huecos de las zonas macizas", "Löcher gefüllter Flächen werden nicht umgewandelt", "les trous des zones pleines ne sont pas convertis", "i fori delle aree piene non vengono convertiti", "塗りつぶし領域の穴は変換されません", "不转换实心区域中的孔", "os furos das zonas preenchidas não são convertidos"];
    RegionCutout, LEFT_OUT, ["cutouts and other special areas are not converted", "no se convierten los recortes ni otras zonas especiales", "Ausschnitte und andere Sonderflächen werden nicht umgewandelt", "les découpes et autres zones spéciales ne sont pas converties", "ritagli e altre aree speciali non vengono convertiti", "切り抜きなどの特殊領域は変換されません", "不转换挖空及其他特殊区域", "recortes e outras zonas especiais não são convertidos"];
    Slot, APPROXIMATED, ["slotted holes written as round holes", "taladros ranurados escritos como taladros redondos", "Langlöcher als runde Bohrungen geschrieben", "trous oblongs écrits comme trous ronds", "fori asolati scritti come fori tondi", "長穴は丸穴として出力されます", "槽形孔写成圆孔", "furos oblongos escritos como furos redondos"];
    SquareHole, APPROXIMATED, ["square holes written as round holes", "taladros cuadrados escritos como redondos", "quadratische Bohrungen als runde geschrieben", "trous carrés écrits comme trous ronds", "fori quadrati scritti come tondi", "角穴は丸穴として出力されます", "方孔写成圆孔", "furos quadrados escritos como redondos"];
    PadShape, APPROXIMATED, ["pad shapes approximated", "formas de pad aproximadas", "Padformen angenähert", "formes de pastille approchées", "forme delle piazzole approssimate", "パッド形状は近似されています", "焊盘形状为近似", "formas de pad aproximadas"];
    PadStack, LEFT_OUT, ["different pad sizes on inner or bottom layers are not kept", "no se conservan los tamaños de pad distintos en capas internas o inferior", "abweichende Padgrößen auf Innen- oder Unterlagen gehen verloren", "les tailles de pastille différentes sur les couches internes ou du dessous sont perdues", "le dimensioni diverse delle piazzole sugli strati interni o inferiore si perdono", "内層や裏面で異なるパッド寸法は保持されません", "内层或底层不同的焊盘尺寸不保留", "tamanhos de pad diferentes nas camadas internas ou inferior não são mantidos"];
    NonPlated, APPROXIMATED, ["non-plated holes with copper written as plated pads", "taladros no metalizados con cobre escritos como pads metalizados", "nicht durchkontaktierte Löcher mit Kupfer als durchkontaktierte Pads geschrieben", "trous non métallisés avec cuivre écrits comme pastilles métallisées", "fori non metallizzati con rame scritti come piazzole metallizzate", "銅のある非めっき穴はめっきパッドとして出力されます", "带铜的非镀通孔写成镀通焊盘", "furos não metalizados com cobre escritos como pads metalizados"];
    MaskPaste, LEFT_OUT, ["own solder mask and paste expansions of pads are not read (EAGLE defaults apply)", "no se leen las expansiones de máscara y pasta propias de los pads (se aplican las de EAGLE)", "eigene Lötstopp- und Pastenmaße der Pads werden nicht gelesen (EAGLE-Vorgaben gelten)", "les ouvertures de vernis et de pâte propres aux pastilles ne sont pas lues (valeurs d’EAGLE)", "le espansioni di maschera e pasta proprie delle piazzole non vengono lette (valgono quelle di EAGLE)", "パッド固有のレジストとペースト拡張は読み取りません(EAGLEの既定値)", "不读取焊盘自定义的阻焊和锡膏扩展(使用 EAGLE 默认值)", "as expansões próprias de máscara e pasta dos pads não são lidas (aplicam-se as do EAGLE)"];
    PadUnnamed, APPROXIMATED, ["pads without a number named P$n", "pads sin número llamados P$n", "Pads ohne Nummer heißen P$n", "pastilles sans numéro nommées P$n", "piazzole senza numero chiamate P$n", "番号のないパッドは P$n と命名", "无编号焊盘命名为 P$n", "pads sem número chamados P$n"];
    PadRepeated, APPROXIMATED, ["repeated pad numbers written as N@2 and connected to the same pin", "números de pad repetidos escritos como N@2 y conectados al mismo pin", "wiederholte Padnummern als N@2 geschrieben und an denselben Pin angeschlossen", "numéros de pastille répétés écrits N@2 et reliés à la même broche", "numeri di piazzola ripetuti scritti N@2 e collegati allo stesso pin", "重複するパッド番号は N@2 とし同じピンに接続", "重复焊盘编号写成 N@2 并接到同一引脚", "números de pad repetidos escritos como N@2 e ligados ao mesmo pino"];
    Origin, APPROXIMATED, ["origin moved to the middle of the pads or of the symbol", "origen movido al centro de los pads o del símbolo", "Ursprung in die Mitte der Pads bzw. des Symbols verschoben", "origine déplacée au centre des pastilles ou du symbole", "origine spostata al centro delle piazzole o del simbolo", "原点をパッドまたはシンボルの中心に移動", "原点移到焊盘或符号中心", "origem movida para o centro dos pads ou do símbolo"];
    NameValue, APPROXIMATED, [">NAME and >VALUE texts added", "añadidos los textos >NAME y >VALUE", "Texte >NAME und >VALUE ergänzt", "textes >NAME et >VALUE ajoutés", "aggiunti i testi >NAME e >VALUE", ">NAME と >VALUE の文字を追加", "添加了 >NAME 和 >VALUE 文字", "adicionados os textos >NAME e >VALUE"];
    TextAlignment, APPROXIMATED, ["alignment, mirroring or font of texts not kept", "no se conserva la alineación, el espejo ni la fuente de los textos", "Ausrichtung, Spiegelung oder Schrift von Texten nicht übernommen", "alignement, miroir ou police des textes non conservés", "allineamento, specchiatura o carattere dei testi non conservati", "文字の配置・反転・フォントは保持されません", "不保留文字的对齐、镜像或字体", "alinhamento, espelho ou tipo de letra dos textos não mantidos"];
    Renamed, APPROXIMATED, ["names changed because EAGLE does not take some of their characters", "nombres cambiados porque EAGLE no admite algunos caracteres", "Namen geändert, weil EAGLE einige Zeichen nicht annimmt", "noms modifiés car EAGLE n’accepte pas certains caractères", "nomi cambiati perché EAGLE non accetta alcuni caratteri", "EAGLEで使えない文字があるため名前を変更", "因 EAGLE 不支持部分字符而改名", "nomes alterados porque o EAGLE não aceita alguns caracteres"];
    PinRepeated, APPROXIMATED, ["repeated pin names numbered NAME@n", "nombres de pin repetidos numerados NOMBRE@n", "wiederholte Pinnamen als NAME@n nummeriert", "noms de broche répétés numérotés NOM@n", "nomi di pin ripetuti numerati NOME@n", "重複するピン名は NAME@n と番号付け", "重复引脚名编号为 NAME@n", "nomes de pino repetidos numerados NOME@n"];
    PinFraction, APPROXIMATED, ["positions of pins with fractions of a unit, kept apart in the file, are not read", "no se leen las fracciones de posición de los pines que el fichero guarda aparte", "gebrochene Pinpositionen, getrennt gespeichert, werden nicht gelesen", "les fractions de position des broches, stockées à part, ne sont pas lues", "le frazioni di posizione dei pin, salvate a parte, non vengono lette", "別に保存されたピン位置の端数は読み取りません", "不读取单独保存的引脚位置小数部分", "as frações de posição dos pinos guardadas à parte não são lidas"];
    PinHidden, APPROXIMATED, ["hidden pins are shown in the symbol", "los pines ocultos se muestran en el símbolo", "verborgene Pins werden im Symbol angezeigt", "les broches masquées sont affichées dans le symbole", "i pin nascosti sono mostrati nel simbolo", "非表示ピンはシンボルに表示されます", "隐藏引脚在符号中显示", "os pinos ocultos aparecem no símbolo"];
    PinLength, APPROXIMATED, ["pin lengths rounded to an EAGLE length (the connection point does not move)", "longitudes de pin redondeadas a una de EAGLE (el punto de conexión no se mueve)", "Pinlängen auf eine EAGLE-Länge gerundet (Anschlusspunkt bleibt)", "longueurs de broche arrondies à une longueur EAGLE (le point de connexion ne bouge pas)", "lunghezze dei pin arrotondate a una di EAGLE (il punto di collegamento non si sposta)", "ピン長はEAGLEの長さに丸め(接続点は不変)", "引脚长度取整为 EAGLE 长度(连接点不动)", "comprimentos de pino arredondados para um do EAGLE (o ponto de ligação não se move)"];
    OpenEmitter, APPROXIMATED, ["open emitter pins written as open collector", "pines de emisor abierto escritos como colector abierto", "Open-Emitter-Pins als Open Collector geschrieben", "broches à émetteur ouvert écrites en collecteur ouvert", "pin a emettitore aperto scritti come collettore aperto", "オープンエミッタのピンはオープンコレクタに", "开射极引脚写成开集电极", "pinos de emissor aberto escritos como coletor aberto"];
    SymbolDrawing, LEFT_OUT, ["drawing objects of a symbol not converted (curves, pies, images, frames, marks)", "objetos de dibujo del símbolo sin convertir (curvas, sectores, imágenes, marcos, marcas)", "nicht umgewandelte Zeichenobjekte des Symbols (Kurven, Sektoren, Bilder, Rahmen, Zeichen)", "objets de dessin du symbole non convertis (courbes, secteurs, images, cadres, repères)", "oggetti di disegno del simbolo non convertiti (curve, settori, immagini, riquadri, segni)", "変換されないシンボル図形(曲線、扇形、画像、枠、マーク)", "未转换的符号图形(曲线、扇形、图片、框、标记)", "objetos de desenho do símbolo não convertidos (curvas, setores, imagens, molduras, marcas)"];
    SymbolShape, APPROXIMATED, ["filled shapes and rounded corners of a symbol drawn as plain outlines", "rellenos y esquinas redondeadas del símbolo dibujados como contornos simples", "Füllungen und runde Ecken des Symbols als einfache Umrisse gezeichnet", "remplissages et coins arrondis du symbole tracés en simples contours", "riempimenti e angoli arrotondati del simbolo disegnati come semplici contorni", "シンボルの塗りと角丸は単純な輪郭になります", "符号的填充和圆角画成简单轮廓", "preenchimentos e cantos redondos do símbolo desenhados como contornos simples"];
    AlternateView, LEFT_OUT, ["pins and drawing of alternative views of a symbol are not converted", "no se convierten las vistas alternativas de un símbolo", "alternative Ansichten eines Symbols werden nicht umgewandelt", "les vues alternatives d’un symbole ne sont pas converties", "le viste alternative di un simbolo non vengono convertite", "シンボルの代替表示は変換されません", "不转换符号的备用视图", "as vistas alternativas de um símbolo não são convertidas"];
    CommonPins, APPROXIMATED, ["pins common to all parts placed in the first gate", "pines comunes a todas las partes puestos en la primera puerta", "allen Teilen gemeinsame Pins ins erste Gate gelegt", "broches communes à toutes les parties placées dans la première porte", "pin comuni a tutte le parti messi nella prima porta", "全パート共通のピンは最初のゲートに配置", "所有部件共用的引脚放到第一个门", "pinos comuns a todas as partes colocados na primeira porta"];
    NoFootprint, LEFT_OUT, ["symbols whose footprint is not in the footprint library: device without package", "símbolos cuya huella no está en la librería de huellas: dispositivo sin huella", "Symbole, deren Footprint nicht in der Bibliothek ist: Device ohne Package", "symboles dont l’empreinte manque dans la bibliothèque : composant sans boîtier", "simboli la cui impronta non è nella libreria: dispositivo senza package", "フットプリントがライブラリにないシンボル:パッケージなしのデバイス", "封装库中缺少其封装的符号:器件无封装", "símbolos cuja pegada não está na biblioteca: dispositivo sem encapsulamento"];
    UnusedFootprint, APPROXIMATED, ["footprints that no symbol uses: written as packages only", "huellas que ningún símbolo usa: escritas solo como huellas", "von keinem Symbol genutzte Footprints: nur als Packages geschrieben", "empreintes utilisées par aucun symbole : écrites seules", "impronte non usate da alcun simbolo: scritte solo come package", "どのシンボルも使わないフットプリントはパッケージのみ出力", "无符号使用的封装:仅写为封装", "pegadas que nenhum símbolo usa: escritas só como encapsulamentos"];
    OneOfEach, APPROXIMATED, ["footprint linked to the symbol because there is only one of each", "huella enlazada al símbolo porque solo hay uno de cada", "Footprint mit Symbol verknüpft, weil es je nur eines gibt", "empreinte liée au symbole car il n’y en a qu’un de chaque", "impronta collegata al simbolo perché ce n’è una sola di ciascuno", "それぞれ一つだけなのでフットプリントとシンボルを関連付け", "因各只有一个而将封装与符号关联", "pegada ligada ao símbolo porque há só um de cada"];
    PinNoPad, LEFT_OUT, ["pins without a pad in the footprint are not connected", "pines sin pad en la huella sin conectar", "Pins ohne Pad im Footprint bleiben unverbunden", "broches sans pastille dans l’empreinte non reliées", "pin senza piazzola nell’impronta non collegati", "フットプリントにパッドがないピンは未接続", "封装中无焊盘的引脚未连接", "pinos sem pad na pegada ficam por ligar"];
    PadNoPin, APPROXIMATED, ["pads that no pin reaches", "pads a los que no llega ningún pin", "Pads ohne Pin", "pastilles reliées à aucune broche", "piazzole senza pin", "どのピンにも接続されないパッド", "没有引脚连接的焊盘", "pads a que nenhum pino chega"];
    SharedPad, LEFT_OUT, ["pins that use a pad of another pin are not connected", "pines que usan el pad de otro pin sin conectar", "Pins, die das Pad eines anderen Pins nutzen, bleiben unverbunden", "broches utilisant la pastille d’une autre broche non reliées", "pin che usano la piazzola di un altro pin non collegati", "他のピンのパッドを使うピンは未接続", "使用其他引脚焊盘的引脚未连接", "pinos que usam o pad de outro pino ficam por ligar"];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_note_has_eight_different_enough_sentences() {
        for note in LibNote::ALL {
            let texts = note.texts();
            assert!(texts.iter().all(|t| !t.is_empty()), "{note:?}");
            assert_ne!(texts[0], texts[1], "{note:?}");
            assert_eq!(note.text(99), texts[0]);
            assert!(note.code() == LEFT_OUT || note.code() == APPROXIMATED);
        }
    }
}
