use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use spine_doc::{Block, Document, Run};
use spine_epub::{Asset, Chapter, Metadata, Project, TocEntry};

use crate::{apply, spawn, Change, Event, Reply, Request, ScriptError};

fn doc(title: &str, text: &str) -> Document {
    Document {
        title: title.into(),
        blocks: vec![Block::para(vec![Run::plain(text)])],
        ..Default::default()
    }
}

fn book() -> Project {
    Project {
        metadata: Metadata { title: "Test book".into(), authors: vec!["A. Writer".into()], ..Metadata::default() },
        chapters: vec![
            Chapter::new("text/one.xhtml", doc("One", "First paragraph.")),
            Chapter::new("text/two.xhtml", doc("Two", "Second paragraph.")),
        ],
        assets: vec![Asset::new("images/a.png", vec![1, 2, 3]), Asset::new("styles/s.css", b"p {}".to_vec())],
        cover: Some("images/a.png".into()),
        stylesheets: vec!["styles/s.css".into()],
        toc: vec![TocEntry {
            label: "One".into(),
            href: "text/one.xhtml#top".into(),
            children: vec![TocEntry { label: "Two".into(), href: "text/two.xhtml".into(), children: Vec::new() }],
        }],
    }
}

/// Runs a script to the end, applying each call to the book as the editor would.
fn run(project: &mut Project, source: &str) -> (Result<(), ScriptError>, Vec<Change>) {
    let rx = spawn(source.to_string(), Arc::new(AtomicBool::new(false)));
    let mut changes = Vec::new();
    loop {
        match rx.recv_blocking().expect("the script thread reports back") {
            Event::Call(request, reply) => match apply(project, request) {
                Ok((value, new)) => {
                    changes.extend(new);
                    let _ = reply.send_blocking(Ok(value));
                }
                Err(message) => {
                    let _ = reply.send_blocking(Err(message));
                }
            },
            Event::Finished(result) => return (result, changes),
        }
    }
}

fn ok(project: &mut Project, source: &str) -> Vec<Change> {
    let (result, changes) = run(project, source);
    if let Err(err) = result {
        panic!("script failed: {err}");
    }
    changes
}

fn fails(project: &mut Project, source: &str) -> ScriptError {
    run(project, source).0.expect_err("the script should fail")
}

fn href_list(project: &Project) -> Vec<String> {
    project.chapters.iter().map(|c| c.href.clone()).collect()
}

// -- book operations directly -------------------------------------------------

#[test]
fn files_lists_chapters_then_assets() {
    let (reply, _) = apply(&mut book(), Request::Files).unwrap();
    let Reply::Files(files) = reply else { panic!("expected files") };
    let names: Vec<(&str, &str)> = files.iter().map(|f| (f.path.as_str(), f.kind)).collect();
    assert_eq!(
        names,
        vec![
            ("text/one.xhtml", "chapter"),
            ("text/two.xhtml", "chapter"),
            ("images/a.png", "asset"),
            ("styles/s.css", "asset"),
        ]
    );
}

#[test]
fn moving_a_file_updates_cover_stylesheets_and_contents() {
    let mut p = book();
    apply(&mut p, Request::Move("images/a.png".into(), "images/cover.png".into())).unwrap();
    apply(&mut p, Request::Move("styles/s.css".into(), "css/main.css".into())).unwrap();
    apply(&mut p, Request::Move("text/one.xhtml".into(), "text/intro.xhtml".into())).unwrap();
    assert_eq!(p.cover.as_deref(), Some("images/cover.png"));
    assert_eq!(p.stylesheets, vec!["css/main.css".to_string()]);
    assert_eq!(p.toc[0].href, "text/intro.xhtml#top", "fragments are kept");
    assert_eq!(href_list(&p), vec!["text/intro.xhtml", "text/two.xhtml"]);
}

#[test]
fn deleting_removes_its_contents_entries_and_references() {
    let mut p = book();
    apply(&mut p, Request::Delete("text/two.xhtml".into())).unwrap();
    assert!(p.toc[0].children.is_empty(), "the child entry pointing at the deleted chapter goes");
    assert_eq!(href_list(&p), vec!["text/one.xhtml"]);

    let mut p = book();
    let (_, changes) = apply(&mut p, Request::Delete("images/a.png".into())).unwrap();
    assert_eq!(p.cover, None);
    assert_eq!(changes, vec![Change::Removed("images/a.png".into())]);
}

