//! Looks a book up online for the Metadata page, in Open Library and Google Books. The requests are
//! made here, because the webview's security policy does not allow other sites. Only the search text
//! and the cover addresses the user picks are sent; no account and no personal detail is.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::identifiers::{is_valid_isbn, normalize};

const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_COVER_BYTES: u64 = 10 * 1024 * 1024;
const USER_AGENT: &str = "SpineWriter";
const MAX_SUBJECTS: usize = 8;
const MAX_RESULTS: usize = 10;
const OPEN_LIBRARY: &str = "Open Library";
const GOOGLE_BOOKS: &str = "Google Books";

/// One book found online, in the shape the Metadata page compares against the book.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct BookMatch {
    pub source: String,
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub publisher: String,
    pub date: String,
    pub language: String,
    pub description: String,
    pub subjects: Vec<String>,
    pub isbn: String,
    pub link: String,
    pub cover_url: String,
}

/// What a search found, and what went wrong with either source.
#[derive(Serialize, Debug, Default, PartialEq)]
pub struct SearchResult {
    pub matches: Vec<BookMatch>,
    pub notes: Vec<String>,
}

// ------------------------------------------------------------------ parsing (no network)

/// The text of a JSON string, trimmed. Empty for anything else.
fn text(value: &Value) -> String {
    value.as_str().map(|s| s.trim().to_string()).unwrap_or_default()
}

/// The strings of a JSON array, trimmed, without blanks.
fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| items.iter().map(text).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default()
}

/// The first valid ISBN among the candidates, ISBN-13 preferred. Empty when there is none.
pub fn pick_isbn<'a>(candidates: impl IntoIterator<Item = &'a str>) -> String {
    let valid: Vec<String> = candidates.into_iter().map(normalize).filter(|n| is_valid_isbn(n)).collect();
    valid.iter().find(|n| n.len() == 13).or(valid.first()).cloned().unwrap_or_default()
}

/// Open Library's three-letter language codes, as the two-letter codes an EPUB uses. Others give "".
fn language_code(code: &str) -> &'static str {
    match code {
        "eng" => "en",
        "fre" | "fra" => "fr",
        "ger" | "deu" => "de",
        "spa" => "es",
        "ita" => "it",
        "por" => "pt",
        "rus" => "ru",
        "jpn" => "ja",
        "chi" | "zho" => "zh",
        "dut" | "nld" => "nl",
        "swe" => "sv",
        "ara" => "ar",
        _ => "",
    }
}

