// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/geodfm_text.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The codes of the geometric checks of Gerber files (`PHOENIX-GDF-<NNN>`), their titles in the
//! eight languages, and the report as text, JSON and CSV.

use eh3d_diagnostic::{Category, Diagnostic, Location, Recoverability, Severity};
use eh3d_phoenix_rules::Lang;

use crate::geodfm::{
    report_level, BoardFace, GeoFacts, GeoFinding, GeoLevel, GeoReport, GeoSeverity, Judgement,
    Marker,
};

/// A conductor or a gap between conductors narrower than the profile allows: the spacing.
pub const SPACING: &str = "PHOENIX-GDF-001";
/// A conductor narrower than the profile allows.
pub const WIDTH: &str = "PHOENIX-GDF-002";
/// The ring of copper round a plated hole, in the worst case, is thinner than the profile allows.
pub const RING: &str = "PHOENIX-GDF-003";
/// Copper closer to the edge of the board than the profile allows.
pub const EDGE: &str = "PHOENIX-GDF-004";
/// A bridge of solder mask between two openings narrower than the profile allows.
pub const MASK_BRIDGE: &str = "PHOENIX-GDF-005";
/// Legend printed over a pad that is not covered by the mask.
pub const SILK_ON_PAD: &str = "PHOENIX-GDF-006";
/// A via inside the opening of a pad.
pub const VIA_IN_PAD: &str = "PHOENIX-GDF-007";
/// Copper with nothing that connects it to anything.
pub const FLOATING: &str = "PHOENIX-GDF-008";
/// A check could not be done.
pub const SKIPPED: &str = "PHOENIX-GDF-009";
/// A layer that a check needs is not among the files.
pub const LAYER_MISSING: &str = "PHOENIX-GDF-010";
/// The figures of the profile were not checked against the maker.
pub const UNVERIFIED: &str = "PHOENIX-GDF-011";
/// Copper measured in the geometry narrower than the profile allows (a neck).
pub const NECK: &str = "PHOENIX-GDF-012";
/// A via inside a pad that the policy says to fill and cap.
pub const VIA_FILL: &str = "PHOENIX-GDF-013";
/// Vias of a pad that are taken as a thermal field.
pub const THERMAL_FIELD: &str = "PHOENIX-GDF-014";
/// Two holes closer than the profile allows.
pub const HOLE_WEB: &str = "PHOENIX-GDF-015";
/// Two holes that overlap.
pub const HOLE_OVERLAP: &str = "PHOENIX-GDF-016";
/// More holes in a square cell than the settings allow.
pub const DENSITY: &str = "PHOENIX-GDF-017";
/// A pad or plated hole without an opening of the mask.
pub const NO_OPENING: &str = "PHOENIX-GDF-018";
/// A mask opening that leaves a track bare.
pub const TRACK_EXPOSED: &str = "PHOENIX-GDF-019";
/// Hatched copper with a line or an opening under the profile.
pub const HATCH: &str = "PHOENIX-GDF-020";
/// A net of the netlist that the copper does not join.
pub const NET_OPEN: &str = "PHOENIX-GDF-021";
/// Copper that joins nets the netlist keeps apart.
pub const NET_SHORT: &str = "PHOENIX-GDF-022";
/// A point of the netlist that is not on copper.
pub const NET_NO_COPPER: &str = "PHOENIX-GDF-023";
/// Two tracks that leave one point at an acute angle, where etchant stays (an acid trap).
pub const ACID_TRAP: &str = "PHOENIX-GDF-024";

