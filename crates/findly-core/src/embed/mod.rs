//! Text embeddings: model catalogue, the [`Embedder`] trait and the in-memory vector index.
//!
//! The default build has no embedder compiled in; semantic search switches on when the
//! `onnx` feature is enabled *and* a model is installed. Every other retrieval signal works
//! without it, and results never claim semantic similarity unless a real model produced it.

use crate::error::{FindlyError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[cfg(feature = "onnx")]
pub mod onnx;
pub mod vector;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedKind {
    Query,
    Passage,
}

pub trait Embedder: Send + Sync {
    fn model_id(&self) -> &str;
    fn dim(&self) -> usize;
    /// Returns one L2-normalised vector per input.
    fn embed(&self, texts: &[&str], kind: EmbedKind) -> Result<Vec<Vec<f32>>>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelFile {
    /// Local file name inside the model directory.
    pub name: String,
    pub url: String,
    /// Pinned SHA-256. Release builds must set this; downloads are rejected on mismatch.
    pub sha256: Option<String>,
    pub approx_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelSpec {
    /// Stable id including version, stored alongside every vector: "multilingual-e5-small@1".
    pub id: String,
    pub name: String,
    pub version: String,
    pub dim: usize,
    pub max_tokens: usize,
    pub query_prefix: String,
    pub passage_prefix: String,
    pub multilingual: bool,
    pub license: String,
    pub files: Vec<ModelFile>,
}

/// Built-in catalogue. Users may also drop a custom spec JSON in `<data>/models/<id>/spec.json`.
pub fn catalog() -> Vec<ModelSpec> {
    let base = "https://huggingface.co/Xenova/multilingual-e5-small/resolve/main";
    vec![ModelSpec {
        id: "multilingual-e5-small@1".into(),
        name: "Multilingual E5 Small (int8)".into(),
        version: "1".into(),
        dim: 384,
        max_tokens: 512,
        query_prefix: "query: ".into(),
        passage_prefix: "passage: ".into(),
        multilingual: true,
        license: "MIT".into(),
        files: vec![
            ModelFile {
                name: "model.onnx".into(),
                url: format!("{base}/onnx/model_quantized.onnx"),
                sha256: None,
                approx_bytes: 118_000_000,
            },
            ModelFile {
                name: "tokenizer.json".into(),
                url: format!("{base}/tokenizer.json"),
                sha256: None,
                approx_bytes: 17_000_000,
            },
        ],
    }]
}

pub fn model_dir(data_dir: &Path, model_id: &str) -> PathBuf {
    let safe: String = model_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    data_dir.join("models").join(safe)
}

pub fn is_installed(data_dir: &Path, spec: &ModelSpec) -> bool {
    let dir = model_dir(data_dir, &spec.id);
    spec.files.iter().all(|f| dir.join(&f.name).is_file())
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelStatus {
    pub spec: ModelSpec,
    pub installed: bool,
    pub active: bool,
    pub runtime_available: bool,
    pub path: String,
}

pub fn runtime_compiled() -> bool {
    cfg!(feature = "onnx")
}

/// Try to construct the embedder for `spec` if the runtime is compiled in and files exist.
pub fn load(data_dir: &Path, spec: &ModelSpec) -> Result<Option<Box<dyn Embedder>>> {
    if !is_installed(data_dir, spec) {
        return Ok(None);
    }
    #[cfg(feature = "onnx")]
    {
        let e = onnx::OnnxEmbedder::load(&model_dir(data_dir, &spec.id), spec.clone())?;
        return Ok(Some(Box::new(e)));
    }
    #[allow(unreachable_code)]
    Ok(None)
}

/// Download model files with checksum verification. Called only on explicit user action.
#[cfg(feature = "download")]
pub fn download(data_dir: &Path, spec: &ModelSpec, progress: &dyn Fn(u64, u64)) -> Result<()> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let dir = model_dir(data_dir, &spec.id);
    std::fs::create_dir_all(&dir)?;
    let total: u64 = spec.files.iter().map(|f| f.approx_bytes).sum();
    let mut done = 0u64;
    for f in &spec.files {
        let dest = dir.join(&f.name);
        let tmp = dir.join(format!("{}.part", f.name));
        let resp = ureq::get(&f.url)
            .call()
            .map_err(|e| FindlyError::Model(format!("download failed: {e}")))?;
        let mut reader = resp.into_body().into_reader();
        let mut out = std::fs::File::create(&tmp)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            done += n as u64;
            progress(done, total);
        }
        out.sync_all()?;
        let got = hex::encode(hasher.finalize());
        if let Some(want) = &f.sha256 {
            if !want.eq_ignore_ascii_case(&got) {
                let _ = std::fs::remove_file(&tmp);
                return Err(FindlyError::Model(format!(
                    "checksum mismatch for {}",
                    f.name
                )));
            }
        }
        std::fs::write(dir.join(format!("{}.sha256", f.name)), &got)?;
        std::fs::rename(&tmp, &dest)?;
    }
    Ok(())
}

pub fn remove(data_dir: &Path, model_id: &str) -> Result<()> {
    let dir = model_dir(data_dir, model_id);
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

pub fn find_spec(id: &str) -> Result<ModelSpec> {
    catalog()
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| FindlyError::NotFound(format!("model {id}")))
}

pub fn l2_normalize(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
}
