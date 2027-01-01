// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/settings_file.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings files that the window reads from `config/`. A file that is not there gives the
//! built-in settings without a word; a file that is there and cannot be used gives them too, and
//! the problem is kept so that the window can show it.

use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use eh3d_phoenix_erc::ErcConfig;
use eh3d_phoenix_libedit::LibSettings;
use eh3d_phoenix_route::RouteSettings;
use eh3d_phoenix_rules::Lang;
use eh3d_phoenix_sync::SyncSettings;

/// The largest settings file that is read when the caller sets no smaller limit.
pub const MAX_SETTINGS_BYTES: u64 = 1 << 20;

/// The files that could not be used: the path and why.
static PROBLEMS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn problems_mut() -> MutexGuard<'static, Vec<(String, String)>> {
    PROBLEMS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text_of(path: &str, max_bytes: u64) -> Result<Option<String>, String> {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if meta.len() > max_bytes {
        return Err(format!("larger than {max_bytes} bytes"));
    }
    std::fs::read_to_string(path)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// The settings of the file `path` as `parse` reads them, or the built-in ones when the file is
/// not there or cannot be used; the second case is noted for [`problems`].
pub fn read_settings<T: Default>(
    path: &str,
    max_bytes: u64,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> T {
    let read = text_of(path, max_bytes).and_then(|text| text.map(|t| parse(&t)).transpose());
    let mut list = problems_mut();
    list.retain(|(p, _)| p != path);
    match read {
        Ok(found) => found.unwrap_or_default(),
        Err(why) => {
            list.push((path.to_owned(), why));
            T::default()
        }
    }
}

/// One line for each settings file that could not be used, in the language `lang`.
pub fn problems(lang: Lang) -> Vec<String> {
    const BUILT_IN: [&str; 8] = [
        "the built-in settings are used",
        "se usan los ajustes de fábrica",
        "es gelten die eingebauten Einstellungen",
        "les réglages d'origine sont utilisés",
        "si usano le impostazioni predefinite",
        "組み込みの設定を使います",
        "使用内置设置",
        "são usadas as definições de origem",
    ];
    let column = Lang::ALL
        .iter()
        .position(|l| l.tag() == lang.tag())
        .unwrap_or(0);
    let words = BUILT_IN.get(column).copied().unwrap_or(BUILT_IN[0]);
    problems_mut()
        .iter()
        .map(|(path, why)| format!("{path}: {why} ({words})"))
        .collect()
}

/// The folder of the settings files that the window reads.
pub const CONFIG_DIR: &str = "config";

fn in_dir<T: Default>(dir: &Path, name: &str, parse: impl FnOnce(&str) -> Result<T, String>) -> T {
    let path = dir.join(name);
    read_settings(&path.to_string_lossy(), MAX_SETTINGS_BYTES, parse)
}

/// The settings of the router and of strict edits (`route.cfg` of `dir`).
pub fn route_of(dir: &Path) -> RouteSettings {
    in_dir(dir, "route.cfg", |text| {
        RouteSettings::parse(text).map_err(|e| e.code.to_string())
    })
}

/// The settings of the electrical rule check (`erc.cfg` of `dir`).
pub fn erc_of(dir: &Path) -> ErcConfig {
    in_dir(dir, "erc.cfg", |text| {
        ErcConfig::parse(text).map_err(|e| e.code().to_string())
    })
}

/// The settings of the library editor (`libedit.cfg` of `dir`).
pub fn library_of(dir: &Path) -> LibSettings {
    in_dir(dir, "libedit.cfg", |text| {
        LibSettings::parse(text).map_err(|e| e.code.to_string())
    })
}

/// The settings of the comparison of schematic and board (`sync.cfg` of `dir`).
pub fn sync_of(dir: &Path) -> SyncSettings {
    in_dir(dir, "sync.cfg", |text| {
        SyncSettings::parse(text).map_err(|e| e.code().to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_reads_the_settings_of_the_router_the_checks_and_the_libraries() {
        let dir = tempfile::tempdir().unwrap();
        let names = ["route.cfg", "erc.cfg", "libedit.cfg", "sync.cfg"];
        for name in names {
            std::fs::write(dir.path().join(name), "no_such_key = 1\n").unwrap();
        }
        assert_eq!(route_of(dir.path()), RouteSettings::default());
        assert_eq!(erc_of(dir.path()), ErcConfig::default());
        let _ = library_of(dir.path());
        let _ = sync_of(dir.path());
        let told = problems(Lang::En);
        for name in names {
            let path = dir.path().join(name).to_string_lossy().into_owned();
            assert!(told.iter().any(|l| l.contains(&path)), "{name}: {told:?}");
        }
    }

    fn number(text: &str) -> Result<u32, String> {
        text.trim()
            .strip_prefix("limit = ")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| "unknown key".to_owned())
    }

    #[test]
    fn a_settings_file_with_a_mistake_is_told_and_one_that_is_not_there_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.cfg");
        let path = path.to_str().unwrap();
        let told = || {
            problems(Lang::En)
                .into_iter()
                .filter(|line| line.contains(path))
                .collect::<Vec<_>>()
        };
        assert_eq!(read_settings(path, 100, number), 0);
        assert!(told().is_empty());
        std::fs::write(path, "limmit = 7").unwrap();
        assert_eq!(read_settings(path, 100, number), 0);
        assert_eq!(told().len(), 1);
        assert!(told()[0].contains("unknown key (the built-in settings are used)"));
        assert_eq!(read_settings(path, 4, number), 0);
        assert!(told()[0].contains("larger than 4 bytes"));
        std::fs::write(path, "limit = 7").unwrap();
        assert_eq!(read_settings(path, 100, number), 7);
        assert!(told().is_empty());
    }
}
