//! Index records (INDX): the contents table of MOBI 6 files and the skeleton and fragment tables of
//! KF8 files. An index is a primary record (its header and the tag table, TAGX), then data records,
//! then CNCX records that hold long strings. Each entry has a label and tag values (numbers).

use std::collections::HashMap;

use super::pdb::{forward_vwi, u16_at, u32_at, Database};

/// One entry: its tag values. (The entry's own label is not needed: the tags say where each part is.)
pub struct Entry {
    pub tags: HashMap<u8, Vec<u64>>,
}

impl Entry {
    /// The first value of a tag, or None.
    pub fn value(&self, tag: u8) -> Option<u64> {
        self.tags.get(&tag).and_then(|v| v.first()).copied()
    }
}

/// One row of the tag table: the tag, how many values it has, the bits that flag it in a control byte,
/// and whether it ends a group of control bytes.
#[derive(Clone, Copy)]
struct TagDef {
    tag: u8,
    values_per_entry: u8,
    mask: u8,
    end_of_group: bool,
}

/// The header of an index: where its tag table is, how many data records follow, and how many CNCX
/// records hold its long strings.
pub struct Header {
    pub data_records: usize,
    pub cncx_records: usize,
    control_bytes: usize,
    tags: Vec<TagDef>,
}

pub fn read_header(head: &[u8]) -> Result<Header, String> {
    if head.get(0..4) != Some(b"INDX") {
        return Err("The book's index is damaged (no INDX record).".to_string());
    }
    let header_length = u32_at(head, 4).unwrap_or(0) as usize;
    let data_records = u32_at(head, 24).unwrap_or(0) as usize;
    let cncx_records = u32_at(head, 52).unwrap_or(0) as usize;
    let tagx = head.get(header_length..).unwrap_or(&[]);
    if tagx.get(0..4) != Some(b"TAGX") {
        return Err("The book's index is damaged (no tag table).".to_string());
    }
    let length = u32_at(tagx, 4).unwrap_or(0) as usize;
    let control_bytes = u32_at(tagx, 8).unwrap_or(0) as usize;
    let mut tags = Vec::new();
    let mut at = 12;
    while at + 4 <= length.min(tagx.len()) {
        tags.push(TagDef {
            tag: tagx[at],
            values_per_entry: tagx[at + 1],
            mask: tagx[at + 2],
            end_of_group: tagx[at + 3] == 1,
        });
        at += 4;
    }
    Ok(Header { data_records, cncx_records, control_bytes, tags })
}

/// Every entry of the index whose primary record is `primary`, in order.
pub fn read_entries(db: &Database, primary: usize) -> Result<(Header, Vec<Entry>), String> {
    let header = read_header(db.record(primary))?;
    let mut entries = Vec::new();
    for r in 1..=header.data_records {
        let rec = db.record(primary + r);
        if rec.get(0..4) != Some(b"INDX") {
            continue;
        }
        let idxt = u32_at(rec, 20).unwrap_or(0) as usize;
        let count = u32_at(rec, 24).unwrap_or(0) as usize;
        for i in 0..count {
            let Some(offset) = u16_at(rec, idxt + 4 + 2 * i) else { break };
            if let Some(entry) = read_entry(rec, offset as usize, &header) {
                entries.push(entry);
            }
        }
    }
    Ok((header, entries))
}

fn read_entry(rec: &[u8], at: usize, header: &Header) -> Option<Entry> {
    let label_length = *rec.get(at)? as usize;
    let mut pos = at + 1 + label_length;
    let control = rec.get(pos..pos + header.control_bytes)?;
    pos += header.control_bytes;

    let mut tags = HashMap::new();
    let mut group = 0usize;
    for def in &header.tags {
        if def.end_of_group {
            group += 1;
            continue;
        }
        let bits = *control.get(group)? & def.mask;
        if bits == 0 {
            continue;
        }
        if bits == def.mask {
            // Every bit set: a count of entries follows, when the tag has more than one bit.
            let count = if def.mask.count_ones() > 1 {
                let (count, next) = forward_vwi(rec, pos)?;
                pos = next;
                count as usize
            } else {
                1
            };
            let mut values = Vec::new();
            for _ in 0..count * def.values_per_entry.max(1) as usize {
                let (value, next) = forward_vwi(rec, pos)?;
                pos = next;
                values.push(value);
            }
            tags.insert(def.tag, values);
        } else {
            // The value is in the control byte itself, shifted down to the mask's lowest bit.
            let shift = def.mask.trailing_zeros();
            tags.insert(def.tag, vec![(bits >> shift) as u64]);
        }
    }
    Some(Entry { tags })
}

/// The long strings of an index, by their offset. Each string is a forward integer length and its
/// bytes; offsets count across the CNCX records in order.
pub fn read_cncx(db: &Database, first: usize, count: usize) -> HashMap<u64, String> {
    let mut strings = HashMap::new();
    let mut base = 0u64;
    for i in 0..count {
        let rec = db.record(first + i);
        let mut pos = 0usize;
        while pos < rec.len() {
            let Some((length, next)) = forward_vwi(rec, pos) else { break };
            let Some(bytes) = rec.get(next..next + length as usize) else { break };
            strings.insert(base + pos as u64, String::from_utf8_lossy(bytes).into_owned());
            pos = next + length as usize;
        }
        base += rec.len() as u64;
    }
    strings
}
