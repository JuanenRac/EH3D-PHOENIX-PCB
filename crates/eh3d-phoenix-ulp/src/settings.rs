// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ulp/src/settings.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings of the reader of user programs, read from the plain `key = value` text
//! `config/ulp.cfg`: every limit of size, tokens, nesting and statements, and how many problems a
//! report lists, and the limits of a run (steps, memory, nesting, output and array size). A missing line keeps the default; an unknown key or a value out of range is
//! refused with its line number.

use crate::codes::{Diag, SETTINGS_INVALID};

/// The settings of one reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UlpSettings {
    /// The largest program, in bytes.
    pub max_source_bytes: usize,
    /// The most tokens a program may have.
    pub max_tokens: usize,
    /// The deepest nesting of blocks, parentheses and expressions.
    pub max_depth: usize,
    /// The most statements (declarations, blocks and functions included) a program may have.
    pub max_statements: usize,
    /// The longest text in quotes, in characters.
    pub max_string_chars: usize,
    /// The longest name, in characters.
    pub max_name_chars: usize,
    /// The most problems that are kept; the rest are counted and the reading goes on to the end.
    pub max_problems: usize,
    /// The most steps a run may take: every statement and every part of an expression counts one.
    pub max_steps: usize,
    /// The most memory the variables of a run may hold, in bytes (text and array elements).
    pub max_memory_bytes: usize,
    /// The deepest nesting of statements, expressions and calls of functions during a run.
    pub max_eval_depth: usize,
    /// The most bytes a run may write.
    pub max_output_bytes: usize,
    /// The most elements one array may have.
    pub max_array_elements: usize,
    /// The one folder a program may read from and write into (`output`, `fileread`, `fileglob`,
    /// `filesize`, `filetime`). Empty: no file is opened. A relative folder is taken from the
    /// directory the command runs in. A program names files inside it with relative names only.
    pub file_dir: String,
    /// The most bytes one file a program writes or reads may have.
    pub max_file_bytes: usize,
    /// The most files a run may open (written or read).
    pub max_files: usize,
    /// How deep the files of `#include` may go, one naming the next.
    pub max_include_depth: usize,
    /// The unit of the grid that `grid.unit` answers: 0 micron, 1 millimetre, 2 mil, 3 inch (the
    /// model keeps no grid of its own).
    pub grid_unit: usize,
    /// The distance of the grid that `grid.distance` answers, in nanometres.
    pub grid_distance_nm: usize,
    /// The longest a sandboxed run may last on the wall clock, in milliseconds; the child process
    /// is stopped when it goes over.
    pub sandbox_wall_ms: usize,
    /// The most bytes the private folder of a sandboxed run may hold, counted when the files are
    /// copied in and when they are copied out.
    pub sandbox_folder_bytes: usize,
    /// The file that gets one line of JSON for each sandboxed run (the hash of the program, the
    /// parameters and the result). Empty: no log.
    pub sandbox_log: String,
    /// Whether the child of a sandboxed run is put under the limits of the operating system (on
    /// Windows, a job object: no other process, no window or clipboard, the memory below
    /// `sandbox_os_memory_bytes`, the child dies with the parent; on Linux and macOS the child
    /// puts ceilings on itself and, on Linux, refuses to start a program or open a socket). 1
    /// yes, 0 no; where the program has no such limit a sandboxed run is refused while this is 1.
    pub sandbox_os_limits: usize,
    /// The most memory the whole child process may use under those limits, in bytes.
    pub sandbox_os_memory_bytes: usize,
    /// The largest file the child may write under those limits (Linux and macOS), in bytes.
    pub sandbox_os_max_file_bytes: usize,
    /// The most files the child may have open under those limits (Linux and macOS).
    pub sandbox_os_max_open_files: usize,
    /// The ceiling of processor time of the child under those limits (Linux and macOS), in seconds.
    pub sandbox_os_cpu_seconds: usize,
    /// Whether a program may ask for a change of the design with `exit("<commands>")`: the
    /// commands are kept as a script and applied, as one reversible step on a copy, only by
    /// `phoenix ulp run --design-out`. 0 no (the default: the call is refused), 1 yes.
    pub allow_design_changes: usize,
    /// The most components and silkscreen texts one program may change in that step.
    pub max_design_changes: usize,
}

