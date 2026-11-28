use thiserror::Error;

#[derive(Debug, Error)]
pub enum FindlyError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("path is not inside an indexed folder")]
    PathNotIndexed,
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("extraction failed: {0}")]
    Extraction(String),
    #[error("embedding model error: {0}")]
    Model(String),
    #[error("{0}")]
    Other(String),
}

impl FindlyError {
    /// A short, user-facing message that never includes file contents.
    pub fn user_message(&self) -> String {
        match self {
            FindlyError::Db(_) => "The local index could not be read or written.".into(),
            FindlyError::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                "Permission denied by the operating system.".into()
            }
            FindlyError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => {
                "The file or folder no longer exists.".into()
            }
            FindlyError::Io(_) => "The file could not be read.".into(),
            other => other.to_string(),
        }
    }
}

impl serde::Serialize for FindlyError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.user_message())
    }
}

pub type Result<T> = std::result::Result<T, FindlyError>;