/// The codes with their titles in the eight languages (en, es, de, fr, it, ja, zh, pt).
pub const TITLES: &[(&str, [&str; 8])] = &[
    (
        SPACING,
        [
            "Copper closer than the profile allows",
            "Cobre más cerca de lo que permite el perfil",
            "Kupfer näher beieinander, als das Profil zulässt",
            "Cuivre plus proche que le profil ne le permet",
            "Rame più vicino di quanto il profilo permetta",
            "銅箔の間隔がプロファイルの許容より狭い",
            "铜箔间距小于配置文件允许的值",
            "Cobre mais próximo do que o perfil permite",
        ],
    ),
    (
        WIDTH,
        [
            "Conductor narrower than the profile allows",
            "Conductor más estrecho de lo que permite el perfil",
            "Leiter schmaler, als das Profil zulässt",
            "Conducteur plus étroit que le profil ne le permet",
            "Conduttore più stretto di quanto il profilo permetta",
            "導体の幅がプロファイルの許容より狭い",
            "导线宽度小于配置文件允许的值",
            "Condutor mais estreito do que o perfil permite",
        ],
    ),
    (
        RING,
        [
            "Annular ring too thin in the worst case",
            "Anillo de cobre demasiado fino en el peor caso",
            "Restring im ungünstigsten Fall zu dünn",
            "Anneau trop mince dans le pire des cas",
            "Anello troppo sottile nel caso peggiore",
            "最悪の場合にアニュラリングが薄すぎる",
            "最坏情况下焊环过薄",
            "Anel de cobre demasiado fino no pior caso",
        ],
    ),
    (
        EDGE,
        [
            "Copper too close to the board edge",
            "Cobre demasiado cerca del borde de la placa",
            "Kupfer zu nah am Platinenrand",
            "Cuivre trop près du bord de la carte",
            "Rame troppo vicino al bordo della scheda",
            "銅箔が基板の端に近すぎる",
            "铜箔距板边过近",
            "Cobre demasiado perto do bordo da placa",
        ],
    ),
    (
        MASK_BRIDGE,
        [
            "Solder mask bridge narrower than the profile allows",
            "Puente de máscara más estrecho de lo que permite el perfil",
            "Lötstoppsteg schmaler, als das Profil zulässt",
            "Pont de vernis plus étroit que le profil ne le permet",
            "Ponte di maschera più stretto di quanto il profilo permetta",
            "ソルダーマスクのブリッジがプロファイルの許容より狭い",
            "阻焊桥宽度小于配置文件允许的值",
            "Ponte de máscara mais estreita do que o perfil permite",
        ],
    ),
    (
        SILK_ON_PAD,
        [
            "Legend printed over an exposed pad",
            "Serigrafía impresa sobre un pad descubierto",
            "Bestückungsdruck über einem freiliegenden Pad",
            "Sérigraphie imprimée sur un pad découvert",
            "Serigrafia stampata su un pad scoperto",
            "露出したパッドの上にシルクが印刷されている",
            "丝印印在裸露的焊盘上",
            "Serigrafia impressa sobre uma pastilha a descoberto",
        ],
    ),
    (
        VIA_IN_PAD,
        [
            "Via inside the opening of a pad",
            "Vía dentro de la abertura de un pad",
            "Via innerhalb der Öffnung eines Pads",
            "Via dans l'ouverture d'un pad",
            "Via dentro l'apertura di un pad",
            "パッドの開口部の中にビアがある",
            "过孔位于焊盘开窗内",
            "Via dentro da abertura de uma pastilha",
        ],
    ),
    (
        FLOATING,
        [
            "Floating copper: nothing connects it",
            "Cobre flotante: nada lo conecta",
            "Schwimmendes Kupfer: nichts verbindet es",
            "Cuivre flottant : rien ne le relie",
            "Rame flottante: nulla la collega",
            "浮いた銅箔：何にも接続されていない",
            "悬空铜箔：没有任何连接",
            "Cobre flutuante: nada o liga",
        ],
    ),
    (
        SKIPPED,
        [
            "A check could not be done",
            "No se pudo hacer una comprobación",
            "Eine Prüfung konnte nicht durchgeführt werden",
            "Une vérification n'a pas pu être faite",
            "Non è stato possibile eseguire un controllo",
            "実行できなかったチェックがある",
            "有一项检查无法完成",
            "Não foi possível fazer uma verificação",
        ],
    ),
    (
        LAYER_MISSING,
        [
            "A layer that a check needs is not among the files",
            "Falta una capa que necesita una comprobación",
            "Eine für eine Prüfung nötige Lage fehlt in den Dateien",
            "Une couche nécessaire à une vérification manque dans les fichiers",
            "Manca un livello necessario a un controllo",
            "チェックに必要なレイヤーがファイルにない",
            "文件中缺少某项检查所需的层",
            "Falta uma camada de que uma verificação precisa",
        ],
    ),
    (
        UNVERIFIED,
        [
            "The figures of the profile are not verified against the maker",
            "Las cifras del perfil no están verificadas con el fabricante",
            "Die Werte des Profils sind nicht beim Hersteller geprüft",
            "Les valeurs du profil ne sont pas vérifiées auprès du fabricant",
            "I valori del profilo non sono verificati con il produttore",
            "プロファイルの数値はメーカーに確認されていません",
            "配置文件的数值尚未与制造商核实",
            "Os valores do perfil não foram verificados junto do fabricante",
        ],
    ),
    (
        NECK,
        [
            "A neck of copper narrower than the profile allows",
            "Cuello de cobre más estrecho de lo que permite el perfil",
            "Kupferengstelle schmaler, als das Profil zulässt",
            "Étranglement de cuivre plus étroit que le profil ne le permet",
            "Strozzatura di rame più stretta di quanto il profilo permetta",
            "プロファイルの許容より細い銅箔のくびれ",
            "铜箔颈部窄于配置文件允许的值",
            "Estrangulamento de cobre mais estreito do que o perfil permite",
        ],
    ),
    (
        VIA_FILL,
        [
            "Via in a pad: to be filled and capped",
            "Vía en un pad: hay que rellenarla y taparla",
            "Via im Pad: muss gefüllt und gedeckelt werden",
            "Via dans un pad : à remplir et boucher",
            "Via in un pad: da riempire e tappare",
            "パッド内のビア：充填して蓋をする必要があります",
            "焊盘内过孔：需要填充并封盖",
            "Via numa pastilha: tem de ser preenchida e tapada",
        ],
    ),
    (
        THERMAL_FIELD,
        [
            "Field of thermal vias, left open",
            "Campo de vías térmicas, se dejan abiertas",
            "Feld thermischer Vias, offen gelassen",
            "Champ de vias thermiques, laissés ouverts",
            "Campo di via termiche, lasciate aperte",
            "サーマルビアの集まり（開放のまま）",
            "散热过孔阵列，保持开口",
            "Campo de vias térmicas, ficam abertas",
        ],
    ),
    (
        HOLE_WEB,
        [
            "Holes closer to each other than the profile allows",
            "Agujeros más cerca entre sí de lo que permite el perfil",
            "Bohrungen näher beieinander, als das Profil zulässt",
            "Trous plus proches que le profil ne le permet",
            "Fori più vicini di quanto il profilo permetta",
            "穴の間隔がプロファイルの許容より狭い",
            "孔间距小于配置文件允许的值",
            "Furos mais próximos entre si do que o perfil permite",
        ],
    ),
    (
        HOLE_OVERLAP,
        [
            "Holes that overlap",
            "Agujeros solapados",
            "Überlappende Bohrungen",
            "Trous qui se chevauchent",
            "Fori sovrapposti",
            "重なり合う穴",
            "相互重叠的孔",
            "Furos sobrepostos",
        ],
    ),
    (
        DENSITY,
        [
            "Too many holes in one area",
            "Demasiados agujeros en una zona",
            "Zu viele Bohrungen in einem Bereich",
            "Trop de trous dans une zone",
            "Troppi fori in una zona",
            "一つの区域に穴が多すぎる",
            "某一区域内的孔过多",
            "Demasiados furos numa zona",
        ],
    ),
    (
        NO_OPENING,
        [
            "Pad or plated hole without a mask opening",
            "Pad o agujero metalizado sin abertura de máscara",
            "Pad oder durchkontaktierte Bohrung ohne Maskenöffnung",
            "Pad ou trou métallisé sans ouverture de vernis",
            "Pad o foro metallizzato senza apertura della maschera",
            "マスク開口のないパッドまたはめっき穴",
            "焊盘或金属化孔没有阻焊开窗",
            "Pastilha ou furo metalizado sem abertura de máscara",
        ],
    ),
    (
        TRACK_EXPOSED,
        [
            "Mask opening leaves a track bare",
            "Una abertura de máscara deja una pista al descubierto",
            "Maskenöffnung legt eine Leiterbahn frei",
            "Une ouverture de vernis laisse une piste à nu",
            "Un'apertura della maschera lascia scoperta una pista",
            "マスク開口で配線が露出している",
            "阻焊开窗使走线裸露",
            "Uma abertura de máscara deixa uma pista a descoberto",
        ],
    ),
    (
        HATCH,
        [
            "Hatched copper with a line or an opening too small",
            "Cobre tramado con línea o abertura demasiado pequeña",
            "Schraffiertes Kupfer mit zu kleiner Linie oder Öffnung",
            "Cuivre hachuré avec une ligne ou une ouverture trop petite",
            "Rame a griglia con linea o apertura troppo piccola",
            "ハッチ銅箔の線幅または開口が小さすぎる",
            "网格铜箔的线宽或开口过小",
            "Cobre tracejado com linha ou abertura demasiado pequena",
        ],
    ),
    (
        NET_OPEN,
        [
            "Open: a net of the netlist is not joined by the copper",
            "Abierto: el cobre no une una red del netlist",
            "Unterbrechung: das Kupfer verbindet ein Netz der Netzliste nicht",
            "Coupure : le cuivre ne relie pas un réseau de la netliste",
            "Interruzione: il rame non collega una rete della netlist",
            "断線：ネットリストのネットが銅箔でつながっていない",
            "开路：网表中的网络未被铜箔连通",
            "Circuito aberto: o cobre não liga uma rede da netlist",
        ],
    ),
    (
        NET_SHORT,
        [
            "Short: the copper joins different nets",
            "Cortocircuito: el cobre une redes distintas",
            "Kurzschluss: das Kupfer verbindet verschiedene Netze",
            "Court-circuit : le cuivre relie des réseaux différents",
            "Cortocircuito: il rame unisce reti diverse",
            "短絡：銅箔が異なるネットをつないでいる",
            "短路：铜箔连接了不同的网络",
            "Curto-circuito: o cobre liga redes diferentes",
        ],
    ),
    (
        NET_NO_COPPER,
        [
            "A point of the netlist is not on copper",
            "Un punto del netlist no está sobre cobre",
            "Ein Punkt der Netzliste liegt nicht auf Kupfer",
            "Un point de la netliste n'est pas sur du cuivre",
            "Un punto della netlist non è sul rame",
            "ネットリストの点が銅箔の上にない",
            "网表中的某个点不在铜箔上",
            "Um ponto da netlist não está sobre cobre",
        ],
    ),
    (
        ACID_TRAP,
        [
            "Acid trap: two tracks meet at an acute angle",
            "Trampa de ácido: dos pistas se unen en ángulo agudo",
            "Säurefalle: zwei Leiterbahnen treffen sich im spitzen Winkel",
            "Piège à acide : deux pistes se rejoignent à angle aigu",
            "Trappola di acido: due piste si uniscono ad angolo acuto",
            "アシッドトラップ：2本の配線が鋭角で接続している",
            "酸角：两条走线以锐角相接",
            "Armadilha de ácido: duas pistas unem-se num ângulo agudo",
        ],
    ),
];

