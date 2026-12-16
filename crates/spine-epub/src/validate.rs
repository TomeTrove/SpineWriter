//! Checks a book with epubcheck (the W3C/IDPF validator, a Java program) and
//! reads its findings. The validator is run as an external process; nothing
//! about it is bundled.

use std::path::{Path, PathBuf};
use std::process::Command;

/// How serious a finding is, as epubcheck labels it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Fatal,
    Error,
    Warning,
    Info,
}

/// One finding from epubcheck.
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub severity: Severity,
    /// epubcheck's identifier, e.g. `RSC-012`.
    pub code: String,
    /// Path inside the EPUB, e.g. `OEBPS/text/chapter-1.xhtml`, when the finding names a file.
    pub file: Option<String>,
    /// 1-based line in `file`, when known.
    pub line: Option<u32>,
    pub message: String,
}

/// Everything one validation run produced.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ValidationReport {
    pub issues: Vec<Issue>,
    /// epubcheck's own output, line by line.
    pub output: Vec<String>,
}

impl ValidationReport {
    /// Findings of one severity.
    pub fn count(&self, severity: Severity) -> usize {
        self.issues.iter().filter(|i| i.severity == severity).count()
    }
}

/// Validates the EPUB at `epub` with the epubcheck jar at `jar`.
///
/// Uses `$JAVA_HOME/bin/java` when set, else `java` from the PATH. Returns an
/// error (not a report) when the jar or Java cannot be run.
pub fn validate_epub(epub: &Path, jar: &Path) -> Result<ValidationReport, String> {
    if !jar.is_file() {
        return Err(format!("epubcheck was not found at {}", jar.display()));
    }
    let mut command = Command::new(java_command());
    command.arg("-jar").arg(jar).arg(epub);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: do not flash a console window.
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            "Java was not found: install a Java runtime or set JAVA_HOME".to_string()
        }
        _ => format!("could not start Java: {e}"),
    })?;

    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let name = epub
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let issues: Vec<Issue> = lines.iter().filter_map(|l| parse_line(l, &name)).collect();
    if issues.is_empty() && !lines.iter().any(|l| l.starts_with("Messages:")) {
        return Err(format!(
            "epubcheck gave no report: {}",
            lines.last().map(String::as_str).unwrap_or("no output")
        ));
    }
    Ok(ValidationReport {
        issues,
        output: lines,
    })
}

fn java_command() -> PathBuf {
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        let exe = if cfg!(windows) { "java.exe" } else { "java" };
        let candidate = PathBuf::from(home).join("bin").join(exe);
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("java")
}

/// Parses one console line such as
/// `ERROR(RSC-012): C:/tmp/book.epub/OEBPS/nav.xhtml(13,38): Fragment identifier is not defined.`
///
/// `epub_name` is the EPUB's file name, used to turn the printed path into a path inside the book.
pub fn parse_line(line: &str, epub_name: &str) -> Option<Issue> {
    let open = line.find('(')?;
    let severity = match &line[..open] {
        "FATAL" => Severity::Fatal,
        "ERROR" => Severity::Error,
        "WARNING" => Severity::Warning,
        "INFO" | "USAGE" => Severity::Info,
        _ => return None,
    };
    let close = open + line[open..].find(')')?;
    let code = line[open + 1..close].to_string();
    let rest = line[close + 1..].strip_prefix(':')?.trim_start();

    let (path, line_no, message) = split_location(rest);
    let file = path.map(|p| match p.find(&format!("{epub_name}/")) {
        Some(i) => p[i + epub_name.len() + 1..].to_string(),
        None => p.to_string(),
    });
    Some(Issue {
        severity,
        code,
        file,
        line: line_no,
        message: message.to_string(),
    })
}

/// Splits `path(line,col): message` into its parts. Paths may contain a colon
/// (`C:/...`), so the location is found by its `(n,n): ` shape.
fn split_location(rest: &str) -> (Option<&str>, Option<u32>, &str) {
    for (i, _) in rest.match_indices('(') {
        let tail = &rest[i + 1..];
        let Some(end) = tail.find("): ") else { continue };
        let Some((l, c)) = tail[..end].split_once(',') else { continue };
        if l.parse::<i64>().is_err() || c.parse::<i64>().is_err() {
            continue;
        }
        let path = (i > 0).then(|| &rest[..i]);
        let line = l.parse::<i64>().ok().filter(|n| *n > 0).map(|n| n as u32);
        return (path, line, &tail[end + 3..]);
    }
    (None, None, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_located_errors_and_warnings() {
        let issue = parse_line(
            "ERROR(RSC-012): C:/tmp/book.epub/OEBPS/nav.xhtml(13,38): Fragment identifier is not defined.",
            "book.epub",
        )
        .unwrap();
        assert_eq!(issue.severity, Severity::Error);
        assert_eq!(issue.code, "RSC-012");
        assert_eq!(issue.file.as_deref(), Some("OEBPS/nav.xhtml"));
        assert_eq!(issue.line, Some(13));
        assert_eq!(issue.message, "Fragment identifier is not defined.");

        let warning = parse_line(
            "WARNING(OPF-085): C:/tmp/book.epub/OEBPS/content.opf(4,61): \"dc:identifier\" is invalid.",
            "book.epub",
        )
        .unwrap();
        assert_eq!(warning.severity, Severity::Warning);
        assert_eq!(warning.file.as_deref(), Some("OEBPS/content.opf"));
    }

    #[test]
    fn parses_findings_without_a_line_or_file() {
        let no_line = parse_line(
            "ERROR(PKG-021): C:/tmp/book.epub/OEBPS/images/a.png(-1,-1): Corrupted image file encountered.",
            "book.epub",
        )
        .unwrap();
        assert_eq!(no_line.file.as_deref(), Some("OEBPS/images/a.png"));
        assert_eq!(no_line.line, None);

        let bare = parse_line("ERROR(PKG-008): The file could not be read.", "book.epub").unwrap();
        assert_eq!(bare.file, None);
        assert_eq!(bare.message, "The file could not be read.");

        assert_eq!(parse_line("Messages: 0 fatals / 1 error / 0 warnings / 0 infos", "book.epub"), None);
        assert_eq!(parse_line("EPUBCheck completed", "book.epub"), None);
    }

    /// Runs the real validator when `EPUBCHECK_JAR` points at it; otherwise does nothing.
    #[test]
    fn validates_a_minimal_book_when_epubcheck_is_configured() {
        let Some(jar) = std::env::var_os("EPUBCHECK_JAR").map(PathBuf::from) else {
            return;
        };
        use crate::{export_epub, Chapter, Metadata, Project};
        use spine_doc::{Block, Document, Run};
        let project = Project {
            metadata: Metadata {
                title: "Check".into(),
                identifier: Some("urn:uuid:check-1".into()),
                ..Metadata::default()
            },
            chapters: vec![Chapter::new(
                "text/one.xhtml",
                Document {
                    title: "One".into(),
                    blocks: vec![Block::para(vec![Run::plain("Hello.")])],
                    ..Default::default()
                },
            )],
            ..Project::default()
        };
        let dir = std::env::temp_dir().join(format!("spine-validate-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let epub = dir.join("check.epub");
        export_epub(&project, &epub).unwrap();
        let report = validate_epub(&epub, &jar);
        let _ = std::fs::remove_dir_all(&dir);
        let report = report.expect("epubcheck runs");
        assert_eq!(report.count(Severity::Error), 0, "{:?}", report.issues);
        assert_eq!(report.count(Severity::Fatal), 0);
    }
}
