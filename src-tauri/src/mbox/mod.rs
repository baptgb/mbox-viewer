//! Lecture de fichiers mbox : découpage en messages bruts et analyse MIME.

mod envelope;
pub mod message;
#[cfg(test)]
mod perf_tests;
pub mod splitter;

pub use envelope::envelope_date;
pub use message::{
    Address, Attachment, Header, ParsedMessage, attachment_bytes, attachments_bytes, is_expunged,
    list_attachments, parse_message, unescape_mboxrd,
};
pub use splitter::{MAX_MESSAGE_BYTES, MboxSplitter, RawMessage, read_message_at, split_mbox_bytes};