/// The words of the report, in the eight languages.
const WORDS: &[(&str, [&str; 8])] = &[
    (
        "warn",
        [
            "WARN", "AVISO", "WARNUNG", "ALERTE", "AVVISO", "警告", "警告", "AVISO",
        ],
    ),
    (
        "info",
        [
            "NOTE", "NOTA", "HINWEIS", "NOTE", "NOTA", "情報", "提示", "NOTA",
        ],
    ),
    (
        "top",
        [
            "top",
            "superior",
            "oben",
            "dessus",
            "superiore",
            "表面",
            "顶层",
            "superior",
        ],
    ),
    (
        "bottom",
        [
            "bottom",
            "inferior",
            "unten",
            "dessous",
            "inferiore",
            "裏面",
            "底层",
            "inferior",
        ],
    ),
    (
        "other",
        [
            "other",
            "otras",
            "andere",
            "autres",
            "altre",
            "その他",
            "其他",
            "outras",
        ],
    ),
    (
        "unmeasured",
        [
            "not measured",
            "sin medir",
            "nicht gemessen",
            "non mesuré",
            "non misurato",
            "未測定",
            "未测量",
            "não medido",
        ],
    ),
    (
        "fiducials",
        [
            "fiducials",
            "fiduciales",
            "Passermarken",
            "mires",
            "fiducial",
            "位置合わせマーク",
            "基准点",
            "marcas fiduciais",
        ],
    ),
    (
        "exposed",
        [
            "exposed copper",
            "cobre expuesto",
            "freiliegendes Kupfer",
            "cuivre exposé",
            "rame esposto",
            "露出した銅箔",
            "裸露铜箔",
            "cobre exposto",
        ],
    ),
    (
        "copper_layers",
        [
            "copper layers",
            "capas de cobre",
            "Kupferlagen",
            "couches de cuivre",
            "strati di rame",
            "銅箔層数",
            "铜层数",
            "camadas de cobre",
        ],
    ),
    (
        "holes",
        [
            "holes",
            "agujeros",
            "Bohrungen",
            "trous",
            "fori",
            "穴",
            "孔",
            "furos",
        ],
    ),
    (
        "pass",
        [
            "PASS",
            "SUPERADO",
            "BESTANDEN",
            "RÉUSSI",
            "SUPERATO",
            "合格",
            "通过",
            "APROVADO",
        ],
    ),
    (
        "fail",
        [
            "FAIL",
            "NO SUPERADO",
            "NICHT BESTANDEN",
            "ÉCHEC",
            "NON SUPERATO",
            "不合格",
            "未通过",
            "REPROVADO",
        ],
    ),
    (
        "profile",
        [
            "profile",
            "perfil",
            "Profil",
            "profil",
            "profilo",
            "プロファイル",
            "配置文件",
            "perfil",
        ],
    ),
    (
        "measured",
        [
            "measured", "medido", "gemessen", "mesuré", "misurato", "実測", "测得", "medido",
        ],
    ),
    (
        "limit",
        [
            "limit", "límite", "Grenze", "limite", "limite", "制限", "限值", "limite",
        ],
    ),
    (
        "layer",
        [
            "layer",
            "capa",
            "Lage",
            "couche",
            "livello",
            "レイヤー",
            "层",
            "camada",
        ],
    ),
    (
        "more",
        [
            "more not listed",
            "más sin listar",
            "weitere nicht aufgeführt",
            "autres non listés",
            "altri non elencati",
            "他に未掲載",
            "另有未列出",
            "mais não listados",
        ],
    ),
    (
        "files",
        [
            "files read",
            "archivos leídos",
            "Dateien gelesen",
            "fichiers lus",
            "file letti",
            "読み込んだファイル",
            "已读取的文件",
            "ficheiros lidos",
        ],
    ),
];

