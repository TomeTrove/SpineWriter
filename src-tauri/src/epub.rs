//! EPUB reading and writing, independent of Tauri so it can be unit tested.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use serde::Serialize;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Html,
    Css,
    Xml,
    Image,
    Font,
    Other,
}

impl Kind {
    pub fn from_name(name: &str) -> Kind {
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        match ext.as_str() {
            "xhtml" | "html" | "htm" => Kind::Html,
            "css" => Kind::Css,
            "xml" | "opf" | "ncx" => Kind::Xml,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" => Kind::Image,
            "ttf" | "otf" | "woff" | "woff2" => Kind::Font,
            _ => Kind::Other,
        }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct EntryInfo {
    pub name: String,
    pub size: u64,
    pub kind: Kind,
}

#[derive(Serialize, Debug)]
pub struct BookInfo {
    pub path: String,
    pub title: String,
    pub opf_path: String,
    /// Entry names of the spine, in reading order.
    pub spine: Vec<String>,
    pub entries: Vec<EntryInfo>,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Reads the archive's table of contents and the OPF metadata. File contents are not read.
pub fn open(path: &Path) -> Result<BookInfo, String> {
    let mut zip = ZipArchive::new(File::open(path).map_err(err)?).map_err(err)?;

    let container = read_raw(&mut zip, "META-INF/container.xml")?;
    let opf_path = find_opf_path(&utf8(container, "META-INF/container.xml")?)?;
    let opf_xml = utf8(read_raw(&mut zip, &opf_path)?, &opf_path)?;
    let opf = parse_opf(&opf_xml)?;

    let base_dir = match opf_path.rfind('/') {
        Some(i) => opf_path[..=i].to_string(),
        None => String::new(),
    };
    let spine = opf
        .spine
        .iter()
        .filter_map(|idref| opf.manifest.get(idref))
        .map(|href| resolve(&base_dir, href))
        .collect();

    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(err)?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().map_err(err)?.into_owned();
        entries.push(EntryInfo {
            kind: Kind::from_name(&name),
            size: file.size(),
            name,
        });
    }

    Ok(BookInfo {
        path: path.to_string_lossy().into_owned(),
        title: opf.title,
        opf_path,
        spine,
        entries,
    })
}

/// Reads one entry as UTF-8 text. Fails for binary or non-UTF-8 content.
pub fn read_text(path: &Path, name: &str) -> Result<String, String> {
    let mut zip = ZipArchive::new(File::open(path).map_err(err)?).map_err(err)?;
    utf8(read_raw(&mut zip, name)?, name)
}

/// Reads one entry as raw bytes, for images and other binary content.
pub fn read_bytes(path: &Path, name: &str) -> Result<Vec<u8>, String> {
    let mut zip = ZipArchive::new(File::open(path).map_err(err)?).map_err(err)?;
    read_raw(&mut zip, name)
}

/// Writes `src` to `dest` with the given text entries replaced (and new ones added).
///
/// The result is written to a temporary file and then renamed over `dest`, so a
/// failure never leaves a half-written book. `mimetype` is always first and
/// stored uncompressed. Unchanged entries are copied without recompressing.
/// `src` may equal `dest` (Save in place).
pub fn save(src: &Path, dest: &Path, changes: &HashMap<String, String>) -> Result<(), String> {
    let tmp = tmp_path(dest);
    let result = write_book(src, &tmp, changes).and_then(|_| fs::rename(&tmp, dest).map_err(err));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_book(src: &Path, tmp: &Path, changes: &HashMap<String, String>) -> Result<(), String> {
    let mut archive = ZipArchive::new(File::open(src).map_err(err)?).map_err(err)?;
    let mut writer = ZipWriter::new(File::create(tmp).map_err(err)?);

    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    writer.start_file("mimetype", stored).map_err(err)?;
    writer.write_all(b"application/epub+zip").map_err(err)?;

    let mut written = HashSet::new();
    for i in 0..archive.len() {
        let name = archive
            .by_index_raw(i)
            .map_err(err)?
            .name()
            .map_err(err)?
            .into_owned();
        if name == "mimetype" {
            continue;
        }
        match changes.get(&name) {
            Some(text) => {
                writer.start_file(&name, deflated).map_err(err)?;
                writer.write_all(text.as_bytes()).map_err(err)?;
            }
            None => {
                let entry = archive.by_index_raw(i).map_err(err)?;
                writer.raw_copy_file(entry).map_err(err)?;
            }
        }
        written.insert(name);
    }

    for (name, text) in changes {
        if name != "mimetype" && !written.contains(name) {
            writer.start_file(name, deflated).map_err(err)?;
            writer.write_all(text.as_bytes()).map_err(err)?;
        }
    }

    writer.finish().map_err(err)?;
    Ok(())
}

const CONTAINER_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;

const STYLE_CSS: &str = "body {\n  font-family: serif;\n  line-height: 1.5;\n  margin: 5%;\n}\n";

/// Creates a new, valid EPUB 3 book with one empty chapter at `dest`.
pub fn create(dest: &Path, title: &str) -> Result<(), String> {
    let title = xml_escape(title);
    let identifier = format!("urn:uuid:{}", uuid::Uuid::new_v4());
    let modified = iso_utc_now();

    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="book-id">{identifier}</dc:identifier>
    <dc:title>{title}</dc:title>
    <dc:language>en</dc:language>
    <meta property="dcterms:modified">{modified}</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="chapter1" href="text/chapter1.xhtml" media-type="application/xhtml+xml"/>
    <item id="style" href="style.css" media-type="text/css"/>
  </manifest>
  <spine>
    <itemref idref="chapter1"/>
  </spine>
</package>
"#
    );

    let nav = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
  <head><title>{title}</title></head>
  <body>
    <nav epub:type="toc">
      <ol><li><a href="text/chapter1.xhtml">Chapter 1</a></li></ol>
    </nav>
  </body>
</html>
"#
    );

    let chapter = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <head>
    <title>Chapter 1</title>
    <link rel="stylesheet" type="text/css" href="../style.css"/>
  </head>
  <body>
    <h1>Chapter 1</h1>
    <p></p>
  </body>
</html>
"#
    );

