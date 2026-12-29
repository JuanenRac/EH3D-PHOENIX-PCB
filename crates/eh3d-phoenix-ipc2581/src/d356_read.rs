// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/src/d356_read.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the pad records of an IPC-D-356A netlist, in the columns that [`crate::d356`] writes.
//!
//! **State: prototype.** Read: the units line (`CUST 0` in 0.0001 inch, `CUST 1` in micrometres),
//! the records `317` and `327` and the end record `999`. Every other line is counted and skipped.
//! It has only been run on files written by this repository and by its tests, never on a file of
//! another program or of a tester.

/// The most records kept.
const MAX_RECORDS: usize = 200_000;

/// The largest file that is read, in bytes.
pub const MAX_BYTES: usize = 32 * 1024 * 1024;

/// One pad record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct D356Record {
    /// The net, as written (trimmed).
    pub net: String,
    /// The reference designator (trimmed).
    pub refdes: String,
    /// The pin (trimmed).
    pub pin: String,
    /// The diameter of the hole in nanometres, when the pad has one.
    pub hole_nm: Option<i64>,
    /// The side the pad is reached from: 0 both, 1 the top, `n` the layer `n` of the stack
    /// (`02` is the bottom of a two layer board, as the writer of this repository says it).
    pub access: u32,
    /// Where, in nanometres.
    pub x_nm: i64,
    /// Where, in nanometres.
    pub y_nm: i64,
    /// The size of the pad in x and y, in nanometres; 0 when the record says none.
    pub size_nm: (i64, i64),
}

/// The records of a file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct D356File {
    /// The pad records in the order of the file.
    pub records: Vec<D356Record>,
    /// How many lines with another operation code were skipped.
    pub skipped: usize,
}

fn column(line: &str, from: usize, to: usize) -> &str {
    line.get(from..to.min(line.len())).unwrap_or("")
}

/// A number after its letter at `at`: `X+009000`, `Y1600`, `D0800`.
fn value(line: &str, at: usize, letter: char, width: usize) -> Option<i64> {
    let field = column(line, at, at + 1 + width);
    let rest = field.strip_prefix(letter)?;
    rest.trim().parse::<i64>().ok()
}

/// Read the text of a netlist. A record that cannot be read, a missing units line before the
/// first record, a file that is not ASCII and a file over the limits are refused with the number
/// of the line.
pub fn read_d356(text: &str) -> Result<D356File, String> {
    if text.len() > MAX_BYTES {
        return Err(format!("the netlist is larger than {MAX_BYTES} bytes"));
    }
    if !text.is_ascii() {
        return Err("the netlist is not plain ASCII".to_owned());
    }
    let mut out = D356File::default();
    let mut unit: Option<i64> = None;
    for (index, raw) in text.lines().enumerate() {
        let at = index + 1;
        let line = raw.trim_end();
        if line.is_empty() || line.starts_with('C') {
            continue;
        }
        if line.starts_with('P') {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.get(1) == Some(&"UNITS") {
                unit = match words.get(2..) {
                    Some(["CUST", "0"]) => Some(2_540),
                    Some(["CUST", "1"]) => Some(1_000),
                    _ => return Err(format!("line {at}: units that are not read")),
                };
            }
            continue;
        }
        if line.starts_with("999") {
            break;
        }
        if !(line.starts_with("317") || line.starts_with("327")) {
            out.skipped += 1;
            continue;
        }
        let Some(unit) = unit else {
            return Err(format!("line {at}: a record before the units line"));
        };
        if out.records.len() >= MAX_RECORDS {
            return Err(format!("more than {MAX_RECORDS} records"));
        }
        let bad = || format!("line {at}: the record cannot be read");
        let access = column(line, 37, 39).parse::<u32>().map_err(|_| bad())?;
        let x = value(line, 39, 'X', 7).ok_or_else(bad)?;
        let y = value(line, 47, 'Y', 7).ok_or_else(bad)?;
        let hole = if line.starts_with("317") {
            value(line, 30, 'D', 4).map(|d| d.saturating_mul(unit))
        } else {
            None
        };
        out.records.push(D356Record {
            net: column(line, 3, 17).trim().to_owned(),
            refdes: column(line, 18, 24).trim().to_owned(),
            pin: column(line, 25, 29).trim().to_owned(),
            hole_nm: hole,
            access,
            x_nm: x.saturating_mul(unit),
            y_nm: y.saturating_mul(unit),
            size_nm: (
                value(line, 55, 'X', 4).unwrap_or(0).saturating_mul(unit),
                value(line, 60, 'Y', 4).unwrap_or(0).saturating_mul(unit),
            ),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "C  test\nP  UNITS CUST 1\n";
    const PAD: &str = "317GND            R1    -1    D0800PA00X+009000Y+020000X1600Y1600R000 S0\n";

    #[test]
    fn a_record_is_read_by_its_columns() {
        let file = read_d356(&format!("{HEAD}{PAD}999\n")).unwrap();
        assert_eq!(file.skipped, 0);
        let r = &file.records[0];
        assert_eq!(
            (r.net.as_str(), r.refdes.as_str(), r.pin.as_str()),
            ("GND", "R1", "1")
        );
        assert_eq!(r.hole_nm, Some(800_000));
        assert_eq!(r.access, 0);
        assert_eq!((r.x_nm, r.y_nm), (9_000_000, 20_000_000));
        assert_eq!(r.size_nm, (1_600_000, 1_600_000));
    }

    #[test]
    fn inches_are_read_and_a_bad_text_is_refused() {
        let inch = format!("P  UNITS CUST 0\n{PAD}999\n");
        assert_eq!(read_d356(&inch).unwrap().records[0].x_nm, 9_000 * 2_540);
        assert!(read_d356(PAD).unwrap_err().contains("before the units"));
        assert!(read_d356("P  UNITS SI\n").is_err());
        assert!(read_d356(&format!("{HEAD}317GND\n"))
            .unwrap_err()
            .contains("line 3"));
        assert!(read_d356("caf\u{e9}").is_err());
        let other = read_d356(&format!("{HEAD}367XX\n{PAD}999\n{PAD}")).unwrap();
        assert_eq!((other.records.len(), other.skipped), (1, 1));
    }
}
