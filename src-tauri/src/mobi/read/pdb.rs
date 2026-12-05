//! The container of a Kindle file: the PalmDOC database (its record table), the headers in record 0,
//! and the metadata block (EXTH). Both the MOBI 6 and KF8 readers start here.

use std::collections::HashMap;

pub const NOT_KINDLE: &str = "This is not a Kindle book (MOBI or AZW3).";
pub const DRM: &str = "This Kindle book is protected by DRM, so SpineWriter cannot open it.";
pub const HUFFMAN: &str = "This Kindle book uses a compression SpineWriter cannot read yet (Huffman/CDIC).";

pub fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    d.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
}

pub fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// The records of a PalmDOC file, in file order.
pub struct Database<'a> {
    data: &'a [u8],
    starts: Vec<usize>,
}

impl<'a> Database<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, String> {
        let count = u16_at(data, 76).ok_or(NOT_KINDLE)? as usize;
        if data.get(60..68) != Some(b"BOOKMOBI") {
            return Err(NOT_KINDLE.to_string());
        }
        let mut starts = Vec::with_capacity(count);
        for i in 0..count {
            let start = u32_at(data, 78 + i * 8).ok_or(NOT_KINDLE)? as usize;
            starts.push(start.min(data.len()));
        }
        if starts.first().is_none() {
            return Err(NOT_KINDLE.to_string());
        }
        Ok(Database { data, starts })
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// The database from record `first` on: a dual-format file's KF8 part, which starts at its own record 0.
    pub fn from_record(&self, first: usize) -> Database<'a> {
        Database { data: self.data, starts: self.starts.get(first..).unwrap_or(&[]).to_vec() }
    }

    /// Record `i`, or an empty slice when it is past the end.
    pub fn record(&self, i: usize) -> &'a [u8] {
        let Some(&start) = self.starts.get(i) else { return &[] };
        let end = self.starts.get(i + 1).copied().unwrap_or(self.data.len());
        &self.data[start..end.max(start)]
    }
}

/// The fields of record 0 that the conversion needs.
pub struct Header {
    pub compression: u16,
    pub text_records: usize,
    pub mobi_version: u32,
    pub encoding: u32,
    pub full_name: String,
    pub first_image: Option<usize>,
    pub extra_flags: u32,
    pub ncx_index: Option<usize>,
    /// KF8 only: the index of fragments (where each piece of the text goes), by record.
    pub fragment_index: Option<usize>,
    pub exth: Exth,
}

/// The EXTH metadata: every value by its record type.
#[derive(Default)]
pub struct Exth {
    pub values: HashMap<u32, Vec<String>>,
}

impl Exth {
    pub fn first(&self, kind: u32) -> Option<&str> {
        self.values.get(&kind).and_then(|v| v.first()).map(String::as_str)
    }

    pub fn all(&self, kind: u32) -> Vec<String> {
        self.values.get(&kind).cloned().unwrap_or_default()
    }