    let entries = [
        ("META-INF/container.xml", CONTAINER_XML.to_string()),
        ("OEBPS/content.opf", opf),
        ("OEBPS/nav.xhtml", nav),
        ("OEBPS/text/chapter1.xhtml", chapter),
        ("OEBPS/style.css", STYLE_CSS.to_string()),
    ];

    let tmp = tmp_path(dest);
    let result = write_new(&tmp, &entries).and_then(|_| fs::rename(&tmp, dest).map_err(err));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_new(path: &Path, entries: &[(&str, String)]) -> Result<(), String> {
    let mut writer = ZipWriter::new(File::create(path).map_err(err)?);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    writer.start_file("mimetype", stored).map_err(err)?;
    writer.write_all(b"application/epub+zip").map_err(err)?;
    for (name, text) in entries {
        writer.start_file(*name, deflated).map_err(err)?;
        writer.write_all(text.as_bytes()).map_err(err)?;
    }
    writer.finish().map_err(err)?;
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Current UTC time as an ISO 8601 string, for dcterms:modified.
fn iso_utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to (year, month, day). Howard Hinnant's algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

fn tmp_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

fn read_raw<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Result<Vec<u8>, String> {
    let mut file = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let mut buf = Vec::with_capacity(file.size() as usize);
    file.read_to_end(&mut buf).map_err(err)?;
    Ok(buf)
}

fn utf8(bytes: Vec<u8>, name: &str) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| format!("{name} is not valid UTF-8"))
}