fn column(lang: Lang) -> usize {
    Lang::ALL.iter().position(|l| *l == lang).unwrap_or(0)
}

/// The title of a code in a language; `None` for a code that is not one of these.
pub fn title(code: &str, lang: Lang) -> Option<&'static str> {
    TITLES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, texts)| texts[column(lang)])
}

fn word(key: &str, lang: Lang) -> &'static str {
    WORDS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or("", |(_, texts)| texts[column(lang)])
}

fn severity_name(s: GeoSeverity) -> &'static str {
    match s {
        GeoSeverity::Error => "error",
        GeoSeverity::Warning => "warning",
        GeoSeverity::Info => "info",
    }
}

fn mm(nm: i64) -> String {
    format!("{:.3}", nm as f64 / 1.0e6)
}

/// The report as text in a language: one line for the result, one for each finding.
pub fn report_text(report: &GeoReport, lang: Lang) -> String {
    let mut out = String::new();
    let result = if report.passed() {
        word("pass", lang)
    } else {
        word("fail", lang)
    };
    out.push_str(&format!(
        "{}: {} ({}: {}, {}: {})\n",
        result,
        report.profile,
        word("profile", lang),
        report.profile,
        word("files", lang),
        report.files
    ));
    for f in &report.findings {
        let title = title(f.code, lang).unwrap_or(f.code);
        out.push_str(&format!(
            "{} [{}] {} | {} {} | x={} y={} mm",
            f.code,
            severity_name(f.severity),
            title,
            word("layer", lang),
            f.layer,
            mm(f.x_nm),
            mm(f.y_nm)
        ));
        if f.limit_nm > 0 {
            out.push_str(&format!(
                " | {} {} mm | {} {} mm",
                word("measured", lang),
                mm(f.measured_nm),
                word("limit", lang),
                mm(f.limit_nm)
            ));
        }
        if !f.detail.is_empty() {
            out.push_str(&format!(" | {}", f.detail));
        }
        out.push('\n');
    }
    for (code, count) in &report.dropped {
        out.push_str(&format!(
            "{} {}: {} {}\n",
            code,
            title(code, lang).unwrap_or(code),
            count,
            word("more", lang)
        ));
    }
    out
}

