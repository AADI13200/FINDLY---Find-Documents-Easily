//! FINDLY core: local indexing and hybrid retrieval engine.
//!
//! Everything here runs on the user's machine. No module in this crate performs network
//! I/O except `embed::download`, which only runs when the user explicitly installs a model
//! (and is compiled only with the `download` feature).

pub mod api;
pub mod chunk;
pub mod classify;
pub mod config;
pub mod db;
pub mod embed;
pub mod engine;
pub mod error;
pub mod extract;
pub mod indexer;
pub mod paths;
pub mod query;
pub mod rank;
pub mod search;

pub use engine::{Engine, EngineEvent, EngineHandle, Progress};
pub use error::{FindlyError, Result};
