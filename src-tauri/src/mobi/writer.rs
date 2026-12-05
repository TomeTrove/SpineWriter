//! Assembles a MOBI file: the PalmDOC database header and record list, record 0 (the PalmDOC header,
//! the MOBI header, the EXTH metadata and the full title), the compressed text, the pictures, and
//! the end records that readers expect.

use super::palmdoc;

/// What the file holds. `text` is the markup from `html::Markup`; `images` are in picture-number order.
pub struct Book {
    pub title: String,
    pub authors: Vec<String>,
    pub language: String,
    pub publisher: String,
    pub description: String,
    pub date: String,
    pub isbn: String,
    pub subjects: Vec<String>,
    pub text: Vec<u8>,
    pub images: Vec<Vec<u8>>,
    pub has_cover: bool,
}

const MOBI_HEADER_LENGTH: usize = 232;
const NONE: u32 = 0xFFFF_FFFF;
/// Fixed record that tells readers where the text's flow markers are.
const FLIS: &[u8] = b"FLIS\0\0\0\x08\0\x41\0\0\0\0\0\0\xff\xff\xff\xff\0\x01\0\x03\0\0\0\x03\0\0\0\x01\xff\xff\xff\xff";
/// The end-of-file record readers look for last.
const END_OF_FILE: &[u8] = b"\xe9\x8e\r\n";
/// Seconds from 1904-01-01 (the PalmOS epoch) to 1970-01-01.
const PALM_EPOCH_OFFSET: u64 = 2_082_844_800;

/// Writes the whole MOBI file.
pub fn write(book: &Book) -> Result<Vec<u8>, String> {
    let text_records: Vec<Vec<u8>> = palmdoc::split(&book.text).into_iter().map(palmdoc::compress).collect();
    let text_count = text_records.len();
    if text_count > u16::MAX as usize {
        return Err("The book is too long for the MOBI format.".to_string());
    }

    let mut records: Vec<Vec<u8>> = vec![Vec::new()];
    records.extend(text_records);
    let first_image = if book.images.is_empty() { NONE } else { records.len() as u32 };
    records.extend(book.images.iter().cloned());
    let last_content = records.len() - 1;
    let flis = records.len() as u32;
    records.push(FLIS.to_vec());
    let fcis = records.len() as u32;
    records.push(fcis_record(book.text.len()));
    records.push(END_OF_FILE.to_vec());

    let exth = exth(book);
    let name_offset = (16 + MOBI_HEADER_LENGTH + exth.len()) as u32;
    let mut record0 = palmdoc_header(book.text.len(), text_count);
    record0.extend(mobi_header(name_offset, book.title.len() as u32, first_image, last_content, fcis, flis));
    record0.extend_from_slice(&exth);
    record0.extend_from_slice(book.title.as_bytes());
    records[0] = record0;

    Ok(database(&book.title, &records))
}

fn palmdoc_header(text_length: usize, text_records: usize) -> Vec<u8> {
    let mut h = Vec::with_capacity(16);
    h.extend(2u16.to_be_bytes()); // PalmDOC compression
    h.extend(0u16.to_be_bytes());
    h.extend((text_length as u32).to_be_bytes());
    h.extend((text_records as u16).to_be_bytes());
    h.extend((palmdoc::RECORD_SIZE as u16).to_be_bytes());
    h.extend(0u16.to_be_bytes()); // no encryption
    h.extend(0u16.to_be_bytes());
    h
}

/// The MOBI header. Offsets are from the start of "MOBI", which is 16 bytes into record 0.
fn mobi_header(name_offset: u32, name_length: u32, first_image: u32, last_content: usize, fcis: u32, flis: u32) -> Vec<u8> {
    let mut h = vec![0u8; MOBI_HEADER_LENGTH];
    h[0..4].copy_from_slice(b"MOBI");
    put_u32(&mut h, 4, MOBI_HEADER_LENGTH as u32);
    put_u32(&mut h, 8, 2); // a book
    put_u32(&mut h, 12, 65001); // UTF-8
    put_u32(&mut h, 16, 1); // unique id
    put_u32(&mut h, 20, 6); // file version
    for offset in (24..=64).step_by(4) {
        put_u32(&mut h, offset, NONE); // index records: none
    }
    put_u32(&mut h, 68, name_offset);
    put_u32(&mut h, 72, name_length);
    put_u32(&mut h, 76, 9); // locale: English
    put_u32(&mut h, 88, 6); // minimum version
    put_u32(&mut h, 92, first_image);
    put_u32(&mut h, 112, 0x50); // EXTH metadata present
    put_u32(&mut h, 148, NONE); // no DRM
    put_u16(&mut h, 176, 1); // first content record
    put_u16(&mut h, 178, last_content as u16);
    put_u32(&mut h, 180, 1);
    put_u32(&mut h, 184, fcis);
    put_u32(&mut h, 188, 1);
    put_u32(&mut h, 192, flis);
    put_u32(&mut h, 196, 1);
    put_u32(&mut h, 208, NONE); // no SRCS record
    put_u32(&mut h, 224, 0); // no extra data after each text record
    put_u32(&mut h, 228, NONE); // no NCX index
    h
}

