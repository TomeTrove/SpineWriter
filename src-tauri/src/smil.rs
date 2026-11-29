//! EPUB 3 Media Overlays: parses a SMIL file into sentence-level pieces, each pairing a
//! sentence in a chapter with a time range of an audio file.

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::Serialize;

use crate::epub::resolve;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Par {
    /// The `par` element's id from the SMIL file.
    pub id: String,
    /// Chapter entry name the sentence belongs to.
    pub text_entry: String,
    /// Element id of the sentence inside the chapter (the part after `#`).
    pub fragment: String,
    /// Audio entry name.
    pub audio_entry: String,
    pub begin_ms: u64,
    pub end_ms: u64,
}

/// Parses a SMIL clock value: `h:mm:ss.fff`, `mm:ss.fff`, `12.5s`, `1500ms`, `2min`, `1h`.
pub fn parse_clock(value: &str) -> Option<u64> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    let ms = if let Some(n) = v.strip_suffix("ms") {
        n.parse::<f64>().ok()?
    } else if let Some(n) = v.strip_suffix("min") {
        n.parse::<f64>().ok()? * 60_000.0
    } else if let Some(n) = v.strip_suffix('h') {
        n.parse::<f64>().ok()? * 3_600_000.0
    } else if let Some(n) = v.strip_suffix('s') {
        n.parse::<f64>().ok()? * 1_000.0
    } else {
        let parts: Vec<&str> = v.split(':').collect();
        let seconds = match parts.as_slice() {
            [h, m, s] => {
                let h: f64 = h.parse().ok()?;
                let m: f64 = m.parse().ok()?;
                let s: f64 = s.parse().ok()?;
                (h * 3600.0 + m * 60.0 + s) * 1_000.0
            }
            [m, s] => {
                let m: f64 = m.parse().ok()?;
                let s: f64 = s.parse().ok()?;
                (m * 60.0 + s) * 1_000.0
            }
            _ => return None,
        };
        seconds
    };
    if ms.is_finite() && ms >= 0.0 {
        Some(ms.round() as u64)
    } else {
        None
    }
}

fn attr(e: &BytesStart, key: &str) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        (a.key.local_name().as_ref() == key)
            .then(|| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok())
            .flatten()
            .map(|v| v.into_owned())
    })
}

#[derive(Default)]
struct Builder {
    id: String,
    text: Option<(String, String)>,
    audio: Option<String>,
    clip: (Option<u64>, Option<u64>),
}

/// Turns one `par` into a `Par`. Pars without a text, an audio file, or a valid clip range
/// are skipped rather than failing the whole overlay.
fn finish(b: Builder, base: &str) -> Option<Par> {
    let (text_href, fragment) = b.text?;
    let audio_href = b.audio?;
    let (begin_ms, end_ms) = (b.clip.0?, b.clip.1?);
    if end_ms <= begin_ms {
        return None;
    }
    Some(Par {
        id: b.id,
        text_entry: resolve(base, &text_href),
        fragment,
        audio_entry: resolve(base, &audio_href),
        begin_ms,
        end_ms,
    })
}

/// Parses the SMIL document at entry `smil_entry`. Relative `src` values are resolved
/// against the SMIL file's folder.
pub fn parse_overlay(xml: &str, smil_entry: &str) -> Vec<Par> {
    let base = match smil_entry.rfind('/') {
        Some(i) => smil_entry[..=i].to_string(),
        None => String::new(),
    };
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut pars = Vec::new();
    let mut current: Option<Builder> = None;

    loop {
        let Ok(event) = reader.read_event() else { break };
        match event {
            Event::Eof => break,
            Event::Start(e) => handle_start(&e, false, &mut current, &mut pars, &base),
            Event::Empty(e) => handle_start(&e, true, &mut current, &mut pars, &base),
            Event::End(e) if e.local_name().as_ref() == "par" => {
                if let Some(p) = current.take().and_then(|b| finish(b, &base)) {
                    pars.push(p);
                }
            }
            _ => {}
        }
    }
    pars
}

