//! In-memory vector index over stored embeddings.
//!
//! Vectors are stored as f32 in SQLite and held in memory as int8 with a per-vector scale
//! (4× smaller: 100k chunks × 384 dims ≈ 38 MB). Search is an exact brute-force scan,
//! which is fast enough for the target corpus size (tens of thousands of files) and has
//! no recall loss. The `VectorIndex` interface allows swapping in sqlite-vec or an ANN
//! index later without touching the ranking code.

use crate::db::repo::blob_to_vector;
use crate::error::Result;
use rusqlite::Connection;
use std::collections::BinaryHeap;

pub struct VectorIndex {
    pub model_id: String,
    pub dim: usize,
    hashes: Vec<String>,
    data: Vec<i8>,
    scales: Vec<f32>,
    /// `embeddings` row count when loaded; used to detect staleness.
    pub loaded_count: i64,
}

#[derive(Debug, Clone)]
pub struct VectorHit {
    pub content_hash: String,
    pub score: f32,
}

impl VectorIndex {
    pub fn load(conn: &Connection, model_id: &str) -> Result<Self> {
        let mut st =
            conn.prepare("SELECT content_hash, dim, vector FROM embeddings WHERE model_id = ?1")?;
        let mut rows = st.query([model_id])?;
        let mut idx = VectorIndex {
            model_id: model_id.into(),
            dim: 0,
            hashes: vec![],
            data: vec![],
            scales: vec![],
            loaded_count: 0,
        };
        while let Some(r) = rows.next()? {
            let h: String = r.get(0)?;
            let dim: i64 = r.get(1)?;
            let blob: Vec<u8> = r.get(2)?;
            let v = blob_to_vector(&blob);
            if idx.dim == 0 {
                idx.dim = dim as usize;
            }
            if v.len() != idx.dim {
                continue;
            }
            idx.push(h, &v);
        }
        idx.loaded_count = count(conn, model_id)?;
        Ok(idx)
    }

    fn push(&mut self, hash: String, v: &[f32]) {
        let max = v.iter().fold(0f32, |m, x| m.max(x.abs())).max(1e-12);
        let scale = max / 127.0;
        self.data.extend(
            v.iter()
                .map(|x| (x / scale).round().clamp(-127.0, 127.0) as i8),
        );
        self.scales.push(scale);
        self.hashes.push(hash);
    }

    pub fn len(&self) -> usize {
        self.hashes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.hashes.is_empty()
    }

    pub fn is_stale(&self, conn: &Connection) -> Result<bool> {
        Ok(count(conn, &self.model_id)? != self.loaded_count)
    }

    /// Top-k by cosine similarity (vectors are L2-normalised so dot product == cosine).
    pub fn search(&self, query: &[f32], k: usize) -> Vec<VectorHit> {
        if self.dim == 0 || query.len() != self.dim || k == 0 {
            return vec![];
        }
        #[derive(PartialEq)]
        struct E(f32, usize);
        impl Eq for E {}
        impl PartialOrd for E {
            fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(o))
            }
        }
        impl Ord for E {
            // Reverse: min-heap on score.
            fn cmp(&self, o: &Self) -> std::cmp::Ordering {
                o.0.partial_cmp(&self.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }
        }
        let mut heap: BinaryHeap<E> = BinaryHeap::with_capacity(k + 1);
        for (i, row) in self.data.chunks_exact(self.dim).enumerate() {
            let mut dot = 0f32;
            for (a, b) in row.iter().zip(query) {
                dot += *a as f32 * b;
            }
            let s = dot * self.scales[i];
            if heap.len() < k {
                heap.push(E(s, i));
            } else if let Some(top) = heap.peek() {
                if s > top.0 {
                    heap.pop();
                    heap.push(E(s, i));
                }
            }
        }
        let mut v: Vec<VectorHit> = heap
            .into_iter()
            .map(|E(s, i)| VectorHit {
                content_hash: self.hashes[i].clone(),
                score: s,
            })
            .collect();
        v.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        v
    }
}

fn count(conn: &Connection, model_id: &str) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM embeddings WHERE model_id = ?1",
        [model_id],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embed::l2_normalize;

    #[test]
    fn quantized_search_ranks_correctly() {
        let mut idx = VectorIndex {
            model_id: "t".into(),
            dim: 4,
            hashes: vec![],
            data: vec![],
            scales: vec![],
            loaded_count: 0,
        };
        for (h, mut v) in [
            ("a", vec![1.0, 0.0, 0.0, 0.0]),
            ("b", vec![0.7, 0.7, 0.0, 0.0]),
            ("c", vec![0.0, 0.0, 1.0, 0.0]),
        ] {
            l2_normalize(&mut v);
            idx.push(h.into(), &v);
        }
        let hits = idx.search(&[1.0, 0.0, 0.0, 0.0], 2);
        assert_eq!(hits[0].content_hash, "a");
        assert_eq!(hits[1].content_hash, "b");
        assert!((hits[0].score - 1.0).abs() < 0.02);
    }
}
