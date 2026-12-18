//! Find and replace over plain text: the matching rules behind the Search rail.
//!
//! Pure functions only, so the rules can be tested without the app. The
//! workspace decides which text to search and where replacements go.

use regex::{Captures, Regex};

/// Most hits listed across the whole book. Past this the list says so.
pub const LIMIT: usize = 2000;

/// What the user typed and ticked in the Search rail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub find: String,
    pub replace: String,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub preserve: bool,
}

/// One match, with enough context to show it in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// Ordinal of this match within its file, counting from 0.
    pub index: usize,
    /// Byte range of the match in the searched text.
    pub start: usize,
    pub end: usize,
    /// 1-based line and column of the match start.
    pub line: usize,
    pub col: usize,
    /// The line before the match, clipped on the left.
    pub before: String,
    /// The matched text exactly as it appears (may contain newlines).
    pub matched: String,
    /// The rest of the line after the match, clipped on the right.
    pub after: String,
}

/// Build the matcher for a query. `Ok(None)` when the Find box is empty.
/// Errors are the regex parser's message, shown under the Find box.
pub fn compile(query: &Query) -> Result<Option<Regex>, String> {
    if query.find.is_empty() {
        return Ok(None);
    }
    let body = if query.regex {
        query.find.clone()
    } else {
        regex::escape(&query.find)
    };
    let body = if query.word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    let case = if query.case { "" } else { "(?i)" };
    let pattern = format!("(?m){case}{body}");
    Regex::new(&pattern)
        .map(Some)
        .map_err(|e| first_line(&e.to_string()))
}

/// Every non-empty match in order. Zero-length matches are ignored, so an
/// empty pattern or `x*` cannot produce endless hits.
fn real_matches<'t>(re: &Regex, text: &'t str) -> Vec<Captures<'t>> {
    re.captures_iter(text)
        .filter(|c| c.get(0).is_some_and(|m| !m.as_str().is_empty()))
        .collect()
}

/// The first matches, up to `limit`. The flag is true when more matches
/// exist beyond the limit.
pub fn find_all(re: &Regex, text: &str, limit: usize) -> (Vec<Hit>, bool) {
    let mut hits = Vec::new();
    let mut more = false;
    // Line bookkeeping is incremental, so a file with many hits is one pass.
    let mut scanned = 0usize;
    let mut line = 1usize;
    let mut line_start = 0usize;
    for (index, caps) in real_matches(re, text).into_iter().enumerate() {
        if hits.len() == limit {
            more = true;
            break;
        }
        let whole = caps.get(0).expect("group 0 always exists");
        let (start, end) = (whole.start(), whole.end());
        for (offset, ch) in text[scanned..start].char_indices() {
            if ch == '\n' {
                line += 1;
                line_start = scanned + offset + 1;
            }
        }
        scanned = start;
        let line_end = text[start..]
            .find('\n')
            .map_or(text.len(), |i| start + i);
        let line_text = text[line_start..line_end].trim_end_matches('\r');
        let line_stop = line_start + line_text.len();
        let before = &text[line_start..start.min(line_stop)];
        let after = &text[end.min(line_stop)..line_stop];
        hits.push(Hit {
            index,
            start,
            end,
            line,
            col: text[line_start..start].chars().count() + 1,
            before: clip_start(before.trim_start(), 10),
            matched: whole.as_str().to_string(),
            after: clip_end(after.trim(), 30),
        });
    }
    (hits, more)
}

/// Keep the last `n` characters, with a leading ellipsis when cut.
fn clip_start(s: &str, n: usize) -> String {
    let count = s.chars().count();
    if count <= n {
        return s.to_string();
    }
    let tail: String = s.chars().skip(count - n).collect();
    format!("…{tail}")
}

/// Keep the first `n` characters, with a trailing ellipsis when cut.
fn clip_end(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let head: String = s.chars().take(n).collect();
    format!("{head}…")
}

fn first_line(message: &str) -> String {
    message.lines().next().unwrap_or(message).trim().to_string()
}

/// The text a match becomes: `$1`-style groups expand in regex mode, then
/// Preserve Case adjusts the letters to follow the match.
fn replacement(query: &Query, caps: &Captures) -> String {
    let matched = caps.get(0).map_or("", |m| m.as_str());
    let mut out = String::new();
    if query.regex {
        caps.expand(&query.replace, &mut out);
    } else {
        out.push_str(&query.replace);
    }
    if query.preserve {
        preserve_case(matched, &out)
    } else {
        out
    }
}

