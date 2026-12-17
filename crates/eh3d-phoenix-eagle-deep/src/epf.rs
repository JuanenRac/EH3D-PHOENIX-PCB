// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-deep/src/epf.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The project files of EAGLE (`.epf`): text in the form of an INI file. The section `[Eagle]`
//! gives the version and the platform, `[Globals]` the options of the project and the libraries
//! it used (`UsedLibraryUrn`, once for each), a section `[Win_n]` describes one window (its
//! `Type`, its `Number` and, for the editors, the `File` it has open) and `[Desktop]` names the
//! windows that are open, in order.
//!
//! What matters to a design is read: the files the project has open (the schematic and the board
//! of the project), the libraries it used and the windows. The look of the windows (the view, the
//! lists of widths and drills, the grid) is counted and kept as it was, not interpreted. The form
//! is written from the files this reader was tried on and has not been compared with the other
//! versions of EAGLE.

use crate::codes::{DeepError, PROJECT_INVALID};

/// The most lines of a project file.
pub const MAX_LINES: usize = 200_000;
/// The most bytes of a project file.
pub const MAX_BYTES: usize = 8 << 20;

/// A window of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpfWindow {
    /// The section name (`Win_1`).
    pub section: String,
    /// The kind of window (`Schematic Editor`, `Board Editor`, `Control Panel`...).
    pub kind: String,
    /// The file it has open, when it is an editor.
    pub file: Option<String>,
    /// The number the window has.
    pub number: Option<i64>,
    /// How many other settings the section holds (the view, the lists, the grid).
    pub settings: usize,
}

/// A project file read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Epf {
    /// The version of EAGLE, as written (`09 05 02`).
    pub version: String,
    /// The platform.
    pub platform: String,
    /// The libraries the project used (the URNs), in order.
    pub libraries: Vec<String>,
    /// How many other entries `[Globals]` holds.
    pub globals: usize,
    /// The windows, in the order of the file.
    pub windows: Vec<EpfWindow>,
    /// The windows that are open, in order (`[Desktop]`).
    pub open: Vec<String>,
}

fn invalid(line: usize, detail: &str) -> DeepError {
    DeepError::new(PROJECT_INVALID, format!("line {line}: {detail}"))
}

/// The value of a line `key=value`: text inside double quotes (which may not hold one) or a bare
/// word.
fn value_of(raw: &str) -> Option<String> {
    let raw = raw.trim();
    match raw.strip_prefix('"') {
        Some(rest) => rest
            .strip_suffix('"')
            .filter(|v| !v.contains('"'))
            .map(str::to_owned),
        None => Some(raw.to_owned()),
    }
}

