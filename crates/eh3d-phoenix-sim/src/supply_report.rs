// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/supply_report.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The text report of a design of [`crate::supply`] in the eight languages: one line for each
//! quantity with its value, the kind of result and whether the model holds for it, then what the
//! model leaves out. The same design and language give the same text.

use eh3d_phoenix_rules::Lang;

use crate::supply::{Design, Reason, ResultKind, Validity};

/// One text in the order of [`Lang::ALL`].
type Words = [&'static str; 8];

/// Which design a report is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportOf {
    /// A buck converter.
    Buck,
    /// A flyback converter fed from the mains.
    Flyback,
}

const TITLE_BUCK: Words = [
    "Buck converter (ideal parts, continuous conduction)",
    "Convertidor reductor (piezas ideales, conducción continua)",
    "Abwärtswandler (ideale Bauteile, kontinuierlicher Betrieb)",
    "Convertisseur abaisseur (composants idéaux, conduction continue)",
    "Convertitore buck (componenti ideali, conduzione continua)",
    "降圧コンバータ（理想部品、連続導通）",
    "降压变换器（理想元件，连续导通）",
    "Conversor redutor (componentes ideais, condução contínua)",
];

const TITLE_FLYBACK: Words = [
    "Flyback converter from the mains (ideal parts)",
    "Convertidor flyback desde la red (piezas ideales)",
    "Sperrwandler am Netz (ideale Bauteile)",
    "Convertisseur flyback sur le secteur (composants idéaux)",
    "Convertitore flyback dalla rete (componenti ideali)",
    "商用電源入力のフライバックコンバータ（理想部品）",
    "市电输入反激变换器（理想元件）",
    "Conversor flyback a partir da rede (componentes ideais)",
];

const INSIDE: Words = [
    "inside the model",
    "dentro del modelo",
    "innerhalb des Modells",
    "dans le modèle",
    "entro il modello",
    "モデルの範囲内",
    "在模型范围内",
    "dentro do modelo",
];

const OUTSIDE: Words = [
    "OUTSIDE THE MODEL",
    "FUERA DEL MODELO",
    "AUSSERHALB DES MODELLS",
    "HORS DU MODÈLE",
    "FUORI DAL MODELLO",
    "モデルの範囲外",
    "超出模型范围",
    "FORA DO MODELO",
];

const NOT_REAL: Words = [
    "Not compared with any real supply: check it against the data sheets and measure it.",
    "No comparado con ninguna fuente real: compruébelo con las hojas de datos y mídalo.",
    "Mit keinem realen Netzteil verglichen: mit den Datenblättern prüfen und nachmessen.",
    "Comparé à aucune alimentation réelle : vérifiez avec les fiches techniques et mesurez.",
    "Non confrontato con alcun alimentatore reale: verificare con i datasheet e misurare.",
    "実際の電源との比較はしていません。データシートで確認し、実測してください。",
    "未与任何实际电源对比：请对照数据手册核对并实测。",
    "Não comparado com nenhuma fonte real: confirme nas folhas de dados e meça.",
];

const MAINS: Words = [
    "Mains voltage: isolation, clearance, creepage, protection and safety standards are not checked here.",
    "Tensión de red: aquí no se comprueban el aislamiento, las distancias, las protecciones ni las normas de seguridad.",
    "Netzspannung: Isolation, Luft- und Kriechstrecken, Schutz und Sicherheitsnormen werden hier nicht geprüft.",
    "Tension du secteur : l'isolation, les distances, les protections et les normes de sécurité ne sont pas vérifiées ici.",
    "Tensione di rete: isolamento, distanze, protezioni e norme di sicurezza non sono verificati qui.",
    "商用電源電圧です。絶縁、空間・沿面距離、保護、安全規格はここでは確認しません。",
    "涉及市电电压：此处不检查隔离、电气间隙、爬电距离、保护和安全标准。",
    "Tensão da rede: o isolamento, as distâncias, as proteções e as normas de segurança não são verificados aqui.",
];

/// The kind of a result in `lang`.
pub fn kind_word(kind: ResultKind, lang: Lang) -> &'static str {
    let words: Words = match kind {
        ResultKind::Calculated => [
            "calculated",
            "calculado",
            "berechnet",
            "calculé",
            "calcolato",
            "計算値",
            "计算值",
            "calculado",
        ],
        ResultKind::Estimated => [
            "estimated",
            "estimado",
            "geschätzt",
            "estimé",
            "stimato",
            "推定値",
            "估计值",
            "estimado",
        ],
        ResultKind::Assumed => [
            "assumed",
            "supuesto",
            "angenommen",
            "supposé",
            "ipotizzato",
            "仮定値",
            "假定值",
            "pressuposto",
        ],
    };
    pick(words, lang)
}

