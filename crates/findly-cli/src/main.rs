//! `findly` — command-line interface to the FINDLY engine.
//!
//! ```text
//! findly index <folder>...          index folders and wait until done
//! findly search "<query>"           search the index
//! findly status                     index statistics
//! findly eval                       run the retrieval benchmark (eval/queries.json)
//! findly bench-scale --files 20000  synthetic throughput / latency benchmark
//! findly serve                      localhost JSON bridge for UI development in a browser
//! ```

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use findly_core::search::SearchOptions;
use findly_core::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(
    name = "findly",
    version,
    about = "FINDLY: find anything, remember nothing."
)]
struct Cli {
    /// Data directory (index database, models). Defaults to $FINDLY_DATA_DIR or ./.findly
    #[arg(long, global = true)]
    data: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Index {
        folders: Vec<String>,
    },
    Search {
        query: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        why: bool,
    },
    Status,
    Eval {
        #[arg(long, default_value = "eval/corpus")]
        corpus: PathBuf,
        #[arg(long, default_value = "eval/queries.json")]
        queries: PathBuf,
        #[arg(long)]
        report: Option<PathBuf>,
        /// Activate this embedding model (must be installed in --data) for semantic search.
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value_t = 5)]
        repeats: usize,
    },
    BenchScale {
        #[arg(long, default_value_t = 20000)]
        files: usize,
        #[arg(long, default_value_t = 100)]
        queries: usize,
        #[arg(long)]
        report: Option<PathBuf>,
    },
    Serve {
        #[arg(long, default_value_t = 7357)]
        port: u16,
    },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let data = cli
        .data
        .clone()
        .unwrap_or_else(|| findly_core::paths::data_dir(None));
    match cli.cmd {
        Cmd::Index { folders } => {
            let e = Engine::open(&data)?;
            let _h = e.start()?;
            for f in &folders {
                let abs = std::fs::canonicalize(f).with_context(|| format!("folder {f}"))?;
                e.add_folder(&abs.to_string_lossy())?;
            }
            let t = Instant::now();
            e.wait_idle(Duration::from_secs(24 * 3600));
            let s = e.stats()?;
            println!(
                "indexed {} files ({} failed, {} chunks) in {:.1}s",
                s.indexed,
                s.failed,
                s.chunks,
                t.elapsed().as_secs_f32()
            );
        }
        Cmd::Search {
            query,
            limit,
            json: as_json,
            why,
        } => {
            let e = Engine::open(&data)?;
            let r = e.search(
                &query,
                &SearchOptions {
                    limit,
                    ..Default::default()
                },
                local_offset_minutes(),
            )?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&r)?);
                return Ok(());
            }
            for c in &r.corrections {
                println!("(also searched “{}” for “{}”)", c.to, c.from);
            }
            if let Some(n) = &r.relaxed_notice {
                println!("{n}");
            }
            for (i, res) in r.results.iter().enumerate() {
                println!(
                    "{:>2}. {}  [{} {:.2}]\n    {}",
                    i + 1,
                    res.file.filename,
                    res.confidence_label,
                    res.confidence,
                    res.file.path
                );
                if let Some(s) = &res.snippet {
                    let t: String = s
                        .parts
                        .iter()
                        .map(|p| {
                            if p.highlight {
                                format!("[{}]", p.text)
                            } else {
                                p.text.clone()
                            }
                        })
                        .collect();
                    println!("    “{}”", t.trim());
                }
                if why {
                    for reason in &res.reasons {
                        println!("    · {}", reason.text);
                    }
                }
            }
            println!(
                "{} results in {} ms (semantic: {})",
                r.results.len(),
                r.took_ms,
                r.semantic_used
            );
        }
        Cmd::Status => {
            let e = Engine::open(&data)?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &json!({ "stats": e.stats()?, "folders": e.list_folders()?, "storage": e.storage()?, "ocr": e.ocr_available(), "semantic": e.semantic_ready() })
                )?
            );
        }
        Cmd::Eval {
            corpus,
            queries,
            report,
            model,
            repeats,
        } => eval(
            &data,
            cli.data.is_some(),
            &corpus,
            &queries,
            report.as_deref(),
            model,
            repeats,
        )?,
        Cmd::BenchScale {
            files,
            queries,
            report,
        } => bench_scale(files, queries, report.as_deref())?,
        Cmd::Serve { port } => serve(&data, port)?,
    }
    Ok(())
}

