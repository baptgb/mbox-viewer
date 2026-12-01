//! Couche d'annotations : dossiers virtuels et tags, persistés à côté de l'index
//! (`app_local_data_dir/annotations/<mailbox_id>.json`). Le fichier mbox n'est jamais modifié.
//!
//! Spécification : `docs/superpowers/specs/2026-12-01-annotations-design.md`.
//! Les DTO ci-dessous sont le contrat avec le frontend (`src/api/types.ts`). La structure interne
//! du store (chargement, résolution clé → id, écriture atomique) est libre.

use serde::{Deserialize, Serialize};

/// Nombre de couleurs de la palette (index `0..16`), identique à `TAG_COLORS` côté TS.
pub const TAG_COLOR_COUNT: u8 = 16;
/// Longueur maximale d'un nom de tag ou de dossier (en caractères).
pub const MAX_NAME_LEN: usize = 60;
/// Plafond d'ids ajoutés par `add_search_to_folder`.
pub const FOLDER_ADD_CAP: usize = 500_000;
/// Version du format du fichier d'annotations.
pub const ANNOTATIONS_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagInfo {
    pub id: String,
    pub name: String,
    /// Index dans la palette (`0..TAG_COLOR_COUNT`).
    pub color: u8,
    /// Nombre de messages portant ce tag dans la mailbox.
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderInfo {
    pub id: String,
    pub name: String,
    /// Requête d'origine si le dossier a été créé depuis une recherche.
    pub query: Option<String>,
    pub count: u64,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationsView {
    pub mailbox_id: String,
    /// Triés par nom (insensible à la casse).
    pub tags: Vec<TagInfo>,
    /// Triés par nom (insensible à la casse).
    pub folders: Vec<FolderInfo>,
}

/// Clé stable d'un message : `mid:<message_id>` si présent, sinon `seq:<id>`.
pub fn message_key(message_id: Option<&str>, id: u64) -> String {
    match message_id.map(str::trim).filter(|m| !m.is_empty()) {
        Some(mid) => format!("mid:{}", mid.to_ascii_lowercase()),
        None => format!("seq:{id}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_key_prefers_message_id() {
        assert_eq!(message_key(Some(" ABC@x.fr "), 7), "mid:abc@x.fr");
        assert_eq!(message_key(Some(""), 7), "seq:7");
        assert_eq!(message_key(None, 7), "seq:7");
    }
}
