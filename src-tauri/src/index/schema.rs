//! Schéma tantivy (spec §4) et poignées de champs.
//!
//! Écart d'implémentation par rapport au tableau de la spec : tantivy indexe et stocke la même
//! valeur ; or `from/to/cc/bcc` doivent être indexés sous forme « nom <adresse> » mais stockés
//! en JSON, et `body` indexé en entier mais stocké tronqué. On utilise donc des champs stockés
//! compagnons (`*_json`, `body_stored`). Les noms des champs indexés sont ceux de la spec.

use tantivy::schema::{
    FAST, FacetOptions, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema,
    TextFieldIndexing, TextOptions,
};

use super::tokenizers::{EMAIL_TOKENIZER, FILENAME_TOKENIZER, LABEL_TOKENIZER, TEXT_TOKENIZER};
use crate::error::{AppError, Result};

/// Version du format d'index (schéma, tokenizers, contenu des champs). Toute modification
/// l'incrémente : un index d'un autre format est reconstruit à la réouverture
/// (`mailbox-meta.json` → `index_format`).
///
/// - 1 : v0.1 (implicite : `mailbox-meta.json` sans `index_format`) ;
/// - 2 : champ `message_key` (couche d'annotations) ;
/// - 3 : messages supprimés de Thunderbird (`X-Mozilla-Status` & 0x0008) non indexés ; message
///   de plus de `mbox::MAX_MESSAGE_BYTES` indexé sur son début, avec sa taille réelle ;
/// - 4 : `message_key` d'un message sans Message-ID = empreinte du contenu (`h:`) au lieu de
///   sa position (`seq:`), qui changeait quand le fichier était modifié (ANN-R1).
pub const INDEX_FORMAT_VERSION: u32 = 4;

pub const F_ID: &str = "id";
pub const F_OFFSET: &str = "offset";
pub const F_LENGTH: &str = "length";
pub const F_MESSAGE_ID: &str = "message_id";
/// Clé d'annotation du message (`annotations::message_key`) : indexée telle quelle (raw) et en
/// champ rapide, pour résoudre clé → id et id → clé sans charger les documents stockés.
pub const F_MESSAGE_KEY: &str = "message_key";
pub const F_THREAD_ID: &str = "thread_id";
pub const F_DATE: &str = "date";
pub const F_FROM: &str = "from";
pub const F_TO: &str = "to";
pub const F_CC: &str = "cc";
pub const F_BCC: &str = "bcc";
pub const F_FROM_JSON: &str = "from_json";
pub const F_TO_JSON: &str = "to_json";
pub const F_CC_JSON: &str = "cc_json";
pub const F_BCC_JSON: &str = "bcc_json";
pub const F_FROM_ADDR: &str = "from_addr";
pub const F_SUBJECT: &str = "subject";
pub const F_BODY: &str = "body";
pub const F_BODY_STORED: &str = "body_stored";
pub const F_ATTACHMENT_NAMES: &str = "attachment_names";
pub const F_HAS_ATTACHMENT: &str = "has_attachment";
pub const F_ATTACHMENT_COUNT: &str = "attachment_count";
pub const F_SIZE: &str = "size";
pub const F_LABELS: &str = "labels";
pub const F_LABEL_FACET: &str = "label_facet";
pub const F_PREVIEW: &str = "preview";

/// Poignées de tous les champs du schéma.
#[derive(Debug, Clone, Copy)]
pub struct Fields {
    pub id: Field,
    pub offset: Field,
    pub length: Field,
    pub message_id: Field,
    pub message_key: Field,
    pub thread_id: Field,
    pub date: Field,
    pub from: Field,
    pub to: Field,
    pub cc: Field,
    pub bcc: Field,
    pub from_json: Field,
    pub to_json: Field,
    pub cc_json: Field,
    pub bcc_json: Field,
    pub from_addr: Field,
    pub subject: Field,
    pub body: Field,
    pub body_stored: Field,
    pub attachment_names: Field,
    pub has_attachment: Field,
    pub attachment_count: Field,
    pub size: Field,
    pub labels: Field,
    pub label_facet: Field,
    pub preview: Field,
}