/// The report as JSON: the result, the profile, the findings and what was left out.
pub fn report_json(report: &GeoReport) -> serde_json::Value {
    let mut findings = Vec::new();
    for f in &report.findings {
        let mut item = serde_json::Map::new();
        item.insert("code".to_owned(), serde_json::Value::from(f.code));
        item.insert(
            "severity".to_owned(),
            serde_json::Value::from(severity_name(f.severity)),
        );
        item.insert("layer".to_owned(), serde_json::Value::from(f.layer.clone()));
        item.insert("x_nm".to_owned(), serde_json::Value::from(f.x_nm));
        item.insert("y_nm".to_owned(), serde_json::Value::from(f.y_nm));
        item.insert(
            "measured_nm".to_owned(),
            serde_json::Value::from(f.measured_nm),
        );
        item.insert("limit_nm".to_owned(), serde_json::Value::from(f.limit_nm));
        item.insert(
            "detail".to_owned(),
            serde_json::Value::from(f.detail.clone()),
        );
        let mut titles = serde_json::Map::new();
        for lang in Lang::ALL {
            titles.insert(
                lang.tag().to_owned(),
                serde_json::Value::from(title(f.code, lang).unwrap_or("")),
            );
        }
        item.insert("title".to_owned(), serde_json::Value::Object(titles));
        findings.push(serde_json::Value::Object(item));
    }
    let mut dropped = serde_json::Map::new();
    for (code, count) in &report.dropped {
        dropped.insert((*code).to_owned(), serde_json::Value::from(*count));
    }
    let mut root = serde_json::Map::new();
    root.insert(
        "format".to_owned(),
        serde_json::Value::from("phoenix-gerber-dfm/1"),
    );
    root.insert(
        "passed".to_owned(),
        serde_json::Value::from(report.passed()),
    );
    root.insert(
        "verdict".to_owned(),
        serde_json::Value::from(report.verdict().word()),
    );
    root.insert(
        "confirmed_findings".to_owned(),
        serde_json::Value::from(report.confirmed_findings()),
    );
    root.insert(
        "inconclusive_findings".to_owned(),
        serde_json::Value::from(report.inconclusive_findings()),
    );
    root.insert(
        "profile".to_owned(),
        serde_json::Value::from(report.profile.clone()),
    );
    root.insert(
        "profile_verified".to_owned(),
        serde_json::Value::from(report.profile_verified),
    );
    root.insert("files".to_owned(), serde_json::Value::from(report.files));
    root.insert("findings".to_owned(), serde_json::Value::Array(findings));
    root.insert("not_listed".to_owned(), serde_json::Value::Object(dropped));
    serde_json::Value::Object(root)
}

