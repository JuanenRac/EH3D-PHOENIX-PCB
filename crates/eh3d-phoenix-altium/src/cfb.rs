// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/cfb.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! A bounded, read-only reader of the Compound File Binary format, as the public specification
//! `[MS-CFB]` describes it: sectors linked by an allocation table, a directory of storages and
//! streams, and a second table of small sectors for the short streams.
//!
//! Nothing is trusted: every offset is checked, every chain has an end (a chain that is longer
//! than its table is a loop), every entry of the directory is visited once and every stream has a
//! largest size.

use std::collections::BTreeMap;

use crate::codes::{AltiumError, BAD_CONTAINER, NOT_COMPOUND, TOO_LARGE};
use crate::records::{u16_at, u32_at};
use crate::Limits;

/// The first eight bytes of every compound file.
pub const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
const NO_ENTRY: u32 = 0xFFFF_FFFF;
const HEADER_BYTES: usize = 512;
const ENTRY_BYTES: usize = 128;
const MINI_BYTES: usize = 64;
const MINI_CUTOFF: u64 = 4096;
const HEADER_DIFAT: usize = 109;
const MAX_PATH_BYTES: usize = 512;

#[derive(Debug, Clone, Copy)]
struct Stream {
    start: u32,
    size: u64,
}

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    kind: u8,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    size: u64,
}

/// An open compound file.
#[derive(Debug)]
pub struct CompoundFile<'a> {
    data: &'a [u8],
    sector_bytes: usize,
    table: Vec<u32>,
    mini_table: Vec<u32>,
    mini_stream: Vec<u8>,
    streams: BTreeMap<String, Stream>,
    max_stream_bytes: usize,
}

fn damaged(why: &str) -> AltiumError {
    AltiumError::new(BAD_CONTAINER, why)
}

fn too_large(why: &str) -> AltiumError {
    AltiumError::new(TOO_LARGE, why)
}

fn field16(bytes: &[u8], at: usize) -> Result<u16, AltiumError> {
    u16_at(bytes, at).ok_or_else(|| damaged("the file ends inside a field"))
}

fn field32(bytes: &[u8], at: usize) -> Result<u32, AltiumError> {
    u32_at(bytes, at).ok_or_else(|| damaged("the file ends inside a field"))
}

// chunks_exact keeps the arithmetic of the sector tables as it was checked
#[allow(clippy::chunks_exact_to_as_chunks)]
fn words(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}

impl<'a> CompoundFile<'a> {
    /// Opens a file held in memory: header, allocation tables and directory.
    pub fn open(data: &'a [u8], limits: &Limits) -> Result<CompoundFile<'a>, AltiumError> {
        if data.len() > limits.max_file_bytes {
            return Err(too_large("the file is larger than max_file_bytes"));
        }
        if data.len() < HEADER_BYTES || data[..8] != SIGNATURE {
            return Err(AltiumError::new(
                NOT_COMPOUND,
                "it does not start with the signature of a compound file",
            ));
        }
        let major = field16(data, 0x1A)?;
        let order = field16(data, 0x1C)?;
        let shift = field16(data, 0x1E)?;
        let mini_shift = field16(data, 0x20)?;
        if order != 0xFFFE || mini_shift != 6 || !matches!((major, shift), (3, 9) | (4, 12)) {
            return Err(damaged(
                "the header names a version or sector size that does not exist",
            ));
        }
        let mut file = CompoundFile {
            data,
            sector_bytes: 1usize << shift,
            table: Vec::new(),
            mini_table: Vec::new(),
            mini_stream: Vec::new(),
            streams: BTreeMap::new(),
            max_stream_bytes: limits.max_stream_bytes,
        };
        file.read_table()?;
        let entries = file.read_directory(major, limits)?;
        let root = entries
            .first()
            .filter(|e| e.kind == 5)
            .ok_or_else(|| damaged("the directory has no root entry"))?;
        let (root_start, root_size, root_child) = (root.start, root.size, root.child);
        let mini_first = field32(data, 0x3C)?;
        let mini_count = field32(data, 0x40)?;
        if mini_count > 0 && mini_first != END_OF_CHAIN {
            let bytes = file.chain(mini_first, file.max_stream_bytes)?;
            file.mini_table = words(&bytes).collect();
        }
        if root_size > 0 {
            let size = usize::try_from(root_size)
                .ok()
                .filter(|s| *s <= file.max_stream_bytes)
                .ok_or_else(|| too_large("the stream of short streams is too large"))?;
            let mut bytes = file.chain(root_start, file.max_stream_bytes)?;
            if bytes.len() < size {
                return Err(damaged("the stream of short streams is cut"));
            }
            bytes.truncate(size);
            file.mini_stream = bytes;
        }
        file.walk(&entries, root_child)?;
        Ok(file)
    }

    /// The paths of all streams, storages joined with `/`.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.streams.keys().map(String::as_str)
    }

