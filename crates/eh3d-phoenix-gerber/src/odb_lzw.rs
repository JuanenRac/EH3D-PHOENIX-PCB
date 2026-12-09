// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_lzw.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A bounded decompressor of the files that the Unix `compress` tool writes (`.Z`), which ODB++
//! jobs use for their large files (`features.Z`). It is written from the description of the
//! format alone:
//!
//! - the file starts with the two bytes `1F 9D`; the third byte holds the most bits of a code in
//!   its low five bits (9 to 16) and, in its top bit, the block mode; the other two bits are
//!   reserved and must be zero;
//! - the rest is a string of codes written least significant bit first, 9 bits wide at the start
//!   and one bit wider each time the table of strings outgrows the width, up to the most bits;
//! - the codes 0 to 255 stand for the byte of the same value; in block mode the code 256 clears
//!   the table (and the width goes back to 9) and the first string is the code 257, without block
//!   mode it is the code 256;
//! - the codes are written in groups of eight: when the width changes or the table is cleared, the
//!   rest of the group that is being written (as many bytes as the old width has bits) is padding
//!   and the next code starts the next group.
//!
//! The data of a file from outside is hostile until shown otherwise, so the reader is strict and
//! bounded: a header that is not valid, reserved bits, a first code that is not a byte, a code
//! that is not in the table, padding that is not zero and data that is cut inside a code are
//! refused with `PHOENIX-GBR-020`; the most bytes of the result and the most codes are limits
//! (`PHOENIX-GBR-003`). It never reads outside its input and always ends, because every step
//! reads one code and the number of codes is limited.

use crate::codes::{GbrError, LIMIT_EXCEEDED, ODB_UNSUPPORTED};

/// The first two bytes of a file written by `compress`.
pub const Z_MAGIC: [u8; 2] = [0x1f, 0x9d];

/// The code that clears the table in block mode.
const CLEAR: u32 = 256;

fn refuse(detail: impl Into<String>) -> GbrError {
    GbrError::new(ODB_UNSUPPORTED, detail)
}

fn limit(detail: impl Into<String>) -> GbrError {
    GbrError::new(LIMIT_EXCEEDED, detail)
}

/// A reader of codes of a width that changes, in groups of eight codes.
struct Codes<'a> {
    data: &'a [u8],
    /// The byte at which the group that is being read starts.
    group: usize,
    /// How many bits of the group have been read.
    used: usize,
    /// The width of a code in bits.
    width: usize,
}

impl Codes<'_> {
    /// Moves to the start of the next group, as the writer does when the width changes or the
    /// table is cleared; nothing moves when the group has not been started.
    fn next_group(&mut self) {
        if self.used > 0 {
            self.group = self.group.saturating_add(self.width);
            self.used = 0;
        }
    }

    /// How many bits are left from the place of the next code.
    fn left(&self) -> usize {
        let at = self.group.saturating_mul(8).saturating_add(self.used);
        self.data.len().saturating_mul(8).saturating_sub(at)
    }

    /// The next code, or `None` when there are not enough bits for one.
    fn read(&mut self) -> Option<u32> {
        if self.used >= self.width * 8 {
            self.group = self.group.saturating_add(self.width);
            self.used = 0;
        }
        if self.left() < self.width {
            return None;
        }
        let start = self.group * 8 + self.used;
        let mut code = 0u32;
        for i in 0..self.width {
            let bit = start + i;
            if (self.data[bit / 8] >> (bit % 8)) & 1 == 1 {
                code |= 1 << i;
            }
        }
        self.used += self.width;
        Some(code)
    }

    /// The bits that are left, which must be the padding of the last byte: fewer than 8 and all
    /// zero.
    fn check_end(&self) -> Result<(), GbrError> {
        let left = self.left();
        if left == 0 {
            return Ok(());
        }
        if left >= 8 {
            return Err(refuse("the .Z data is cut inside a code"));
        }
        let at = self.group * 8 + self.used;
        let last = self.data[at / 8] >> (at % 8);
        if last != 0 {
            return Err(refuse("the .Z data ends with bits that are not padding"));
        }
        Ok(())
    }
}

