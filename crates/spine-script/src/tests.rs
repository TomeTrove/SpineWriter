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

#[test]
fn moving_a_chapter_keeps_the_spine_files_placed_after_it() {
    let mut p = book();
    p.assets.push(Asset {
        media_type: Some("video/mp4".into()),
        spine: Some(spine_epub::SpineSlot { linear: true, after: Some("text/one.xhtml".into()) }),
        ..Asset::new("media/clip.mp4", vec![0])
    });
    apply(&mut p, Request::Move("text/one.xhtml".into(), "text/intro.xhtml".into())).unwrap();
    let slot = p.assets.iter().find(|a| a.href == "media/clip.mp4").unwrap().spine.clone();
    assert_eq!(slot.unwrap().after.as_deref(), Some("text/intro.xhtml"));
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
            ("nav.xhtml", "nav"),
            ("toc.ncx", "nav"),
            ("content.opf", "package"),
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

// -- package files and binary files ------------------------------------------

fn text_of(p: &mut Project, href: &str) -> String {
    let (reply, _) = apply(p, Request::ReadText(href.into())).unwrap();
    let Reply::Text(text) = reply else { panic!("expected text") };
    text
}

#[test]
fn package_files_are_found_and_read() {
    let mut p = book();
    for href in ["nav.xhtml", "toc.ncx", "content.opf"] {
        let (reply, _) = apply(&mut p, Request::Exists(href.into())).unwrap();
        assert_eq!(reply, Reply::Bool(true), "{href} exists");
    }
    let (reply, _) = apply(&mut p, Request::Exists("text/nav.xhtml".into())).unwrap();
    assert_eq!(reply, Reply::Bool(false), "only the root file is the package's");
    assert!(text_of(&mut p, "nav.xhtml").contains("epub:type=\"toc\""));
    assert!(text_of(&mut p, "toc.ncx").contains("<navMap>"));
    assert!(text_of(&mut p, "content.opf").contains("Test book"));
}

#[test]
fn nav_and_ncx_share_one_contents_list() {
    let mut p = book();
    let nav = text_of(&mut p, "nav.xhtml");
    let (_, changes) =
        apply(&mut p, Request::WriteText("nav.xhtml".into(), nav.replace("One</a>", "Intro</a>"))).unwrap();
    assert_eq!(p.toc[0].label, "Intro");
    assert_eq!(p.toc[0].href, "text/one.xhtml#top", "the link target is kept");
    assert_eq!(changes, vec![Change::Changed("nav.xhtml".into()), Change::Changed("toc.ncx".into())]);
    assert!(text_of(&mut p, "toc.ncx").contains("<text>Intro</text>"));
}

#[test]
fn a_bad_nav_is_refused_and_changes_nothing() {
    let mut p = book();
    assert!(apply(&mut p, Request::WriteText("nav.xhtml".into(), "<html><nav></html>".into())).is_err());
    assert_eq!(p.toc[0].label, "One");
}

#[test]
fn content_opf_changes_metadata() {
    let mut p = book();
    let opf = text_of(&mut p, "content.opf");
    let (_, changes) =
        apply(&mut p, Request::WriteText("content.opf".into(), opf.replace("Test book", "Renamed book"))).unwrap();
    assert_eq!(p.metadata.title, "Renamed book");
    assert!(changes.contains(&Change::Meta));
    assert!(changes.contains(&Change::Reordered));
}

#[test]
fn package_files_cannot_be_created_copied_moved_or_deleted() {
    let mut p = book();
    for href in ["nav.xhtml", "toc.ncx", "content.opf"] {
        assert!(apply(&mut p, Request::Create(href.into(), String::new())).is_err(), "create {href}");
        assert!(apply(&mut p, Request::Copy(href.into(), "x/copy.xhtml".into())).is_err(), "copy {href}");
        assert!(apply(&mut p, Request::Move(href.into(), "x/moved.xhtml".into())).is_err(), "move {href}");
        assert!(apply(&mut p, Request::Delete(href.into())).is_err(), "delete {href}");
    }
    assert_eq!(href_list(&p), vec!["text/one.xhtml", "text/two.xhtml"]);
    assert_eq!(p.toc.len(), 1);
}

#[test]
fn base64_reads_and_writes_binary_assets() {
    let mut p = book();
    let (reply, _) = apply(&mut p, Request::ReadBase64("images/a.png".into())).unwrap();
    assert_eq!(reply, Reply::Text("AQID".into()));

    apply(&mut p, Request::WriteBase64("images/a.png".into(), "/9g=\n".into())).unwrap();
    assert_eq!(p.assets[0].bytes().unwrap(), vec![0xff, 0xd8], "line breaks are ignored");

    apply(&mut p, Request::WriteBase64("images/a.png".into(), "AQI".into())).unwrap();
    assert_eq!(p.assets[0].bytes().unwrap(), vec![1, 2], "padding is optional");

    assert!(apply(&mut p, Request::WriteBase64("images/a.png".into(), "!!!".into())).is_err());
    assert_eq!(p.assets[0].bytes().unwrap(), vec![1, 2], "bad data changes nothing");
}

#[test]
fn base64_on_chapters_and_package_files_uses_their_text() {
    use base64::Engine as _;
    let mut p = book();
    let nav = text_of(&mut p, "nav.xhtml");
    let (reply, _) = apply(&mut p, Request::ReadBase64("nav.xhtml".into())).unwrap();
    assert_eq!(reply, Reply::Text(base64::engine::general_purpose::STANDARD.encode(nav)));

    // Bytes that are not UTF-8 cannot become chapter or package text.
    assert!(apply(&mut p, Request::WriteBase64("text/one.xhtml".into(), "/w==".into())).is_err());
    assert!(apply(&mut p, Request::WriteBase64("nav.xhtml".into(), "/w==".into())).is_err());
}

#[test]
fn a_script_edits_the_nav_document() {
    let mut p = book();
    ok(
        &mut p,
        r#"
        let nav = read_text("nav.xhtml");
        nav.replace("One</a>", "Intro</a>");   // replace() changes the string in place
        write_text("nav.xhtml", nav);
        "#,
    );
    assert_eq!(p.toc[0].label, "Intro");
}

#[test]
fn a_section_survives_deleting_a_chapter_under_it() {
    let mut p = book();
    let nav = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><span>Part</span><ol>
<li><a href="text/one.xhtml">One</a></li><li><a href="text/two.xhtml">Two</a></li>
</ol></li></ol></nav></body></html>"#;
    apply(&mut p, Request::WriteText("nav.xhtml".into(), nav.into())).unwrap();
    ok(&mut p, r#"delete("text/one.xhtml");"#);
    assert_eq!(p.toc.len(), 1);
    assert_eq!(p.toc[0].label, "Part");
    assert_eq!(p.toc[0].href, "");
    assert_eq!(p.toc[0].children.len(), 1);
    assert_eq!(p.toc[0].children[0].href, "text/two.xhtml");
}

#[test]
fn a_script_copies_a_binary_asset_with_base64() {
    let mut p = book();
    ok(
        &mut p,
        r#"
        create("images/copy.png", "");
        write_base64("images/copy.png", read_base64("images/a.png"));
        "#,
    );
    assert_eq!(p.assets.iter().find(|a| a.href == "images/copy.png").unwrap().bytes().unwrap(), vec![1, 2, 3]);
}

#[test]
fn read_text_still_refuses_binary_assets() {
    let mut p = book();
    apply(&mut p, Request::WriteBase64("images/a.png".into(), "/w==".into())).unwrap();
    let err = apply(&mut p, Request::ReadText("images/a.png".into())).unwrap_err();
    assert!(err.contains("not a text file"));
    let (reply, _) = apply(&mut p, Request::ReadBase64("images/a.png".into())).unwrap();
    assert_eq!(reply, Reply::Text("/w==".into()), "the bytes are still there");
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

// -- imports and prompts -------------------------------------------------------

use crate::{spawn_in, Library};

fn library(files: &[(&str, &str)]) -> Library {
    Library { files: files.iter().map(|(id, text)| (id.to_string(), text.to_string())).collect() }
}

/// Runs `source` as script `id` with `files` importable, applying book calls. Returns
/// the result and what the script printed.
fn run_importing(id: &str, source: &str, files: &[(&str, &str)]) -> (Result<(), ScriptError>, Vec<String>) {
    let rx = spawn_in(source.to_string(), id.to_string(), library(files), Arc::new(AtomicBool::new(false)));
    let mut printed = Vec::new();
    loop {
        match rx.recv_blocking().expect("the script thread reports back") {
            Event::Call(Request::Print(text), reply) => {
                printed.push(text);
                let _ = reply.send_blocking(Ok(Reply::Unit));
            }
            Event::Call(_, reply) => {
                let _ = reply.send_blocking(Err("not used here".into()));
            }
            Event::Finished(result) => return (result, printed),
        }
    }
}

/// Runs `source`, answering each prompt from `answers` in order. Returns the result and
/// the prompts the script asked.
fn run_prompting(source: &str, mut answers: Vec<Result<Reply, String>>) -> (Result<(), ScriptError>, Vec<Request>, Vec<String>) {
    answers.reverse();
    let rx = spawn_in(source.to_string(), "main.rhai".into(), Library::default(), Arc::new(AtomicBool::new(false)));
    let mut asked = Vec::new();
    let mut printed = Vec::new();
    loop {
        match rx.recv_blocking().expect("the script thread reports back") {
            Event::Call(Request::Print(text), reply) => {
                printed.push(text);
                let _ = reply.send_blocking(Ok(Reply::Unit));
            }
            Event::Call(request, reply) => {
                let is_prompt = matches!(
                    request,
                    Request::Ask { .. } | Request::Confirm(_) | Request::Choose { .. } | Request::AskNumber { .. }
                );
                let answer = if is_prompt {
                    asked.push(request);
                    answers.pop().unwrap_or(Err("Stopped".into()))
                } else {
                    Err("not used here".into())
                };
                let _ = reply.send_blocking(answer);
            }
            Event::Finished(result) => return (result, asked, printed),
        }
    }
}

#[test]
fn a_package_is_imported_by_its_folder_name() {
    let (result, printed) = run_importing(
        "run.rhai",
        "import \"greet\" as g; print(g::hello());",
        &[("greet/main.rhai", "fn hello() { \"hello\" }")],
    );
    result.expect("the script runs");
    assert_eq!(printed, ["hello"]);
}

#[test]
fn a_single_script_is_imported_by_its_name_and_a_package_wins() {
    let files = [("util.rhai", "fn value() { 1 }"), ("pkg/main.rhai", "fn value() { 2 }")];
    let (result, printed) = run_importing("run.rhai", "import \"util\" as u; print(u::value());", &files);
    result.expect("the script runs");
    assert_eq!(printed, ["1"]);
    let files = [("util.rhai", "fn value() { 1 }"), ("util/main.rhai", "fn value() { 2 }")];
    let (result, printed) = run_importing("run.rhai", "import \"util\" as u; print(u::value());", &files);
    result.expect("the script runs");
    assert_eq!(printed, ["2"]);
}

#[test]
fn relative_imports_start_at_the_importing_folder() {
    let files = [("pkg/helper.rhai", "fn value() { 7 }")];
    let (result, printed) = run_importing("pkg/main.rhai", "import \"./helper\" as h; print(h::value());", &files);
    result.expect("the script runs");
    assert_eq!(printed, ["7"]);
}

#[test]
fn a_module_runs_once_and_knows_it_was_imported() {
    let files = [("m/main.rhai", "print(\"loaded\"); export let flag = IMPORTED;")];
    let (result, printed) = run_importing(
        "run.rhai",
        "import \"m\" as a; import \"m\" as b; print(a::flag);",
        &files,
    );
    result.expect("the script runs");
    assert_eq!(printed, ["loaded", "true"]);
}

#[test]
fn a_missing_module_names_what_it_looked_for() {
    let (result, _) = run_importing("run.rhai", "import \"nope\" as n;", &[]);
    let err = result.expect_err("the import fails");
    assert!(err.message.contains("not found"), "{err}");
    assert!(err.message.contains("nope/main.rhai, nope.rhai"), "{err}");
    assert_eq!(err.line, Some(1));
}

#[test]
fn imports_that_go_round_in_a_circle_are_reported() {
    let files = [("a.rhai", "import \"b\" as b;"), ("b.rhai", "import \"a\" as a;")];
    let (result, _) = run_importing("run.rhai", "import \"a\" as a;", &files);
    let err = result.expect_err("the cycle is an error");
    assert!(err.message.contains("circle"), "{err}");
    assert!(err.message.contains("a.rhai -> b.rhai -> a.rhai"), "{err}");
}

#[test]
fn imports_cannot_leave_the_library() {
    let (result, _) = run_importing("run.rhai", "import \"../../etc\" as e;", &[]);
    assert!(result.expect_err("refused").message.contains("above the scripts folder"));
}

#[test]
fn prompts_return_the_answers() {
    let source = r#"
        let name = ask("Name?", "Ann");
        print(name);
        print(confirm("Sure?"));
        print(choose("Pick", ["a", "b"]));
        print(ask_number("How many?", 3));
        print(ask_number("Ratio?"));
    "#;
    let answers = vec![
        Ok(Reply::Text("Bob".into())),
        Ok(Reply::Bool(true)),
        Ok(Reply::Text("b".into())),
        Ok(Reply::Int(4)),
        Ok(Reply::Float(2.5)),
    ];
    let (result, asked, printed) = run_prompting(source, answers);
    result.expect("the script runs");
    assert_eq!(printed, ["Bob", "true", "b", "4", "2.5"]);
    assert_eq!(
        asked[0],
        Request::Ask { question: "Name?".into(), default: Some("Ann".into()) }
    );
    assert_eq!(asked[3], Request::AskNumber { question: "How many?".into(), default: Some(3.0) });
}

#[test]
fn a_cancelled_prompt_stops_the_script() {
    let source = "let a = ask(\"first\"); print(\"after\");";
    let (result, _, printed) = run_prompting(source, vec![Err("Stopped".into())]);
    assert_eq!(result.expect_err("the script stops").message, "Stopped");
    assert!(printed.is_empty());
}

#[test]
fn bad_prompt_arguments_are_refused_before_asking() {
    let (result, asked, _) = run_prompting("choose(\"q\", [1, 2]);", vec![]);
    assert!(result.expect_err("refused").message.contains("must be text"));
    assert!(asked.is_empty());
    let (result, asked, _) = run_prompting("choose(\"q\", []);", vec![]);
    assert!(result.expect_err("refused").message.contains("from 1 to 200"));
    assert!(asked.is_empty());
    let long = "x".repeat(2001);
    let (result, asked, _) = run_prompting(&format!("ask(\"{long}\");"), vec![]);
    assert!(result.expect_err("refused").message.contains("at most 2000"));
    assert!(asked.is_empty());
}

#[test]
fn the_book_refuses_prompts_when_asked_directly() {
    let mut p = book();
    assert_eq!(apply(&mut p, Request::Confirm("ok?".into())).unwrap_err(), "prompts need the editor");
}


#[test]
fn metadata_links_follow_moved_and_deleted_files() {
    let mut p = book();
    p.metadata.other.push(spine_epub::MetaItem {
        name: "link".into(),
        attrs: vec![("rel".into(), "record".into()), ("href".into(), "text/one.xhtml".into())],
        ..Default::default()
    });
    apply(&mut p, Request::Move("text/one.xhtml".into(), "text/intro.xhtml".into())).unwrap();
    let link = p.metadata.other.iter().find(|i| i.name == "link").unwrap();
    assert!(link.attrs.iter().any(|(k, v)| k == "href" && v == "text/intro.xhtml"), "{:?}", link.attrs);
    apply(&mut p, Request::Delete("text/intro.xhtml".into())).unwrap();
    assert!(!p.metadata.other.iter().any(|i| i.name == "link"));
}

fn with_package_links(mut p: Project) -> Project {
    p.assets.push(Asset { media_type: Some("application/smil+xml".into()), ..Asset::new("media/one.smil", b"<smil/>".to_vec()) });
    p.metadata.package.links = vec![spine_epub::ItemLink {
        item: "text/one.xhtml".into(),
        attr: "media-overlay".into(),
        target: "media/one.smil".into(),
    }];
    p.metadata.package.spine_properties = vec![("text/two.xhtml".into(), "page-spread-right".into())];
    p
}

#[test]
fn moving_a_file_retargets_package_links_and_spine_properties() {
    let mut p = with_package_links(book());
    apply(&mut p, Request::Move("text/one.xhtml".into(), "text/intro.xhtml".into())).unwrap();
    apply(&mut p, Request::Move("media/one.smil".into(), "media/intro.smil".into())).unwrap();
    apply(&mut p, Request::Move("text/two.xhtml".into(), "text/end.xhtml".into())).unwrap();
    let links = &p.metadata.package.links;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].item, "text/intro.xhtml");
    assert_eq!(links[0].target, "media/intro.smil");
    assert_eq!(p.metadata.package.spine_properties, [("text/end.xhtml".to_string(), "page-spread-right".to_string())]);
}

#[test]
fn deleting_a_file_drops_its_package_links_and_spine_properties() {
    let mut p = with_package_links(book());
    apply(&mut p, Request::Delete("media/one.smil".into())).unwrap();
    assert!(p.metadata.package.links.is_empty());
    assert_eq!(p.metadata.package.spine_properties.len(), 1);
    apply(&mut p, Request::Delete("text/two.xhtml".into())).unwrap();
    assert!(p.metadata.package.spine_properties.is_empty());
}

#[test]
fn moving_and_deleting_update_bindings_and_collections() {
    let mut p = with_package_links(book());
    p.metadata.package.bindings = Some(r#"<bindings><mediaType media-type="x/y" handler="text/one.xhtml"/></bindings>"#.into());
    p.metadata.package.collections = vec![
        r#"<collection role="index"><link href="text/one.xhtml"/><link href="text/two.xhtml"/></collection>"#.into(),
    ];
    apply(&mut p, Request::Move("text/one.xhtml".into(), "text/intro.xhtml".into())).unwrap();
    let bindings = p.metadata.package.bindings.clone().unwrap();
    assert!(bindings.contains(r#"handler="text/intro.xhtml""#), "{bindings}");
    assert!(p.metadata.package.collections[0].contains(r#"<link href="text/intro.xhtml"/>"#));

    apply(&mut p, Request::Delete("text/intro.xhtml".into())).unwrap();
    let bindings = p.metadata.package.bindings.clone().unwrap();
    assert!(!bindings.contains("mediaType"), "{bindings}");
    assert!(!p.metadata.package.collections[0].contains("text/intro.xhtml"));
    assert!(p.metadata.package.collections[0].contains("text/two.xhtml"));
}

/// An encryption declaration naming the two fonts by their `OEBPS/` paths.
const DECLARATION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
<enc:EncryptedData><enc:EncryptionMethod Algorithm="http://ns.adobe.com/pdf/enc#RC"/><enc:CipherData><enc:CipherReference URI="OEBPS/fonts/a.ttf"/></enc:CipherData></enc:EncryptedData>
<enc:EncryptedData><enc:EncryptionMethod Algorithm="http://ns.adobe.com/pdf/enc#RC"/><enc:CipherData><enc:CipherReference URI="OEBPS/fonts/c.ttf"/></enc:CipherData></enc:EncryptedData>
</encryption>"#;

/// The book with two encrypted fonts and their declaration.
fn encrypted_book() -> Project {
    let mut p = book();
    p.assets.push(Asset::new("fonts/a.ttf", vec![9, 9, 9]));
    p.assets.push(Asset::new("fonts/c.ttf", vec![8, 8, 8]));
    p.metadata.package.files.push(spine_epub::ExtraFile {
        path: "META-INF/encryption.xml".into(),
        data: spine_epub::AssetData::Memory(DECLARATION.as_bytes().to_vec()),
    });
    p
}

fn declaration(p: &Project) -> String {
    let file = p.metadata.package.files.iter().find(|f| f.path == "META-INF/encryption.xml");
    String::from_utf8(file.expect("the declaration is kept").bytes().unwrap().into_owned()).unwrap()
}

#[test]
fn moving_a_font_updates_its_encryption_declaration() {
    let mut p = encrypted_book();
    apply(&mut p, Request::Move("fonts/a.ttf".into(), "fonts/b.ttf".into())).unwrap();
    let text = declaration(&p);
    assert!(text.contains("URI=\"OEBPS/fonts/b.ttf\""), "{text}");
    assert!(!text.contains("fonts/a.ttf"), "{text}");
    assert!(text.contains("URI=\"OEBPS/fonts/c.ttf\""), "the other font keeps its entry");
}

#[test]
fn deleting_a_font_removes_only_its_declaration() {
    let mut p = encrypted_book();
    apply(&mut p, Request::Delete("fonts/a.ttf".into())).unwrap();
    let text = declaration(&p);
    assert!(!text.contains("fonts/a.ttf"), "{text}");
    assert!(text.contains("URI=\"OEBPS/fonts/c.ttf\""), "{text}");
    assert_eq!(text.matches("<enc:EncryptedData>").count(), 1, "{text}");
    assert_eq!(text.matches("</enc:EncryptedData>").count(), 1, "{text}");
}

#[test]
fn the_declaration_goes_once_no_declared_font_is_left() {
    let mut p = encrypted_book();
    apply(&mut p, Request::Delete("fonts/a.ttf".into())).unwrap();
    apply(&mut p, Request::Delete("fonts/c.ttf".into())).unwrap();
    assert!(p.metadata.package.files.is_empty());
}

#[test]
fn moving_and_deleting_update_the_other_navigation_sections() {
    let mut p = book();
    p.metadata.package.nav_extra = vec![
        "<nav epub:type=\"lot\"><ol><li><a href=\"text/one.xhtml#t1\">Table</a></li></ol></nav>".into(),
        "<nav epub:type=\"index\"><ol><li><a href=\"text/two.xhtml\">Two</a></li></ol></nav>".into(),
    ];
    apply(&mut p, Request::Move("text/one.xhtml".into(), "text/intro.xhtml".into())).unwrap();
    assert!(p.metadata.package.nav_extra[0].contains("href=\"text/intro.xhtml#t1\""));
    apply(&mut p, Request::Delete("text/two.xhtml".into())).unwrap();
    assert_eq!(p.metadata.package.nav_extra.len(), 1, "the section that linked to the deleted file goes");
    assert!(p.metadata.package.nav_extra[0].contains("epub:type=\"lot\""));
}