use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{path}: {source}")]
    File { path: PathBuf, source: std::io::Error },
    #[error("not a valid Procreate file: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("could not parse Document.archive: {0}")]
    Plist(#[from] plist::Error),
    #[error("invalid Document.archive: {0}")]
    Archive(String),
    #[error("corrupt tile {path}: {reason}")]
    Tile { path: String, reason: String },
    #[error("could not encode image: {0}")]
    Image(#[from] image::ImageError),
    #[error("{0}")]
    Unsupported(String),
}

impl Error {
    pub(crate) fn context(self, key: &str) -> Self {
        match self {
            Error::Archive(msg) => Error::Archive(format!("`{key}`: {msg}")),
            other => other,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
