//! Font obfuscation. Adobe (`http://ns.adobe.com/pdf/enc#RC`) and IDPF
//! (`http://www.idpf.org/2008/embedding`) scramble the start of a font file with a key that
//! comes from the book's unique identifier. Undoing that makes the font a plain, usable file.

use sha1::{Digest, Sha1};

/// Adobe's font obfuscation algorithm.
pub const ADOBE: &str = "http://ns.adobe.com/pdf/enc#RC";
/// The IDPF font obfuscation algorithm.
pub const IDPF: &str = "http://www.idpf.org/2008/embedding";

/// The plain font for an obfuscated file, or `None` when the algorithm is not a known
/// obfuscation, the key cannot be derived, or the result does not look like a font. In each
/// of those cases the file should be kept exactly as it was.
pub fn unobfuscate(algorithm: &str, identifier: Option<&str>, data: &[u8]) -> Option<Vec<u8>> {
    let identifier = identifier?;
    let (key, span) = match algorithm {
        ADOBE => (adobe_key(identifier)?, 1024),
        IDPF => {
            let compact: String = identifier.chars().filter(|c| !c.is_whitespace()).collect();
            (Sha1::digest(compact.as_bytes()).to_vec(), 1040)
        }
        _ => return None,
    };
    let mut plain = data.to_vec();
    for (i, byte) in plain.iter_mut().take(span).enumerate() {
        *byte ^= key[i % key.len()];
    }
    looks_like_font(&plain).then_some(plain)
}

/// Adobe's key: the identifier's UUID as 16 bytes (`urn:uuid:` or `uuid:` and the dashes removed).
fn adobe_key(identifier: &str) -> Option<Vec<u8>> {
    let lower = identifier.trim().to_ascii_lowercase();
    let uuid = lower
        .strip_prefix("urn:uuid:")
        .or_else(|| lower.strip_prefix("uuid:"))
        .unwrap_or(&lower);
    let hex: String = uuid.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..16).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect()
}

/// Whether the bytes start with a font file's signature (TrueType, OpenType, WOFF, WOFF2 or a collection).
fn looks_like_font(data: &[u8]) -> bool {
    matches!(
        data.get(..4),
        Some(b"\x00\x01\x00\x00" | b"OTTO" | b"true" | b"wOFF" | b"wOF2" | b"ttcf")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "urn:uuid:05a91afd-aa64-4a92-9f38-b401521203fc";

    /// Scrambles `plain` the way the algorithm does, so unscrambling must give it back.
    fn scramble(algorithm: &str, identifier: &str, plain: &[u8]) -> Vec<u8> {
        let key: Vec<u8> = match algorithm {
            ADOBE => adobe_key(identifier).unwrap(),
            _ => Sha1::digest(identifier.chars().filter(|c| !c.is_whitespace()).collect::<String>().as_bytes()).to_vec(),
        };
        let span = if algorithm == ADOBE { 1024 } else { 1040 };
        let mut out = plain.to_vec();
        for (i, byte) in out.iter_mut().take(span).enumerate() {
            *byte ^= key[i % key.len()];
        }
        out
    }

    fn font() -> Vec<u8> {
        let mut font = b"\x00\x01\x00\x00".to_vec();
        font.extend((0..3000u32).map(|i| (i % 251) as u8));
        font
    }

    #[test]
    fn adobe_font_unlocks_to_the_plain_bytes() {
        let plain = font();
        let scrambled = scramble(ADOBE, UUID, &plain);
        assert_eq!(unobfuscate(ADOBE, Some(UUID), &scrambled), Some(plain));
    }

    #[test]
    fn idpf_font_unlocks_to_the_plain_bytes() {
        let plain = font();
        let id = "urn:uuid:  05a91afd-aa64-4a92-9f38-b401521203fc\n";
        let scrambled = scramble(IDPF, id, &plain);
        assert_eq!(unobfuscate(IDPF, Some(id), &scrambled), Some(plain));
    }

    #[test]
    fn missing_or_unusable_identifier_keeps_the_file() {
        let scrambled = scramble(ADOBE, UUID, &font());
        assert_eq!(unobfuscate(ADOBE, None, &scrambled), None);
        assert_eq!(unobfuscate(ADOBE, Some("not-a-uuid"), &scrambled), None);
    }

    #[test]
    fn unknown_algorithm_is_not_unlocked() {
        let scrambled = scramble(ADOBE, UUID, &font());
        assert_eq!(unobfuscate("http://www.w3.org/2001/04/xmlenc#aes128-cbc", Some(UUID), &scrambled), None);
    }

    #[test]
    fn wrong_key_is_not_mistaken_for_a_font() {
        let scrambled = scramble(ADOBE, UUID, &font());
        let other = "urn:uuid:00000000-0000-0000-0000-000000000000";
        assert_eq!(unobfuscate(ADOBE, Some(other), &scrambled), None);
    }
}