fn put_u32(h: &mut [u8], at: usize, value: u32) {
    h[at..at + 4].copy_from_slice(&value.to_be_bytes());
}

fn put_u16(h: &mut [u8], at: usize, value: u16) {
    h[at..at + 2].copy_from_slice(&value.to_be_bytes());
}

/// The EXTH block of extra metadata, padded to a multiple of four bytes.
fn exth(book: &Book) -> Vec<u8> {
    // Record types: 100 author, 101 publisher, 103 description, 104 ISBN, 105 subject, 106 date,
    // 201/202 cover and thumbnail (picture numbers), 501 document type, 503 title, 524 language.
    let mut texts: Vec<(u32, &str)> = vec![(101, &book.publisher), (103, &book.description), (104, &book.isbn)];
    texts.extend(book.subjects.iter().map(|s| (105, s.as_str())));
    texts.push((106, &book.date));
    texts.push((524, &book.language));
    let mut records: Vec<(u32, Vec<u8>)> = book.authors.iter().map(|a| (100, a.as_bytes().to_vec())).collect();
    records.extend(texts.into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k, v.as_bytes().to_vec())));
    if book.has_cover {
        records.push((201, 0u32.to_be_bytes().to_vec())); // cover: picture 1
        records.push((202, 0u32.to_be_bytes().to_vec())); // thumbnail: picture 1
    }
    records.push((501, b"EBOK".to_vec()));
    records.push((503, book.title.as_bytes().to_vec()));

    let mut body = Vec::new();
    for (kind, data) in &records {
        body.extend(kind.to_be_bytes());
        body.extend(((data.len() + 8) as u32).to_be_bytes());
        body.extend_from_slice(data);
    }
    let mut out = b"EXTH".to_vec();
    out.extend(((12 + body.len()) as u32).to_be_bytes());
    out.extend((records.len() as u32).to_be_bytes());
    out.extend(body);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    out
}

/// The end-of-text record: the offsets of the text and its flow data.
fn fcis_record(text_length: usize) -> Vec<u8> {
    let mut out = b"FCIS\0\0\0\x14\0\0\0\x10\0\0\0\x02\0\0\0\0".to_vec();
    out.extend((text_length as u32).to_be_bytes());
    out.extend_from_slice(b"\0\0\0\0\0\0\0\x20\0\0\0\x08\0\x01\0\x01\0\0\0\0");
    out
}

/// The PalmDOC database: its header, the record list, and the records.
fn database(title: &str, records: &[Vec<u8>]) -> Vec<u8> {
    let mut name: Vec<u8> = title.bytes().filter(|b| b.is_ascii_graphic() || *b == b' ').take(31).collect();
    name.resize(32, 0);
    let now = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        + PALM_EPOCH_OFFSET) as u32;

    let mut out = name;
    out.extend(0u16.to_be_bytes()); // attributes
    out.extend(0u16.to_be_bytes()); // version
    out.extend(now.to_be_bytes()); // created
    out.extend(now.to_be_bytes()); // modified
    out.extend(0u32.to_be_bytes()); // last backup
    out.extend(0u32.to_be_bytes()); // modification number
    out.extend(0u32.to_be_bytes()); // app info
    out.extend(0u32.to_be_bytes()); // sort info
    out.extend_from_slice(b"BOOK");
    out.extend_from_slice(b"MOBI");
    out.extend(((records.len() * 2 - 1) as u32).to_be_bytes()); // unique id seed
    out.extend(0u32.to_be_bytes()); // next record list
    out.extend((records.len() as u16).to_be_bytes());

    let mut offset = out.len() + records.len() * 8 + 2;
    for (i, record) in records.iter().enumerate() {
        out.extend((offset as u32).to_be_bytes());
        out.push(0); // attributes
        out.extend_from_slice(&(2 * i as u32).to_be_bytes()[1..]); // unique id, 3 bytes
        offset += record.len();
    }
    out.extend([0, 0]); // gap before the first record
    for record in records {
        out.extend_from_slice(record);
    }
    out
}