    /// True when the file has a stream of this path.
    pub fn has(&self, path: &str) -> bool {
        self.streams.contains_key(path)
    }

    /// The bytes of a stream, `None` when the file has no stream of this path.
    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>, AltiumError> {
        let Some(stream) = self.streams.get(path).copied() else {
            return Ok(None);
        };
        let size = usize::try_from(stream.size)
            .ok()
            .filter(|s| *s <= self.max_stream_bytes)
            .ok_or_else(|| too_large("a stream is larger than max_stream_bytes"))?;
        if size == 0 {
            return Ok(Some(Vec::new()));
        }
        let mut bytes = if stream.size < MINI_CUTOFF {
            self.mini_chain(stream.start, size)?
        } else {
            self.chain(
                stream.start,
                self.max_stream_bytes.saturating_add(self.sector_bytes),
            )?
        };
        if bytes.len() < size {
            return Err(damaged("a stream is shorter than its directory entry says"));
        }
        bytes.truncate(size);
        Ok(Some(bytes))
    }

    /// The bytes of sector `n`; the last sector of a file may be short.
    fn sector(&self, n: u32) -> Result<&'a [u8], AltiumError> {
        let start = usize::try_from(n)
            .ok()
            .and_then(|n| n.checked_add(1))
            .and_then(|n| n.checked_mul(self.sector_bytes))
            .filter(|s| *s < self.data.len())
            .ok_or_else(|| damaged("a sector is outside the file"))?;
        let end = start.saturating_add(self.sector_bytes).min(self.data.len());
        Ok(&self.data[start..end])
    }

    /// The allocation table, gathered from the sectors that the header and the chain of lists name.
    fn read_table(&mut self) -> Result<(), AltiumError> {
        let data = self.data;
        let sectors = data.len() / self.sector_bytes + 1;
        let count = field32(data, 0x2C)? as usize;
        if count > sectors {
            return Err(damaged("the allocation table is longer than the file"));
        }
        let mut places = Vec::with_capacity(count);
        for i in 0..HEADER_DIFAT.min(count) {
            places.push(field32(data, 0x4C + i * 4)?);
        }
        let mut next = field32(data, 0x44)?;
        let mut lists = 0usize;
        while places.len() < count {
            lists += 1;
            if lists > sectors {
                return Err(damaged("the lists of the allocation table form a loop"));
            }
            let block: Vec<u32> = words(self.sector(next)?).collect();
            let Some((last, entries)) = block.split_last() else {
                return Err(damaged("a list of the allocation table is empty"));
            };
            let wanted = count - places.len();
            places.extend(entries.iter().take(wanted).copied());
            next = *last;
        }
        let mut table = Vec::new();
        for place in places {
            table.extend(words(self.sector(place)?));
        }
        self.table = table;
        Ok(())
    }

    /// The sectors of a chain, one after the other, at most `most` bytes.
    fn chain(&self, start: u32, most: usize) -> Result<Vec<u8>, AltiumError> {
        let mut out = Vec::new();
        let mut at = start;
        let mut steps = 0usize;
        while at != END_OF_CHAIN {
            steps += 1;
            if steps > self.table.len() {
                return Err(damaged("a chain of sectors forms a loop"));
            }
            let next = *self
                .table
                .get(at as usize)
                .ok_or_else(|| damaged("a chain leaves the allocation table"))?;
            out.extend_from_slice(self.sector(at)?);
            if out.len() > most {
                return Err(too_large("a chain is longer than the largest stream"));
            }
            at = next;
        }
        Ok(out)
    }

    /// A short stream: its small sectors inside the stream of the root entry.
    fn mini_chain(&self, start: u32, size: usize) -> Result<Vec<u8>, AltiumError> {
        let mut out = Vec::with_capacity(size.min(MINI_CUTOFF as usize));
        let mut at = start;
        let mut steps = 0usize;
        while at != END_OF_CHAIN && out.len() < size {
            steps += 1;
            if steps > self.mini_table.len() {
                return Err(damaged("a chain of small sectors forms a loop"));
            }
            let next = *self
                .mini_table
                .get(at as usize)
                .ok_or_else(|| damaged("a chain leaves the table of small sectors"))?;
            let from = (at as usize)
                .checked_mul(MINI_BYTES)
                .ok_or_else(|| damaged("a small sector is outside the file"))?;
            let to = from.saturating_add(MINI_BYTES).min(self.mini_stream.len());
            let piece = self
                .mini_stream
                .get(from..to)
                .ok_or_else(|| damaged("a small sector is outside its stream"))?;
            out.extend_from_slice(piece);
            at = next;
        }
        Ok(out)
    }

    // chunks_exact keeps the arithmetic of the directory as it was checked
    #[allow(clippy::chunks_exact_to_as_chunks)]
    fn read_directory(&self, major: u16, limits: &Limits) -> Result<Vec<Entry>, AltiumError> {
        let first = field32(self.data, 0x30)?;
        let most = limits.max_entries.saturating_mul(ENTRY_BYTES);
        let bytes = self.chain(first, most.saturating_add(self.sector_bytes))?;
        let mut entries = Vec::new();
        for raw in bytes.chunks_exact(ENTRY_BYTES) {
            let name_bytes = usize::from(field16(raw, 64)?).min(64);
            let units: Vec<u16> = raw[..name_bytes.saturating_sub(2)]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let low = u64::from(field32(raw, 120)?);
            let high = u64::from(field32(raw, 124)?);
            // version 3 files may hold anything in the upper half of the size
            let size = if major == 3 { low } else { low | (high << 32) };
            entries.push(Entry {
                name: String::from_utf16_lossy(&units),
                kind: raw[66],
                left: field32(raw, 68)?,
                right: field32(raw, 72)?,
                child: field32(raw, 76)?,
                start: field32(raw, 116)?,
                size,
            });
        }
        if entries.len()
            > limits
                .max_entries
                .saturating_add(self.sector_bytes / ENTRY_BYTES)
        {
            return Err(too_large(
                "the container holds more entries than max_entries",
            ));
        }
        Ok(entries)
    }

    /// Gives every stream its path. Each entry is visited once, so a damaged tree cannot loop.
    fn walk(&mut self, entries: &[Entry], first: u32) -> Result<(), AltiumError> {
        let mut seen = vec![false; entries.len()];
        let mut pending: Vec<(u32, String)> = vec![(first, String::new())];
        while let Some((index, prefix)) = pending.pop() {
            if index == NO_ENTRY {
                continue;
            }
            let i = index as usize;
            let entry = entries
                .get(i)
                .ok_or_else(|| damaged("the directory names an entry that does not exist"))?;
            if seen[i] {
                return Err(damaged("the tree of the directory forms a loop"));
            }
            seen[i] = true;
            let path = format!("{prefix}{}", entry.name);
            if path.len() > MAX_PATH_BYTES {
                return Err(too_large("a path inside the container is too long"));
            }
            pending.push((entry.left, prefix.clone()));
            pending.push((entry.right, prefix));
            match entry.kind {
                1 => pending.push((entry.child, format!("{path}/"))),
                2 => {
                    self.streams.insert(
                        path,
                        Stream {
                            start: entry.start,
                            size: entry.size,
                        },
                    );
                }
                _ => {}
            }
        }
        Ok(())
    }
}