/// The finding as the common diagnostic of the suite: the stable code, the English title, the
/// layer as the location and the numbers as arguments. A finding that says a check could not be
/// made is `inconclusive`; the others are `recoverable` (the rest of the report can be used).
pub fn finding_diagnostic(f: &GeoFinding) -> Diagnostic {
    let severity = match f.severity {
        GeoSeverity::Error => Severity::Error,
        GeoSeverity::Warning => Severity::Warning,
        GeoSeverity::Info => Severity::Info,
    };
    let recoverability = if f.is_inconclusive() {
        Recoverability::Inconclusive
    } else {
        Recoverability::Recoverable
    };
    let mut d = Diagnostic::new(0, severity, title(f.code, Lang::En).unwrap_or(f.code))
        .with_code(f.code)
        .with_category(Category::Manufacturing)
        .with_recoverability(recoverability)
        .with_location(Location::Entry(f.layer.clone()))
        .with_arg("x_nm", f.x_nm.to_string())
        .with_arg("y_nm", f.y_nm.to_string());
    if f.limit_nm > 0 {
        d = d
            .with_arg("measured_nm", f.measured_nm.to_string())
            .with_arg("limit_nm", f.limit_nm.to_string());
    }
    if !f.detail.is_empty() {
        d = d.with_arg("detail", f.detail.clone());
    }
    d
}

/// Every finding of the report as a common diagnostic, in the order of the report.
pub fn report_diagnostics(report: &GeoReport) -> Vec<Diagnostic> {
    report.findings.iter().map(finding_diagnostic).collect()
}