/// Why a quantity is outside its model, in `lang`.
pub fn reason_words(reason: Reason, lang: Lang) -> &'static str {
    let words: Words = match reason {
        Reason::DutyOutOfRange => [
            "duty cycle out of range",
            "ciclo de trabajo fuera de rango",
            "Tastgrad außerhalb des Bereichs",
            "rapport cyclique hors plage",
            "duty cycle fuori intervallo",
            "デューティ比が範囲外",
            "占空比超出范围",
            "ciclo de trabalho fora do intervalo",
        ],
        Reason::RippleOutOfRange => [
            "current ripple out of range",
            "rizado de corriente fuera de rango",
            "Stromwelligkeit außerhalb des Bereichs",
            "ondulation de courant hors plage",
            "ondulazione di corrente fuori intervallo",
            "電流リップルが範囲外",
            "电流纹波超出范围",
            "ondulação da corrente fora do intervalo",
        ],
        Reason::LeavesContinuousConduction => [
            "leaves continuous conduction at a load in use",
            "sale de conducción continua con una carga en uso",
            "verlässt den kontinuierlichen Betrieb bei genutzter Last",
            "quitte la conduction continue à une charge utilisée",
            "esce dalla conduzione continua con un carico in uso",
            "使用する負荷で連続導通を外れる",
            "在使用的负载下脱离连续导通",
            "sai da condução contínua com uma carga em uso",
        ],
        Reason::OutputNotBelowInput => [
            "output not below the lowest input",
            "la salida no queda por debajo de la entrada mínima",
            "Ausgang nicht unter der kleinsten Eingangsspannung",
            "sortie non inférieure à l'entrée minimale",
            "uscita non inferiore all'ingresso minimo",
            "出力が最低入力より低くない",
            "输出不低于最低输入",
            "a saída não fica abaixo da entrada mínima",
        ],
        Reason::DiscontinuousConduction => [
            "discontinuous conduction",
            "conducción discontinua",
            "lückender Betrieb",
            "conduction discontinue",
            "conduzione discontinua",
            "不連続導通",
            "断续导通",
            "condução descontínua",
        ],
        Reason::BulkRippleTooLarge => [
            "bulk capacitor voltage falls too far",
            "la tensión del condensador de entrada cae demasiado",
            "Spannung des Zwischenkreiskondensators sinkt zu stark",
            "la tension du condensateur d'entrée chute trop",
            "la tensione del condensatore di ingresso cala troppo",
            "入力平滑コンデンサの電圧低下が大きすぎる",
            "输入储能电容电压跌落过大",
            "a tensão do condensador de entrada cai demasiado",
        ],
    };
    pick(words, lang)
}

