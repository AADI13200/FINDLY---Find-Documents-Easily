// Mirrors of the Rust types serialised by findly-core. Keep in sync with crates/findly-core.

export type Category =
  | "document" | "spreadsheet" | "presentation" | "image" | "code" | "data" | "archive" | "audio" | "video" | "other";

export interface FileRecord {
  id: number;
  folder_id: number;
  path: string;
  rel_path: string;
  filename: string;
  extension: string;
  category: Category;
  mime_type: string | null;
  size: number;
  modified_time: number | null;
  created_time: number | null;
  file_hash: string | null;
  indexing_status: "queued" | "processing" | "indexed" | "failed" | "skipped";
  extraction_status: "none" | "ok" | "partial" | "metadata_only" | "failed" | "unsupported";
  extractor_version: number;
  last_indexed_at: number | null;
  error_message: string | null;
  metadata: Record<string, unknown> | null;
  starred: boolean;
}

export interface SnippetPart { text: string; highlight: boolean }
export interface Snippet { parts: SnippetPart[]; locator: string | null; source: "content" | "ocr" | "structure" | string }

export type ReasonKind =
  | "semantic" | "content" | "ocr" | "phrase" | "filename" | "location" | "file_type" | "date" | "feedback" | "recency";
export interface Reason { kind: ReasonKind; text: string; contribution: number }

export interface Signals {
  semantic: number | null; semantic_raw: number | null; bm25: number; coverage: number; phrase: number;
  filename: number; location: number; type_match: number; date_match: number; recency: number; feedback: number;
}

export interface SearchResult {
  file: FileRecord;
  score: number;
  confidence: number;
  confidence_label: "high" | "medium" | "low";
  snippet: Snippet | null;
  matched_terms: string[];
  reasons: Reason[];
  signals: Signals;
}

export interface ParsedQuery {
  raw: string;
  normalized: string;
  terms: string[];
  phrases: string[];
  expansions: string[];
  file_type: { categories: Category[]; extensions: string[]; label: string } | null;
  date: { from: number | null; to: number | null; field: "modified" | "created" | "any"; label: string } | null;
  location: string[];
  location_hints: string[];
  strict: boolean;
  intents: string[];
  visual: boolean;
}

export interface SearchResponse {
  query: string;
  parsed: ParsedQuery;
  results: SearchResult[];
  total_candidates: number;
  took_ms: number;
  semantic_used: boolean;
  corrections: { from: string; to: string }[];
  relaxed_notice: string | null;
  history_id: number | null;
}

export type SortBy = "relevance" | "modified" | "name" | "size";
export interface UiFilters {
  categories: string[];
  extensions: string[];
  folder_ids: number[];
  modified_from: number | null;
  modified_to: number | null;
}
export interface SearchOptions {
  limit: number;
  filters: UiFilters;
  sort: SortBy;
  semantic: boolean;
  record_history: boolean;
  bypass_cache?: boolean;
}

export interface Progress {
  state: "idle" | "scanning" | "indexing" | "embedding" | "paused";
  scanning_folder: string | null;
  scanned: number;
  pending: number;
  processed_session: number;
  failed_session: number;
  embedded_session: number;
  embeddings_pending: number;
  current_file: string | null;
  workers: number;
  files_per_minute: number;
}

export type EngineEvent =
  | ({ type: "progress" } & Progress)
  | { type: "folder_updated"; folder_id: number }
  | { type: "index_changed" }
  | { type: "recovered"; backup: string };

export interface Folder {
  id: number; path: string; enabled: boolean; status: string; added_at: number; indexed_at: number | null;
  last_error: string | null; file_count: number; indexed_count: number; failed_count: number;
}
export interface Exclusion { id: number; folder_id: number | null; kind: "path" | "extension" | "name"; value: string }
export interface IndexStats {
  folders: number; files: number; indexed: number; queued: number; failed: number; chunks: number;
  embeddings: number; by_category: [string, number][]; db_bytes: number;
}
export interface IndexError { file_id: number; path: string; error: string; at: number | null }
export interface StorageInfo { data_dir: string; database_bytes: number; models_bytes: number }
export interface HistoryEntry { id: number; query: string; timestamp: number; result_count: number }
export interface ChunkView { chunk_index: number; source: string; locator: string | null; text: string }

export interface ModelStatus {
  spec: { id: string; name: string; version: string; dim: number; multilingual: boolean; license: string; files: { name: string; approx_bytes: number }[] };
  installed: boolean; active: boolean; runtime_available: boolean; path: string;
}

export interface AppConfig {
  indexer: {
    max_file_size_mb: number;
    intensity: "low" | "balanced" | "high";
    follow_symlinks: boolean;
    index_hidden: boolean;
    ocr_enabled: boolean;
    tesseract_path: string | null;
    ocr_languages: string;
    default_excluded_dirs: string[];
    max_chunks_per_file: number;
  };
  ranking: Record<string, number>;
  privacy: { telemetry_enabled: boolean; llm_assist_enabled: boolean; llm_assist_consented_at: number | null; keep_search_history: boolean };
  theme: "system" | "light" | "dark" | null;
  locale: string | null;
  global_shortcut: string | null;
  active_model: string | null;
}

export interface Capabilities {
  ocr: boolean; semantic: boolean; onnx_runtime: boolean; model_download: boolean; supported_extensions: string[]; version: string;
}