/// The table of strings: each one is a string and a byte.
struct Table {
    prefix: Vec<u16>,
    byte: Vec<u8>,
    length: Vec<u32>,
    /// The first byte of each string.
    first: Vec<u8>,
}

impl Table {
    fn new(block: bool) -> Table {
        let mut t = Table {
            prefix: Vec::with_capacity(1 << 12),
            byte: Vec::with_capacity(1 << 12),
            length: Vec::with_capacity(1 << 12),
            first: Vec::with_capacity(1 << 12),
        };
        t.reset(block);
        t
    }

    /// Back to the 256 strings of one byte; in block mode the entry 256 is the clear code and
    /// holds no string.
    fn reset(&mut self, block: bool) {
        self.prefix.clear();
        self.byte.clear();
        self.length.clear();
        self.first.clear();
        for b in 0..=255u8 {
            self.prefix.push(0);
            self.byte.push(b);
            self.length.push(1);
            self.first.push(b);
        }
        if block {
            self.prefix.push(0);
            self.byte.push(0);
            self.length.push(0);
            self.first.push(0);
        }
    }

    fn add(&mut self, prefix: usize, byte: u8) {
        self.prefix.push(prefix as u16);
        self.byte.push(byte);
        self.length.push(self.length[prefix] + 1);
        self.first.push(self.first[prefix]);
    }

    /// Appends the string of an entry to `out`.
    fn write(&self, mut entry: usize, out: &mut Vec<u8>) {
        let len = self.length[entry] as usize;
        let start = out.len();
        out.resize(start + len, 0);
        for slot in out[start..].iter_mut().rev() {
            *slot = self.byte[entry];
            entry = usize::from(self.prefix[entry]);
        }
    }
}