/// Plain text from a description that may hold HTML: tags removed, common entities decoded, spaces tidied.
pub fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether an Open Library key is a work key (`/works/OL...W`), safe to put in a URL.
fn is_work_key(key: &str) -> bool {
    key.strip_prefix("/works/")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// The matches of an Open Library search response.
pub fn parse_open_library(json: &Value) -> Vec<BookMatch> {
    let docs = json["docs"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    docs.iter()
        .filter_map(|doc| {
            let title = text(&doc["title"]);
            let key = text(&doc["key"]);
            if title.is_empty() || !is_work_key(&key) {
                return None;
            }
            let first_language = strings(&doc["language"]).into_iter().next().unwrap_or_default();
            let mut subjects = strings(&doc["subject"]);
            subjects.truncate(MAX_SUBJECTS);
            let isbns = strings(&doc["isbn"]);
            Some(BookMatch {
                source: OPEN_LIBRARY.into(),
                id: key.clone(),
                title,
                authors: strings(&doc["author_name"]),
                publisher: strings(&doc["publisher"]).into_iter().next().unwrap_or_default(),
                date: doc["first_publish_year"].as_i64().map(|y| y.to_string()).unwrap_or_default(),
                language: language_code(&first_language).into(),
                description: String::new(),
                subjects,
                isbn: pick_isbn(isbns.iter().map(String::as_str)),
                link: format!("https://openlibrary.org{key}"),
                cover_url: doc["cover_i"]
                    .as_i64()
                    .map(|id| format!("https://covers.openlibrary.org/b/id/{id}-L.jpg"))
                    .unwrap_or_default(),
            })
        })
        .take(MAX_RESULTS)
        .collect()
}

/// The matches of a Google Books search response.
pub fn parse_google_books(json: &Value) -> Vec<BookMatch> {
    let items = json["items"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    items
        .iter()
        .filter_map(|item| {
            let info = &item["volumeInfo"];
            let title = text(&info["title"]);
            if title.is_empty() {
                return None;
            }
            let identifiers: Vec<String> = info["industryIdentifiers"]
                .as_array()
                .map(|list| list.iter().map(|i| text(&i["identifier"])).collect())
                .unwrap_or_default();
            let mut subjects = strings(&info["categories"]);
            subjects.truncate(MAX_SUBJECTS);
            let language = text(&info["language"]);
            let link = text(&info["infoLink"]);
            Some(BookMatch {
                source: GOOGLE_BOOKS.into(),
                id: text(&item["id"]),
                title,
                authors: strings(&info["authors"]),
                publisher: text(&info["publisher"]),
                date: text(&info["publishedDate"]),
                language: if language.len() <= 3 && language.chars().all(|c| c.is_ascii_alphabetic()) {
                    language
                } else {
                    String::new()
                },
                description: strip_tags(&text(&info["description"])),
                subjects,
                isbn: pick_isbn(identifiers.iter().map(String::as_str)),
                link: if link.starts_with("https://") { link } else { String::new() },
                cover_url: text(&info["imageLinks"]["thumbnail"]).replacen("http://", "https://", 1),
            })
        })
        .take(MAX_RESULTS)
        .collect()
}

/// The description of an Open Library work: plain text, or an object with the text in `value`.
pub fn parse_work_description(json: &Value) -> String {
    match &json["description"] {
        Value::String(s) => s.trim().to_string(),
        object @ Value::Object(_) => text(&object["value"]),
        _ => String::new(),
    }
}

// ----------------------------------------------------------------- requests (no parsing)

/// The ISBN in a search, when the search text is one (hyphens and spaces allowed).
pub fn isbn_query(query: &str) -> Option<String> {
    let digits = normalize(query);
    is_valid_isbn(&digits).then_some(digits)
}

/// Percent-encodes text for a URL query: letters, digits and -_.~ stay, everything else is encoded.
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn open_library_url(query: &str, isbn: Option<&str>) -> String {
    const FIELDS: &str = "key,title,author_name,publisher,first_publish_year,language,isbn,subject,cover_i";
    let search = match isbn {
        Some(digits) => format!("isbn={digits}"),
        None => format!("q={}", encode(query)),
    };
    format!("https://openlibrary.org/search.json?{search}&limit={MAX_RESULTS}&fields={FIELDS}")
}

pub fn google_books_url(query: &str, isbn: Option<&str>) -> String {
    const FIELDS: &str = "items(id,volumeInfo(title,authors,publisher,publishedDate,language,description,categories,industryIdentifiers,infoLink,imageLinks/thumbnail))";
    let q = match isbn {
        Some(digits) => format!("isbn:{digits}"),
        None => query.to_string(),
    };
    format!(
        "https://www.googleapis.com/books/v1/volumes?q={}&maxResults={MAX_RESULTS}&printType=books&fields={}",
        encode(&q),
        encode(FIELDS)
    )
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).build().into()
}

/// The body of a GET as text. No network, a timeout or an error status each give a message.
fn get_text(url: &str) -> Result<String, String> {
    let mut response = agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| e.to_string())?;
    response.body_mut().read_to_string().map_err(|e| e.to_string())
}

fn open_library(query: &str, isbn: Option<&str>) -> Result<Vec<BookMatch>, String> {
    let body = get_text(&open_library_url(query, isbn))?;
    let json: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(parse_open_library(&json))
}

fn google_books(query: &str, isbn: Option<&str>) -> Result<Vec<BookMatch>, String> {
    let body = get_text(&google_books_url(query, isbn))?;
    let json: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(parse_google_books(&json))
}

/// Searches both sources at once. A source that fails is a note; the other source's matches still show.
pub fn search(query: &str) -> SearchResult {
    let isbn = isbn_query(query);
    let (open, google) = std::thread::scope(|scope| {
        let open = scope.spawn(|| open_library(query, isbn.as_deref()));
        let google = scope.spawn(|| google_books(query, isbn.as_deref()));
        (
            open.join().unwrap_or_else(|_| Err("it stopped unexpectedly".to_string())),
            google.join().unwrap_or_else(|_| Err("it stopped unexpectedly".to_string())),
        )
    });
    let mut out = SearchResult::default();
    match open {
        Ok(matches) => out.matches.extend(matches),
        Err(e) => out.notes.push(format!("{OPEN_LIBRARY} did not answer: {e}.")),
    }
    match google {
        Ok(matches) => out.matches.extend(matches),
        Err(e) => out.notes.push(format!("{GOOGLE_BOOKS} did not answer: {e}. It limits how often it can be asked.")),
    }
    out
}

/// Searches Open Library and Google Books for a title, author or ISBN.
#[tauri::command]
pub async fn search_books(query: String) -> Result<SearchResult, String> {
    let query = query.trim().to_string();
    if query.is_empty() {
        return Err("Type a title, an author or an ISBN to search.".into());
    }
    tauri::async_runtime::spawn_blocking(move || search(&query))
        .await
        .map_err(|e| e.to_string())
}

/// Fills in what a search does not give: an Open Library result's description, from its work.
#[tauri::command]
pub async fn lookup_details(book: BookMatch) -> Result<BookMatch, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut book = book;
        if book.source == OPEN_LIBRARY && book.description.is_empty() && is_work_key(&book.id) {
            if let Ok(body) = get_text(&format!("https://openlibrary.org{}.json", book.id)) {
                if let Ok(json) = serde_json::from_str::<Value>(&body) {
                    book.description = parse_work_description(&json);
                }
            }
        }
        Ok(book)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Whether a cover address is an https address on one of the image hosts the lookup uses.
pub fn is_cover_host(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    matches!(host, "covers.openlibrary.org" | "books.google.com" | "books.googleusercontent.com")
}

/// The image type of some bytes, from their first bytes: jpg, png, gif or webp. None for anything else.
pub fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if bytes.starts_with(b"GIF8") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// The bytes of a cover image from one of the lookup's image hosts. Only images are returned.
#[tauri::command]
pub async fn fetch_cover(url: String) -> Result<tauri::ipc::Response, String> {
    if !is_cover_host(&url) {
        return Err("That is not a cover address from the lookup services.".into());
    }
    let bytes = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let mut response = agent()
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| e.to_string())?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_COVER_BYTES)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        if image_extension(&bytes).is_none() {
            return Err("The address did not give an image.".into());
        }
        Ok(bytes)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(tauri::ipc::Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn open_library_results_are_read_with_their_cover_and_isbn() {
        let json = json!({ "docs": [{
            "key": "/works/OL893415W",
            "title": " Dune ",
            "author_name": ["Frank Herbert"],
            "publisher": ["Ace"],
            "first_publish_year": 1965,
            "language": ["eng", "fre"],
            "isbn": ["0441172717", "9780441172719", "bogus"],
            "subject": ["Science fiction", "Desert planets"],
            "cover_i": 12345
        }]});
        let found = parse_open_library(&json);
        assert_eq!(found.len(), 1);
        let book = &found[0];
        assert_eq!(book.source, "Open Library");
        assert_eq!(book.title, "Dune");
        assert_eq!(book.authors, vec!["Frank Herbert"]);
        assert_eq!(book.date, "1965");
        assert_eq!(book.language, "en", "the first language, as two letters");
        assert_eq!(book.isbn, "9780441172719", "ISBN-13 is preferred");
        assert_eq!(book.link, "https://openlibrary.org/works/OL893415W");
        assert_eq!(book.cover_url, "https://covers.openlibrary.org/b/id/12345-L.jpg");
    }

    #[test]
    fn open_library_entries_with_a_bad_key_or_no_title_are_dropped() {
        let json = json!({ "docs": [
            { "key": "/works/OL1W", "title": "" },
            { "key": "https://evil.test/x", "title": "Nope" },
            { "key": "/works/OL2W", "title": "Kept" }
        ]});
        let found = parse_open_library(&json);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Kept");
    }

    #[test]
    fn google_books_results_are_read_with_html_stripped_and_https_covers() {
        let json = json!({ "items": [{
            "id": "abc123",
            "volumeInfo": {
                "title": "Dune",
                "authors": ["Frank Herbert"],
                "publisher": "Ace",
                "publishedDate": "1965-08-01",
                "language": "en",
                "description": "<p>A &amp; B &quot;epic&quot;</p><br>Desert.",
                "categories": ["Fiction"],
                "industryIdentifiers": [
                    { "type": "ISBN_10", "identifier": "0441172717" },
                    { "type": "ISBN_13", "identifier": "978-0-441-17271-9" }
                ],
                "infoLink": "https://books.google.com/books?id=abc123",
                "imageLinks": { "thumbnail": "http://books.google.com/cover.jpg" }
            }
        }]});
        let found = parse_google_books(&json);
        let book = &found[0];
        assert_eq!(book.source, "Google Books");
        assert_eq!(book.description, "A & B \"epic\" Desert.");
        assert_eq!(book.isbn, "9780441172719");
        assert_eq!(book.cover_url, "https://books.google.com/cover.jpg");
        assert_eq!(book.subjects, vec!["Fiction"]);
    }

    #[test]
    fn a_google_link_that_is_not_https_is_dropped() {
        let json = json!({ "items": [{ "volumeInfo": { "title": "X", "infoLink": "http://plain.test" } }] });
        assert_eq!(parse_google_books(&json)[0].link, "");
    }

    #[test]
    fn subjects_are_capped() {
        let many: Vec<String> = (0..20).map(|i| format!("Subject {i}")).collect();
        let json = json!({ "docs": [{ "key": "/works/OL9W", "title": "Many", "subject": many }] });
        assert_eq!(parse_open_library(&json)[0].subjects.len(), MAX_SUBJECTS);
    }

    #[test]
    fn a_work_description_is_text_or_an_object() {
        assert_eq!(parse_work_description(&json!({ "description": " Plain " })), "Plain");
        assert_eq!(parse_work_description(&json!({ "description": { "value": "Boxed" } })), "Boxed");
        assert_eq!(parse_work_description(&json!({})), "");
    }

    #[test]
    fn an_isbn_in_the_search_is_recognised_and_other_text_is_not() {
        assert_eq!(isbn_query("978-0-441-17271-9").as_deref(), Some("9780441172719"));
        assert_eq!(isbn_query("Dune Frank Herbert"), None);
        assert_eq!(isbn_query("1234567890123"), None, "a wrong check digit is not an ISBN");
    }

    #[test]
    fn queries_are_encoded_and_use_the_isbn_when_there_is_one() {
        assert!(open_library_url("Dune & Co", None).contains("q=Dune%20%26%20Co"));
        assert!(open_library_url("x", Some("9780441172719")).contains("isbn=9780441172719"));
        assert!(google_books_url("x", Some("9780441172719")).contains("q=isbn%3A9780441172719"));
    }

    #[test]
    fn only_the_three_image_hosts_over_https_are_allowed() {
        assert!(is_cover_host("https://covers.openlibrary.org/b/id/1-L.jpg"));
        assert!(is_cover_host("https://books.google.com/cover.jpg"));
        assert!(is_cover_host("https://books.googleusercontent.com/x"));
        assert!(!is_cover_host("http://covers.openlibrary.org/x"));
        assert!(!is_cover_host("https://books.google.com.evil.test/x"));
        assert!(!is_cover_host("https://evil.test/books.google.com"));
        assert!(!is_cover_host("https://user@covers.openlibrary.org.evil.test/x"));
        assert!(!is_cover_host("file:///C:/secret.jpg"));
    }

    #[test]
    fn only_real_images_are_accepted() {
        assert_eq!(image_extension(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(image_extension(&[0x89, b'P', b'N', b'G', 0, 0]), Some("png"));
        assert_eq!(image_extension(b"GIF89a"), Some("gif"));
        assert_eq!(image_extension(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(image_extension(b"<html>not an image</html>"), None);
        assert_eq!(image_extension(b""), None);
    }

    #[test]
    fn work_keys_must_be_plain() {
        assert!(is_work_key("/works/OL893415W"));
        assert!(!is_work_key("/works/"));
        assert!(!is_work_key("/works/OL1W/../../x"));
    }
}