fn local_offset_minutes() -> i32 {
    // The CLI has no reliable cross-platform local-tz source without extra deps; honour TZ_OFFSET_MINUTES.
    std::env::var("TZ_OFFSET_MINUTES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

// ------------------------------------------------------------------ evaluation

#[derive(Deserialize)]
struct QueryFile {
    queries: Vec<EvalQuery>,
    #[serde(default)]
    negative: Vec<NegQuery>,
}
#[derive(Deserialize)]
struct EvalQuery {
    id: String,
    kind: String,
    query: String,
    relevant: Vec<String>,
    #[serde(default)]
    needs_semantic: bool,
}
#[derive(Deserialize)]
struct NegQuery {
    id: String,
    query: String,
}

#[derive(Default, Clone, serde::Serialize)]
struct Metrics {
    n: usize,
    p_at_5: f64,
    r_at_10: f64,
    mrr: f64,
    hit_at_1: f64,
    hit_at_5: f64,
}

impl Metrics {
    fn add(&mut self, ranked: &[String], relevant: &[String]) {
        let rel: std::collections::HashSet<&String> = relevant.iter().collect();
        let top5 = ranked.iter().take(5).filter(|r| rel.contains(r)).count();
        let top10 = ranked.iter().take(10).filter(|r| rel.contains(r)).count();
        let first = ranked.iter().position(|r| rel.contains(r));
        self.n += 1;
        self.p_at_5 += top5 as f64 / 5.0;
        self.r_at_10 += top10 as f64 / relevant.len().max(1) as f64;
        self.mrr += first.map(|p| 1.0 / (p as f64 + 1.0)).unwrap_or(0.0);
        self.hit_at_1 += (first == Some(0)) as i32 as f64;
        self.hit_at_5 += first.is_some_and(|p| p < 5) as i32 as f64;
    }
    fn finish(mut self) -> Self {
        let n = self.n.max(1) as f64;
        self.p_at_5 /= n;
        self.r_at_10 /= n;
        self.mrr /= n;
        self.hit_at_1 /= n;
        self.hit_at_5 /= n;
        self
    }
}

fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let idx = ((v.len() as f64 - 1.0) * p).round() as usize;
    v[idx]
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            std::fs::create_dir_all(&to)?;
            copy_dir(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

fn eval(
    data: &Path,
    data_given: bool,
    corpus: &Path,
    queries: &Path,
    report: Option<&Path>,
    model: Option<String>,
    repeats: usize,
) -> Result<()> {
    let qf: QueryFile =
        serde_json::from_str(&std::fs::read_to_string(queries).context("queries file")?)?;
    let manifest: BTreeMap<String, i64> = serde_json::from_str(
        &std::fs::read_to_string(corpus.join("manifest.json"))
            .context("corpus manifest (run eval/generate_corpus.py)")?,
    )?;

    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("corpus");
    std::fs::create_dir_all(&root)?;
    copy_dir(corpus, &root)?;
    std::fs::remove_file(root.join("manifest.json"))?;
    let now = std::time::SystemTime::now();
    for (rel, days) in &manifest {
        let t = now - Duration::from_secs((*days as u64) * 86400 + 3600);
        filetime::set_file_mtime(root.join(rel), filetime::FileTime::from_system_time(t))?;
    }
    // Fresh index unless the caller supplied --data (e.g. to reuse installed models).
    let data_dir = if data_given {
        data.join("eval-index")
    } else {
        tmp.path().join("data")
    };
    if data_dir.exists() {
        std::fs::remove_dir_all(&data_dir)?;
    }
    if let Some(m) = &model {
        // Models live in the parent data dir; link the models folder in.
        let src = data.join("models");
        std::fs::create_dir_all(&data_dir)?;
        copy_dir(&src, &{
            let d = data_dir.join("models");
            std::fs::create_dir_all(&d)?;
            d
        })?;
        let _ = m;
    }
    let engine = Engine::open(&data_dir)?;
    if let Some(m) = &model {
        engine.activate_model(Some(m))?;
        if !engine.semantic_ready() {
            bail!(
                "model {m} could not be loaded (build with --features onnx and install the model)"
            );
        }
    }
    let _h = engine.start()?;
    let t0 = Instant::now();
    engine.add_folder(&root.to_string_lossy())?;
    engine.wait_idle(Duration::from_secs(3600));
    let index_secs = t0.elapsed().as_secs_f64();
    let stats = engine.stats()?;
    let canon_root = findly_core::paths::dunce_canonicalize(&root)?;

    let mut overall = Metrics::default();
    let mut by_kind: BTreeMap<String, Metrics> = BTreeMap::new();
    let mut lexical_only = Metrics::default();
    let mut latencies: Vec<f64> = vec![];
    let mut rows = vec![];
    for q in &qf.queries {
        let opts = SearchOptions {
            limit: 10,
            bypass_cache: true,
            ..Default::default()
        };
        let mut times = vec![];
        let mut resp = None;
        for _ in 0..repeats.max(1) {
            let t = Instant::now();
            let r = engine.search(&q.query, &opts, 0)?;
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            resp = Some(r);
        }
        let resp = resp.unwrap();
        let med = percentile(&mut times.clone(), 0.5);
        latencies.push(med);
        let ranked: Vec<String> = resp
            .results
            .iter()
            .map(|r| {
                Path::new(&r.file.path)
                    .strip_prefix(&canon_root)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default()
            })
            .collect();
        overall.add(&ranked, &q.relevant);
        by_kind
            .entry(q.kind.clone())
            .or_default()
            .add(&ranked, &q.relevant);
        if !q.needs_semantic {
            lexical_only.add(&ranked, &q.relevant);
        }
        let first = ranked
            .iter()
            .position(|r| q.relevant.contains(r))
            .map(|p| p + 1);
        rows.push(json!({ "id": q.id, "kind": q.kind, "query": q.query, "first_relevant_rank": first, "top3": ranked.iter().take(3).collect::<Vec<_>>(), "latency_ms": med, "needs_semantic": q.needs_semantic }));
    }
    let mut neg_rows = vec![];
    for n in &qf.negative {
        let r = engine.search(
            &n.query,
            &SearchOptions {
                bypass_cache: true,
                ..Default::default()
            },
            0,
        )?;
        neg_rows.push(json!({ "id": n.id, "query": n.query, "results": r.results.len() }));
    }
    let overall = overall.finish();
    let lexical_only = lexical_only.finish();
    let p50 = percentile(&mut latencies.clone(), 0.5);
    let p95 = percentile(&mut latencies.clone(), 0.95);
    let out = json!({
        "corpus_files": stats.files,
        "chunks": stats.chunks,
        "failed": stats.failed,
        "semantic": engine.semantic_ready(),
        "ocr": engine.ocr_available(),
        "indexing_seconds": index_secs,
        "files_per_second": stats.files as f64 / index_secs.max(1e-6),
        "latency_ms_p50": p50,
        "latency_ms_p95": p95,
        "overall": overall,
        "excluding_needs_semantic": lexical_only,
        "by_kind": by_kind.into_iter().map(|(k, m)| (k, m.finish())).collect::<BTreeMap<_, _>>(),
        "queries": rows,
        "negative": neg_rows,
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    if let Some(p) = report {
        std::fs::write(p, serde_json::to_string_pretty(&out)?)?;
        eprintln!("report written to {}", p.display());
    }
    Ok(())
}

// ------------------------------------------------------------------ synthetic scale benchmark

fn bench_scale(files: usize, nq: usize, report: Option<&Path>) -> Result<()> {
    use rand::prelude::*;
    let mut rng = StdRng::seed_from_u64(42);
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("corpus");
    // Zipf-ish vocabulary of synthetic words plus some real ones.
    let real = [
        "invoice",
        "budget",
        "architecture",
        "kubernetes",
        "python",
        "error",
        "meeting",
        "contract",
        "design",
        "security",
        "travel",
        "report",
        "lecture",
        "neural",
        "network",
        "database",
        "migration",
        "customer",
        "pricing",
        "roadmap",
    ];
    let vocab: Vec<String> = (0..8000)
        .map(|i| {
            if i < real.len() {
                real[i].to_string()
            } else {
                let len = rng.random_range(4..10);
                (0..len)
                    .map(|_| (b'a' + rng.random_range(0..26)) as char)
                    .collect()
            }
        })
        .collect();
    let pick = |rng: &mut StdRng| -> &str {
        let r: f64 = rng.random();
        &vocab[((r * r * r) * vocab.len() as f64) as usize]
    };
    let t = Instant::now();
    for i in 0..files {
        let dir = root.join(format!("d{:02}/s{:03}", i % 37, i % 211));
        std::fs::create_dir_all(&dir)?;
        let words: usize = rng.random_range(80..900);
        let body: Vec<&str> = (0..words).map(|_| pick(&mut rng)).collect();
        let ext = ["txt", "md", "csv", "json"][i % 4];
        let content = match ext {
            "json" => serde_json::to_string(
                &json!({ "title": body[..5].join(" "), "body": body.join(" ") }),
            )?,
            "csv" => format!(
                "col_a,col_b\n{}",
                body.chunks(2)
                    .map(|c| c.join(","))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            _ => body.join(" "),
        };
        std::fs::write(
            dir.join(format!("{}_{}_{i}.{ext}", pick(&mut rng), pick(&mut rng))),
            content,
        )?;
    }
    eprintln!(
        "generated {files} files in {:.1}s",
        t.elapsed().as_secs_f32()
    );

    let data = tmp.path().join("data");
    let engine = Engine::open(&data)?;
    let _h = engine.start()?;
    let t0 = Instant::now();
    engine.add_folder(&root.to_string_lossy())?;
    engine.wait_idle(Duration::from_secs(7200));
    let idx_s = t0.elapsed().as_secs_f64();
    let stats = engine.stats()?;

    // Re-scan with nothing changed (incremental path).
    let t1 = Instant::now();
    engine.rescan_all()?;
    engine.wait_idle(Duration::from_secs(3600));
    let rescan_s = t1.elapsed().as_secs_f64();

    // Two query distributions: words drawn uniformly from the vocabulary (distinctive words a
    // person remembers) and words drawn from the same skewed distribution as the documents
    // (worst case: query terms appear in nearly every file).
    let mut lat = vec![];
    let mut lat_head = vec![];
    let mut lat_meta = vec![];
    for i in 0..nq {
        let a = &vocab[rng.random_range(0..vocab.len())];
        let b = &vocab[rng.random_range(0..vocab.len())];
        let q = if i % 2 == 0 {
            format!("{a} {b}")
        } else {
            a.clone()
        };
        let t = Instant::now();
        engine.search(
            &q,
            &SearchOptions {
                limit: 20,
                bypass_cache: true,
                ..Default::default()
            },
            0,
        )?;
        lat.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    for i in 0..nq {
        let q = format!(
            "{} {}",
            pick(&mut rng),
            if i % 2 == 0 { pick(&mut rng) } else { "" }
        );
        let t = Instant::now();
        engine.search(
            &q,
            &SearchOptions {
                limit: 20,
                bypass_cache: true,
                ..Default::default()
            },
            0,
        )?;
        lat_head.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    for q in ["json files", "csv files from the past month", "markdown"] {
        let t = Instant::now();
        engine.search(
            q,
            &SearchOptions {
                limit: 50,
                bypass_cache: true,
                ..Default::default()
            },
            0,
        )?;
        lat_meta.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let storage = engine.storage()?;
    let out = json!({
        "files": stats.files,
        "chunks": stats.chunks,
        "workers": engine.progress().workers,
        "cpu_threads": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
        "initial_index_seconds": idx_s,
        "files_per_second": stats.files as f64 / idx_s,
        "unchanged_rescan_seconds": rescan_s,
        "query_ms_p50_distinctive_terms": percentile(&mut lat.clone(), 0.5),
        "query_ms_p95_distinctive_terms": percentile(&mut lat.clone(), 0.95),
        "query_ms_p50_worst_case_common_terms": percentile(&mut lat_head.clone(), 0.5),
        "query_ms_p95_worst_case_common_terms": percentile(&mut lat_head.clone(), 0.95),
        "metadata_query_ms_max": lat_meta.iter().cloned().fold(0.0, f64::max),
        "database_mb": storage.database_bytes as f64 / 1e6,
        "semantic": false,
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    if let Some(p) = report {
        std::fs::write(p, serde_json::to_string_pretty(&out)?)?;
    }
    Ok(())
}

// ------------------------------------------------------------------ dev bridge

/// A localhost-only JSON bridge so the React UI can run in a normal browser against the real
/// engine during development. Requires a per-run token; binds to 127.0.0.1 only.
fn serve(data: &Path, port: u16) -> Result<()> {
    let engine = Engine::open(data)?;
    let _h = engine.start()?;
    let token = std::env::var("FINDLY_DEV_TOKEN").unwrap_or_else(|_| {
        use rand::Rng;
        let mut r = rand::rng();
        (0..32)
            .map(|_| format!("{:x}", r.random_range(0..16)))
            .collect()
    });
    let server =
        tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| anyhow::anyhow!("{e}"))?;
    eprintln!(
        "FINDLY dev bridge on http://127.0.0.1:{port}  (data: {})",
        data.display()
    );
    eprintln!("token: {token}");
    for mut req in server.incoming_requests() {
        let url = req.url().to_string();
        let origin_ok = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("Origin"))
            .is_none_or(|h| {
                let o = h.value.as_str();
                o.starts_with("http://localhost:") || o.starts_with("http://127.0.0.1:")
            });
        let token_ok = req
            .headers()
            .iter()
            .any(|h| h.field.equiv("X-Findly-Token") && h.value.as_str() == token);
        let respond = |req: tiny_http::Request, code: u16, body: Value| {
            let resp = tiny_http::Response::from_string(body.to_string())
                .with_status_code(code)
                .with_header(
                    "Content-Type: application/json"
                        .parse::<tiny_http::Header>()
                        .unwrap(),
                );
            let _ = req.respond(resp);
        };
        if req.method() != &tiny_http::Method::Post || !url.starts_with("/api/") {
            respond(req, 404, json!({ "error": "not found" }));
            continue;
        }
        if !origin_ok || !token_ok {
            respond(req, 403, json!({ "error": "forbidden" }));
            continue;
        }
        let cmd = url.trim_start_matches("/api/").to_string();
        let mut body = String::new();
        use std::io::Read;
        if req
            .as_reader()
            .take(1 << 20)
            .read_to_string(&mut body)
            .is_err()
        {
            respond(req, 400, json!({ "error": "bad body" }));
            continue;
        }
        let args: Value = if body.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&body).unwrap_or(Value::Null)
        };
        match findly_core::api::dispatch(&engine, &cmd, args) {
            Ok(v) => respond(req, 200, json!({ "ok": v })),
            Err(e) => respond(req, 200, json!({ "error": e.user_message() })),
        }
    }
    Ok(())
}