fn csv_field(text: &str) -> String {
    if text.contains(['"', ',', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

fn level_word(level: GeoLevel, lang: Lang) -> &'static str {
    match level {
        GeoLevel::Ok => word("pass", lang),
        GeoLevel::Info => word("info", lang),
        GeoLevel::Warn => word("warn", lang),
        GeoLevel::Block => word("fail", lang),
    }
}

fn face_key(face: BoardFace) -> &'static str {
    match face {
        BoardFace::Top => "top",
        BoardFace::Bottom => "bottom",
        BoardFace::Other => "other",
    }
}

/// One level for the report and its numbered markers by face, as text.
pub fn summary_text(report: &GeoReport, marks: &[Marker], lang: Lang) -> String {
    let mut out = format!(
        "{}: {}\n",
        level_word(report_level(report), lang),
        report.profile
    );
    let mut face = None;
    for m in marks {
        if face != Some(m.face) {
            face = Some(m.face);
            out.push_str(&format!("[{}]\n", word(face_key(m.face), lang)));
        }
        let Some(f) = report.findings.get(m.finding) else {
            continue;
        };
        out.push_str(&format!(
            "  {}. {} {} {} | x={} y={} mm\n",
            m.number,
            level_word(m.level, lang),
            f.code,
            title(f.code, lang).unwrap_or(f.code),
            mm(f.x_nm),
            mm(f.y_nm)
        ));
    }
    out
}

/// The level and the markers as JSON, to add to the report.
pub fn summary_json(report: &GeoReport, marks: &[Marker]) -> serde_json::Value {
    let level = |l: GeoLevel| match l {
        GeoLevel::Ok => "ok",
        GeoLevel::Info => "info",
        GeoLevel::Warn => "warn",
        GeoLevel::Block => "block",
    };
    let markers: Vec<serde_json::Value> = marks
        .iter()
        .filter_map(|m| {
            let f = report.findings.get(m.finding)?;
            Some(serde_json::json!({
                "number": m.number,
                "face": face_key(m.face),
                "level": level(m.level),
                "code": f.code,
                "x_nm": f.x_nm,
                "y_nm": f.y_nm,
            }))
        })
        .collect();
    serde_json::json!({ "level": level(report_level(report)), "markers": markers })
}

/// The measured figures as text, then each judgement by the key of the figure in the profile.
pub fn facts_text(f: &GeoFacts, judged: &[(String, Vec<Judgement>)], lang: Lang) -> String {
    let shown =
        |v: Option<i64>| v.map_or_else(|| word("unmeasured", lang).to_owned(), |v| v.to_string());
    let mut out = format!(
        "{}: {}\n{}: {}\n{}: {}\n",
        word("files", lang),
        f.files,
        word("copper_layers", lang),
        f.copper_layers,
        word("holes", lang),
        f.holes
    );
    for (key, value) in [
        ("min_track_width_nm", f.min_track_nm),
        ("min_drill_nm", f.min_drill_nm),
        ("max_drill_nm", f.max_drill_nm),
        ("min_drill_spacing_nm", f.min_hole_web_nm),
        ("min_annular_ring_nm", f.min_ring_nm),
        ("min_smd_pad_nm", f.min_smd_pad_nm),
    ] {
        out.push_str(&format!("{key} = {}\n", shown(value)));
    }
    for (n, face) in ["top", "bottom"].into_iter().enumerate() {
        out.push_str(&format!(
            "{} ({}): {}\n",
            word("exposed", lang),
            word(face, lang),
            f.exposed_um2[n].map_or_else(
                || word("unmeasured", lang).to_owned(),
                |a| format!("{:.3} mm2", a as f64 / 1.0e6)
            )
        ));
    }
    out.push_str(&format!("{}: {}\n", word("fiducials", lang), f.fiducials));
    for why in &f.skipped {
        out.push_str(&format!(
            "{}: {why}\n",
            title(SKIPPED, lang).unwrap_or(SKIPPED)
        ));
    }
    for (profile, list) in judged {
        out.push_str(&format!("{} {profile}\n", word("profile", lang)));
        for j in list {
            let result = match j.ok {
                Some(true) => word("pass", lang),
                Some(false) => word("fail", lang),
                None => word("unmeasured", lang),
            };
            out.push_str(&format!(
                "  {} {}: {} / {}\n",
                result,
                j.rule,
                shown(j.measured),
                j.limit
            ));
        }
    }
    out
}

/// The measured figures and the judgements as JSON (format `phoenix-gerber-facts/1`).
pub fn facts_json(f: &GeoFacts, judged: &[(String, Vec<Judgement>)]) -> serde_json::Value {
    let profiles: Vec<serde_json::Value> = judged
        .iter()
        .map(|(name, list)| {
            let rules: Vec<serde_json::Value> = list
                .iter()
                .map(|j| {
                    serde_json::json!({
                        "rule": j.rule,
                        "measured": j.measured,
                        "limit": j.limit,
                        "ok": j.ok,
                    })
                })
                .collect();
            serde_json::json!({ "profile": name, "rules": rules })
        })
        .collect();
    serde_json::json!({
        "format": "phoenix-gerber-facts/1",
        "files": f.files,
        "copper_layers": f.copper_layers,
        "holes": f.holes,
        "min_track_width_nm": f.min_track_nm,
        "min_drill_nm": f.min_drill_nm,
        "max_drill_nm": f.max_drill_nm,
        "min_drill_spacing_nm": f.min_hole_web_nm,
        "min_annular_ring_nm": f.min_ring_nm,
        "min_smd_pad_nm": f.min_smd_pad_nm,
        "exposed_um2_top": f.exposed_um2[0],
        "exposed_um2_bottom": f.exposed_um2[1],
        "fiducials": f.fiducials,
        "skipped": f.skipped,
        "profiles": profiles,
    })
}

/// The findings as CSV with a header line: code, severity, layer, x and y in millimetres, the
/// measured value and the limit in millimetres, and the title in the language.
pub fn report_csv(report: &GeoReport, lang: Lang) -> String {
    let mut out = String::from("code,severity,layer,x_mm,y_mm,measured_mm,limit_mm,title\n");
    for f in &report.findings {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            f.code,
            severity_name(f.severity),
            csv_field(&f.layer),
            mm(f.x_nm),
            mm(f.y_nm),
            mm(f.measured_nm),
            mm(f.limit_nm),
            csv_field(title(f.code, lang).unwrap_or(""))
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_its_title_in_the_eight_languages() {
        let mut seen = std::collections::BTreeSet::new();
        for (code, texts) in TITLES {
            assert!(seen.insert(*code), "{code} twice");
            assert!(code.starts_with("PHOENIX-GDF-"));
            for t in texts {
                assert!(!t.trim().is_empty(), "{code}");
            }
            // no two languages share a text except by chance of a name
            let distinct: std::collections::BTreeSet<_> = texts.iter().collect();
            assert!(distinct.len() >= 7, "{code}");
        }
        assert_eq!(TITLES.len(), 24);
        for (key, texts) in WORDS {
            assert!(texts.iter().all(|t| !t.is_empty()), "{key}");
        }
    }

    fn finding(code: &'static str, severity: GeoSeverity) -> GeoFinding {
        GeoFinding {
            code,
            severity,
            layer: "top.gtl".to_owned(),
            x_nm: 1_000_000,
            y_nm: -2_000_000,
            measured_nm: 90_000,
            limit_nm: 100_000,
            detail: String::new(),
        }
    }

    fn report(profile_verified: bool, findings: Vec<GeoFinding>) -> GeoReport {
        GeoReport {
            profile: "p".to_owned(),
            profile_verified,
            files: 1,
            findings,
            dropped: Vec::new(),
        }
    }

    #[test]
    fn a_finding_becomes_the_common_diagnostic_with_its_code_and_numbers() {
        let d = finding_diagnostic(&finding(SPACING, GeoSeverity::Error));
        assert_eq!(d.code.as_deref(), Some(SPACING));
        assert_eq!(d.severity, Severity::Error);
        assert_eq!(d.category, Some(Category::Manufacturing));
        assert_eq!(d.recoverability, Some(Recoverability::Recoverable));
        assert_eq!(d.location, Some(Location::Entry("top.gtl".to_owned())));
        assert!(d
            .args
            .contains(&("limit_nm".to_owned(), "100000".to_owned())));
        assert!(d.args.contains(&("x_nm".to_owned(), "1000000".to_owned())));
    }

    #[test]
    fn the_notes_about_checks_that_could_not_be_made_are_inconclusive() {
        for code in [SKIPPED, LAYER_MISSING, UNVERIFIED] {
            let f = finding(code, GeoSeverity::Info);
            assert!(f.is_inconclusive(), "{code}");
            assert_eq!(
                finding_diagnostic(&f).recoverability,
                Some(Recoverability::Inconclusive)
            );
        }
        assert!(!finding(RING, GeoSeverity::Warning).is_inconclusive());
    }

    #[test]
    fn the_verdict_is_confirmed_only_when_nothing_was_skipped_and_the_profile_is_verified() {
        use crate::geodfm::GeoVerdict;
        let clean = report(true, Vec::new());
        assert_eq!(clean.verdict(), GeoVerdict::Confirmed);
        assert_eq!(
            report(false, Vec::new()).verdict(),
            GeoVerdict::Inconclusive
        );
        let skipped = report(true, vec![finding(SKIPPED, GeoSeverity::Info)]);
        assert_eq!(skipped.verdict(), GeoVerdict::Inconclusive);
        let failed = report(
            true,
            vec![
                finding(SKIPPED, GeoSeverity::Info),
                finding(SPACING, GeoSeverity::Error),
            ],
        );
        assert_eq!(failed.verdict(), GeoVerdict::Failed);
        assert_eq!(failed.confirmed_findings(), 1);
        assert_eq!(failed.inconclusive_findings(), 1);
        let json = report_json(&failed);
        assert_eq!(json["verdict"], "failed");
        assert_eq!(json["confirmed_findings"], 1);
        assert_eq!(json["inconclusive_findings"], 1);
        assert_eq!(report_diagnostics(&failed).len(), 2);
    }

    #[test]
    fn the_portuguese_is_the_one_of_portugal() {
        let pt = title(MASK_BRIDGE, Lang::Pt).unwrap();
        assert!(pt.contains("máscara"));
        assert!(title(SILK_ON_PAD, Lang::Pt).unwrap().contains("pastilha"));
        assert!(title("PHOENIX-GDF-999", Lang::En).is_none());
    }
}