/// The name of a quantity in `lang`; a name that is not known is given as it is.
pub fn quantity_words(name: &'static str, lang: Lang) -> &'static str {
    let words: Words = match name {
        "duty_min" => [
            "lowest duty cycle",
            "ciclo de trabajo mínimo",
            "kleinster Tastgrad",
            "rapport cyclique minimal",
            "duty cycle minimo",
            "最小デューティ比",
            "最小占空比",
            "ciclo de trabalho mínimo",
        ],
        "duty_max" => [
            "highest duty cycle",
            "ciclo de trabajo máximo",
            "größter Tastgrad",
            "rapport cyclique maximal",
            "duty cycle massimo",
            "最大デューティ比",
            "最大占空比",
            "ciclo de trabalho máximo",
        ],
        "inductance" => [
            "inductance",
            "inductancia",
            "Induktivität",
            "inductance",
            "induttanza",
            "インダクタンス",
            "电感量",
            "indutância",
        ],
        "inductor_peak_current" => [
            "peak current of the inductor",
            "corriente de pico de la bobina",
            "Spitzenstrom der Drossel",
            "courant de crête de la bobine",
            "corrente di picco dell'induttore",
            "インダクタのピーク電流",
            "电感峰值电流",
            "corrente de pico da bobina",
        ],
        "output_capacitance_min" => [
            "least output capacitance",
            "capacidad de salida mínima",
            "kleinste Ausgangskapazität",
            "capacité de sortie minimale",
            "capacità di uscita minima",
            "最小出力容量",
            "最小输出电容",
            "capacidade de saída mínima",
        ],
        "input_capacitor_rms_current" => [
            "RMS current of the input capacitor",
            "corriente eficaz del condensador de entrada",
            "Effektivstrom des Eingangskondensators",
            "courant efficace du condensateur d'entrée",
            "corrente efficace del condensatore di ingresso",
            "入力コンデンサの実効電流",
            "输入电容有效值电流",
            "corrente eficaz do condensador de entrada",
        ],
        "continuous_conduction_boundary_current" => [
            "load current at the boundary of continuous conduction",
            "corriente de carga en el límite de conducción continua",
            "Laststrom an der Grenze des kontinuierlichen Betriebs",
            "courant de charge à la limite de conduction continue",
            "corrente di carico al limite della conduzione continua",
            "連続導通の境界となる負荷電流",
            "连续导通临界负载电流",
            "corrente de carga no limite da condução contínua",
        ],
        "input_power" => [
            "input power",
            "potencia de entrada",
            "Eingangsleistung",
            "puissance d'entrée",
            "potenza di ingresso",
            "入力電力",
            "输入功率",
            "potência de entrada",
        ],
        "dc_voltage_max" => [
            "highest DC voltage after the bridge",
            "tensión continua máxima tras el puente",
            "höchste Gleichspannung nach dem Gleichrichter",
            "tension continue maximale après le pont",
            "tensione continua massima dopo il ponte",
            "整流後の最大直流電圧",
            "整流后最高直流电压",
            "tensão contínua máxima após a ponte",
        ],
        "dc_voltage_min" => [
            "lowest DC voltage (valley)",
            "tensión continua mínima (valle)",
            "kleinste Gleichspannung (Tal)",
            "tension continue minimale (creux)",
            "tensione continua minima (valle)",
            "最小直流電圧（谷）",
            "最低直流电压（谷值）",
            "tensão contínua mínima (vale)",
        ],
        "reflected_voltage" => [
            "reflected voltage",
            "tensión reflejada",
            "reflektierte Spannung",
            "tension réfléchie",
            "tensione riflessa",
            "反射電圧",
            "反射电压",
            "tensão refletida",
        ],
        "turns_ratio" => [
            "turns ratio primary to secondary",
            "relación de espiras primario/secundario",
            "Windungsverhältnis primär zu sekundär",
            "rapport de spires primaire/secondaire",
            "rapporto spire primario/secondario",
            "巻数比（一次対二次）",
            "匝数比（初级比次级）",
            "relação de espiras primário/secundário",
        ],
        "primary_inductance" => [
            "inductance of the primary",
            "inductancia del primario",
            "Primärinduktivität",
            "inductance du primaire",
            "induttanza del primario",
            "一次インダクタンス",
            "初级电感量",
            "indutância do primário",
        ],
        "primary_peak_current" => [
            "peak current of the primary",
            "corriente de pico del primario",
            "Primärspitzenstrom",
            "courant de crête du primaire",
            "corrente di picco del primario",
            "一次ピーク電流",
            "初级峰值电流",
            "corrente de pico do primário",
        ],
        "primary_rms_current" => [
            "RMS current of the primary",
            "corriente eficaz del primario",
            "Primäreffektivstrom",
            "courant efficace du primaire",
            "corrente efficace del primario",
            "一次実効電流",
            "初级有效值电流",
            "corrente eficaz do primário",
        ],
        "switch_voltage" => [
            "voltage across the switch, without the leakage spike",
            "tensión en el interruptor, sin el pico de fuga",
            "Spannung am Schalter ohne Streuspitze",
            "tension sur l'interrupteur, sans la pointe de fuite",
            "tensione sull'interruttore, senza il picco di dispersione",
            "スイッチ電圧（漏れスパイクを除く）",
            "开关管电压（不含漏感尖峰）",
            "tensão no interruptor, sem o pico de fuga",
        ],
        "secondary_peak_current" => [
            "peak current of the secondary",
            "corriente de pico del secundario",
            "Sekundärspitzenstrom",
            "courant de crête du secondaire",
            "corrente di picco del secondario",
            "二次ピーク電流",
            "次级峰值电流",
            "corrente de pico do secundário",
        ],
        "secondary_rms_current" => [
            "RMS current of the secondary",
            "corriente eficaz del secundario",
            "Sekundäreffektivstrom",
            "courant efficace du secondaire",
            "corrente efficace del secondario",
            "二次実効電流",
            "次级有效值电流",
            "corrente eficaz do secundário",
        ],
        "diode_reverse_voltage" => [
            "reverse voltage of the output diode, without ringing",
            "tensión inversa del diodo de salida, sin oscilaciones",
            "Sperrspannung der Ausgangsdiode ohne Überschwingen",
            "tension inverse de la diode de sortie, sans oscillations",
            "tensione inversa del diodo di uscita, senza oscillazioni",
            "出力ダイオードの逆電圧（リンギングを除く）",
            "输出二极管反向电压（不含振铃）",
            "tensão inversa do díodo de saída, sem oscilações",
        ],
        "output_capacitor_rms_current" => [
            "RMS current of the output capacitor",
            "corriente eficaz del condensador de salida",
            "Effektivstrom des Ausgangskondensators",
            "courant efficace du condensateur de sortie",
            "corrente efficace del condensatore di uscita",
            "出力コンデンサの実効電流",
            "输出电容有效值电流",
            "corrente eficaz do condensador de saída",
        ],
        other => [other; 8],
    };
    pick(words, lang)
}

fn pick(words: Words, lang: Lang) -> &'static str {
    Lang::ALL
        .iter()
        .position(|l| *l == lang)
        .map_or(words[0], |i| words[i])
}