/// Reads the records back from a file, for tests.
#[cfg(test)]
pub fn read_records(file: &[u8]) -> Vec<Vec<u8>> {
    let count = u16::from_be_bytes([file[76], file[77]]) as usize;
    let offsets: Vec<usize> = (0..count)
        .map(|i| {
            let at = 78 + i * 8;
            u32::from_be_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]) as usize
        })
        .collect();
    (0..count)
        .map(|i| {
            let end = offsets.get(i + 1).copied().unwrap_or(file.len());
            file[offsets[i]..end].to_vec()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mobi::palmdoc::decompress;

    fn sample(has_cover: bool, images: Vec<Vec<u8>>) -> Book {
        Book {
            title: "Lantern Keeper".to_string(),
            authors: vec!["A. Writer".to_string()],
            language: "en".to_string(),
            publisher: "Pub".to_string(),
            description: "A short tale.".to_string(),
            date: "2026-01-01".to_string(),
            isbn: "9780000000002".to_string(),
            subjects: vec!["Fiction".to_string()],
            text: "<mbp:pagebreak/><h1>Start</h1><p>Some text café 😀 and more text here.</p>".repeat(200).into_bytes(),
            images,
            has_cover,
        }
    }

    #[test]
    fn the_headers_describe_the_records() {
        let file = write(&sample(true, vec![vec![0xFF, 0xD8, 0xFF, 1, 2]])).unwrap();
        let records = read_records(&file);
        let text_count = palmdoc::split(&sample(true, vec![]).text).len();

        let rec0 = &records[0];
        assert_eq!(u16::from_be_bytes([rec0[0], rec0[1]]), 2, "PalmDOC compression");
        assert_eq!(u32::from_be_bytes([rec0[4], rec0[5], rec0[6], rec0[7]]) as usize, sample(true, vec![]).text.len());
        assert_eq!(&rec0[16..20], b"MOBI");
        assert_eq!(u32::from_be_bytes([rec0[16 + 20], rec0[16 + 21], rec0[16 + 22], rec0[16 + 23]]), 6, "file version");
        assert_eq!(&rec0[16 + MOBI_HEADER_LENGTH..16 + MOBI_HEADER_LENGTH + 4], b"EXTH");

        // Text records follow record 0, then the picture, then the flow, the end-of-text and end-of-file records.
        let first_image = u32::from_be_bytes([rec0[16 + 92], rec0[16 + 93], rec0[16 + 94], rec0[16 + 95]]) as usize;
        assert_eq!(first_image, 1 + text_count);
        assert_eq!(records[first_image], vec![0xFF, 0xD8, 0xFF, 1, 2]);
        assert_eq!(records.last().unwrap().as_slice(), END_OF_FILE);
        assert_eq!(records[records.len() - 3].as_slice(), FLIS);
    }

    #[test]
    fn the_text_records_decompress_to_the_book_text() {
        let book = sample(false, vec![]);
        let file = write(&book).unwrap();
        let records = read_records(&file);
        let count = palmdoc::split(&book.text).len();
        let mut text = Vec::new();
        for record in &records[1..=count] {
            text.extend(decompress(record));
        }
        assert_eq!(text, book.text);
    }

    #[test]
    fn the_metadata_is_in_the_exth_block_and_the_full_title_follows_it() {
        let file = write(&sample(true, vec![vec![1, 2, 3]])).unwrap();
        let rec0 = &read_records(&file)[0];
        let exth_at = 16 + MOBI_HEADER_LENGTH;
        let name_offset = u32::from_be_bytes([rec0[16 + 68], rec0[16 + 69], rec0[16 + 70], rec0[16 + 71]]) as usize;
        assert_eq!(&rec0[name_offset..name_offset + 14], b"Lantern Keeper");
        let block = &rec0[exth_at..];
        let text = String::from_utf8_lossy(block).into_owned();
        assert!(text.contains("A. Writer"));
        assert!(text.contains("Fiction"));
        assert!(text.contains("9780000000002"));
        assert!(block.windows(4).any(|w| w == [0, 0, 0, 201]), "cover offset record present");
    }

    #[test]
    fn the_pdb_record_offsets_are_in_order_and_cover_the_file() {
        let file = write(&sample(false, vec![])).unwrap();
        let count = u16::from_be_bytes([file[76], file[77]]) as usize;
        let mut last = 0;
        for i in 0..count {
            let at = 78 + i * 8;
            let offset = u32::from_be_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]) as usize;
            assert!(offset > last && offset <= file.len());
            last = offset;
        }
        assert_eq!(&file[60..64], b"BOOK");
        assert_eq!(&file[64..68], b"MOBI");
    }
}