    /// A 32-bit number stored in an EXTH record, such as the cover's picture number.
    pub fn number(&self, kind: u32) -> Option<u32> {
        let bytes = self.values.get(&kind)?.first()?;
        let raw = bytes.as_bytes();
        (raw.len() == 4).then(|| u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }
}

/// Reads record 0. `mobi_at` is where the "MOBI" header starts, which is after the 16-byte PalmDOC header.
pub fn header(record0: &[u8]) -> Result<Header, String> {
    let compression = u16_at(record0, 0).ok_or(NOT_KINDLE)?;
    u32_at(record0, 4).ok_or(NOT_KINDLE)?;
    let text_records = u16_at(record0, 8).ok_or(NOT_KINDLE)? as usize;
    let encryption = u16_at(record0, 12).unwrap_or(0);
    if compression == 17480 {
        return Err(HUFFMAN.to_string());
    }
    if encryption != 0 {
        return Err(DRM.to_string());
    }
    if record0.get(16..20) != Some(b"MOBI") {
        return Err(NOT_KINDLE.to_string());
    }
    let m = 16;
    let header_length = u32_at(record0, m + 4).unwrap_or(0) as usize;
    let mobi_version = u32_at(record0, m + 20).unwrap_or(0);
    let encoding = u32_at(record0, m + 12).unwrap_or(65001);
    let name_offset = u32_at(record0, m + 68).unwrap_or(0) as usize;
    let name_length = u32_at(record0, m + 72).unwrap_or(0) as usize;
    let full_name = record0
        .get(name_offset..name_offset + name_length)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default();
    let exth_flags = u32_at(record0, m + 112).unwrap_or(0);
    let first_image = u32_at(record0, m + 92).filter(|&v| v != u32::MAX && v != 0).map(|v| v as usize);
    let extra_flags = if header_length >= 228 { u32_at(record0, m + 224).unwrap_or(0) } else { 0 };
    let ncx_index = if header_length >= 232 {
        u32_at(record0, m + 228).filter(|&v| v != u32::MAX).map(|v| v as usize)
    } else {
        None
    };
    let fragment_index = if header_length >= 236 {
        u32_at(record0, m + 232).filter(|&v| v != u32::MAX).map(|v| v as usize)
    } else {
        None
    };

    let exth = if exth_flags & 0x40 != 0 { read_exth(record0, m + header_length)? } else { Exth::default() };
    Ok(Header {
        compression,
        text_records,
        mobi_version,
        encoding,
        full_name,
        first_image,
        extra_flags,
        ncx_index,
        fragment_index,
        exth,
    })
}

fn read_exth(record0: &[u8], at: usize) -> Result<Exth, String> {
    let mut exth = Exth::default();
    if record0.get(at..at + 4) != Some(b"EXTH") {
        return Ok(exth);
    }
    let count = u32_at(record0, at + 8).unwrap_or(0);
    let mut pos = at + 12;
    for _ in 0..count {
        let kind = u32_at(record0, pos).unwrap_or(0);
        let length = u32_at(record0, pos + 4).unwrap_or(0) as usize;
        if length < 8 {
            break;
        }
        let data = record0.get(pos + 8..pos + length).unwrap_or(&[]);
        exth.values
            .entry(kind)
            .or_default()
            .push(String::from_utf8_lossy(data).into_owned());
        pos += length;
    }
    Ok(exth)
}

/// Removes the trailing data a record carries after its text: entries flagged in `flags` (bits 1 to
/// 15, each a backward variable-width size) and the multibyte-overlap bytes (bit 0).
pub fn strip_trailing(record: &[u8], flags: u32) -> &[u8] {
    let mut end = record.len();
    for bit in 1..16 {
        if flags & (1 << bit) != 0 {
            let size = backward_vwi(record, end);
            end = end.saturating_sub(size);
        }
    }
    if flags & 1 != 0 && end > 0 {
        let extra = (record[end - 1] & 3) as usize + 1;
        end = end.saturating_sub(extra);
    }
    &record[..end]
}

/// A variable-width integer read backwards from `end`: its low 7 bits come first, and the byte with the
/// high bit set ends it. Returns the value (0 when the record is too short).
pub fn backward_vwi(record: &[u8], end: usize) -> usize {
    let mut value = 0usize;
    let mut shift = 0;
    let mut at = end;
    while at > 0 {
        at -= 1;
        let b = record[at];
        value |= ((b & 0x7f) as usize) << shift;
        shift += 7;
        if b & 0x80 != 0 || shift > 28 {
            break;
        }
    }
    value
}

/// A forward variable-width integer at `pos` (the high bit marks its last byte). Returns the value and
/// the position after it.
pub fn forward_vwi(data: &[u8], pos: usize) -> Option<(u64, usize)> {
    let mut value = 0u64;
    let mut at = pos;
    loop {
        let b = *data.get(at)?;
        at += 1;
        value = (value << 7) | (b & 0x7f) as u64;
        if b & 0x80 != 0 {
            return Some((value, at));
        }
        if at - pos > 9 {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_integers_end_at_the_byte_with_the_high_bit() {
        // 300 = 0b10 0101100 -> groups 0x02 and 0x2C, the last one with the high bit set.
        assert_eq!(forward_vwi(&[0x02, 0xAC], 0), Some((300, 2)));
        assert_eq!(forward_vwi(&[0x01], 0), None);
    }

    #[test]
    fn a_one_byte_backward_size_is_read_from_the_end() {
        assert_eq!(backward_vwi(&[b'x', 0x82], 2), 2);
    }

    #[test]
    fn a_trailing_entry_is_removed_from_the_end() {
        // Text "abc" followed by one entry whose backward size is 2 ("c" and its size byte).
        assert_eq!(strip_trailing(b"abc\x82", 2), b"ab");
        // Without the flag nothing is removed.
        assert_eq!(strip_trailing(b"abc", 0), b"abc");
    }
}
