//! Single application error, serialised to the frontend as `{ kind, message }`.

use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("mailbox not found: {0}")]
    MailboxNotFound(String),
    #[error("message not found: {0}")]
    MessageNotFound(u64),
    #[error("attachment not found: {0}")]
    AttachmentNotFound(usize),
    #[error("invalid query: {0}")]
    InvalidQuery(String),
    #[error("index: {0}")]
    Index(String),
    #[error("parse: {0}")]
    Parse(String),
    #[error("indexing cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

impl AppError {
    pub fn kind(&self) -> &'static str {
        match self {
            AppError::Io(_) => "io",
            AppError::MailboxNotFound(_) => "mailbox_not_found",
            AppError::MessageNotFound(_) => "message_not_found",
            AppError::AttachmentNotFound(_) => "attachment_not_found",
            AppError::InvalidQuery(_) => "invalid_query",
            AppError::Index(_) => "index",
            AppError::Parse(_) => "parse",
            AppError::Cancelled => "cancelled",
            AppError::Other(_) => "other",
        }
    }
}

#[derive(Serialize)]
struct ErrorDto<'a> {
    kind: &'a str,
    message: String,
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        ErrorDto { kind: self.kind(), message: self.to_string() }.serialize(serializer)
    }
}

impl From<tantivy::TantivyError> for AppError {
    fn from(e: tantivy::TantivyError) -> Self {
        AppError::Index(e.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::Other(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, AppError>;