/// A value with its unit and the prefix that leaves one to three digits before the point; a
/// quantity with no unit is given as it is, with four decimals.
pub fn engineering(value: f64, unit: &str) -> String {
    if unit.is_empty() {
        return format!("{value:.4}");
    }
    const PREFIXES: [(f64, &str); 7] = [
        (1e6, "M"),
        (1e3, "k"),
        (1.0, ""),
        (1e-3, "m"),
        (1e-6, "u"),
        (1e-9, "n"),
        (1e-12, "p"),
    ];
    let size = value.abs();
    let (scale, prefix) = PREFIXES
        .into_iter()
        .find(|(scale, _)| size >= *scale * 0.999_999_5)
        .unwrap_or((1.0, ""));
    format!("{:.3} {prefix}{unit}", value / scale)
}

/// The report of `design` in `lang`.
pub fn report_text(of: ReportOf, design: &Design, lang: Lang) -> String {
    let title = match of {
        ReportOf::Buck => TITLE_BUCK,
        ReportOf::Flyback => TITLE_FLYBACK,
    };
    let mut text = format!("{}\n", pick(title, lang));
    for q in &design.quantities {
        let validity = match q.validity {
            Validity::Inside => pick(INSIDE, lang).to_owned(),
            Validity::Outside(reason) => {
                format!("{}: {}", pick(OUTSIDE, lang), reason_words(reason, lang))
            }
        };
        text.push_str(&format!(
            "  {}: {} [{}] - {validity}\n",
            quantity_words(q.name, lang),
            engineering(q.value, q.unit),
            kind_word(q.kind, lang),
        ));
    }
    text.push_str(pick(NOT_REAL, lang));
    text.push('\n');
    if of == ReportOf::Flyback {
        text.push_str(pick(MAINS, lang));
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supply::{design_flyback, FlybackRanges, FlybackSpec};

    fn design() -> Design {
        design_flyback(
            &FlybackSpec {
                vac_min: 90.0,
                vac_max: 264.0,
                line_hz: 50.0,
                bulk_capacitance: 100e-6,
                vout: 12.0,
                iout_max: 2.0,
                diode_drop: 0.5,
                efficiency: 0.8,
                switching_hz: 100_000.0,
                duty_max: 0.45,
                ripple_factor: 1.5,
            },
            &FlybackRanges {
                duty: (0.1, 0.5),
                ripple_factor: (0.25, 1.0),
                min_valley_ratio: 0.7,
            },
        )
        .unwrap()
    }

    #[test]
    fn the_report_is_written_in_the_eight_languages() {
        let design = design();
        let mut seen = std::collections::BTreeSet::new();
        for lang in Lang::ALL {
            let text = report_text(ReportOf::Flyback, &design, lang);
            // a line for the title, one for each quantity and two notes
            assert_eq!(text.lines().count(), design.quantities.len() + 3);
            assert!(text.contains(reason_words(Reason::DiscontinuousConduction, lang)));
            for q in &design.quantities {
                assert_ne!(quantity_words(q.name, lang), q.name, "{}", q.name);
            }
            assert!(seen.insert(text), "{} repeats another", lang.tag());
        }
    }

    #[test]
    fn values_are_written_with_a_prefix() {
        assert_eq!(engineering(3e-6, "F"), "3.000 uF");
        assert_eq!(engineering(2.3, "A"), "2.300 A");
        assert_eq!(engineering(0.001, "H"), "1.000 mH");
        assert_eq!(engineering(373.352, "V"), "373.352 V");
        assert_eq!(engineering(6.5, ""), "6.5000");
    }
}
