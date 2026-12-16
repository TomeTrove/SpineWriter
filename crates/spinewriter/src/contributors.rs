//! The people who contributed to SpineWriter, shown on the About page.
//!
//! The list is generated at release build time by `scripts/contributors.sh` and
//! embedded here, so the app never needs the network to show it.

/// One contributor: their GitHub login, profile URL and number of commits.
#[derive(Clone, Debug, PartialEq)]
pub struct Contributor {
    pub login: String,
    pub url: String,
    pub commits: u32,
}

const LIST: &str = include_str!("../contributors.tsv");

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
}
