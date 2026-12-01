//! Découpage d'un fichier mbox en messages bruts, en streaming (mmap + memchr).
//!
//! Sémantique du découpage (contrat) :
//! - Un message commence à une ligne d'enveloppe `From ` (début de fichier ou précédée d'une
//!   ligne vide) dont le reste ressemble à `<expéditeur> <date asctime>` ; une ligne `From `
//!   qui ne satisfait pas ce critère (ex. « From here on, … » dans un corps) ne découpe PAS.
//! - `offset` = position du premier octet de la ligne d'enveloppe ; `length` = nombre
//!   d'octets jusqu'à la ligne d'enveloppe suivante (exclue) ou la fin du fichier.
//! - `bytes` = exactement `file[offset..offset+length]`, ligne d'enveloppe incluse, aucun
//!   dé-échappement (`>From` reste tel quel — c'est `parse_message` qui dé-échappe).
//! - Fins de ligne LF ou CRLF acceptées. Fichier vide → aucun message. Octets avant la
//!   première enveloppe (ex. BOM, en-têtes de dossier) → ignorés.
//! - Ne panique jamais sur un contenu arbitraire.

use std::path::Path;

use crate::error::Result;

/// Message brut tel que découpé dans le fichier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMessage {
    /// Numéro séquentiel (0-based) dans le fichier.
    pub index: u64,
    /// Position du premier octet de la ligne d'enveloppe `From `.
    pub offset: u64,
    /// Longueur en octets du message (enveloppe incluse).
    pub length: u64,
    /// Contenu de la ligne d'enveloppe après `From ` (sans fin de ligne), si présente.
    pub from_line: Option<String>,
    /// Octets bruts du message (`file[offset..offset+length]`).
    pub bytes: Vec<u8>,
}

/// Itérateur en streaming sur les messages d'un fichier mbox.
pub struct MboxSplitter {
    _private: (),
}

impl MboxSplitter {
    /// Ouvre le fichier (mmap en lecture seule). Erreur si le fichier n'existe pas.
    pub fn open(path: &Path) -> Result<Self> {
        let _ = path;
        todo!("mbox::splitter::MboxSplitter::open")
    }

    /// Taille totale du fichier en octets.
    pub fn total_bytes(&self) -> u64 {
        todo!("mbox::splitter::MboxSplitter::total_bytes")
    }

    /// Octets déjà consommés (pour la progression).
    pub fn bytes_read(&self) -> u64 {
        todo!("mbox::splitter::MboxSplitter::bytes_read")
    }
}

impl Iterator for MboxSplitter {
    type Item = Result<RawMessage>;

    fn next(&mut self) -> Option<Self::Item> {
        todo!("mbox::splitter::MboxSplitter::next")
    }
}

/// Découpe pure : retourne les `(offset, length)` de chaque message de `data`.
/// Même sémantique que l'itérateur ; sert aux tests et à l'implémentation.
pub fn split_mbox_bytes(data: &[u8]) -> Vec<(u64, u64)> {
    let _ = data;
    todo!("mbox::splitter::split_mbox_bytes")
}

/// Relit les octets bruts d'un message à partir de sa position (enveloppe incluse).
pub fn read_message_at(path: &Path, offset: u64, length: u64) -> Result<Vec<u8>> {
    let _ = (path, offset, length);
    todo!("mbox::splitter::read_message_at")
}