/// Handles an opening (or self-closing) element. `is_empty` is true for `<par/>`-style tags,
/// which have no children and so finish immediately.
fn handle_start(
    e: &BytesStart,
    is_empty: bool,
    current: &mut Option<Builder>,
    pars: &mut Vec<Par>,
    base: &str,
) {
    match e.local_name().as_ref() {
        "par" => {
            if current.is_none() {
                *current = Some(Builder {
                    id: attr(e, "id").unwrap_or_default(),
                    ..Builder::default()
                });
                if is_empty {
                    if let Some(p) = current.take().and_then(|b| finish(b, base)) {
                        pars.push(p);
                    }
                }
            }
        }
        "text" => {
            if let (Some(b), Some(src)) = (current.as_mut(), attr(e, "src")) {
                let (path, fragment) = match src.split_once('#') {
                    Some((p, f)) => (p.to_string(), f.to_string()),
                    None => (src.clone(), String::new()),
                };
                b.text = Some((path, fragment));
            }
        }
        "audio" => {
            if let Some(b) = current.as_mut() {
                b.audio = attr(e, "src");
                b.clip = (
                    attr(e, "clipBegin").as_deref().and_then(parse_clock),
                    attr(e, "clipEnd").as_deref().and_then(parse_clock),
                );
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMIL: &str = r#"<?xml version='1.0' encoding='utf-8'?>
<smil xmlns="http://www.w3.org/ns/SMIL" xmlns:epub="http://www.idpf.org/2007/ops" version="3.0">
<body>
  <seq id="seq-chapter-0001" epub:textref="../text/chapter-0001.xhtml" epub:type="bodymatter chapter">
    <par id="par-c1-s1"><text src="../text/chapter-0001.xhtml#c1-s1"/><audio src="../audio/chapter-0001.mp3" clipBegin="0:00:01.070" clipEnd="0:00:04.970"/></par>
    <par id="par-c1-s2"><text src="../text/chapter-0001.xhtml#c1-s2"/><audio src="../audio/chapter-0001.mp3" clipBegin="0:00:06.270" clipEnd="0:00:08.290"/></par>
  </seq>
</body>
</smil>"#;

    #[test]
    fn clock_values_in_every_form() {
        assert_eq!(parse_clock("0:00:09.170"), Some(9170));
        assert_eq!(parse_clock("1:02:03.5"), Some(3_723_500));
        assert_eq!(parse_clock("01:02"), Some(62_000));
        assert_eq!(parse_clock("12.5s"), Some(12_500));
        assert_eq!(parse_clock("1500ms"), Some(1500));
        assert_eq!(parse_clock("2min"), Some(120_000));
        assert_eq!(parse_clock("1h"), Some(3_600_000));
        assert_eq!(parse_clock(""), None);
        assert_eq!(parse_clock("soon"), None);
        assert_eq!(parse_clock("-3s"), None);
        assert_eq!(parse_clock("1:2:3:4"), None);
    }

    #[test]
    fn pars_resolve_paths_and_times() {
        let pars = parse_overlay(SMIL, "OEBPS/smil/chapter-0001.smil");
        assert_eq!(pars.len(), 2);
        assert_eq!(pars[0].id, "par-c1-s1");
        assert_eq!(pars[0].text_entry, "OEBPS/text/chapter-0001.xhtml");
        assert_eq!(pars[0].fragment, "c1-s1");
        assert_eq!(pars[0].audio_entry, "OEBPS/audio/chapter-0001.mp3");
        assert_eq!(pars[0].begin_ms, 1070);
        assert_eq!(pars[0].end_ms, 4970);
        assert_eq!(pars[1].begin_ms, 6270);
    }

    #[test]
    fn bad_pars_are_skipped_not_fatal() {
        let xml = r#"<smil xmlns="http://www.w3.org/ns/SMIL"><body><seq>
            <par id="ok"><text src="a.xhtml#x"/><audio src="a.mp3" clipBegin="1s" clipEnd="2s"/></par>
            <par id="no-end"><text src="a.xhtml#y"/><audio src="a.mp3" clipBegin="1s"/></par>
            <par id="reversed"><text src="a.xhtml#z"/><audio src="a.mp3" clipBegin="5s" clipEnd="2s"/></par>
            <par id="no-text"><audio src="a.mp3" clipBegin="1s" clipEnd="2s"/></par>
        </seq></body></smil>"#;
        let pars = parse_overlay(xml, "smil/x.smil");
        let ids: Vec<&str> = pars.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["ok"]);
        assert_eq!(pars[0].text_entry, "smil/a.xhtml");
        assert_eq!(pars[0].audio_entry, "smil/a.mp3");
    }

    #[test]
    fn garbage_yields_no_pars() {
        assert!(parse_overlay("not xml at all <<", "smil/x.smil").is_empty());
    }
}
