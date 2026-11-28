//! ONNX Runtime embedder (CPU by default). onnxruntime is loaded dynamically from
//! the app bundle (`onnxruntime.dll` / `libonnxruntime.so` / `.dylib`) or `ORT_DYLIB_PATH`.

use super::{l2_normalize, EmbedKind, Embedder, ModelSpec};
use crate::error::{FindlyError, Result};
use ndarray::Array2;
use ort::session::{builder::GraphOptimizationLevel, Session};
use ort::value::TensorRef;
use parking_lot::Mutex;
use std::path::Path;
use tokenizers::{PaddingParams, Tokenizer, TruncationParams};

pub struct OnnxEmbedder {
    spec: ModelSpec,
    session: Mutex<Session>,
    tokenizer: Tokenizer,
    needs_token_type_ids: bool,
}

fn merr<E: std::fmt::Display>(e: E) -> FindlyError {
    FindlyError::Model(e.to_string())
}

static INIT: std::sync::Once = std::sync::Once::new();

fn init_runtime() {
    INIT.call_once(|| {
        let lib = std::env::var("ORT_DYLIB_PATH").ok().or_else(|| {
            let name = if cfg!(windows) {
                "onnxruntime.dll"
            } else if cfg!(target_os = "macos") {
                "libonnxruntime.dylib"
            } else {
                "libonnxruntime.so"
            };
            std::env::current_exe()
                .ok()?
                .parent()
                .map(|d| d.join(name))
                .filter(|p| p.is_file())
                .map(|p| p.to_string_lossy().into_owned())
        });
        if let Some(lib) = lib {
            let _ = ort::init_from(lib).commit();
        }
    });
}

impl OnnxEmbedder {
    pub fn load(dir: &Path, spec: ModelSpec) -> Result<Self> {
        init_runtime();
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2)
            .clamp(1, 4);
        let session = Session::builder()
            .map_err(merr)?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(merr)?
            .with_intra_threads(threads)
            .map_err(merr)?
            .commit_from_file(dir.join("model.onnx"))
            .map_err(merr)?;
        let needs_token_type_ids = session.inputs.iter().any(|i| i.name == "token_type_ids");
        let mut tokenizer = Tokenizer::from_file(dir.join("tokenizer.json")).map_err(merr)?;
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: spec.max_tokens,
                ..Default::default()
            }))
            .map_err(merr)?;
        tokenizer.with_padding(Some(PaddingParams::default()));
        Ok(Self {
            spec,
            session: Mutex::new(session),
            tokenizer,
            needs_token_type_ids,
        })
    }
}

impl Embedder for OnnxEmbedder {
    fn model_id(&self) -> &str {
        &self.spec.id
    }
    fn dim(&self) -> usize {
        self.spec.dim
    }
    fn embed(&self, texts: &[&str], kind: EmbedKind) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(vec![]);
        }
        let prefix = match kind {
            EmbedKind::Query => &self.spec.query_prefix,
            EmbedKind::Passage => &self.spec.passage_prefix,
        };
        let inputs: Vec<String> = texts.iter().map(|t| format!("{prefix}{t}")).collect();
        let enc = self.tokenizer.encode_batch(inputs, true).map_err(merr)?;
        let b = enc.len();
        let l = enc.iter().map(|e| e.len()).max().unwrap_or(0);
        let mut ids = Array2::<i64>::zeros((b, l));
        let mut mask = Array2::<i64>::zeros((b, l));
        for (i, e) in enc.iter().enumerate() {
            for (j, (&id, &m)) in e.get_ids().iter().zip(e.get_attention_mask()).enumerate() {
                ids[[i, j]] = id as i64;
                mask[[i, j]] = m as i64;
            }
        }
        let types = Array2::<i64>::zeros((b, l));
        let mut session = self.session.lock();
        let outputs = if self.needs_token_type_ids {
            session.run(ort::inputs![
                "input_ids" => TensorRef::from_array_view(&ids).map_err(merr)?,
                "attention_mask" => TensorRef::from_array_view(&mask).map_err(merr)?,
                "token_type_ids" => TensorRef::from_array_view(&types).map_err(merr)?,
            ])
        } else {
            session.run(ort::inputs![
                "input_ids" => TensorRef::from_array_view(&ids).map_err(merr)?,
                "attention_mask" => TensorRef::from_array_view(&mask).map_err(merr)?,
            ])
        }
        .map_err(merr)?;
        let (shape, data) = outputs[0].try_extract_tensor::<f32>().map_err(merr)?;
        // last_hidden_state: [b, l, d] → masked mean pooling.
        let d = *shape.last().unwrap_or(&0) as usize;
        let mut out = Vec::with_capacity(b);
        for i in 0..b {
            let mut v = vec![0f32; d];
            let mut count = 0f32;
            for j in 0..l {
                if mask[[i, j]] == 0 {
                    continue;
                }
                count += 1.0;
                let base = (i * l + j) * d;
                for k in 0..d {
                    v[k] += data[base + k];
                }
            }
            if count > 0.0 {
                v.iter_mut().for_each(|x| *x /= count);
            }
            l2_normalize(&mut v);
            out.push(v);
        }
        Ok(out)
    }
}
