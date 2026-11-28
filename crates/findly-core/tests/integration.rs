//! End-to-end tests: real files on disk → engine → search.

use findly_core::db::repo;
use findly_core::search::SearchOptions;
use findly_core::Engine;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

fn write(p: &Path, s: &str) {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(p, s).unwrap();
}

fn zip_file(p: &Path, entries: &[(&str, &str)]) {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).unwrap();
    }
    let f = std::fs::File::create(p).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let opts: zip::write::SimpleFileOptions = Default::default();
    for (name, body) in entries {
        z.start_file(*name, opts).unwrap();
        z.write_all(body.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

fn docx(p: &Path, paragraphs: &[&str]) {
    let body: String = paragraphs
        .iter()
        .map(|t| format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>"))
        .collect();
    zip_file(
        p,
        &[
            ("[Content_Types].xml", "<Types/>"),
            (
                "word/document.xml",
                &format!(
                    r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body>{body}</w:body></w:document>"#
                ),
            ),
        ],
    );
}

fn pptx(p: &Path, slides: &[(&str, &str)]) {
    let mut entries: Vec<(String, String)> =
        vec![("[Content_Types].xml".into(), "<Types/>".into())];
    for (i, (title, body)) in slides.iter().enumerate() {
        entries.push((
            format!("ppt/slides/slide{}.xml", i + 1),
            format!(r#"<p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree>
                <p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>{title}</a:t></a:r></a:p></p:txBody></p:sp>
                <p:sp><p:txBody><a:p><a:r><a:t>{body}</a:t></a:r></a:p></p:txBody></p:sp>
            </p:spTree></p:cSld></p:sld>"#),
        ));
    }
    let refs: Vec<(&str, &str)> = entries
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    zip_file(p, &refs);
}

struct Fixture {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    engine: Engine,
    _handle: findly_core::EngineHandle,
}

fn setup(build: impl FnOnce(&Path)) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("files");
    std::fs::create_dir_all(&root).unwrap();
    build(&root);
    let engine = Engine::open(&dir.path().join("data")).unwrap();
    let handle = engine.start().unwrap();
    engine.add_folder(&root.to_string_lossy()).unwrap();
    assert!(
        engine.wait_idle(Duration::from_secs(60)),
        "indexing did not finish"
    );
    Fixture {
        root: findly_core::paths::dunce_canonicalize(&root).unwrap(),
        _dir: dir,
        engine,
        _handle: handle,
    }
}

fn top(engine: &Engine, q: &str) -> Vec<String> {
    let r = engine
        .search(
            q,
            &SearchOptions {
                semantic: false,
                ..Default::default()
            },
            0,
        )
        .unwrap();
    r.results.into_iter().map(|r| r.file.filename).collect()
}

fn corpus(root: &Path) {
    docx(&root.join("Projects/AWS_Cloud_Architecture.docx"), &[
        "Reference architecture for the web platform.",
        "Static assets are served from Amazon S3 through CloudFront with origin access control.",
    ]);
    docx(
        &root.join("Security/crypto_comparison.docx"),
        &[
            "Symmetric vs asymmetric encryption.",
            "AES is fast and used for bulk data; RSA is used for key exchange and signatures.",
        ],
    );
    pptx(
        &root.join("Talks/intro.pptx"),
        &[
            ("Cloud Computing 101", "IaaS PaaS SaaS explained"),
            ("Elasticity", "Scale out on demand"),
        ],
    );
    write(
        &root.join("Finance/expenses_2026.csv"),
        "date,category,amount\n2026-01-03,groceries,54.20\n2026-01-05,rent,1200\n",
    );
    write(&root.join("notes/python_install.md"), "# Python installation problem\n\npip failed with SSL certificate verify failed on Windows.\n");
    write(
        &root.join("Downloads/meeting.txt"),
        "Agenda: quarterly revenue forecast and hiring plan.\n",
    );
    write(&root.join("page.html"), "<html><head><title>Kubernetes notes</title><script>var secret='do-not-index';</script></head><body><p>Pods and services</p></body></html>");
    write(
        &root.join("data.json"),
        r#"{"project": "neural network experiments", "layers": [64, 32]}"#,
    );
    write(&root.join("unknown.xyz"), "binary-ish");
}

#[test]
fn end_to_end_search() {
    let fx = setup(corpus);
    let e = &fx.engine;
    let stats = e.stats().unwrap();
    assert_eq!(stats.files, 9);
    assert_eq!(stats.failed, 0, "{:?}", e.errors(10).unwrap());

    // Content (words inside the file, not in the name)
    assert_eq!(top(e, "cloudfront s3")[0], "AWS_Cloud_Architecture.docx");
    // Filename
    assert_eq!(top(e, "aws architecture")[0], "AWS_Cloud_Architecture.docx");
    // Typo in filename and content
    assert_eq!(top(e, "architecure")[0], "AWS_Cloud_Architecture.docx");
    // Comparison doc by content
    assert_eq!(
        top(e, "document containing the comparison between AES and RSA")[0],
        "crypto_comparison.docx"
    );
    // Presentation type constraint + slide title
    let r = top(e, "presentation explaining cloud computing");
    assert_eq!(r, vec!["intro.pptx"]);
    // Spreadsheet type with no content terms → metadata query
    assert_eq!(top(e, "excel files"), vec!["expenses_2026.csv"]);
    assert!(top(e, "spreadsheet where I tracked my expenses")[0].starts_with("expenses"));
    // Location constraint
    assert_eq!(top(e, "revenue in downloads"), vec!["meeting.txt"]);
    // Phrase
    assert_eq!(top(e, "\"quarterly revenue forecast\"")[0], "meeting.txt");
    // Scripts are never indexed
    assert!(
        top(e, "secret do-not-index")
            .iter()
            .all(|f| f != "page.html")
            || top(e, "do-not-index").is_empty()
    );
    // Unsupported types still findable by name
    assert_eq!(top(e, "unknown")[0], "unknown.xyz");
    // JSON values
    assert_eq!(top(e, "neural network experiments")[0], "data.json");
}

#[test]
fn explanations_reflect_real_signals() {
    let fx = setup(corpus);
    let r = fx
        .engine
        .search(
            "aws cloudfront",
            &SearchOptions {
                semantic: false,
                ..Default::default()
            },
            0,
        )
        .unwrap();
    let best = &r.results[0];
    let kinds: Vec<String> = best
        .reasons
        .iter()
        .map(|x| format!("{:?}", x.kind))
        .collect();
    assert!(kinds.contains(&"Filename".to_string()), "{kinds:?}");
    assert!(kinds.contains(&"Content".to_string()), "{kinds:?}");
    assert!(
        !kinds.contains(&"Semantic".to_string()),
        "no model loaded, so no semantic reason"
    );
    assert!(!r.semantic_used);
    let snip = best.snippet.as_ref().unwrap();
    assert!(snip
        .parts
        .iter()
        .any(|p| p.highlight && p.text.eq_ignore_ascii_case("cloudfront")));
}

#[test]
fn incremental_modify_delete_and_unchanged() {
    let fx = setup(corpus);
    let e = &fx.engine;
    let target = fx.root.join("Downloads/meeting.txt");

    // Unchanged rescan queues nothing.
    let mut conn = findly_core::db::open(&e.data_dir().join("index.db")).unwrap();
    let cfg = e.config().indexer;
    let folder = e.list_folders().unwrap()[0].id;
    let s =
        findly_core::indexer::scan_folder(&mut conn, folder, &cfg, &Default::default(), &|_, _| {})
            .unwrap();
    assert_eq!(s.queued, 0);
    assert_eq!(s.removed, 0);

    // Modify (ensure mtime changes).
    std::thread::sleep(Duration::from_millis(1100));
    write(&target, "Agenda: offsite planning in Lisbon.");
    e.reindex_folder(folder, false).unwrap();
    assert!(e.wait_idle(Duration::from_secs(30)));
    assert_eq!(top(e, "lisbon"), vec!["meeting.txt"]);
    assert!(!top(e, "\"quarterly revenue forecast\"").contains(&"meeting.txt".to_string()));

    // Delete.
    std::fs::remove_file(&target).unwrap();
    e.reindex_folder(folder, false).unwrap();
    assert!(e.wait_idle(Duration::from_secs(30)));
    assert!(top(e, "lisbon").is_empty());
    assert_eq!(e.stats().unwrap().files, 8);
}

#[test]
fn duplicates_share_content() {
    let fx = setup(|root| {
        write(
            &root.join("a/report.txt"),
            "Kafka consumer lag dashboard runbook.",
        );
        write(
            &root.join("b/report-copy.txt"),
            "Kafka consumer lag dashboard runbook.",
        );
    });
    let e = &fx.engine;
    let files = top(e, "kafka runbook");
    assert_eq!(files.len(), 2);
    let all = e.list_files(&Default::default()).unwrap();
    let dups = e.duplicates(all[0].id).unwrap();
    assert_eq!(dups.len(), 1);
}

#[test]
fn corrupt_large_and_weird_files_do_not_break_indexing() {
    let fx = setup(|root| {
        write(&root.join("broken.docx"), "this is not a zip file");
        write(&root.join("broken.pdf"), "%PDF-1.7 garbage garbage");
        write(&root.join("broken.xlsx"), "nope");
        write(&root.join("fake.png"), "not an image");
        write(&root.join("~$lockfile.docx"), "office lock file");
        std::fs::write(root.join("big.txt"), vec![b'a'; 2 * 1024 * 1024]).unwrap();
        write(&root.join("good.txt"), "healthy file about zebras");
        write(&root.join(".hidden/secret.txt"), "hidden zebras");
        write(&root.join("node_modules/pkg/readme.txt"), "zebras in deps");
    });
    let e = &fx.engine;
    let mut cfg = e.config();
    cfg.indexer.max_file_size_mb = 1;
    e.set_config(cfg).unwrap();
    e.reindex_folder(e.list_folders().unwrap()[0].id, true)
        .unwrap();
    assert!(e.wait_idle(Duration::from_secs(30)));

    assert_eq!(
        top(e, "zebras"),
        vec!["good.txt"],
        "hidden dirs and node_modules are skipped"
    );
    // Corrupt files are still findable by name, with a recorded error.
    assert!(!top(e, "broken docx").is_empty());
    let errs = e.errors(50).unwrap();
    assert!(errs.iter().any(|x| x.path.ends_with("broken.docx")));
    let all = e
        .list_files(&repo::FileListQuery {
            limit: Some(100),
            ..Default::default()
        })
        .unwrap();
    assert!(all.iter().all(|f| f.filename != "~$lockfile.docx"));
    let big = all.iter().find(|f| f.filename == "big.txt").unwrap();
    assert_eq!(big.extraction_status, "metadata_only");
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_followed() {
    let outside = tempfile::tempdir().unwrap();
    write(
        &outside.path().join("private.txt"),
        "outside secret giraffe",
    );
    let op = outside.path().to_path_buf();
    let fx = setup(move |root| {
        write(&root.join("inside.txt"), "inside giraffe");
        std::os::unix::fs::symlink(&op, root.join("link_dir")).unwrap();
        std::os::unix::fs::symlink(op.join("private.txt"), root.join("link_file.txt")).unwrap();
    });
    assert_eq!(top(&fx.engine, "giraffe"), vec!["inside.txt"]);
}

#[test]
fn remove_folder_and_delete_index() {
    let fx = setup(corpus);
    let e = &fx.engine;
    let id = e.list_folders().unwrap()[0].id;
    let some_file = e.list_files(&Default::default()).unwrap()[0].id;
    assert!(e.authorized_path(some_file).is_ok());
    e.remove_folder(id).unwrap();
    assert_eq!(e.stats().unwrap().files, 0);
    assert!(e.authorized_path(some_file).is_err());
    assert!(
        fx.root.join("Downloads/meeting.txt").exists(),
        "original files untouched"
    );
    e.delete_index(true).unwrap();
    assert_eq!(e.stats().unwrap().folders, 0);
}

#[test]
fn rejects_bad_folders() {
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::open(&dir.path().join("data")).unwrap();
    assert!(e.add_folder("relative/path").is_err());
    assert!(e.add_folder("/definitely/not/here/xyz").is_err());
    #[cfg(unix)]
    assert!(e.add_folder("/").is_err());
    let sub = dir.path().join("x/y");
    std::fs::create_dir_all(&sub).unwrap();
    e.add_folder(&dir.path().join("x").to_string_lossy())
        .unwrap();
    assert!(
        e.add_folder(&sub.to_string_lossy()).is_err(),
        "nested folder rejected"
    );
    assert!(e.search(&"a".repeat(5000), &Default::default(), 0).is_err());
}

#[test]
fn work_queue_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("files");
    for i in 0..30 {
        write(
            &root.join(format!("note{i}.txt")),
            &format!("restart test document number {i} pelican"),
        );
    }
    let data = dir.path().join("data");
    {
        // Scan only (no workers): jobs persist in the database.
        let e = Engine::open(&data).unwrap();
        let f = e.add_folder(&root.to_string_lossy()).unwrap();
        let mut conn = findly_core::db::open(&data.join("index.db")).unwrap();
        findly_core::indexer::scan_folder(
            &mut conn,
            f.id,
            &e.config().indexer,
            &Default::default(),
            &|_, _| {},
        )
        .unwrap();
        // Simulate a crash mid-job.
        conn.execute(
            "UPDATE jobs SET status='running' WHERE id IN (SELECT id FROM jobs LIMIT 3)",
            [],
        )
        .unwrap();
        assert_eq!(repo::pending_job_count(&conn).unwrap(), 30);
    }
    let e = Engine::open(&data).unwrap();
    let _h = e.start().unwrap();
    assert!(e.wait_idle(Duration::from_secs(60)));
    assert_eq!(top(&e, "pelican").len(), 30);
}

#[test]
fn feedback_promotes_chosen_file() {
    let fx = setup(|root| {
        write(&root.join("alpha.txt"), "llama recipe soup");
        write(&root.join("beta.txt"), "llama recipe soup");
    });
    let e = &fx.engine;
    let before = top(e, "llama soup");
    let loser = before.last().unwrap().clone();
    let id = e
        .list_files(&Default::default())
        .unwrap()
        .into_iter()
        .find(|f| f.filename == loser)
        .unwrap()
        .id;
    e.feedback(id, None, "llama soup", 1).unwrap();
    assert_eq!(top(e, "llama soup")[0], loser);
}

#[test]
fn ocr_on_screenshot_if_tesseract_available() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../eval/corpus/Pictures/Screenshots/screenshot_python_error.png");
    if !fixture.exists() {
        eprintln!("skipping: run eval/generate_corpus.py first");
        return;
    }
    let fx = setup(|root| {
        std::fs::copy(&fixture, root.join("Screenshot 2026-11-20.png")).unwrap();
    });
    if !fx.engine.ocr_available() {
        eprintln!("skipping: tesseract not installed");
        return;
    }
    let r = fx
        .engine
        .search(
            "screenshot of the python error",
            &SearchOptions {
                semantic: false,
                ..Default::default()
            },
            0,
        )
        .unwrap();
    assert_eq!(r.results.len(), 1);
    assert!(r.results[0]
        .reasons
        .iter()
        .any(|x| format!("{:?}", x.kind) == "Ocr"));
}