/// Unpacks the data of a `.Z` file (the file of `compress`). `max_output` is the most bytes the
/// result may have and `max_codes` the most codes that are read; a file that goes past either is
/// refused with `PHOENIX-GBR-003`, and a file that is not valid with `PHOENIX-GBR-020`.
pub fn decompress_z(
    bytes: &[u8],
    max_output: usize,
    max_codes: usize,
) -> Result<Vec<u8>, GbrError> {
    if bytes.len() < 3 {
        return Err(refuse("the .Z header is cut"));
    }
    if bytes[..2] != Z_MAGIC {
        return Err(refuse("the .Z header is not valid"));
    }
    let flags = bytes[2];
    if flags & 0x60 != 0 {
        return Err(refuse("the .Z header has reserved bits"));
    }
    let max_bits = usize::from(flags & 0x1f);
    if !(9..=16).contains(&max_bits) {
        return Err(refuse(format!(
            "the .Z header asks for codes of {max_bits} bits, 9 to 16 are read"
        )));
    }
    let block = flags & 0x80 != 0;
    let first_free: usize = if block { 257 } else { 256 };
    let table_end = 1usize << max_bits;

    let mut codes = Codes {
        data: &bytes[3..],
        group: 0,
        used: 0,
        width: 9,
    };
    let mut table = Table::new(block);
    let mut out: Vec<u8> = Vec::new();
    let mut previous: Option<usize> = None;
    let mut count = 0usize;
    loop {
        // The width grows when the table has outgrown it (the writer does the same after the
        // code that made it outgrow).
        if codes.width < max_bits && table.length.len() > (1usize << codes.width) - 1 {
            codes.next_group();
            codes.width += 1;
        }
        let Some(code) = codes.read() else {
            break;
        };
        count += 1;
        if count > max_codes {
            return Err(limit(format!(
                "the .Z data has more than {max_codes} codes"
            )));
        }
        if block && code == CLEAR {
            table.reset(block);
            codes.next_group();
            codes.width = 9;
            previous = None;
            continue;
        }
        let code = code as usize;
        let Some(prev) = previous else {
            if code > 255 {
                return Err(refuse("the .Z data does not start with a byte"));
            }
            out.push(code as u8);
            if out.len() > max_output {
                return Err(limit(format!(
                    "the .Z data has more than {max_output} bytes"
                )));
            }
            previous = Some(code);
            continue;
        };
        let known = table.length.len();
        let (entry, new_byte) = if code < known && (code < 256 || code >= first_free) {
            (code, table.first[code])
        } else if code == known && known < table_end {
            (prev, table.first[prev])
        } else {
            return Err(refuse(format!(
                "the .Z data has the code {code}, which is not in the table"
            )));
        };
        let length = table.length[entry] as usize + usize::from(code == known);
        if out.len().saturating_add(length) > max_output {
            return Err(limit(format!(
                "the .Z data has more than {max_output} bytes"
            )));
        }
        if code == known {
            table.add(prev, new_byte);
            table.write(code, &mut out);
        } else {
            table.write(entry, &mut out);
            if known < table_end {
                table.add(prev, new_byte);
            }
        }
        previous = Some(code);
    }
    codes.check_end()?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Writes codes the way `compress` does, to test the reader against: least significant bit
    /// first, a width that grows, groups of eight codes padded when the width changes or the
    /// table is cleared.
    struct Writer {
        out: Vec<u8>,
        group: usize,
        used: usize,
        width: usize,
    }

    impl Writer {
        fn put(&mut self, code: u32) {
            let end = self.group + (self.used + self.width).div_ceil(8);
            if self.out.len() < end {
                self.out.resize(end, 0);
            }
            for i in 0..self.width {
                if (code >> i) & 1 == 1 {
                    let bit = self.group * 8 + self.used + i;
                    self.out[bit / 8] |= 1 << (bit % 8);
                }
            }
            self.used += self.width;
            if self.used == self.width * 8 {
                self.group += self.width;
                self.used = 0;
            }
        }

        fn next_group(&mut self) {
            if self.used > 0 {
                self.group += self.width;
                self.used = 0;
                if self.out.len() < self.group {
                    self.out.resize(self.group, 0);
                }
            }
        }
    }

    /// A small `compress`: `clear_after` clears the table after that many data codes.
    pub(crate) fn pack(
        data: &[u8],
        max_bits: usize,
        block: bool,
        clear_after: Option<usize>,
    ) -> Vec<u8> {
        let flags = max_bits as u8 | if block { 0x80 } else { 0 };
        let mut w = Writer {
            out: vec![0x1f, 0x9d, flags],
            group: 3,
            used: 0,
            width: 9,
        };
        let first: usize = if block { 257 } else { 256 };
        let end = 1usize << max_bits;
        let mut free = first;
        let mut table: HashMap<(usize, u8), usize> = HashMap::new();
        let mut sent = 0usize;
        let Some((&head, rest)) = data.split_first() else {
            return w.out;
        };
        let mut entry = usize::from(head);
        for &byte in rest {
            if let Some(&n) = table.get(&(entry, byte)) {
                entry = n;
                continue;
            }
            w.put(entry as u32);
            sent += 1;
            if free > (1usize << w.width) - 1 && w.width < max_bits {
                w.next_group();
                w.width += 1;
            }
            if free < end {
                table.insert((entry, byte), free);
                free += 1;
            }
            if block && (clear_after.is_some_and(|n| sent >= n) || free == end) {
                w.put(256);
                w.next_group();
                w.width = 9;
                free = first;
                table.clear();
                sent = 0;
            }
            entry = usize::from(byte);
        }
        w.put(entry as u32);
        w.out
    }

    const BIG: usize = 1 << 28;

    fn unpack(bytes: &[u8]) -> Result<Vec<u8>, GbrError> {
        decompress_z(bytes, BIG, BIG)
    }

    /// Bytes that are not very regular but repeat, from a fixed seed.
    pub(crate) fn sample(len: usize, seed: u64) -> Vec<u8> {
        let mut state = seed;
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let pick = (state >> 33) as usize;
            if pick.is_multiple_of(3) && out.len() > 8 {
                let from = pick / 3 % (out.len() - 4);
                for i in 0..(pick % 7 + 2) {
                    let b = out[from + i % 4];
                    out.push(b);
                }
            } else {
                out.push(b"ABCDEFG 0123\n"[pick % 13]);
            }
        }
        out.truncate(len);
        out
    }

    #[test]
    fn a_known_stream_is_read() {
        // "ABABA" as the tool writes it: the codes 65, 66, 257 and 65 in 9 bits each.
        let bytes = [0x1f, 0x9d, 0x90, 0x41, 0x84, 0x04, 0x0c, 0x02];
        assert_eq!(unpack(&bytes).unwrap(), b"ABABA");
        assert_eq!(pack(b"ABABA", 16, true, None), bytes);
        // Only the header: an empty file.
        assert_eq!(unpack(&[0x1f, 0x9d, 0x90]).unwrap(), b"");
        // A run of one byte uses the code that is not in the table yet.
        let run = pack(&[b'a'; 40], 16, true, None);
        assert_eq!(unpack(&run).unwrap(), vec![b'a'; 40]);
    }

    #[test]
    fn data_goes_there_and_back_in_every_mode() {
        for (len, seed) in [(1, 1), (2, 2), (300, 3), (5000, 4), (70_000, 5)] {
            let data = sample(len, seed);
            for max_bits in [9, 10, 12, 16] {
                for block in [true, false] {
                    let packed = pack(&data, max_bits, block, None);
                    assert_eq!(
                        unpack(&packed).unwrap(),
                        data,
                        "{len} bytes, {max_bits} bits, block {block}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_width_goes_from_9_to_10_bits_and_on() {
        // Enough different strings to fill the table of 9 bits (512) and then more.
        let data = sample(30_000, 11);
        let packed = pack(&data, 12, true, None);
        assert_eq!(unpack(&packed).unwrap(), data);
        // The same data cannot be read if the reader does not follow the width: shift one byte.
        let mut broken = packed.clone();
        broken.remove(40);
        assert_ne!(unpack(&broken).ok(), Some(data));
    }

    #[test]
    fn the_table_is_cleared_and_the_width_goes_back() {
        let data = sample(40_000, 21);
        for after in [1usize, 5, 255, 256, 700, 2000] {
            let packed = pack(&data, 16, true, Some(after));
            assert_eq!(unpack(&packed).unwrap(), data, "clear after {after}");
        }
        // A table that fills up is cleared by the writer.
        let packed = pack(&data, 9, true, None);
        assert_eq!(unpack(&packed).unwrap(), data);
        // Without the block mode the code 256 is a string and not a clear.
        let packed = pack(&data, 9, false, None);
        assert_eq!(unpack(&packed).unwrap(), data);
    }

    #[test]
    fn a_header_that_is_not_valid_is_refused() {
        for bytes in [
            &b""[..],
            &[0x1f][..],
            &[0x1f, 0x9d][..],
            &[0x1f, 0x8b, 0x90][..],
            &[0x1f, 0x9d, 0x88][..],
            &[0x1f, 0x9d, 0x91][..],
            &[0x1f, 0x9d, 0x90 | 0x20][..],
            &[0x1f, 0x9d, 0x90 | 0x40][..],
            &[0x1f, 0x9d, 0x80][..],
            &[0x1f, 0x9d, 0x08][..],
            &[0x1f, 0x9d, 0x91 + 0x0f][..],
        ] {
            let e = unpack(bytes).unwrap_err();
            assert_eq!(e.code, ODB_UNSUPPORTED, "{bytes:?}");
        }
    }

    #[test]
    fn data_that_is_not_valid_is_refused() {
        // The first code is not a byte: 300 in 9 bits.
        let mut w = Writer {
            out: vec![0x1f, 0x9d, 0x90],
            group: 3,
            used: 0,
            width: 9,
        };
        w.put(300);
        assert!(unpack(&w.out).unwrap_err().detail.contains("start"));
        // A code far past the table.
        let mut w = Writer {
            out: vec![0x1f, 0x9d, 0x90],
            group: 3,
            used: 0,
            width: 9,
        };
        w.put(65);
        w.put(500);
        let e = unpack(&w.out).unwrap_err();
        assert_eq!(e.code, ODB_UNSUPPORTED);
        assert!(e.detail.contains("not in the table"), "{e}");
        // The clear code is a string-less entry in block mode: 256 after a clear is read as a
        // clear, and the code 257 right after a clear is not in the table.
        let mut w = Writer {
            out: vec![0x1f, 0x9d, 0x90],
            group: 3,
            used: 0,
            width: 9,
        };
        w.put(65);
        w.put(256);
        w.next_group();
        w.put(257);
        assert!(unpack(&w.out).is_err());
    }

    #[test]
    fn data_that_is_cut_or_padded_wrongly_is_refused() {
        let data = sample(3000, 31);
        let packed = pack(&data, 16, true, None);
        // Every cut is either read as a shorter file or refused, and never panics; a cut inside
        // a code is refused.
        let mut refused = 0;
        for cut in 0..packed.len() {
            match unpack(&packed[..cut]) {
                Ok(text) => assert!(data.starts_with(&text), "{cut}"),
                Err(e) => {
                    refused += 1;
                    assert_eq!(e.code, ODB_UNSUPPORTED);
                }
            }
        }
        assert!(refused > 0);
        let short = [0x1f, 0x9d, 0x90, 0x41, 0x84, 0x04, 0x0c];
        assert!(unpack(&short).unwrap_err().detail.contains("padding"));
        // Eight codes fill a group of nine bytes; one byte more is the start of a code that is cut.
        let mut w = Writer {
            out: vec![0x1f, 0x9d, 0x90],
            group: 3,
            used: 0,
            width: 9,
        };
        for _ in 0..8 {
            w.put(65);
        }
        assert_eq!(unpack(&w.out).unwrap(), b"AAAAAAAA");
        w.out.push(0);
        assert!(unpack(&w.out).unwrap_err().detail.contains("cut"));
        let mut padded = vec![0x1f, 0x9d, 0x90, 0x41, 0x84, 0x04, 0x0c, 0x02];
        padded[7] = 0x12;
        assert!(unpack(&padded).unwrap_err().detail.contains("padding"));
    }

    #[test]
    fn a_bomb_is_stopped_by_the_limits() {
        // A million bytes of one letter pack into a few thousand bytes.
        let data = vec![b'z'; 1_000_000];
        let packed = pack(&data, 16, true, None);
        assert!(packed.len() < 10_000);
        assert_eq!(unpack(&packed).unwrap().len(), 1_000_000);
        let e = decompress_z(&packed, 999_999, BIG).unwrap_err();
        assert_eq!(e.code, LIMIT_EXCEEDED);
        assert!(e.detail.contains("999999"), "{e}");
        assert_eq!(
            decompress_z(&packed, 1_000_000, BIG).unwrap().len(),
            1_000_000
        );
        let e = decompress_z(&packed, BIG, 100).unwrap_err();
        assert_eq!(e.code, LIMIT_EXCEEDED);
        assert!(e.detail.contains("codes"), "{e}");
        // The cap of one byte holds even for the first byte.
        assert_eq!(
            decompress_z(&packed, 0, BIG).unwrap_err().code,
            LIMIT_EXCEEDED
        );
    }

    #[test]
    fn damage_at_random_never_panics_and_always_ends() {
        let data = sample(4000, 41);
        let packed = pack(&data, 12, true, Some(900));
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..400 {
            let mut copy = packed.clone();
            for _ in 0..3 {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let at = (state >> 33) as usize % copy.len();
                copy[at] ^= 1 << ((state >> 20) % 8);
            }
            let _ = decompress_z(&copy, 1 << 20, 1 << 20);
        }
        for len in 0..40 {
            let noise: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            let _ = decompress_z(&noise, 1 << 20, 1 << 20);
            let mut with_header = vec![0x1f, 0x9d, 0x90];
            with_header.extend(&noise);
            let _ = decompress_z(&with_header, 1 << 20, 1 << 20);
        }
    }
}