/// VS Code's Preserve Case: an all-lower match gives a lower-case
/// replacement, all-upper gives upper, a Capitalised match capitalises the
/// first letter. Anything else (mixed case) is left as typed.
pub fn preserve_case(matched: &str, replace: &str) -> String {
    let letters: Vec<char> = matched.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return replace.to_string();
    }
    if letters.iter().all(|c| c.is_lowercase()) {
        return replace.to_lowercase();
    }
    if letters.iter().all(|c| c.is_uppercase()) {
        return replace.to_uppercase();
    }
    let capitalised = letters[0].is_uppercase() && letters[1..].iter().all(|c| c.is_lowercase());
    if capitalised {
        let mut chars = replace.chars();
        return match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        };
    }
    replace.to_string()
}

/// Rewrite the matches for which `pick(index)` is true, leaving the rest.
/// Returns the new text and how many matches were changed.
fn rewrite(re: &Regex, text: &str, query: &Query, pick: impl Fn(usize) -> bool) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    let mut changed = 0usize;
    for (index, caps) in real_matches(re, text).into_iter().enumerate() {
        if !pick(index) {
            continue;
        }
        let whole = caps.get(0).expect("group 0 always exists");
        out.push_str(&text[last..whole.start()]);
        out.push_str(&replacement(query, &caps));
        last = whole.end();
        changed += 1;
    }
    out.push_str(&text[last..]);
    (out, changed)
}

/// Replace every match. Returns the new text and the number replaced.
pub fn replace_all(re: &Regex, text: &str, query: &Query) -> (String, usize) {
    rewrite(re, text, query, |_| true)
}