impl Epf {
    /// Reads a project file.
    pub fn parse(text: &str) -> Result<Epf, DeepError> {
        if text.len() > MAX_BYTES {
            return Err(DeepError::new(
                PROJECT_INVALID,
                format!("the file is over {MAX_BYTES} bytes"),
            ));
        }
        let mut epf = Epf::default();
        let mut section = String::new();
        let mut seen_eagle = false;
        for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let number = n + 1;
            if number > MAX_LINES {
                return Err(invalid(number, "more lines than the limit"));
            }
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[') {
                let name = name
                    .strip_suffix(']')
                    .ok_or_else(|| invalid(number, "a section that is not closed"))?;
                if name.is_empty() {
                    return Err(invalid(number, "a section with no name"));
                }
                section = name.to_owned();
                seen_eagle |= section == "Eagle";
                if section.starts_with("Win_") {
                    epf.windows.push(EpfWindow {
                        section: section.clone(),
                        kind: String::new(),
                        file: None,
                        number: None,
                        settings: 0,
                    });
                }
                continue;
            }
            let (key, raw) = line
                .split_once('=')
                .ok_or_else(|| invalid(number, "a line that is not key=value"))?;
            let key = key.trim();
            let value = value_of(raw).ok_or_else(|| invalid(number, "a value with a bad quote"))?;
            if section.is_empty() {
                return Err(invalid(number, "an entry before the first section"));
            }
            match (section.as_str(), key) {
                ("Eagle", "Version") => epf.version = value,
                ("Eagle", "Platform") => epf.platform = value,
                ("Globals", "UsedLibraryUrn") => epf.libraries.push(value),
                ("Globals", _) => epf.globals += 1,
                ("Desktop", "Window") => epf.open.push(value),
                (s, _) if s.starts_with("Win_") => {
                    if let Some(w) = epf.windows.last_mut() {
                        match key {
                            "Type" => w.kind = value,
                            "File" => w.file = Some(value),
                            "Number" => w.number = value.parse().ok(),
                            _ => w.settings += 1,
                        }
                    }
                }
                _ => {}
            }
        }
        if !seen_eagle {
            return Err(DeepError::new(
                PROJECT_INVALID,
                "there is no [Eagle] section",
            ));
        }
        Ok(epf)
    }

    /// The files that the editors of the project have open, in order and without repeats.
    pub fn files(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for file in self.windows.iter().filter_map(|w| w.file.as_deref()) {
            if !out.contains(&file) {
                out.push(file);
            }
        }
        out
    }

    /// The windows named by `[Desktop]` that no section describes.
    pub fn missing_windows(&self) -> Vec<&str> {
        self.open
            .iter()
            .filter(|name| !self.windows.iter().any(|w| &w.section == *name))
            .map(String::as_str)
            .collect()
    }

    /// The report.
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "project file, EAGLE version {}, platform {}\n{} libraries used, {} entries in the globals, {} windows ({} open)\n",
            self.version,
            self.platform,
            self.libraries.len(),
            self.globals,
            self.windows.len(),
            self.open.len()
        );
        for w in &self.windows {
            out.push_str(&format!("{}: {}", w.section, w.kind));
            if let Some(file) = &w.file {
                out.push_str(&format!(", file {file}"));
            }
            out.push('\n');
        }
        for name in self.missing_windows() {
            out.push_str(&format!("the desktop names {name}, which has no section\n"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPF: &str = "[Eagle]\nVersion=\"09 05 02\"\nPlatform=\"Windows\"\nGlobals=\"Globals\"\nDesktop=\"Desktop\"\n\n[Globals]\nAutoSaveProject=1\nUsedLibraryUrn=\"urn:adsk.eagle:library:1\"\nUsedLibraryUrn=\"urn:adsk.eagle:library:2\"\n\n[Win_1]\nType=\"Schematic Editor\"\nNumber=1\nFile=\"a.sch\"\nView=\"0 0 1 1\"\n\n[Win_2]\nType=\"Board Editor\"\nNumber=2\nFile=\"a.brd\"\n\n[Win_3]\nType=\"Control Panel\"\nNumber=0\n\n[Desktop]\nScreen=\"1920 1080\"\nWindow=\"Win_1\"\nWindow=\"Win_2\"\nWindow=\"Win_3\"\nWindow=\"Win_9\"\n";

    #[test]
    fn a_project_is_read() {
        let epf = Epf::parse(EPF).unwrap();
        assert_eq!(
            (epf.version.as_str(), epf.platform.as_str()),
            ("09 05 02", "Windows")
        );
        assert_eq!(epf.libraries.len(), 2);
        assert_eq!(epf.globals, 1);
        assert_eq!(epf.windows.len(), 3);
        assert_eq!(epf.windows[0].kind, "Schematic Editor");
        assert_eq!(epf.windows[0].settings, 1);
        assert_eq!(epf.windows[2].number, Some(0));
        assert_eq!(epf.files(), ["a.sch", "a.brd"]);
        assert_eq!(epf.open.len(), 4);
        assert_eq!(epf.missing_windows(), ["Win_9"]);
        assert!(epf.to_text().contains("Win_9, which has no section"));
    }

    #[test]
    fn a_byte_order_mark_and_comments_are_taken() {
        let text = format!("\u{feff}; a note\n{EPF}");
        assert!(Epf::parse(&text).is_ok());
    }

    #[test]
    fn what_is_not_a_project_is_refused() {
        for text in [
            "",
            "[Globals]\nA=1\n",
            "A=1\n[Eagle]\n",
            "[Eagle\nVersion=1\n",
            "[Eagle]\nthis is not an entry\n",
            "[Eagle]\nVersion=\"1\n",
            "[]\n",
        ] {
            assert!(Epf::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn the_limits_hold() {
        let long = format!("[Eagle]\n{}", "A=1\n".repeat(MAX_LINES));
        assert!(Epf::parse(&long).is_err());
    }
}