impl Default for UlpSettings {
    fn default() -> Self {
        UlpSettings {
            max_source_bytes: 1_048_576,
            max_tokens: 200_000,
            max_depth: 100,
            max_statements: 50_000,
            max_string_chars: 65_536,
            max_name_chars: 128,
            max_problems: 50,
            max_steps: 1_000_000,
            max_memory_bytes: 16_777_216,
            max_eval_depth: 200,
            max_output_bytes: 1_048_576,
            max_array_elements: 100_000,
            file_dir: String::new(),
            max_file_bytes: 1_048_576,
            max_files: 64,
            max_include_depth: 8,
            grid_unit: 1,
            grid_distance_nm: 1_000_000,
            sandbox_wall_ms: 20_000,
            sandbox_folder_bytes: 16_777_216,
            sandbox_log: String::new(),
            sandbox_os_limits: 1,
            sandbox_os_memory_bytes: 1_073_741_824,
            sandbox_os_max_file_bytes: 67_108_864,
            sandbox_os_max_open_files: 64,
            sandbox_os_cpu_seconds: 300,
            allow_design_changes: 0,
            max_design_changes: 200,
        }
    }
}

/// The largest nesting that the settings may ask for: the reader calls itself once for each level.
pub const DEPTH_CEILING: usize = 500;

/// The largest nesting of a run that the settings may ask for: the evaluator calls itself once for
/// each level, on a stack made for it.
pub const EVAL_DEPTH_CEILING: usize = 2000;

