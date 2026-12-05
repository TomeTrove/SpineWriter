//! PalmDOC compression, the text encoding of MOBI files. Each 4,096-byte record is compressed on its
//! own, so a back-reference never reaches into another record.

/// Largest text record before compression, as the MOBI header declares it.
pub const RECORD_SIZE: usize = 4096;

const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 10;
const MAX_DISTANCE: usize = 2047;
const CHAIN_LIMIT: usize = 32;
const HASH_SIZE: usize = 1 << 13;
const NONE: usize = usize::MAX;

/// Splits UTF-8 text into records of at most `RECORD_SIZE` bytes. A record never ends inside a character.
pub fn split(text: &[u8]) -> Vec<&[u8]> {
    let mut records = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + RECORD_SIZE).min(text.len());
        if end < text.len() {
            while end > start && (text[end] & 0xC0) == 0x80 {
                end -= 1;
            }
        }
        records.push(&text[start..end]);
        start = end;
    }
    records
}

/// Compresses one record. Bytes go out as literal runs, as back-references to an earlier match of
/// three to ten bytes within 2,047 bytes, or as a space followed by a letter in one byte.
pub fn compress(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() / 2 + 16);
    let mut run: Vec<u8> = Vec::with_capacity(8);
    let mut head = vec![NONE; HASH_SIZE];
    let mut prev = vec![NONE; input.len()];
    let mut i = 0;
    while i < input.len() {
        let (length, distance) = longest_match(input, i, &head, &prev);
        if length >= MIN_MATCH {
            flush_run(&mut out, &mut run);
            let m = ((distance << 3) | (length - MIN_MATCH)) as u16;
            out.push(0x80 | (m >> 8) as u8);
            out.push(m as u8);
            for k in i..i + length {
                remember(input, k, &mut head, &mut prev);
            }
            i += length;
            continue;
        }
        if input[i] == b' ' && i + 1 < input.len() && (0x40..=0x7f).contains(&input[i + 1]) {
            flush_run(&mut out, &mut run);
            out.push(input[i + 1] ^ 0x80);
            remember(input, i, &mut head, &mut prev);
            remember(input, i + 1, &mut head, &mut prev);
            i += 2;
            continue;
        }
        let byte = input[i];
        if byte == 0 || (0x09..=0x7f).contains(&byte) {
            flush_run(&mut out, &mut run);
            out.push(byte);
        } else {
            // Bytes 0x01-0x08 and 0x80-0xff cannot stand alone, so they go in a counted run.
            run.push(byte);
            if run.len() == 8 {
                flush_run(&mut out, &mut run);
            }
        }
        remember(input, i, &mut head, &mut prev);
        i += 1;
    }
    flush_run(&mut out, &mut run);
    out
}

fn flush_run(out: &mut Vec<u8>, run: &mut Vec<u8>) {
    if !run.is_empty() {
        out.push(run.len() as u8);
        out.extend_from_slice(run);
        run.clear();
    }
}

fn hash(bytes: &[u8]) -> usize {
    (((bytes[0] as usize) << 10) ^ ((bytes[1] as usize) << 5) ^ bytes[2] as usize) & (HASH_SIZE - 1)
}

fn remember(input: &[u8], at: usize, head: &mut [usize], prev: &mut [usize]) {
    if at + MIN_MATCH > input.len() {
        return;
    }
    let h = hash(&input[at..]);
    prev[at] = head[h];
    head[h] = at;
}

/// The longest earlier match at `at`, as (length, distance). Length is 0 when there is none.
fn longest_match(input: &[u8], at: usize, head: &[usize], prev: &[usize]) -> (usize, usize) {
    if at + MIN_MATCH > input.len() {
        return (0, 0);
    }
    let max = (input.len() - at).min(MAX_MATCH);
    let mut best = (0, 0);
    let mut candidate = head[hash(&input[at..])];
    let mut steps = 0;
    while candidate != NONE && steps < CHAIN_LIMIT {
        let distance = at - candidate;
        if distance > MAX_DISTANCE {
            break;
        }
        let mut length = 0;
        while length < max && input[candidate + length] == input[at + length] {
            length += 1;
        }
        if length >= MIN_MATCH && length > best.0 {
            best = (length, distance);
            if length == max {
                break;
            }
        }
        candidate = prev[candidate];
        steps += 1;
    }
    best
}

/// The reverse of `compress`: PalmDOC text back to bytes. A damaged record stops where the damage
/// starts, so the bytes before it are kept.
pub fn decompress(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let c = data[i];
        i += 1;
        match c {
            0 => out.push(0),
            1..=8 => {
                let n = c as usize;
                match data.get(i..i + n) {
                    Some(run) => out.extend_from_slice(run),
                    None => break,
                }
                i += n;
            }
            9..=0x7f => out.push(c),
            0x80..=0xbf => {
                let Some(&low) = data.get(i) else { break };
                i += 1;
                let m = (((c & 0x3f) as usize) << 8) | low as usize;
                let (distance, length) = (m >> 3, (m & 7) + 3);
                if distance == 0 || distance > out.len() {
                    break;
                }
                let start = out.len() - distance;
                for k in 0..length {
                    let b = out[start + k];
                    out.push(b);
                }
            }
            _ => {
                out.push(b' ');
                out.push(c ^ 0x80);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(text: &[u8]) {
        assert_eq!(decompress(&compress(text)), text);
    }

    #[test]
    fn text_with_accents_and_emoji_round_trips() {
        round_trip("Café déjà vu — naïve 😀 ünïcödé, “quotes”. ".repeat(40).as_bytes());
    }

    #[test]
    fn long_repeats_round_trip_and_shrink() {
        let text = "the quick brown fox jumps over the lazy dog ".repeat(90);
        let packed = compress(text.as_bytes());
        assert_eq!(decompress(&packed), text.as_bytes());
        assert!(packed.len() < text.len() / 2, "{} bytes packed from {}", packed.len(), text.len());
    }

    #[test]
    fn every_byte_value_round_trips() {
        let bytes: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 256) as u8).collect();
        round_trip(&bytes);
        let all: Vec<u8> = (0..=255u8).collect();
        round_trip(&all);
    }

    #[test]
    fn records_never_split_a_character() {
        let text = "é".repeat(3000);
        let records = split(text.as_bytes());
        assert!(records.iter().all(|r| r.len() <= RECORD_SIZE));
        for record in &records {
            assert!(std::str::from_utf8(record).is_ok());
        }
        assert_eq!(records.concat(), text.as_bytes());
    }
}
