// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/router_texts.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts of `autoroute compare` and of `autoroute native --push` in the eight languages.

use eh3d_phoenix_rules::Lang;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Text {
    Board,
    Router,
    Routed,
    Tracks,
    Vias,
    Length,
    Seconds,
    Note,
    ExternalOff,
    ExternalMissing,
    ExternalDryRun,
    Pushed,
}

/// The text in a language. In [`Text::Pushed`], `{n}` and `{m}` stand for the two numbers.
pub(crate) fn text(key: Text, lang: Lang) -> &'static str {
    // en, es, de, fr, it, ja, zh, pt
    let all: [&'static str; 8] = match key {
        Text::Board => [
            "board", "placa", "Platine", "carte", "scheda", "基板", "电路板", "placa",
        ],
        Text::Router => [
            "router", "trazador", "Router", "routeur", "router", "ルーター", "布线器", "traçador",
        ],
        Text::Routed => [
            "routed", "trazadas", "geroutet", "routées", "tracciate", "配線済み", "已布通",
            "traçadas",
        ],
        Text::Tracks => [
            "tracks", "pistas", "Leiterbahnen", "pistes", "piste", "配線", "走线", "pistas",
        ],
        Text::Vias => ["vias", "vías", "Vias", "vias", "via", "ビア", "过孔", "vias"],
        Text::Length => [
            "length (mm)", "longitud (mm)", "Länge (mm)", "longueur (mm)", "lunghezza (mm)",
            "長さ (mm)", "长度 (mm)", "comprimento (mm)",
        ],
        Text::Seconds => [
            "seconds", "segundos", "Sekunden", "secondes", "secondi", "秒", "秒", "segundos",
        ],
        Text::Note => ["note", "nota", "Hinweis", "remarque", "nota", "備考", "备注", "nota"],
        Text::ExternalOff => [
            "external autorouter not run: it is switched off (enabled = false)",
            "trazador externo no ejecutado: está apagado (enabled = false)",
            "externer Autorouter nicht gestartet: er ist ausgeschaltet (enabled = false)",
            "routeur externe non lancé : il est désactivé (enabled = false)",
            "router esterno non avviato: è disattivato (enabled = false)",
            "外部オートルーターは実行していません：無効です (enabled = false)",
            "未运行外部自动布线器：已关闭 (enabled = false)",
            "traçador externo não executado: está desligado (enabled = false)",
        ],
        Text::ExternalMissing => [
            "external autorouter not run: the program of the settings is not installed",
            "trazador externo no ejecutado: el programa de los ajustes no está instalado",
            "externer Autorouter nicht gestartet: das eingestellte Programm ist nicht installiert",
            "routeur externe non lancé : le programme des réglages n'est pas installé",
            "router esterno non avviato: il programma delle impostazioni non è installato",
            "外部オートルーターは実行していません：設定のプログラムがインストールされていません",
            "未运行外部自动布线器：设置中的程序未安装",
            "traçador externo não executado: o programa das definições não está instalado",
        ],
        Text::ExternalDryRun => [
            "external autorouter not run: give --execute to start it",
            "trazador externo no ejecutado: añade --execute para arrancarlo",
            "externer Autorouter nicht gestartet: mit --execute starten",
            "routeur externe non lancé : ajoutez --execute pour le démarrer",
            "router esterno non avviato: aggiungi --execute per avviarlo",
            "外部オートルーターは実行していません：開始するには --execute を指定してください",
            "未运行外部自动布线器：使用 --execute 启动",
            "traçador externo não executado: acrescente --execute para o iniciar",
        ],
        Text::Pushed => [
            "push: {n} of {m} connections left open were routed by pushing tracks aside",
            "empuje: {n} de {m} conexiones pendientes se trazaron apartando pistas",
            "Schieben: {n} von {m} offenen Verbindungen durch Wegschieben von Leiterbahnen geroutet",
            "poussée : {n} des {m} connexions restantes routées en écartant des pistes",
            "spinta: {n} di {m} connessioni rimaste tracciate spostando piste",
            "押しのけ：未配線 {m} 本のうち {n} 本を、配線を押しのけて接続しました",
            "推挤：{m} 条未布通的连接中有 {n} 条通过推开走线布通",
            "empurrar: {n} de {m} ligações em falta foram traçadas afastando pistas",
        ],
    };
    all[match lang {
        Lang::En => 0,
        Lang::Es => 1,
        Lang::De => 2,
        Lang::Fr => 3,
        Lang::It => 4,
        Lang::Ja => 5,
        Lang::Zh => 6,
        Lang::Pt => 7,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_push_text_keeps_its_two_numbers_in_every_language() {
        for tag in ["en", "es", "de", "fr", "it", "ja", "zh", "pt"] {
            let lang = Lang::from_tag(tag).unwrap();
            let line = text(Text::Pushed, lang);
            assert!(line.contains("{n}") && line.contains("{m}"), "{tag}");
        }
    }
}