fn find_opf_path(container_xml: &str) -> Result<String, String> {
    let mut reader = Reader::from_str(container_xml);
    reader.config_mut().trim_text(true);
    loop {
        match reader.read_event().map_err(err)? {
            Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == "rootfile" => {
                if let Some(path) = attr(&e, "full-path")? {
                    return Ok(path);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Err("container.xml does not name an OPF file".into())
}

struct Opf {
    title: String,
    /// manifest item id -> href (relative to the OPF)
    manifest: HashMap<String, String>,
    /// itemref idrefs in reading order
    spine: Vec<String>,
}

fn parse_opf(xml: &str) -> Result<Opf, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut title = String::new();
    let mut manifest = HashMap::new();
    let mut spine = Vec::new();

    loop {
        match reader.read_event().map_err(err)? {
            Event::Start(e) if e.local_name().as_ref() == "title" && title.is_empty() => {
                let raw = reader.read_text(e.name()).map_err(err)?.into_inner();
                title = quick_xml::escape::unescape(&raw)
                    .map_err(err)?
                    .into_owned();
            }
            Event::Empty(e) | Event::Start(e) => match e.local_name().as_ref() {
                "item" => {
                    if let (Some(id), Some(href)) = (attr(&e, "id")?, attr(&e, "href")?) {
                        manifest.insert(id, href);
                    }
                }
                "itemref" => {
                    if let Some(idref) = attr(&e, "idref")? {
                        spine.push(idref);
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }

    Ok(Opf {
        title,
        manifest,
        spine,
    })
}

fn attr(e: &BytesStart, key: &str) -> Result<Option<String>, String> {
    for a in e.attributes() {
        let a = a.map_err(err)?;
        if a.key.local_name().as_ref() == key {
            let value = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(err)?
                .into_owned();
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// Turns an OPF-relative href into a zip entry name, e.g. "OEBPS/" + "text/a%20b.xhtml#x".
fn resolve(base_dir: &str, href: &str) -> String {
    let path = href.split('#').next().unwrap_or("");
    let decoded = percent_decode(path);
    let joined = if decoded.starts_with('/') {
        decoded
    } else {
        format!("{base_dir}{decoded}")
    };

    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#;

    const OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test Book</dc:title>
  </metadata>
  <manifest>
    <item id="c1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="css" href="style.css" media-type="text/css"/>
    <item id="img" href="images/cover%20art.png" media-type="image/png"/>
  </manifest>
  <spine>
    <itemref idref="c1"/>
  </spine>
</package>"#;

    const CH1: &str = "<html><body>one</body></html>";
    const CSS: &str = "p { margin: 0; }";
    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0, 255];

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "epub-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Builds a valid EPUB like the spec wants: mimetype first and stored.
    fn make_epub(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = ZipWriter::new(File::create(path).unwrap());
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        w.start_file("mimetype", stored).unwrap();
        w.write_all(b"application/epub+zip").unwrap();
        for (name, bytes) in files {
            w.start_file(*name, deflated).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap();
    }

    fn sample(dir: &Path) -> PathBuf {
        let path = dir.join("book.epub");
        make_epub(
            &path,
            &[
                ("META-INF/container.xml", CONTAINER.as_bytes()),
                ("OEBPS/content.opf", OPF.as_bytes()),
                ("OEBPS/text/ch1.xhtml", CH1.as_bytes()),
                ("OEBPS/style.css", CSS.as_bytes()),
                ("OEBPS/images/cover art.png", PNG),
            ],
        );
        path
    }

    #[test]
    fn open_parses_title_spine_and_entries() {
        let dir = temp_dir("open");
        let book = open(&sample(&dir)).unwrap();

        assert_eq!(book.title, "Test Book");
        assert_eq!(book.opf_path, "OEBPS/content.opf");
        assert_eq!(book.spine, vec!["OEBPS/text/ch1.xhtml"]);

        let kind_of = |n: &str| book.entries.iter().find(|e| e.name == n).map(|e| e.kind);
        assert_eq!(kind_of("OEBPS/text/ch1.xhtml"), Some(Kind::Html));
        assert_eq!(kind_of("OEBPS/style.css"), Some(Kind::Css));
        assert_eq!(kind_of("OEBPS/images/cover art.png"), Some(Kind::Image));
        assert_eq!(kind_of("mimetype"), Some(Kind::Other));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_text_returns_content_and_rejects_binary() {
        let dir = temp_dir("read");
        let path = sample(&dir);

        assert_eq!(read_text(&path, "OEBPS/text/ch1.xhtml").unwrap(), CH1);
        assert_eq!(read_bytes(&path, "OEBPS/images/cover art.png").unwrap(), PNG);
        assert!(read_text(&path, "OEBPS/images/cover art.png").is_err());
        assert!(read_text(&path, "missing.xhtml").is_err());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resolve_handles_relative_encoded_and_fragment_hrefs() {
        assert_eq!(resolve("OEBPS/", "text/a%20b.xhtml#frag"), "OEBPS/text/a b.xhtml");
        assert_eq!(resolve("OEBPS/", "../META-INF/x.xml"), "META-INF/x.xml");
        assert_eq!(resolve("", "ch.xhtml"), "ch.xhtml");
    }

    #[test]
    fn save_applies_changes_and_keeps_mimetype_first_and_stored() {
        let dir = temp_dir("save");
        let src = sample(&dir);
        let dest = dir.join("out.epub");

        let mut changes = HashMap::new();
        changes.insert("OEBPS/style.css".to_string(), "p { color: red; }".to_string());
        changes.insert("OEBPS/new.xhtml".to_string(), "<html>new</html>".to_string());
        save(&src, &dest, &changes).unwrap();

        assert_eq!(read_text(&dest, "OEBPS/style.css").unwrap(), "p { color: red; }");
        assert_eq!(read_text(&dest, "OEBPS/new.xhtml").unwrap(), "<html>new</html>");

        let mut zip = ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name().unwrap(), "mimetype");
        assert_eq!(first.compression(), CompressionMethod::Stored);
        drop(first);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_copies_unchanged_entries_byte_identical() {
        let dir = temp_dir("identical");
        let src = sample(&dir);
        let dest = dir.join("out.epub");

        let mut changes = HashMap::new();
        changes.insert("OEBPS/style.css".to_string(), "changed".to_string());
        save(&src, &dest, &changes).unwrap();

        assert_eq!(
            read_bytes(&src, "OEBPS/text/ch1.xhtml").unwrap(),
            read_bytes(&dest, "OEBPS/text/ch1.xhtml").unwrap()
        );
        assert_eq!(
            read_bytes(&src, "OEBPS/images/cover art.png").unwrap(),
            read_bytes(&dest, "OEBPS/images/cover art.png").unwrap()
        );

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_as_leaves_original_untouched() {
        let dir = temp_dir("saveas");
        let src = sample(&dir);
        let before = fs::read(&src).unwrap();
        let dest = dir.join("copy.epub");

        let mut changes = HashMap::new();
        changes.insert("OEBPS/style.css".to_string(), "changed".to_string());
        save(&src, &dest, &changes).unwrap();

        assert_eq!(fs::read(&src).unwrap(), before);
        assert_eq!(read_text(&dest, "OEBPS/style.css").unwrap(), "changed");
        assert!(!tmp_path(&dest).exists());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn create_makes_a_valid_book_that_opens() {
        let dir = temp_dir("create");
        let path = dir.join("New Book.epub");

        create(&path, "Tom & Jerry <Vol. 1>").unwrap();
        let book = open(&path).unwrap();

        assert_eq!(book.title, "Tom & Jerry <Vol. 1>");
        assert_eq!(book.spine, vec!["OEBPS/text/chapter1.xhtml"]);
        assert!(read_text(&path, "OEBPS/nav.xhtml").unwrap().contains("Chapter 1"));

        let mut zip = ZipArchive::new(File::open(&path).unwrap()).unwrap();
        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name().unwrap(), "mimetype");
        assert_eq!(first.compression(), CompressionMethod::Stored);
        drop(first);

        assert!(!tmp_path(&path).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn civil_from_days_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }

    #[test]
    fn save_in_place_replaces_the_book() {
        let dir = temp_dir("inplace");
        let path = sample(&dir);

        let mut changes = HashMap::new();
        changes.insert("OEBPS/style.css".to_string(), "in place".to_string());
        save(&path, &path, &changes).unwrap();

        assert_eq!(read_text(&path, "OEBPS/style.css").unwrap(), "in place");
        assert_eq!(read_text(&path, "OEBPS/text/ch1.xhtml").unwrap(), CH1);

        fs::remove_dir_all(dir).unwrap();
    }
}