fn text_options(tokenizer: &str, stored: bool) -> TextOptions {
    let indexing = TextFieldIndexing::default()
        .set_tokenizer(tokenizer)
        .set_index_option(IndexRecordOption::WithFreqsAndPositions);
    let options = TextOptions::default().set_indexing_options(indexing);
    if stored {
        options.set_stored()
    } else {
        options
    }
}

/// Construit le schéma de l'index.
pub fn build_schema() -> Schema {
    let mut b = Schema::builder();
    b.add_u64_field(F_ID, INDEXED | STORED | FAST);
    b.add_u64_field(F_OFFSET, STORED);
    b.add_u64_field(F_LENGTH, STORED);
    b.add_text_field(F_MESSAGE_ID, STRING | STORED);
    b.add_text_field(F_MESSAGE_KEY, STRING | FAST);
    b.add_text_field(F_THREAD_ID, STRING | STORED);
    b.add_i64_field(F_DATE, INDEXED | STORED | FAST);
    b.add_text_field(F_FROM, text_options(EMAIL_TOKENIZER, false));
    b.add_text_field(F_TO, text_options(EMAIL_TOKENIZER, false));
    b.add_text_field(F_CC, text_options(EMAIL_TOKENIZER, false));
    b.add_text_field(F_BCC, text_options(EMAIL_TOKENIZER, false));
    b.add_text_field(F_FROM_JSON, STORED);
    b.add_text_field(F_TO_JSON, STORED);
    b.add_text_field(F_CC_JSON, STORED);
    b.add_text_field(F_BCC_JSON, STORED);
    b.add_text_field(F_FROM_ADDR, STRING | FAST);
    b.add_text_field(F_SUBJECT, text_options(TEXT_TOKENIZER, true));
    b.add_text_field(F_BODY, text_options(TEXT_TOKENIZER, false));
    b.add_text_field(F_BODY_STORED, STORED);
    b.add_text_field(F_ATTACHMENT_NAMES, text_options(FILENAME_TOKENIZER, true));
    b.add_u64_field(F_HAS_ATTACHMENT, INDEXED | FAST);
    b.add_u64_field(F_ATTACHMENT_COUNT, STORED | FAST);
    b.add_u64_field(F_SIZE, INDEXED | STORED | FAST);
    b.add_text_field(F_LABELS, text_options(LABEL_TOKENIZER, true));
    b.add_facet_field(F_LABEL_FACET, FacetOptions::default());
    b.add_text_field(F_PREVIEW, STORED);
    b.build()
}

fn field(schema: &Schema, name: &str) -> Result<Field> {
    schema.get_field(name).map_err(|_| {
        AppError::Index(format!(
            "schéma d'index incompatible : champ `{name}` absent"
        ))
    })
}

impl Fields {
    /// Résout les champs dans `schema` ; échoue si l'index a un schéma incompatible.
    pub fn from_schema(schema: &Schema) -> Result<Fields> {
        Ok(Fields {
            id: field(schema, F_ID)?,
            offset: field(schema, F_OFFSET)?,
            length: field(schema, F_LENGTH)?,
            message_id: field(schema, F_MESSAGE_ID)?,
            message_key: field(schema, F_MESSAGE_KEY)?,
            thread_id: field(schema, F_THREAD_ID)?,
            date: field(schema, F_DATE)?,
            from: field(schema, F_FROM)?,
            to: field(schema, F_TO)?,
            cc: field(schema, F_CC)?,
            bcc: field(schema, F_BCC)?,
            from_json: field(schema, F_FROM_JSON)?,
            to_json: field(schema, F_TO_JSON)?,
            cc_json: field(schema, F_CC_JSON)?,
            bcc_json: field(schema, F_BCC_JSON)?,
            from_addr: field(schema, F_FROM_ADDR)?,
            subject: field(schema, F_SUBJECT)?,
            body: field(schema, F_BODY)?,
            body_stored: field(schema, F_BODY_STORED)?,
            attachment_names: field(schema, F_ATTACHMENT_NAMES)?,
            has_attachment: field(schema, F_HAS_ATTACHMENT)?,
            attachment_count: field(schema, F_ATTACHMENT_COUNT)?,
            size: field(schema, F_SIZE)?,
            labels: field(schema, F_LABELS)?,
            label_facet: field(schema, F_LABEL_FACET)?,
            preview: field(schema, F_PREVIEW)?,
        })
    }
}
