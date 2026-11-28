-- FINDLY schema v1
-- All user data lives in this local database. Nothing here is ever uploaded.

CREATE TABLE folders (
    id            INTEGER PRIMARY KEY,
    path          TEXT    NOT NULL UNIQUE,          -- canonical absolute path
    enabled       INTEGER NOT NULL DEFAULT 1,
    status        TEXT    NOT NULL DEFAULT 'pending', -- pending|scanning|indexing|idle|paused|error
    added_at      INTEGER NOT NULL,
    indexed_at    INTEGER,
    last_error    TEXT,
    scan_generation INTEGER NOT NULL DEFAULT 0
);

-- Exclusions: folder_id NULL = global rule.
CREATE TABLE exclusions (
    id        INTEGER PRIMARY KEY,
    folder_id INTEGER REFERENCES folders(id) ON DELETE CASCADE,
    kind      TEXT NOT NULL CHECK (kind IN ('path','extension','name')),
    value     TEXT NOT NULL,
    UNIQUE(folder_id, kind, value)
);

CREATE TABLE files (
    id                INTEGER PRIMARY KEY,
    folder_id         INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    canonical_path    TEXT    NOT NULL UNIQUE,
    rel_path          TEXT    NOT NULL,              -- path relative to folder root (for location matching)
    filename          TEXT    NOT NULL,
    extension         TEXT    NOT NULL DEFAULT '',
    category          TEXT    NOT NULL DEFAULT 'other', -- document|spreadsheet|presentation|image|code|data|other
    mime_type         TEXT,
    size              INTEGER NOT NULL,
    modified_time     INTEGER,                        -- unix seconds
    created_time      INTEGER,
    file_hash         TEXT,                           -- blake3 of full content
    indexing_status   TEXT NOT NULL DEFAULT 'queued', -- queued|processing|indexed|failed|skipped
    extraction_status TEXT NOT NULL DEFAULT 'none',   -- none|ok|partial|metadata_only|failed|unsupported
    extractor_version INTEGER NOT NULL DEFAULT 0,
    last_indexed_at   INTEGER,
    error_message     TEXT,
    attempts          INTEGER NOT NULL DEFAULT 0,
    metadata_json     TEXT,                           -- type-specific metadata (dimensions, sheets, slides...)
    starred           INTEGER NOT NULL DEFAULT 0,
    seen_generation   INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_files_folder     ON files(folder_id);
CREATE INDEX idx_files_status     ON files(indexing_status);
CREATE INDEX idx_files_hash       ON files(file_hash);
CREATE INDEX idx_files_modified   ON files(modified_time);
CREATE INDEX idx_files_category   ON files(category, modified_time);
CREATE INDEX idx_files_extension  ON files(extension);

-- Chunks of extracted text. content_hash keys embeddings so identical text is embedded once.
CREATE TABLE chunks (
    id           INTEGER PRIMARY KEY,
    file_id      INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    chunk_index  INTEGER NOT NULL,
    source       TEXT    NOT NULL DEFAULT 'content', -- content|ocr|structure
    locator      TEXT,                               -- "page 3", "slide 2", "sheet Budget"
    text         TEXT    NOT NULL,
    aux          TEXT    NOT NULL DEFAULT '', -- split identifiers (ModuleNotFoundError → module not found error); indexed, never shown
    content_hash TEXT    NOT NULL,
    UNIQUE(file_id, chunk_index)
);
CREATE INDEX idx_chunks_hash ON chunks(content_hash);

-- Full-text index over chunk text (external content, kept in sync by triggers). BM25 via bm25().
CREATE VIRTUAL TABLE chunks_fts USING fts5(
    text, aux, content='chunks', content_rowid='id',
    tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER chunks_ai AFTER INSERT ON chunks BEGIN
    INSERT INTO chunks_fts(rowid, text, aux) VALUES (new.id, new.text, new.aux);
END;
CREATE TRIGGER chunks_ad AFTER DELETE ON chunks BEGIN
    INSERT INTO chunks_fts(chunks_fts, rowid, text, aux) VALUES ('delete', old.id, old.text, old.aux);
END;
CREATE TRIGGER chunks_au AFTER UPDATE ON chunks BEGIN
    INSERT INTO chunks_fts(chunks_fts, rowid, text, aux) VALUES ('delete', old.id, old.text, old.aux);
    INSERT INTO chunks_fts(rowid, text, aux) VALUES (new.id, new.text, new.aux);
END;

-- Vocabulary view for spelling tolerance.
CREATE VIRTUAL TABLE chunks_vocab USING fts5vocab(chunks_fts, 'row');

-- Trigram index over filename + relative path: substring and typo-tolerant filename search.
CREATE VIRTUAL TABLE names_fts USING fts5(
    filename, rel_path, content='files', content_rowid='id', tokenize='trigram'
);
CREATE TRIGGER files_ai AFTER INSERT ON files BEGIN
    INSERT INTO names_fts(rowid, filename, rel_path) VALUES (new.id, new.filename, new.rel_path);
END;
CREATE TRIGGER files_ad AFTER DELETE ON files BEGIN
    INSERT INTO names_fts(names_fts, rowid, filename, rel_path) VALUES ('delete', old.id, old.filename, old.rel_path);
END;
CREATE TRIGGER files_au AFTER UPDATE OF filename, rel_path ON files BEGIN
    INSERT INTO names_fts(names_fts, rowid, filename, rel_path) VALUES ('delete', old.id, old.filename, old.rel_path);
    INSERT INTO names_fts(rowid, filename, rel_path) VALUES (new.id, new.filename, new.rel_path);
END;

-- Embedding vectors, keyed by content hash + model so unchanged/duplicate text is never re-embedded.
CREATE TABLE embeddings (
    content_hash TEXT    NOT NULL,
    model_id     TEXT    NOT NULL,
    dim          INTEGER NOT NULL,
    vector       BLOB    NOT NULL,   -- little-endian f32 * dim, L2-normalised
    PRIMARY KEY (content_hash, model_id)
) WITHOUT ROWID;

-- Persistent work queue: survives restarts.
CREATE TABLE jobs (
    id              INTEGER PRIMARY KEY,
    file_id         INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    kind            TEXT    NOT NULL DEFAULT 'index',  -- index|embed
    status          TEXT    NOT NULL DEFAULT 'pending', -- pending|running|done|failed
    priority        INTEGER NOT NULL DEFAULT 0,
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    error           TEXT,
    UNIQUE(file_id, kind)
);
CREATE INDEX idx_jobs_ready ON jobs(status, next_attempt_at, priority DESC);

CREATE TABLE search_history (
    id           INTEGER PRIMARY KEY,
    query        TEXT    NOT NULL,
    normalized   TEXT    NOT NULL,
    timestamp    INTEGER NOT NULL,
    result_count INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_history_ts ON search_history(timestamp DESC);

CREATE TABLE feedback (
    id                 INTEGER PRIMARY KEY,
    file_id            INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    query_id           INTEGER REFERENCES search_history(id) ON DELETE SET NULL,
    normalized_query   TEXT    NOT NULL,
    relevance_feedback INTEGER NOT NULL CHECK (relevance_feedback IN (-1, 1)), -- -1 not relevant, 1 opened/relevant
    timestamp          INTEGER NOT NULL
);
CREATE INDEX idx_feedback_q ON feedback(normalized_query, file_id);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE models (
    id        TEXT PRIMARY KEY,        -- e.g. "multilingual-e5-small@1"
    name      TEXT NOT NULL,
    version   TEXT NOT NULL,
    dim       INTEGER NOT NULL,
    path      TEXT,
    sha256    TEXT,
    installed INTEGER NOT NULL DEFAULT 0,
    active    INTEGER NOT NULL DEFAULT 0
);