#[test]
fn names_must_be_valid_and_free() {
    let mut p = book();
    assert!(apply(&mut p, Request::Create("text/one.xhtml".into(), String::new())).is_err(), "taken");
    assert!(apply(&mut p, Request::Create("text/a b.xhtml".into(), String::new())).is_err(), "space");
    assert!(apply(&mut p, Request::Copy("text/one.xhtml".into(), "images/a.png".into())).is_err(), "asset name taken");
    assert!(apply(&mut p, Request::ReadText("text/missing.xhtml".into())).is_err());
}

#[test]
fn copy_and_chapter_order() {
    let mut p = book();
    apply(&mut p, Request::Copy("text/one.xhtml".into(), "text/copy.xhtml".into())).unwrap();
    assert_eq!(href_list(&p), vec!["text/one.xhtml", "text/two.xhtml", "text/copy.xhtml"]);
    apply(&mut p, Request::MoveChapter("text/copy.xhtml".into(), 0)).unwrap();
    assert_eq!(href_list(&p)[0], "text/copy.xhtml");
    let (_, changes) = apply(&mut p, Request::MoveChapter("text/copy.xhtml".into(), 1)).unwrap();
    assert_eq!(changes, vec![Change::Reordered]);
    assert!(apply(&mut p, Request::MoveChapter("text/copy.xhtml".into(), 9)).is_err());
}

#[test]
fn block_editing_by_position() {
    let mut p = book();
    apply(&mut p, Request::InsertBlock("text/one.xhtml".into(), 0, "heading2".into(), "Title".into())).unwrap();
    apply(&mut p, Request::SetBlockText("text/one.xhtml".into(), 1, "Changed.".into())).unwrap();
    let (reply, _) = apply(&mut p, Request::Blocks("text/one.xhtml".into())).unwrap();
    let Reply::Blocks(blocks) = reply else { panic!("expected blocks") };
    assert_eq!(blocks.len(), 2);
    assert_eq!((blocks[0].kind.as_str(), blocks[0].level, blocks[0].text.as_str()), ("heading", 2, "Title"));
    assert_eq!(blocks[1].text, "Changed.");
    apply(&mut p, Request::DeleteBlock("text/one.xhtml".into(), 0)).unwrap();
    assert!(apply(&mut p, Request::DeleteBlock("text/one.xhtml".into(), 5)).is_err());
    assert!(apply(&mut p, Request::InsertBlock("text/one.xhtml".into(), 0, "table".into(), "x".into())).is_err());
}

#[test]
fn replacing_text_counts_matches() {
    let mut p = book();
    let (reply, changes) =
        apply(&mut p, Request::ReplaceText("text/one.xhtml".into(), "paragraph".into(), "passage".into())).unwrap();
    assert_eq!(reply, Reply::Count(1));
    assert_eq!(changes, vec![Change::Changed("text/one.xhtml".into())]);
    let (reply, changes) =
        apply(&mut p, Request::ReplaceRegex("text/one.xhtml".into(), r"(\w+) passage".into(), "$1!".into())).unwrap();
    assert_eq!(reply, Reply::Count(1));
    assert!(!changes.is_empty());
    let (reply, changes) = apply(&mut p, Request::ReplaceText("text/one.xhtml".into(), "zebra".into(), "x".into())).unwrap();
    assert_eq!(reply, Reply::Count(0));
    assert!(changes.is_empty(), "nothing matched, nothing changed");
    assert!(apply(&mut p, Request::ReplaceRegex("text/one.xhtml".into(), "(".into(), "x".into())).is_err());
}

#[test]
fn metadata_round_trip_and_unknown_fields() {
    let mut p = book();
    apply(&mut p, Request::SetMeta("title".into(), "New title".into())).unwrap();
    apply(&mut p, Request::SetMeta("authors".into(), "A. Writer; B. Editor".into())).unwrap();
    apply(&mut p, Request::SetMeta("publisher".into(), "".into())).unwrap();
    assert_eq!(p.metadata.title, "New title");
    assert_eq!(p.metadata.authors, vec!["A. Writer".to_string(), "B. Editor".to_string()]);
    assert_eq!(p.metadata.publisher, None);
    assert!(apply(&mut p, Request::SetMeta("isbn".into(), "1".into())).is_err());
    assert!(apply(&mut p, Request::SetMeta("language".into(), " ".into())).is_err());
}

