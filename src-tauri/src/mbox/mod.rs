//! Lecture de fichiers mbox : découpage en messages bruts et analyse MIME.

mod envelope;
pub mod message;
#[cfg(test)]
mod perf_tests;
pub mod splitter;

pub use envelope::envelope_date;
pub use message::{
    Address, Attachment, Header, ParsedMessage, attachment_bytes, attachments_bytes, parse_message,
    unescape_mboxrd,
};
pub use splitter::{MboxSplitter, RawMessage, read_message_at, split_mbox_bytes};
