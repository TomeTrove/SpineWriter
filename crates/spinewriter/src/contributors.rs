//! The people who contributed to SpineWriter, shown on the About page.
//!
//! The list and the profile pictures are generated at release build time by
//! `scripts/contributors.sh` and embedded here, so the app never needs the network.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use gpui::{Image, ImageFormat};

// `AVATARS`: the `(login, bytes)` table written by build.rs.
include!(concat!(env!("OUT_DIR"), "/avatars.rs"));

/// One contributor: their GitHub login, profile URL and number of commits.
#[derive(Clone, Debug, PartialEq)]
pub struct Contributor {
    pub login: String,
    pub url: String,
    pub commits: u32,
}

const LIST: &str = include_str!("../contributors.tsv");

/// The profile picture embedded for `login` (matched without regard to case), or
/// `None` when there is none or its bytes are not a recognised image.
pub fn avatar(login: &str) -> Option<Arc<Image>> {
    static CACHE: OnceLock<HashMap<String, Arc<Image>>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            AVATARS
                .iter()
                .filter_map(|(name, bytes)| {
                    let format = image_format(bytes)?;
                    let image = Image::from_bytes(format, bytes.to_vec());
                    Some((name.to_ascii_lowercase(), Arc::new(image)))
                })
                .collect()
        })
        .get(&login.to_ascii_lowercase())
        .cloned()
}

/// The image format of `bytes`, from its magic number. `None` for anything else.
pub fn image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else {
        None
    }
}

/// The contributors embedded in this build, most commits first.
pub fn all() -> Vec<Contributor> {
    parse(LIST)
}

/// Parses `login<TAB>profile-url<TAB>commit-count` lines. Blank lines and `#`
/// comments are skipped, and so are malformed lines and profile URLs that are not
/// on github.com.
pub fn parse(text: &str) -> Vec<Contributor> {
    text.lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let login = parts.next()?.trim();
            let url = parts.next()?.trim();
            let commits = parts.next()?.trim().parse().ok()?;
            let on_github = url
                .strip_prefix("https://github.com/")
                .is_some_and(|rest| !rest.is_empty());
            (!login.is_empty() && on_github).then(|| Contributor {
                login: login.to_string(),
                url: url.to_string(),
                commits,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rows_and_skips_comments() {
        let text = "# header\n\nalice\thttps://github.com/alice\t12\nbob\thttps://github.com/bob\t1\n";
        assert_eq!(
            parse(text),
            vec![
                Contributor {
                    login: "alice".into(),
                    url: "https://github.com/alice".into(),
                    commits: 12,
                },
                Contributor {
                    login: "bob".into(),
                    url: "https://github.com/bob".into(),
                    commits: 1,
                },
            ]
        );
    }

    #[test]
    fn rejects_malformed_rows_and_foreign_urls() {
        let text = "carol\thttps://example.com/carol\t3\n\
                    dave\thttps://github.com/dave\tmany\n\
                    erin\thttps://github.com/erin\n\
                    \thttps://github.com/nobody\t2\n\
                    frank\thttps://github.com/\t4\n";
        assert!(parse(text).is_empty());
    }

    #[test]
    fn embedded_list_is_valid() {
        for person in all() {
            assert!(person.url.starts_with("https://github.com/"));
        }
    }

    #[test]
    fn recognises_the_four_avatar_formats() {
        assert_eq!(image_format(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0]), Some(ImageFormat::Png));
        assert_eq!(image_format(&[0xff, 0xd8, 0xff, 0xe0]), Some(ImageFormat::Jpeg));
        assert_eq!(image_format(b"GIF89a...."), Some(ImageFormat::Gif));
        assert_eq!(image_format(b"RIFF\0\0\0\0WEBPVP8 "), Some(ImageFormat::Webp));
    }

    #[test]
    fn rejects_garbage_empty_and_truncated_data() {
        assert_eq!(image_format(b""), None);
        assert_eq!(image_format(b"<html>not an image</html>"), None);
        assert_eq!(image_format(&[0x89, b'P', b'N']), None);
        assert_eq!(image_format(b"RIFF\0\0\0\0WAVE"), None);
    }

    #[test]
    fn unknown_logins_have_no_avatar() {
        assert!(avatar("nobody-by-this-name").is_none());
    }
}