impl UlpSettings {
    /// Parses a settings text. Blank lines and lines starting with `#` are ignored.
    pub fn parse(text: &str) -> Result<UlpSettings, Diag> {
        let mut s = UlpSettings::default();
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (key, value) = trimmed
                .split_once('=')
                .ok_or_else(|| Diag::at(SETTINGS_INVALID, line, 1, "not key = value"))?;
            let (key, value) = (key.trim(), value.trim());
            let bad = || {
                Diag::at(
                    SETTINGS_INVALID,
                    line,
                    1,
                    format!("the value of {key} is not valid"),
                )
            };
            let number = || value.parse::<usize>().map_err(|_| bad());
            match key {
                "max_source_bytes" => s.max_source_bytes = number()?,
                "max_tokens" => s.max_tokens = number()?,
                "max_depth" => s.max_depth = number()?,
                "max_statements" => s.max_statements = number()?,
                "max_string_chars" => s.max_string_chars = number()?,
                "max_name_chars" => s.max_name_chars = number()?,
                "max_problems" => s.max_problems = number()?,
                "max_steps" => s.max_steps = number()?,
                "max_memory_bytes" => s.max_memory_bytes = number()?,
                "max_eval_depth" => s.max_eval_depth = number()?,
                "max_output_bytes" => s.max_output_bytes = number()?,
                "max_array_elements" => s.max_array_elements = number()?,
                "file_dir" => s.file_dir = value.to_owned(),
                "max_file_bytes" => s.max_file_bytes = number()?,
                "max_files" => s.max_files = number()?,
                "max_include_depth" => s.max_include_depth = number()?,
                "grid_unit" => s.grid_unit = number()?,
                "grid_distance_nm" => s.grid_distance_nm = number()?,
                "sandbox_wall_ms" => s.sandbox_wall_ms = number()?,
                "sandbox_folder_bytes" => s.sandbox_folder_bytes = number()?,
                "sandbox_log" => s.sandbox_log = value.to_owned(),
                "sandbox_os_limits" => s.sandbox_os_limits = number()?,
                "sandbox_os_memory_bytes" => s.sandbox_os_memory_bytes = number()?,
                "sandbox_os_max_file_bytes" => s.sandbox_os_max_file_bytes = number()?,
                "sandbox_os_max_open_files" => s.sandbox_os_max_open_files = number()?,
                "sandbox_os_cpu_seconds" => s.sandbox_os_cpu_seconds = number()?,
                "allow_design_changes" => s.allow_design_changes = number()?,
                "max_design_changes" => s.max_design_changes = number()?,
                _ => {
                    return Err(Diag::at(
                        SETTINGS_INVALID,
                        line,
                        1,
                        format!("unknown key {key}"),
                    ))
                }
            }
        }
        s.validate()?;
        Ok(s)
    }

    /// The settings as the text that [`UlpSettings::parse`] reads back to the same values. The
    /// sandbox gives it to the child process.
    pub fn to_text(&self) -> String {
        let numbers = [
            ("max_source_bytes", self.max_source_bytes),
            ("max_tokens", self.max_tokens),
            ("max_depth", self.max_depth),
            ("max_statements", self.max_statements),
            ("max_string_chars", self.max_string_chars),
            ("max_name_chars", self.max_name_chars),
            ("max_problems", self.max_problems),
            ("max_steps", self.max_steps),
            ("max_memory_bytes", self.max_memory_bytes),
            ("max_eval_depth", self.max_eval_depth),
            ("max_output_bytes", self.max_output_bytes),
            ("max_array_elements", self.max_array_elements),
            ("max_file_bytes", self.max_file_bytes),
            ("max_files", self.max_files),
            ("max_include_depth", self.max_include_depth),
            ("grid_unit", self.grid_unit),
            ("grid_distance_nm", self.grid_distance_nm),
            ("sandbox_wall_ms", self.sandbox_wall_ms),
            ("sandbox_folder_bytes", self.sandbox_folder_bytes),
            ("sandbox_os_limits", self.sandbox_os_limits),
            ("sandbox_os_memory_bytes", self.sandbox_os_memory_bytes),
            ("sandbox_os_max_file_bytes", self.sandbox_os_max_file_bytes),
            ("sandbox_os_max_open_files", self.sandbox_os_max_open_files),
            ("sandbox_os_cpu_seconds", self.sandbox_os_cpu_seconds),
            ("allow_design_changes", self.allow_design_changes),
            ("max_design_changes", self.max_design_changes),
        ];
        let mut text = String::new();
        for (key, value) in numbers {
            text.push_str(&format!("{key} = {value}\n"));
        }
        text.push_str(&format!("file_dir = {}\n", self.file_dir));
        text.push_str(&format!("sandbox_log = {}\n", self.sandbox_log));
        text
    }

    /// Checks the ranges that the reader relies on.
    pub fn validate(&self) -> Result<(), Diag> {
        let fail = |what: &str| Err(Diag::new(SETTINGS_INVALID, what.to_string()));
        if !(1..=1 << 30).contains(&self.max_source_bytes) {
            return fail("max_source_bytes must be between 1 and 1073741824");
        }
        if !(1..=100_000_000).contains(&self.max_tokens) {
            return fail("max_tokens must be between 1 and 100000000");
        }
        if !(1..=DEPTH_CEILING).contains(&self.max_depth) {
            return fail("max_depth must be between 1 and 500");
        }
        if !(1..=10_000_000).contains(&self.max_statements) {
            return fail("max_statements must be between 1 and 10000000");
        }
        if !(1..=1 << 24).contains(&self.max_string_chars) {
            return fail("max_string_chars must be between 1 and 16777216");
        }
        if !(1..=4096).contains(&self.max_name_chars) {
            return fail("max_name_chars must be between 1 and 4096");
        }
        if !(1..=100_000).contains(&self.max_problems) {
            return fail("max_problems must be between 1 and 100000");
        }
        if !(1..=4_000_000_000).contains(&self.max_steps) {
            return fail("max_steps must be between 1 and 4000000000");
        }
        if !(1024..=1 << 30).contains(&self.max_memory_bytes) {
            return fail("max_memory_bytes must be between 1024 and 1073741824");
        }
        if !(1..=EVAL_DEPTH_CEILING).contains(&self.max_eval_depth) {
            return fail("max_eval_depth must be between 1 and 2000");
        }
        if !(0..=1 << 30).contains(&self.max_output_bytes) {
            return fail("max_output_bytes must be between 0 and 1073741824");
        }
        if !(1..=10_000_000).contains(&self.max_array_elements) {
            return fail("max_array_elements must be between 1 and 10000000");
        }
        if !(1..=1 << 30).contains(&self.max_file_bytes) {
            return fail("max_file_bytes must be between 1 and 1073741824");
        }
        if !(1..=10_000).contains(&self.max_files) {
            return fail("max_files must be between 1 and 10000");
        }
        if !(1..=64).contains(&self.max_include_depth) {
            return fail("max_include_depth must be between 1 and 64");
        }
        if self.grid_unit > 3 {
            return fail("grid_unit must be between 0 and 3");
        }
        if !(1..=1_000_000_000).contains(&self.grid_distance_nm) {
            return fail("grid_distance_nm must be between 1 and 1000000000");
        }
        if !(100..=3_600_000).contains(&self.sandbox_wall_ms) {
            return fail("sandbox_wall_ms must be between 100 and 3600000");
        }
        if !(1..=1 << 30).contains(&self.sandbox_folder_bytes) {
            return fail("sandbox_folder_bytes must be between 1 and 1073741824");
        }
        if self.sandbox_os_limits > 1 {
            return fail("sandbox_os_limits must be 0 or 1");
        }
        if self.allow_design_changes > 1 {
            return fail("allow_design_changes must be 0 or 1");
        }
        if !(1..=100_000).contains(&self.max_design_changes) {
            return fail("max_design_changes must be between 1 and 100000");
        }
        // As u64: the ceiling does not fit in the usize of a 32-bit build.
        if !(1_048_576..=1_u64 << 40).contains(&(self.sandbox_os_memory_bytes as u64)) {
            return fail("sandbox_os_memory_bytes must be between 1048576 and 1099511627776");
        }
        if !(1..=1_u64 << 40).contains(&(self.sandbox_os_max_file_bytes as u64)) {
            return fail("sandbox_os_max_file_bytes must be between 1 and 1099511627776");
        }
        if !(8..=4096).contains(&self.sandbox_os_max_open_files) {
            return fail("sandbox_os_max_open_files must be between 8 and 4096");
        }
        if !(1..=86_400).contains(&self.sandbox_os_cpu_seconds) {
            return fail("sandbox_os_cpu_seconds must be between 1 and 86400");
        }
        if self.sandbox_log.len() > 4096 {
            return fail("sandbox_log is not a valid file name");
        }
        if self.file_dir.len() > 4096 || self.file_dir.contains(' ') {
            return fail("file_dir is not a valid folder name");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_valid_and_a_blank_text_keeps_them() {
        assert!(UlpSettings::default().validate().is_ok());
        assert_eq!(
            UlpSettings::parse("# nothing\n\n").unwrap(),
            UlpSettings::default()
        );
    }

    #[test]
    fn the_file_in_the_config_folder_holds_the_defaults() {
        let text = include_str!("../../../config/ulp.cfg");
        assert_eq!(UlpSettings::parse(text).unwrap(), UlpSettings::default());
    }

    #[test]
    fn the_text_of_the_settings_reads_back_to_the_same_values() {
        let s = UlpSettings {
            max_steps: 77,
            file_dir: "run".to_owned(),
            sandbox_wall_ms: 500,
            sandbox_log: "log.jsonl".to_owned(),
            ..UlpSettings::default()
        };
        assert_eq!(UlpSettings::parse(&s.to_text()).unwrap(), s);
        let d = UlpSettings::default();
        assert_eq!(UlpSettings::parse(&d.to_text()).unwrap(), d);
    }

    #[test]
    fn lines_change_the_values() {
        let s = UlpSettings::parse(
            "max_source_bytes = 100\nmax_tokens = 50\nmax_depth = 8\nmax_statements = 9\nmax_string_chars = 20\nmax_name_chars = 12\nmax_problems = 3\n",
        )
        .unwrap();
        assert_eq!(
            (
                s.max_source_bytes,
                s.max_tokens,
                s.max_depth,
                s.max_statements,
                s.max_string_chars,
                s.max_name_chars,
                s.max_problems
            ),
            (100, 50, 8, 9, 20, 12, 3)
        );
    }

    #[test]
    fn a_bad_line_is_refused_with_its_number() {
        for (text, line) in [
            ("max_tokens\n", 1),
            ("\nmax_tokens = many\n", 2),
            ("# x\n\nunknown_key = 1\n", 3),
            ("max_depth = -1\n", 1),
        ] {
            let e = UlpSettings::parse(text).unwrap_err();
            assert_eq!(e.code, SETTINGS_INVALID, "{text:?}");
            assert_eq!(e.line, line, "{text:?}");
        }
    }

    #[test]
    fn a_value_out_of_range_is_refused() {
        for text in [
            "max_source_bytes = 0",
            "max_tokens = 0",
            "max_depth = 0",
            "max_depth = 501",
            "max_statements = 0",
            "max_string_chars = 0",
            "max_name_chars = 0",
            "max_name_chars = 4097",
            "max_problems = 0",
            "max_problems = 100001",
            "max_steps = 0",
            "max_steps = 4000000001",
            "max_memory_bytes = 1023",
            "max_eval_depth = 0",
            "max_eval_depth = 2001",
            "max_output_bytes = 1073741825",
            "max_array_elements = 0",
            "max_file_bytes = 0",
            "max_files = 0",
            "max_files = 10001",
            "grid_unit = 4",
            "grid_distance_nm = 0",
            "sandbox_wall_ms = 99",
            "sandbox_wall_ms = 3600001",
            "sandbox_folder_bytes = 0",
            "sandbox_os_limits = 2",
            "sandbox_os_memory_bytes = 1048575",
            "sandbox_os_max_file_bytes = 0",
            "sandbox_os_max_open_files = 7",
            "sandbox_os_max_open_files = 4097",
            "sandbox_os_cpu_seconds = 0",
            "sandbox_os_cpu_seconds = 86401",
            "allow_design_changes = 2",
            "max_design_changes = 0",
            "max_design_changes = 100001",
        ] {
            let e = UlpSettings::parse(text).unwrap_err();
            assert_eq!(e.code, SETTINGS_INVALID, "{text}");
        }
    }
}