/// Replace only the match at `index`, but only if it still reads `expected`.
/// `None` means the text moved since the list was built: the caller should
/// refresh the list rather than edit the wrong place.
pub fn replace_nth(
    re: &Regex,
    text: &str,
    index: usize,
    expected: &str,
    query: &Query,
) -> Option<String> {
    let found = real_matches(re, text).into_iter().nth(index)?;
    if found.get(0)?.as_str() != expected {
        return None;
    }
    let (out, changed) = rewrite(re, text, query, |i| i == index);
    (changed == 1).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(find: &str) -> Query {
        Query {
            find: find.to_string(),
            ..Query::default()
        }
    }

    fn matcher(query: &Query) -> Regex {
        compile(query).expect("compiles").expect("non-empty")
    }

    #[test]
    fn empty_find_has_no_matcher() {
        assert!(compile(&q("")).unwrap().is_none());
    }

    #[test]
    fn literal_text_is_escaped_and_regex_mode_is_not() {
        let text = "a.c abc";
        let literal = matcher(&q("a.c"));
        assert_eq!(find_all(&literal, text, 10).0.len(), 1);

        let regex = Query {
            regex: true,
            ..q("a.c")
        };
        assert_eq!(find_all(&matcher(&regex), text, 10).0.len(), 2);
    }

    #[test]
    fn case_is_ignored_unless_match_case_is_on() {
        let text = "Quiet quiet QUIET";
        assert_eq!(find_all(&matcher(&q("quiet")), text, 10).0.len(), 3);
        let strict = Query {
            case: true,
            ..q("quiet")
        };
        assert_eq!(find_all(&matcher(&strict), text, 10).0.len(), 1);
    }

    #[test]
    fn whole_word_skips_words_that_contain_the_text() {
        let text = "cat concatenate cats cat.";
        let word = Query {
            word: true,
            ..q("cat")
        };
        let hits = find_all(&matcher(&word), text, 10).0;
        let starts: Vec<usize> = hits.iter().map(|h| h.start).collect();
        assert_eq!(starts, vec![0, 21]);
    }

    #[test]
    fn invalid_regex_gives_a_message() {
        let bad = Query {
            regex: true,
            ..q("(unclosed")
        };
        let err = compile(&bad).unwrap_err();
        assert!(!err.is_empty());
        assert!(!err.contains('\n'));
    }

    #[test]
    fn line_and_column_are_one_based_and_context_is_split() {
        let text = "first line\r\n  a very quiet morning  \r\nlast";
        let hits = find_all(&matcher(&q("quiet")), text, 10).0;
        assert_eq!(hits.len(), 1);
        let hit = &hits[0];
        assert_eq!(hit.line, 2);
        assert_eq!(hit.col, 10);
        assert_eq!(hit.before, "a very ");
        assert_eq!(hit.matched, "quiet");
        assert_eq!(hit.after, "morning");
        assert_eq!(&text[hit.start..hit.end], "quiet");
    }

    #[test]
    fn caret_anchors_match_per_line() {
        let text = "one\ntwo\nthree";
        let regex = Query {
            regex: true,
            ..q("^t\\w+")
        };
        let hits = find_all(&matcher(&regex), text, 10).0;
        let words: Vec<&str> = hits.iter().map(|h| h.matched.as_str()).collect();
        assert_eq!(words, vec!["two", "three"]);
    }

    #[test]
    fn zero_length_matches_are_skipped() {
        let text = "abc";
        let regex = Query {
            regex: true,
            ..q("x*")
        };
        assert!(find_all(&matcher(&regex), text, 10).0.is_empty());
        let (out, n) = replace_all(&matcher(&regex), text, &regex);
        assert_eq!((out.as_str(), n), ("abc", 0));
    }

    #[test]
    fn dollar_groups_expand_only_in_regex_mode() {
        let regex = Query {
            regex: true,
            replace: "[$1]".to_string(),
            ..q("(q\\w+)")
        };
        let (out, n) = replace_all(&matcher(&regex), "a quiet b", &regex);
        assert_eq!((out.as_str(), n), ("a [quiet] b", 1));

        let literal = Query {
            replace: "[$1]".to_string(),
            ..q("(q\\w+)")
        };
        let (out, _) = replace_all(&matcher(&literal), "a (q\\w+) b", &literal);
        assert_eq!(out, "a [$1] b");
    }

    #[test]
    fn preserve_case_follows_the_match() {
        assert_eq!(preserve_case("quiet", "LOUD"), "loud");
        assert_eq!(preserve_case("QUIET", "loud"), "LOUD");
        assert_eq!(preserve_case("Quiet", "loud"), "Loud");
        assert_eq!(preserve_case("QuIeT", "loud"), "loud");
        assert_eq!(preserve_case("123", "Loud"), "Loud");
    }

    #[test]
    fn preserve_case_applies_during_replace() {
        let query = Query {
            replace: "loud".to_string(),
            preserve: true,
            ..q("quiet")
        };
        let (out, n) = replace_all(&matcher(&query), "Quiet, quiet. QUIET.", &query);
        assert_eq!((out.as_str(), n), ("Loud, loud. LOUD.", 3));
    }

    #[test]
    fn replace_nth_changes_one_match_only() {
        let query = Query {
            replace: "loud".to_string(),
            ..q("quiet")
        };
        let re = matcher(&query);
        let text = "quiet quiet quiet";
        let out = replace_nth(&re, text, 1, "quiet", &query).expect("in range");
        assert_eq!(out, "quiet loud quiet");
    }

    #[test]
    fn replace_nth_refuses_when_the_text_moved() {
        let query = Query {
            replace: "loud".to_string(),
            ..q("quiet")
        };
        let re = matcher(&query);
        // The list said match 1 was "quiet", but the text now has "Quiet".
        let moved = Query {
            case: true,
            ..query.clone()
        };
        let text = "quiet Quiet";
        assert!(replace_nth(&matcher(&moved), text, 0, "Quiet", &query).is_none());
        assert!(replace_nth(&re, text, 5, "quiet", &query).is_none());
    }

    #[test]
    fn results_stop_at_the_limit_and_say_so() {
        let text = "x x x x x";
        let re = matcher(&q("x"));
        let (hits, more) = find_all(&re, text, 3);
        assert_eq!(hits.len(), 3);
        assert!(more);
        let (hits, more) = find_all(&re, text, 5);
        assert_eq!(hits.len(), 5);
        assert!(!more);
        assert_eq!(hits[4].index, 4);
    }

    #[test]
    fn long_context_is_clipped_with_an_ellipsis() {
        let long = format!("{}needle{}", "a".repeat(100), "b".repeat(200));
        let hits = find_all(&matcher(&q("needle")), &long, 10).0;
        assert!(hits[0].before.starts_with('…'));
        assert_eq!(hits[0].before.chars().count(), 11);
        assert!(hits[0].after.ends_with('…'));
    }
}