// -- scripts ----------------------------------------------------------------

#[test]
fn a_script_creates_edits_and_removes_files() {
    let mut p = book();
    let changes = ok(
        &mut p,
        r#"
        let text = read_text("text/one.xhtml");
        text.replace("First", "Third");   // replace() changes the string in place
        create("text/three.xhtml", text);
        for n in 1..=3 {
            create("text/extra-" + n + ".xhtml", read_text("text/two.xhtml"));
        }
        delete("text/extra-2.xhtml");
        move("text/extra-3.xhtml", "text/last.xhtml");
        "#,
    );
    assert_eq!(href_list(&p), vec!["text/one.xhtml", "text/two.xhtml", "text/three.xhtml", "text/extra-1.xhtml", "text/last.xhtml"]);
    assert!(read_text_of(&p, "text/three.xhtml").contains("Third paragraph"));
    assert!(changes.contains(&Change::Removed("text/extra-2.xhtml".into())));
    assert!(changes.contains(&Change::Renamed { from: "text/extra-3.xhtml".into(), to: "text/last.xhtml".into() }));
}

fn read_text_of(p: &Project, href: &str) -> String {
    match apply(&mut p.clone(), Request::ReadText(href.into())).unwrap().0 {
        Reply::Text(t) => t,
        other => panic!("expected text, got {other:?}"),
    }
}

#[test]
fn a_script_can_read_metadata_and_print() {
    let mut p = book();
    let changes = ok(
        &mut p,
        r#"
        let m = meta();
        print("Title is " + m["title"]);
        set_meta("title", m["title"] + " (draft)");
        "#,
    );
    assert_eq!(p.metadata.title, "Test book (draft)");
    assert!(changes.contains(&Change::Log("Title is Test book".into())));
    assert!(changes.contains(&Change::Meta));
}

#[test]
fn a_runtime_error_reports_its_line() {
    let mut p = book();
    let err = fails(&mut p, "let a = 1;\nlet b = a + 1;\ndelete(\"text/nowhere.xhtml\");");
    assert_eq!(err.line, Some(3));
    assert!(err.message.contains("No file named text/nowhere.xhtml"), "{}", err.message);
}

#[test]
fn an_unknown_function_is_reported() {
    let mut p = book();
    let err = fails(&mut p, "let a = 1;\nlet b = launch_missiles();");
    assert_eq!(err.line, Some(2));
}

#[test]
fn a_syntax_error_is_reported_with_its_line() {
    let mut p = book();
    let err = fails(&mut p, "let a = 1;\nlet b = ;");
    assert_eq!(err.line, Some(2));
}

#[test]
fn the_script_cannot_reach_the_disk_or_the_network() {
    let mut p = book();
    fails(&mut p, r#"let f = open_file("C:/secret.txt");"#);
}

#[test]
fn stopping_ends_a_running_loop() {
    let cancel = Arc::new(AtomicBool::new(false));
    let rx = spawn("let n = 0; loop { n += 1; }".into(), cancel.clone());
    let stopper = {
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            cancel.store(true, Ordering::Relaxed);
        })
    };
    let started = Instant::now();
    let finished = loop {
        match rx.recv_blocking().unwrap() {
            Event::Finished(result) => break result,
            Event::Call(_, _) => panic!("the loop makes no calls"),
        }
    };
    stopper.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(finished.unwrap_err().message, "Stopped");
}

#[test]
fn stopping_interrupts_a_long_sleep() {
    let cancel = Arc::new(AtomicBool::new(false));
    let rx = spawn("sleep(60000);".into(), cancel.clone());
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    cancel.store(true, Ordering::Relaxed);
    let finished = loop {
        if let Event::Finished(result) = rx.recv_blocking().unwrap() {
            break result;
        }
    };
    assert!(started.elapsed() < Duration::from_secs(2), "sleep should wake on stop");
    assert_eq!(finished.unwrap_err().message, "Stopped");
}

#[test]
fn a_script_that_creates_ten_chapters_leaves_them_in_the_book() {
    let mut p = book();
    ok(
        &mut p,
        r#"
        for n in 1..=10 {
            create("text/gen-" + n + ".xhtml", read_text("text/one.xhtml"));
        }
        "#,
    );
    assert_eq!(p.chapters.len(), 12);
}
