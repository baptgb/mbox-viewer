//! Couche d'annotations : dossiers virtuels et tags, persistés à côté de l'index
//! (`app_local_data_dir/annotations/<mailbox_id>.json`). Le fichier mbox n'est jamais modifié.
//!
//! Spécification : `docs/superpowers/specs/2026-12-01-annotations-design.md`.
//! Les DTO ci-dessous sont le contrat avec le frontend (`src/api/types.ts`). La structure interne
//! du store (chargement, résolution clé → id, écriture atomique) est libre.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, Result};
use crate::index::MessageSummary;
use crate::mbox::ParsedMessage;
use crate::query::{AnnotationOperator, Node, rename_annotation_term};
use crate::state::write_atomic;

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

/// Longueur maximale (octets) d'un Message-ID utilisé comme clé (limite de ligne RFC 5322) :
/// au-delà, la clé de contenu `h:` est utilisée (un terme d'index est borné à ~64 Ko).
pub const MAX_MESSAGE_ID_KEY_BYTES: usize = 998;

/// Préfixe des clés tirées du Message-ID.
pub const MESSAGE_ID_KEY_PREFIX: &str = "mid:";
/// Préfixe des clés tirées du contenu (message sans Message-ID exploitable).
pub const CONTENT_KEY_PREFIX: &str = "h:";
/// Préfixe des clés de position `seq:<id>` écrites par la v0.2.0 (migrées en `h:`).
pub const LEGACY_POSITION_KEY_PREFIX: &str = "seq:";
/// Préfixe donné à une clé `seq:` qui n'a pas pu être migrée sans risque d'attribution à un
/// autre message (fichier modifié depuis) : conservée dans le fichier, jamais résolue.
pub const ORPHAN_KEY_PREFIX: &str = "orphan:";

/// Clé stable d'un message : `mid:<message_id en minuscules ASCII>` si présent (≤
/// [`MAX_MESSAGE_ID_KEY_BYTES`] octets), sinon [`content_key`]. Ne dépend jamais de la position
/// du message dans le fichier (ANN-R1) : ajout en tête, suppression ou compaction ne déplacent
/// pas les annotations sur un autre message.
pub fn message_key(parsed: &ParsedMessage) -> String {
    match parsed
        .message_id
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty() && m.len() <= MAX_MESSAGE_ID_KEY_BYTES)
    {
        Some(mid) => format!("{MESSAGE_ID_KEY_PREFIX}{}", mid.to_ascii_lowercase()),
        None => content_key(parsed),
    }
}

/// Clé `h:<32 hex>` : empreinte BLAKE3 du contenu décodé qui ne change pas quand le fichier est
/// réordonné, compacté ou que ses en-têtes d'état sont réécrits (`X-Mozilla-Status`, `Status`,
/// enveloppe `From `, labels) : en-tête `Date` brut, sujet, expéditeurs et destinataires
/// (`From`, `To`, `Cc`), corps texte et HTML (sans `\r` : fins de ligne indifférentes), nom,
/// type et taille des pièces jointes. Deux messages de contenu identique partagent leur clé,
/// donc leurs annotations (comme des Message-ID dupliqués).
pub fn content_key(parsed: &ParsedMessage) -> String {
    let mut hasher = blake3::Hasher::new();
    let mut field = |tag: u8, bytes: &[u8]| {
        hasher.update(&[tag]);
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    };
    field(b'd', parsed.date_raw.as_deref().unwrap_or_default().trim().as_bytes());
    field(b's', parsed.subject.as_deref().unwrap_or_default().as_bytes());
    for (tag, list) in [(b'f', &parsed.from), (b't', &parsed.to), (b'c', &parsed.cc)] {
        for address in list {
            field(tag, address.name.as_deref().unwrap_or_default().as_bytes());
            field(tag, address.address.as_deref().unwrap_or_default().as_bytes());
        }
    }
    for (tag, body) in [(b'x', &parsed.text_body), (b'h', &parsed.html_body)] {
        let body = body.as_deref().unwrap_or_default();
        let stripped: Vec<u8> = body.bytes().filter(|b| *b != b'\r').collect();
        field(tag, &stripped);
    }
    for attachment in &parsed.attachments {
        field(b'a', attachment.filename.as_deref().unwrap_or_default().as_bytes());
        field(b'm', attachment.mime_type.as_bytes());
        field(b'z', &attachment.size.to_le_bytes());
    }
    let hex = hasher.finalize().to_hex();
    format!(
        "{CONTENT_KEY_PREFIX}{}",
        hex.as_str().get(..32).unwrap_or(hex.as_str())
    )
}

// ---------------------------------------------------------------------------------------------
// Fichier persistant

/// Sous-dossier de `app_local_data_dir` contenant un fichier `<mailbox_id>.json` par mailbox.
pub const ANNOTATIONS_DIR: &str = "annotations";
/// Sous-dossier de [`ANNOTATIONS_DIR`] où `remove_mailbox` met de côté le fichier d'une mailbox
/// retirée (`<mailbox_id>.<taille>.<mtime>.json`, signature du fichier mbox au retrait) ; repris
/// si un fichier de même signature est rouvert (ANN-R2).
pub const REMOVED_ANNOTATIONS_DIR: &str = "removed";

/// Tag persisté (ordre du fichier = ordre de création).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTag {
    pub id: String,
    pub name: String,
    pub color: u8,
    #[serde(default)]
    pub created_at: i64,
}

/// Dossier virtuel persisté (ordre du fichier = ordre de création).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub created_at: i64,
}

/// Annotations d'une clé de message (ids triés par ordre de création des tags / dossiers).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MessageRefs {
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub folders: Vec<String>,
}

impl MessageRefs {
    fn is_empty(&self) -> bool {
        self.tags.is_empty() && self.folders.is_empty()
    }
}

/// Contenu de `annotations/<mailbox_id>.json` (spec §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationsFile {
    pub version: u32,
    #[serde(default)]
    pub tags: Vec<StoredTag>,
    #[serde(default)]
    pub folders: Vec<StoredFolder>,
    /// Clé de message ([`message_key`]) → annotations.
    #[serde(default)]
    pub messages: BTreeMap<String, MessageRefs>,
}

impl Default for AnnotationsFile {
    fn default() -> Self {
        AnnotationsFile {
            version: ANNOTATIONS_FORMAT_VERSION,
            tags: Vec::new(),
            folders: Vec::new(),
            messages: BTreeMap::new(),
        }
    }
}

impl AnnotationsFile {
    /// Rend cohérent un fichier lu sur disque (édité à la main, version antérieure…) : ids de
    /// tags/dossiers dupliqués ou vides retirés, couleur hors palette ramenée à 0, références
    /// vers des tags/dossiers inexistants retirées, références triées par ordre de création.
    fn sanitize(&mut self) {
        let mut seen = HashSet::new();
        self.tags
            .retain(|t| !t.id.is_empty() && seen.insert(t.id.clone()));
        for tag in &mut self.tags {
            if tag.color >= TAG_COLOR_COUNT {
                tag.color = 0;
            }
        }
        let mut seen = HashSet::new();
        self.folders
            .retain(|f| !f.id.is_empty() && seen.insert(f.id.clone()));
        let tag_rank = rank_of(self.tags.iter().map(|t| t.id.as_str()));
        let folder_rank = rank_of(self.folders.iter().map(|f| f.id.as_str()));
        for refs in self.messages.values_mut() {
            normalize_refs(&mut refs.tags, &tag_rank);
            normalize_refs(&mut refs.folders, &folder_rank);
        }
        self.messages.retain(|_, refs| !refs.is_empty());
    }
}

/// Position de chaque id dans l'ordre de création.
fn rank_of<'a>(ids: impl Iterator<Item = &'a str>) -> HashMap<String, usize> {
    ids.enumerate().map(|(i, id)| (id.to_string(), i)).collect()
}

/// Garde les ids connus, sans doublon, triés selon `rank`.
fn normalize_refs(ids: &mut Vec<String>, rank: &HashMap<String, usize>) {
    ids.retain(|id| rank.contains_key(id));
    ids.sort_by_key(|id| rank.get(id).copied().unwrap_or(usize::MAX));
    ids.dedup();
}

/// Nom validé (trim) : non vide, ≤ [`MAX_NAME_LEN`] caractères, sans caractère de contrôle ni
/// guillemet (un nom doit pouvoir s'écrire `tag:"…"` / `folder:"…"` dans une requête).
pub fn validate_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AppError::Other("Le nom ne peut pas être vide".to_string()));
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(AppError::Other(format!(
            "Le nom ne doit pas dépasser {MAX_NAME_LEN} caractères"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(AppError::Other(
            "Le nom ne peut pas contenir de caractère de contrôle".to_string(),
        ));
    }
    if name
        .chars()
        .any(|c| matches!(c, '"' | '“' | '”' | '«' | '»' | '„'))
    {
        return Err(AppError::Other(
            "Le nom ne peut pas contenir de guillemets".to_string(),
        ));
    }
    Ok(name.to_string())
}

fn validate_color(color: u8) -> Result<u8> {
    if color < TAG_COLOR_COUNT {
        Ok(color)
    } else {
        Err(AppError::Other(format!(
            "Couleur invalide : {color} (attendu : 0 à {})",
            TAG_COLOR_COUNT - 1
        )))
    }
}

/// Forme de comparaison des noms (unicité et recherche insensibles à la casse).
fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Identifiant court aléatoire `<prefix>_xxxxxx` (6 hex ; 16 après des collisions répétées)
/// absent de `taken`.
fn new_id(prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut attempt = 0usize;
    loop {
        let counter = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut hasher = blake3::Hasher::new();
        hasher.update(&counter.to_le_bytes());
        hasher.update(&nanos.to_le_bytes());
        hasher.update(&std::process::id().to_le_bytes());
        let hex = hasher.finalize().to_hex();
        let len = if attempt < 32 { 6 } else { 16 };
        let id = format!(
            "{prefix}_{}",
            hex.as_str().get(..len).unwrap_or(hex.as_str())
        );
        if !taken(&id) {
            return id;
        }
        attempt += 1;
    }
}

/// Correspondance clé ↔ ids pour l'index courant (seulement les clés annotées).
#[derive(Debug, Default)]
struct Resolution {
    key_ids: HashMap<String, Vec<u64>>,
    id_key: HashMap<u64, String>,
}

impl Resolution {
    /// Ajoute les paires `(id, clé)` retenues par `keep`. Linéaire (SEC2-3) : les ids sont
    /// empilés puis chaque liste touchée est triée et dédoublonnée une seule fois, même si des
    /// centaines de milliers de messages partagent une clé (Message-ID dupliqué).
    fn extend(&mut self, pairs: Vec<(u64, String)>, keep: impl Fn(&str) -> bool) {
        let mut touched: HashSet<String> = HashSet::new();
        for (id, key) in pairs {
            if !keep(&key) {
                continue;
            }
            self.key_ids.entry(key.clone()).or_default().push(id);
            if !touched.contains(&key) {
                touched.insert(key.clone());
            }
            self.id_key.insert(id, key);
        }
        for key in touched {
            if let Some(ids) = self.key_ids.get_mut(&key) {
                ids.sort_unstable();
                ids.dedup();
            }
        }
    }

    fn remove_key(&mut self, key: &str) {
        if let Some(ids) = self.key_ids.remove(key) {
            for id in ids {
                self.id_key.remove(&id);
            }
        }
    }
}

/// Annotations d'une mailbox : fichier persistant + résolution des clés en ids pour l'index
/// courant. Toute modification est écrite (atomiquement) avant d'être appliquée en mémoire :
/// un échec d'écriture laisse le store inchangé.
#[derive(Debug)]
pub struct AnnotationStore {
    path: PathBuf,
    data: AnnotationsFile,
    resolution: Option<Resolution>,
    /// Lecture du fichier impossible (autre que « absent » ou « corrompu ») : les modifications
    /// sont refusées pour ne jamais écraser un fichier qui n'a pas pu être lu.
    load_error: Option<String>,
}

impl AnnotationStore {
    /// Chemin du fichier d'annotations d'une mailbox.
    pub fn path_for(data_dir: &Path, mailbox_id: &str) -> PathBuf {
        data_dir
            .join(ANNOTATIONS_DIR)
            .join(format!("{mailbox_id}.json"))
    }

    /// Charge le fichier (absent → store vide ; illisible ou d'une version inconnue → renommé
    /// `<fichier>.bak-<horodatage>`, store vide, avertissement journalisé).
    pub fn load(path: PathBuf) -> Self {
        let mut store = AnnotationStore {
            path,
            data: AnnotationsFile::default(),
            resolution: None,
            load_error: None,
        };
        match std::fs::read(&store.path) {
            Ok(bytes) => match serde_json::from_slice::<AnnotationsFile>(&bytes) {
                Ok(mut file) if file.version == ANNOTATIONS_FORMAT_VERSION => {
                    file.sanitize();
                    store.data = file;
                }
                Ok(file) => {
                    store.set_aside(&format!("version {} non prise en charge", file.version))
                }
                Err(e) => store.set_aside(&e.to_string()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                log::error!("lecture de {} impossible : {e}", store.path.display());
                store.load_error = Some(e.to_string());
            }
        }
        store
    }

    /// Met de côté un fichier inexploitable (`.bak-<horodatage>`).
    fn set_aside(&mut self, reason: &str) {
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S");
        let mut backup = self.path.with_file_name(format!("{name}.bak-{stamp}"));
        let mut n = 1;
        while backup.exists() {
            backup = self.path.with_file_name(format!("{name}.bak-{stamp}-{n}"));
            n += 1;
        }
        match std::fs::rename(&self.path, &backup) {
            Ok(()) => log::warn!(
                "{} illisible ({reason}) : sauvegardé sous {}, annotations réinitialisées",
                self.path.display(),
                backup.display()
            ),
            Err(e) => log::error!(
                "{} illisible ({reason}) et impossible à sauvegarder ({e}) : annotations réinitialisées",
                self.path.display()
            ),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn data(&self) -> &AnnotationsFile {
        &self.data
    }

    /// Supprime le fichier (absent : sans erreur).
    pub fn delete_file(&self) -> Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    // ------------------------------------------------------------ résolution

    /// Clés annotées (à résoudre en ids auprès de l'index).
    pub fn annotated_keys(&self) -> Vec<String> {
        self.data.messages.keys().cloned().collect()
    }

    /// Clés de position héritées de la v0.2.0 (`seq:<id>`) et leur `id`, à migrer.
    pub fn legacy_position_keys(&self) -> Vec<(String, u64)> {
        self.data
            .messages
            .keys()
            .filter_map(|key| {
                let id = key.strip_prefix(LEGACY_POSITION_KEY_PREFIX)?.parse().ok()?;
                Some((key.clone(), id))
            })
            .collect()
    }

    /// Date de dernière modification du fichier (secondes Unix), s'il existe.
    pub fn file_mtime(&self) -> Option<i64> {
        crate::state::file_signature(&self.path)
            .ok()
            .map(|(_, mtime)| mtime)
    }

    /// Renomme des clés (migration) en une seule écriture ; les annotations d'une clé renommée
    /// sont fusionnées avec celles déjà présentes sous la clé cible. La résolution est oubliée
    /// (reconstruite au prochain accès).
    pub fn rename_keys(&mut self, renames: &[(String, String)]) -> Result<()> {
        let mut next = self.data.clone();
        for (from, to) in renames {
            if from == to {
                continue;
            }
            let Some(refs) = next.messages.remove(from) else {
                continue;
            };
            let target = next.messages.entry(to.clone()).or_default();
            target.tags.extend(refs.tags);
            target.folders.extend(refs.folders);
        }
        next.sanitize();
        self.commit(next)?;
        self.resolution = None;
        Ok(())
    }

    /// Remplace la résolution par `pairs` (`(id, clé)` issus de l'index) ; les clés non
    /// annotées sont ignorées.
    pub fn set_resolution(&mut self, pairs: Vec<(u64, String)>) {
        let mut resolution = Resolution::default();
        resolution.extend(pairs, |key| self.data.messages.contains_key(key));
        self.resolution = Some(resolution);
    }

    /// Ajoute des correspondances (clés nouvellement annotées) à la résolution courante.
    pub fn extend_resolution(&mut self, pairs: Vec<(u64, String)>) {
        let messages = &self.data.messages;
        self.resolution
            .get_or_insert_with(Resolution::default)
            .extend(pairs, |key| messages.contains_key(key));
    }

    /// Oublie la résolution (index retiré ou remplacé).
    pub fn clear_resolution(&mut self) {
        self.resolution = None;
    }

    pub fn is_resolved(&self) -> bool {
        self.resolution.is_some()
    }

    /// Ids résolus portant une clé dont les annotations satisfont `pred`, triés.
    fn ids_where(&self, pred: impl Fn(&MessageRefs) -> bool) -> Vec<u64> {
        let Some(resolution) = &self.resolution else {
            return Vec::new();
        };
        let mut out: Vec<u64> = self
            .data
            .messages
            .iter()
            .filter(|(_, refs)| pred(refs))
            .filter_map(|(key, _)| resolution.key_ids.get(key))
            .flatten()
            .copied()
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Ids (résolus) des messages portant le tag `tag_id`.
    pub fn ids_with_tag(&self, tag_id: &str) -> Vec<u64> {
        self.ids_where(|refs| refs.tags.iter().any(|t| t == tag_id))
    }

    /// Ids (résolus) des messages du dossier `folder_id`.
    pub fn ids_in_folder(&self, folder_id: &str) -> Vec<u64> {
        self.ids_where(|refs| refs.folders.iter().any(|f| f == folder_id))
    }

    pub fn tag_by_name(&self, name: &str) -> Option<&StoredTag> {
        let wanted = name_key(name);
        self.data.tags.iter().find(|t| name_key(&t.name) == wanted)
    }

    pub fn folder_by_name(&self, name: &str) -> Option<&StoredFolder> {
        let wanted = name_key(name);
        self.data
            .folders
            .iter()
            .find(|f| name_key(&f.name) == wanted)
    }

    /// Remplace chaque `Tag`/`Folder` de la requête par l'`IdSet` de ses messages ; un nom
    /// inconnu donne un ensemble vide et un avertissement (retourné).
    pub fn resolve_query(&self, root: &mut Node) -> Vec<String> {
        let mut warnings = Vec::new();
        self.resolve_node(root, &mut warnings);
        warnings
    }

    fn resolve_node(&self, node: &mut Node, warnings: &mut Vec<String>) {
        let replacement = match node {
            Node::And(children) | Node::Or(children) => {
                for child in children {
                    self.resolve_node(child, warnings);
                }
                None
            }
            Node::Not(inner) => {
                self.resolve_node(inner, warnings);
                None
            }
            Node::Tag(name) => Some(match self.tag_by_name(name) {
                Some(tag) => self.ids_with_tag(&tag.id),
                None => {
                    push_unique(warnings, format!("Tag inconnu : \"{name}\""));
                    Vec::new()
                }
            }),
            Node::Folder(name) => Some(match self.folder_by_name(name) {
                Some(folder) => self.ids_in_folder(&folder.id),
                None => {
                    push_unique(warnings, format!("Dossier inconnu : \"{name}\""));
                    Vec::new()
                }
            }),
            _ => None,
        };
        if let Some(ids) = replacement {
            *node = Node::IdSet(ids);
        }
    }

    /// Renseigne `tag_ids` / `folder_ids` (ordre de création) d'un résumé.
    pub fn decorate(&self, summary: &mut MessageSummary) {
        let refs = self
            .resolution
            .as_ref()
            .and_then(|r| r.id_key.get(&summary.id))
            .and_then(|key| self.data.messages.get(key));
        match refs {
            Some(refs) => {
                summary.tag_ids.clone_from(&refs.tags);
                summary.folder_ids.clone_from(&refs.folders);
            }
            None => {
                summary.tag_ids.clear();
                summary.folder_ids.clear();
            }
        }
    }

    /// Vue envoyée au frontend. `count` = messages résolus ; sans résolution (mailbox non
    /// prête), nombre de clés annotées.
    pub fn view(&self, mailbox_id: &str) -> AnnotationsView {
        let mut tag_counts: HashMap<&str, u64> = HashMap::new();
        let mut folder_counts: HashMap<&str, u64> = HashMap::new();
        for (key, refs) in &self.data.messages {
            let n = match &self.resolution {
                Some(r) => r.key_ids.get(key).map_or(0, |ids| ids.len() as u64),
                None => 1,
            };
            if n == 0 {
                continue;
            }
            for tag in &refs.tags {
                *tag_counts.entry(tag.as_str()).or_insert(0) += n;
            }
            for folder in &refs.folders {
                *folder_counts.entry(folder.as_str()).or_insert(0) += n;
            }
        }
        let mut tags: Vec<TagInfo> = self
            .data
            .tags
            .iter()
            .map(|t| TagInfo {
                id: t.id.clone(),
                name: t.name.clone(),
                color: t.color,
                count: tag_counts.get(t.id.as_str()).copied().unwrap_or(0),
            })
            .collect();
        tags.sort_by(|a, b| {
            name_key(&a.name)
                .cmp(&name_key(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut folders: Vec<FolderInfo> = self
            .data
            .folders
            .iter()
            .map(|f| FolderInfo {
                id: f.id.clone(),
                name: f.name.clone(),
                query: f.query.clone(),
                count: folder_counts.get(f.id.as_str()).copied().unwrap_or(0),
                created_at: f.created_at,
            })
            .collect();
        folders.sort_by(|a, b| {
            name_key(&a.name)
                .cmp(&name_key(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        AnnotationsView {
            mailbox_id: mailbox_id.to_string(),
            tags,
            folders,
        }
    }

    // ---------------------------------------------------------- modifications

    /// Écrit `next` puis l'adopte (rien ne change si l'écriture échoue).
    fn commit(&mut self, next: AnnotationsFile) -> Result<()> {
        self.write_file(&next)?;
        self.data = next;
        Ok(())
    }

    /// Écrit `file` atomiquement, en JSON compact (R4 : fichier deux fois plus petit que
    /// indenté, réécrit à chaque modification). Refusé si le fichier existant n'a pas pu être lu.
    fn write_file(&self, file: &AnnotationsFile) -> Result<()> {
        if let Some(e) = &self.load_error {
            return Err(AppError::Other(format!(
                "annotations illisibles ({e}) : modification refusée pour ne pas écraser {}",
                self.path.display()
            )));
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        write_atomic(&self.path, &serde_json::to_vec(file)?)
    }

    /// Modifie en place les listes de tags et de dossiers (sans toucher aux messages), écrit le
    /// fichier, et restaure les listes si l'écriture échoue (pas de copie du store entier, R4).
    fn edit_lists(
        &mut self,
        edit: impl FnOnce(&mut Vec<StoredTag>, &mut Vec<StoredFolder>),
    ) -> Result<()> {
        let saved = (self.data.tags.clone(), self.data.folders.clone());
        edit(&mut self.data.tags, &mut self.data.folders);
        if let Err(e) = self.write_file(&self.data) {
            (self.data.tags, self.data.folders) = saved;
            return Err(e);
        }
        Ok(())
    }

    /// Modifie en place les annotations des clés `keys` (`edit` reçoit des annotations vides
    /// pour une clé non annotée), écrit le fichier, et retourne `(clés nouvellement annotées,
    /// clés vidées)`. Seules les clés modifiées sont sauvegardées et restaurées si l'écriture
    /// échoue : pas de copie du store entier à chaque clic (R4). Rien n'est écrit si rien ne
    /// change.
    fn edit_messages(
        &mut self,
        keys: &[String],
        mut edit: impl FnMut(&mut MessageRefs),
    ) -> Result<(Vec<String>, Vec<String>)> {
        let mut saved: Vec<(String, Option<MessageRefs>)> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let (mut added, mut emptied) = (Vec::new(), Vec::new());
        for key in keys {
            if !seen.insert(key.as_str()) {
                continue;
            }
            let before = self.data.messages.get(key).cloned();
            let mut refs = before.clone().unwrap_or_default();
            edit(&mut refs);
            let unchanged = match &before {
                Some(before) => *before == refs,
                None => refs.is_empty(),
            };
            if unchanged {
                continue;
            }
            if refs.is_empty() {
                self.data.messages.remove(key);
                emptied.push(key.clone());
            } else {
                if before.is_none() {
                    added.push(key.clone());
                }
                self.data.messages.insert(key.clone(), refs);
            }
            saved.push((key.clone(), before));
        }
        if saved.is_empty() {
            return Ok((added, emptied));
        }
        if let Err(e) = self.write_file(&self.data) {
            for (key, before) in saved {
                match before {
                    Some(refs) => self.data.messages.insert(key, refs),
                    None => self.data.messages.remove(&key),
                };
            }
            return Err(e);
        }
        Ok((added, emptied))
    }

    fn tag_index(&self, tag_id: &str) -> Result<usize> {
        self.data
            .tags
            .iter()
            .position(|t| t.id == tag_id)
            .ok_or_else(|| AppError::Other(format!("Tag introuvable : {tag_id}")))
    }

    fn folder_index(&self, folder_id: &str) -> Result<usize> {
        self.data
            .folders
            .iter()
            .position(|f| f.id == folder_id)
            .ok_or_else(|| AppError::Other(format!("Dossier introuvable : {folder_id}")))
    }

    fn check_unique_tag(&self, name: &str, except: Option<&str>) -> Result<()> {
        let wanted = name_key(name);
        if self
            .data
            .tags
            .iter()
            .any(|t| Some(t.id.as_str()) != except && name_key(&t.name) == wanted)
        {
            return Err(AppError::Other(format!(
                "Un tag nommé « {name} » existe déjà"
            )));
        }
        Ok(())
    }

    fn check_unique_folder(&self, name: &str, except: Option<&str>) -> Result<()> {
        let wanted = name_key(name);
        if self
            .data
            .folders
            .iter()
            .any(|f| Some(f.id.as_str()) != except && name_key(&f.name) == wanted)
        {
            return Err(AppError::Other(format!(
                "Un dossier nommé « {name} » existe déjà"
            )));
        }
        Ok(())
    }

    /// Crée un tag ; retourne son id.
    pub fn create_tag(&mut self, name: &str, color: u8) -> Result<String> {
        let name = validate_name(name)?;
        let color = validate_color(color)?;
        self.check_unique_tag(&name, None)?;
        let id = new_id("t", |id| self.data.tags.iter().any(|t| t.id == id));
        let tag = StoredTag {
            id: id.clone(),
            name,
            color,
            created_at: chrono::Utc::now().timestamp(),
        };
        self.edit_lists(|tags, _| tags.push(tag))?;
        Ok(id)
    }

    /// Renomme et/ou recolore un tag (`None` = inchangé).
    pub fn update_tag(
        &mut self,
        tag_id: &str,
        name: Option<&str>,
        color: Option<u8>,
    ) -> Result<()> {
        let index = self.tag_index(tag_id)?;
        let name = name.map(validate_name).transpose()?;
        let color = color.map(validate_color).transpose()?;
        if let Some(name) = &name {
            self.check_unique_tag(name, Some(tag_id))?;
        }
        self.edit_lists(|tags, folders| {
            if let Some(tag) = tags.get_mut(index) {
                if let Some(name) = name {
                    let old = std::mem::replace(&mut tag.name, name);
                    rename_in_folder_queries(folders, AnnotationOperator::Tag, &old, &tag.name);
                }
                if let Some(color) = color {
                    tag.color = color;
                }
            }
        })
    }

    /// Supprime un tag et le retire de tous les messages.
    pub fn delete_tag(&mut self, tag_id: &str) -> Result<()> {
        let index = self.tag_index(tag_id)?;
        let mut next = self.data.clone();
        next.tags.remove(index);
        for refs in next.messages.values_mut() {
            refs.tags.retain(|t| t != tag_id);
        }
        let emptied = drop_empty(&mut next);
        self.commit(next)?;
        self.forget_keys(&emptied);
        Ok(())
    }

    /// Crée un dossier (requête d'origine facultative) ; retourne son id.
    pub fn create_folder(&mut self, name: &str, query: Option<&str>) -> Result<String> {
        let name = validate_name(name)?;
        self.check_unique_folder(&name, None)?;
        let id = new_id("f", |id| self.data.folders.iter().any(|f| f.id == id));
        let folder = StoredFolder {
            id: id.clone(),
            name,
            query: query
                .map(str::trim)
                .filter(|q| !q.is_empty())
                .map(str::to_string),
            created_at: chrono::Utc::now().timestamp(),
        };
        self.edit_lists(|_, folders| folders.push(folder))?;
        Ok(id)
    }

    pub fn rename_folder(&mut self, folder_id: &str, name: &str) -> Result<()> {
        let index = self.folder_index(folder_id)?;
        let name = validate_name(name)?;
        self.check_unique_folder(&name, Some(folder_id))?;
        self.edit_lists(|_, folders| {
            if let Some(folder) = folders.get_mut(index) {
                let old = std::mem::replace(&mut folder.name, name.clone());
                rename_in_folder_queries(folders, AnnotationOperator::Folder, &old, &name);
            }
        })
    }

    /// Supprime un dossier et le retire de tous les messages.
    pub fn delete_folder(&mut self, folder_id: &str) -> Result<()> {
        let index = self.folder_index(folder_id)?;
        let mut next = self.data.clone();
        next.folders.remove(index);
        for refs in next.messages.values_mut() {
            refs.folders.retain(|f| f != folder_id);
        }
        let emptied = drop_empty(&mut next);
        self.commit(next)?;
        self.forget_keys(&emptied);
        Ok(())
    }

    /// Ajoute (`add`) puis retire (`remove`) des tags sur les clés `keys`. Tag inconnu → erreur
    /// (rien n'est modifié). Retourne les clés nouvellement annotées (à résoudre).
    pub fn set_tags(
        &mut self,
        keys: &[String],
        add: &[String],
        remove: &[String],
    ) -> Result<Vec<String>> {
        for tag in add.iter().chain(remove) {
            self.tag_index(tag)?;
        }
        let rank = rank_of(self.data.tags.iter().map(|t| t.id.as_str()));
        let (added, emptied) = self.edit_messages(keys, |refs| {
            refs.tags.extend(add.iter().cloned());
            refs.tags.retain(|t| !remove.contains(t));
            normalize_refs(&mut refs.tags, &rank);
        })?;
        self.forget_keys(&emptied);
        Ok(added)
    }

    /// Ajoute les clés `keys` au dossier (idempotent). Retourne les clés nouvellement annotées.
    pub fn add_to_folder(&mut self, folder_id: &str, keys: &[String]) -> Result<Vec<String>> {
        self.folder_index(folder_id)?;
        let rank = rank_of(self.data.folders.iter().map(|f| f.id.as_str()));
        let (added, _) = self.edit_messages(keys, |refs| {
            if !refs.folders.iter().any(|f| f == folder_id) {
                refs.folders.push(folder_id.to_string());
                normalize_refs(&mut refs.folders, &rank);
            }
        })?;
        Ok(added)
    }

    /// Retire les clés `keys` du dossier (idempotent).
    pub fn remove_from_folder(&mut self, folder_id: &str, keys: &[String]) -> Result<()> {
        self.folder_index(folder_id)?;
        let (_, emptied) = self.edit_messages(keys, |refs| {
            refs.folders.retain(|f| f != folder_id);
        })?;
        self.forget_keys(&emptied);
        Ok(())
    }

    fn forget_keys(&mut self, keys: &[String]) {
        if let Some(resolution) = &mut self.resolution {
            for key in keys {
                resolution.remove_key(key);
            }
        }
    }
}

/// Réécrit, dans les requêtes mémorisées des dossiers, les termes `tag:`/`folder:` qui
/// désignent `old` (renommé en `new`), pour que « Relancer la recherche d'origine » reste juste.
fn rename_in_folder_queries(
    folders: &mut [StoredFolder],
    operator: AnnotationOperator,
    old: &str,
    new: &str,
) {
    if old == new {
        return;
    }
    for folder in folders {
        if let Some(rewritten) = folder
            .query
            .as_deref()
            .and_then(|query| rename_annotation_term(query, operator, old, new))
        {
            folder.query = Some(rewritten);
        }
    }
}

/// Retire les clés sans plus aucune annotation ; retourne ces clés.
fn drop_empty(file: &mut AnnotationsFile) -> Vec<String> {
    let emptied: Vec<String> = file
        .messages
        .iter()
        .filter(|(_, refs)| refs.is_empty())
        .map(|(key, _)| key.clone())
        .collect();
    for key in &emptied {
        file.messages.remove(key);
    }
    emptied
}

fn push_unique(out: &mut Vec<String>, message: String) {
    if !out.contains(&message) {
        out.push(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &tempfile::TempDir) -> AnnotationStore {
        AnnotationStore::load(AnnotationStore::path_for(dir.path(), "0123456789abcdef"))
    }

    fn on_disk(store: &AnnotationStore) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(store.path()).expect("read")).expect("json")
    }

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|k| k.to_string()).collect()
    }

    fn summary(id: u64) -> MessageSummary {
        MessageSummary {
            id,
            message_id: None,
            thread_id: String::new(),
            date: None,
            from: Vec::new(),
            to: Vec::new(),
            cc: Vec::new(),
            subject: String::new(),
            preview: String::new(),
            snippet: None,
            has_attachment: false,
            attachment_count: 0,
            attachment_names: Vec::new(),
            labels: Vec::new(),
            size: 0,
            tag_ids: vec!["stale".into()],
            folder_ids: vec!["stale".into()],
        }
    }

    #[test]
    fn missing_file_gives_an_empty_store_without_writing() {
        let dir = tempfile::tempdir().expect("tmp");
        let s = store(&dir);
        assert_eq!(s.data(), &AnnotationsFile::default());
        assert!(!s.path().exists());
        let view = s.view("0123456789abcdef");
        assert_eq!(view.mailbox_id, "0123456789abcdef");
        assert!(view.tags.is_empty() && view.folders.is_empty());
    }

    #[test]
    fn create_tag_persists_in_the_documented_format() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let id = s.create_tag("  Client Atlas ", 11).expect("create");
        assert!(id.starts_with("t_") && id.len() == 8, "{id}");
        let json = on_disk(&s);
        assert_eq!(json["version"], 1);
        assert_eq!(json["tags"][0]["id"], id.as_str());
        assert_eq!(json["tags"][0]["name"], "Client Atlas");
        assert_eq!(json["tags"][0]["color"], 11);
        assert!(json["tags"][0]["created_at"].as_i64().unwrap_or(0) > 0);
        assert_eq!(json["folders"], serde_json::json!([]));
        assert_eq!(json["messages"], serde_json::json!({}));
        // Rechargement : identique.
        let again = store(&dir);
        assert_eq!(again.data(), s.data());
        assert_eq!(
            again.path(),
            dir.path().join("annotations/0123456789abcdef.json")
        );
    }

    #[test]
    fn names_are_validated() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        for bad in ["", "   ", "a\"b", "« x »", "tab\there", &"x".repeat(61)] {
            let err = s.create_tag(bad, 0).expect_err(bad);
            assert_eq!(err.kind(), "other");
        }
        assert!(
            s.create_tag(&"é".repeat(60), 0).is_ok(),
            "60 caractères (multi-octets)"
        );
        assert!(s.create_folder("", None).is_err());
        assert!(s.create_folder(&"x".repeat(61), None).is_err());
        assert_eq!(s.data().tags.len(), 1);
    }

    #[test]
    fn names_are_unique_case_insensitively_per_kind() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        s.create_tag("Urgent", 0).expect("tag");
        let err = s.create_tag(" URGENT ", 3).expect_err("doublon");
        assert!(err.to_string().contains("existe déjà"), "{err}");
        // Même nom pour un dossier : autorisé (espaces de noms distincts).
        let folder = s.create_folder("urgent", None).expect("folder");
        assert!(s.create_folder("Urgent", None).is_err());
        let other = s.create_folder("Autre", None).expect("folder");
        assert!(s.rename_folder(&other, "URGENT").is_err());
        s.rename_folder(&folder, "Urgent")
            .expect("même dossier, autre casse");
    }

    #[test]
    fn colors_must_be_in_the_palette() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        assert!(s.create_tag("a", 15).is_ok());
        assert!(s.create_tag("b", TAG_COLOR_COUNT).is_err());
        let id = s.data().tags[0].id.clone();
        assert!(s.update_tag(&id, None, Some(16)).is_err());
    }

    #[test]
    fn update_tag_changes_only_given_fields() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let a = s.create_tag("Alpha", 1).expect("a");
        s.create_tag("Beta", 2).expect("b");
        s.update_tag(&a, None, Some(9)).expect("color");
        assert_eq!(
            (s.data().tags[0].name.as_str(), s.data().tags[0].color),
            ("Alpha", 9)
        );
        s.update_tag(&a, Some("ALPHA"), None)
            .expect("même tag, autre casse");
        assert_eq!(
            (s.data().tags[0].name.as_str(), s.data().tags[0].color),
            ("ALPHA", 9)
        );
        assert!(s.update_tag(&a, Some("beta"), None).is_err());
        assert!(s.update_tag("t_nope", Some("x"), None).is_err());
        assert_eq!(store(&dir).data(), s.data());
    }

    #[test]
    fn renaming_rewrites_the_stored_queries_of_folders() {
        // R3 : « Relancer la recherche d'origine » doit rester juste après un renommage.
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("Traité", 0).expect("tag");
        let docs = s.create_folder("Docs", None).expect("docs");
        let todo = s.create_folder("A faire", Some("-tag:Traité from:x")).expect("todo");
        let mixed = s
            .create_folder("Mixte", Some("(tag:\"traité\" OR folder:Docs) subject:\"tag:Traité\""))
            .expect("mixed");
        let other = s.create_folder("Autre", Some("tag:Traitement")).expect("other");
        let query_of = |s: &AnnotationStore, id: &str| {
            s.data()
                .folders
                .iter()
                .find(|f| f.id == id)
                .and_then(|f| f.query.clone())
        };

        s.update_tag(&t, None, Some(3)).expect("couleur seule");
        assert_eq!(query_of(&s, &todo).as_deref(), Some("-tag:Traité from:x"));
        s.update_tag(&t, Some("Fait"), None).expect("rename tag");
        assert_eq!(query_of(&s, &todo).as_deref(), Some("-tag:\"Fait\" from:x"));
        assert_eq!(
            query_of(&s, &mixed).as_deref(),
            Some("(tag:\"Fait\" OR folder:Docs) subject:\"tag:Traité\"")
        );
        assert_eq!(query_of(&s, &other).as_deref(), Some("tag:Traitement"));
        assert_eq!(query_of(&s, &docs), None);

        s.rename_folder(&docs, "Documents 2026").expect("rename folder");
        assert_eq!(
            query_of(&s, &mixed).as_deref(),
            Some("(tag:\"Fait\" OR folder:\"Documents 2026\") subject:\"tag:Traité\"")
        );
        // Persisté dans la même écriture ; la vue renvoyée au frontend suit.
        assert_eq!(store(&dir).data(), s.data());
        let view = s.view("m");
        let todo_view = view.folders.iter().find(|f| f.id == todo).expect("todo");
        assert_eq!(todo_view.query.as_deref(), Some("-tag:\"Fait\" from:x"));
    }

    #[test]
    fn delete_tag_and_folder_remove_their_references() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t1 = s.create_tag("T1", 0).expect("t1");
        let t2 = s.create_tag("T2", 1).expect("t2");
        let f = s.create_folder("F", Some("from:x")).expect("f");
        s.set_tags(&keys(&["mid:a", "mid:b"]), &[t1.clone(), t2.clone()], &[])
            .expect("tags");
        s.add_to_folder(&f, &keys(&["mid:b", "seq:3"]))
            .expect("folder");
        s.set_resolution(vec![
            (1, "mid:a".into()),
            (2, "mid:b".into()),
            (3, "seq:3".into()),
        ]);

        s.delete_tag(&t1).expect("delete t1");
        assert_eq!(s.data().messages["mid:a"].tags, vec![t2.clone()]);
        s.delete_tag(&t2).expect("delete t2");
        // mid:a n'a plus rien : retiré du fichier et de la résolution.
        assert!(!s.data().messages.contains_key("mid:a"));
        assert_eq!(s.data().messages["mid:b"].folders, vec![f.clone()]);
        let mut m = summary(1);
        s.decorate(&mut m);
        assert!(m.tag_ids.is_empty());

        s.delete_folder(&f).expect("delete folder");
        assert!(s.data().messages.is_empty());
        assert!(s.delete_folder(&f).is_err());
        assert!(s.delete_tag(&t1).is_err());
        let json = on_disk(&s);
        assert_eq!(json["messages"], serde_json::json!({}));
        assert_eq!(json["tags"], serde_json::json!([]));
    }

    #[test]
    fn folder_query_is_trimmed_and_optional() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let a = s
            .create_folder("A", Some("  label:Factures after:2026 "))
            .expect("a");
        s.create_folder("B", Some("   ")).expect("b");
        s.create_folder("C", None).expect("c");
        assert!(a.starts_with("f_"));
        let view = s.view("m");
        let queries: Vec<Option<&str>> = view.folders.iter().map(|f| f.query.as_deref()).collect();
        assert_eq!(queries, vec![Some("label:Factures after:2026"), None, None]);
        assert!(view.folders.iter().all(|f| f.created_at > 0));
    }

    #[test]
    fn set_tags_adds_removes_and_rejects_unknown_tags_atomically() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t1 = s.create_tag("T1", 0).expect("t1");
        let t2 = s.create_tag("T2", 1).expect("t2");
        let added = s
            .set_tags(&keys(&["mid:a", "seq:4"]), std::slice::from_ref(&t1), &[])
            .expect("add");
        assert_eq!(added, keys(&["mid:a", "seq:4"]));
        let before = s.data().clone();
        assert!(
            s.set_tags(&keys(&["mid:a"]), &["t_unknown".into()], &[])
                .is_err()
        );
        assert!(
            s.set_tags(&keys(&["mid:a"]), &[], &["t_unknown".into()])
                .is_err()
        );
        assert_eq!(s.data(), &before);
        assert_eq!(store(&dir).data(), &before);
        // Ajout + retrait dans le même appel ; retrait sur une clé non annotée : sans effet.
        let added = s
            .set_tags(
                &keys(&["mid:a", "mid:new"]),
                std::slice::from_ref(&t2),
                std::slice::from_ref(&t1),
            )
            .expect("mixed");
        assert_eq!(added, keys(&["mid:new"]));
        assert_eq!(s.data().messages["mid:a"].tags, vec![t2.clone()]);
        s.set_tags(&keys(&["mid:other"]), &[], std::slice::from_ref(&t1))
            .expect("noop");
        assert!(!s.data().messages.contains_key("mid:other"));
        s.set_tags(&keys(&["seq:4"]), &[], std::slice::from_ref(&t1))
            .expect("remove last");
        assert!(!s.data().messages.contains_key("seq:4"));
    }

    #[test]
    fn references_follow_creation_order() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let z = s.create_tag("Zèbre", 0).expect("z");
        let a = s.create_tag("Abeille", 1).expect("a");
        s.set_tags(&keys(&["mid:x"]), std::slice::from_ref(&a), &[])
            .expect("a");
        s.set_tags(&keys(&["mid:x"]), &[z.clone(), a.clone()], &[])
            .expect("z");
        assert_eq!(s.data().messages["mid:x"].tags, vec![z.clone(), a.clone()]);
        s.set_resolution(vec![(5, "mid:x".into())]);
        let mut m = summary(5);
        s.decorate(&mut m);
        assert_eq!(m.tag_ids, vec![z, a]);
        assert!(m.folder_ids.is_empty());
        // Vue : triée par nom (casse ignorée), pas par création.
        let names: Vec<String> = s.view("m").tags.into_iter().map(|t| t.name).collect();
        assert_eq!(names, vec!["Abeille".to_string(), "Zèbre".to_string()]);
    }

    #[test]
    fn folder_membership_is_idempotent() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let f = s.create_folder("F", None).expect("f");
        assert_eq!(
            s.add_to_folder(&f, &keys(&["mid:a"])).expect("1"),
            keys(&["mid:a"])
        );
        assert!(
            s.add_to_folder(&f, &keys(&["mid:a"]))
                .expect("2")
                .is_empty()
        );
        assert_eq!(s.data().messages["mid:a"].folders, vec![f.clone()]);
        s.remove_from_folder(&f, &keys(&["mid:a", "mid:never"]))
            .expect("rm");
        s.remove_from_folder(&f, &keys(&["mid:a"]))
            .expect("rm again");
        assert!(s.data().messages.is_empty());
        assert!(s.add_to_folder("f_nope", &keys(&["mid:a"])).is_err());
        assert!(s.remove_from_folder("f_nope", &keys(&["mid:a"])).is_err());
    }

    #[test]
    fn counts_use_resolved_messages() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("T", 0).expect("t");
        let f = s.create_folder("F", None).expect("f");
        s.set_tags(
            &keys(&["mid:dup", "mid:gone", "seq:7"]),
            std::slice::from_ref(&t),
            &[],
        )
        .expect("tags");
        s.add_to_folder(&f, &keys(&["mid:dup"])).expect("folder");
        // Sans résolution (mailbox non prête) : une unité par clé.
        assert_eq!(s.view("m").tags[0].count, 3);
        // Message-ID dupliqué → 2 messages ; clé introuvable → non comptée.
        s.set_resolution(vec![
            (1, "mid:dup".into()),
            (9, "mid:dup".into()),
            (7, "seq:7".into()),
            (8, "mid:not-annotated".into()),
        ]);
        let view = s.view("m");
        assert_eq!(view.tags[0].count, 3);
        assert_eq!(view.folders[0].count, 2);
        assert_eq!(s.ids_with_tag(&t), vec![1, 7, 9]);
        assert_eq!(s.ids_in_folder(&f), vec![1, 9]);
        let mut m = summary(9);
        s.decorate(&mut m);
        assert_eq!(
            (m.tag_ids, m.folder_ids),
            (vec![t.clone()], vec![f.clone()])
        );
        let mut unannotated = summary(8);
        s.decorate(&mut unannotated);
        assert!(unannotated.tag_ids.is_empty() && unannotated.folder_ids.is_empty());
        // Nouvelle clé résolue incrémentalement.
        s.set_tags(&keys(&["mid:late"]), std::slice::from_ref(&t), &[])
            .expect("late");
        s.extend_resolution(vec![(20, "mid:late".into())]);
        assert_eq!(s.view("m").tags[0].count, 4);
        s.clear_resolution();
        assert!(!s.is_resolved());
        assert!(s.ids_with_tag(&t).is_empty());
    }

    #[test]
    fn resolving_many_duplicate_message_ids_is_linear() {
        // SEC2-3 : 100 000 messages partageant un Message-ID (mbox forgé, envoi en masse).
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("T", 0).expect("t");
        s.set_tags(&keys(&["mid:dup"]), std::slice::from_ref(&t), &[])
            .expect("tag");
        let pairs: Vec<(u64, String)> = (0..100_000u64).map(|id| (id, "mid:dup".into())).collect();
        let start = std::time::Instant::now();
        s.set_resolution(pairs.clone());
        s.extend_resolution(pairs);
        let elapsed = start.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(2), "{elapsed:?}");
        assert_eq!(s.view("m").tags[0].count, 100_000);
        assert_eq!(s.ids_with_tag(&t).len(), 100_000);
    }

    #[test]
    fn resolve_query_replaces_tags_and_folders_by_id_sets() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("Client Atlas", 0).expect("t");
        let f = s.create_folder("Factures", None).expect("f");
        s.set_tags(&keys(&["mid:a"]), &[t], &[]).expect("tag");
        s.add_to_folder(&f, &keys(&["mid:b"])).expect("folder");
        s.set_resolution(vec![(3, "mid:a".into()), (4, "mid:b".into())]);

        let mut root =
            crate::query::parse("tag:\"client atlas\" -folder:FACTURES OR tag:Inconnu").root;
        let warnings = s.resolve_query(&mut root);
        assert_eq!(warnings, vec!["Tag inconnu : \"Inconnu\"".to_string()]);
        assert_eq!(
            root.to_string(),
            "(and ids[3] (or (and ALL (not ids[4])) ids[]))"
        );
        let mut folder = Node::Folder("Nulle part".into());
        assert_eq!(
            s.resolve_query(&mut folder),
            vec!["Dossier inconnu : \"Nulle part\"".to_string()]
        );
        assert_eq!(folder, Node::IdSet(Vec::new()));
        let mut plain = crate::query::parse("from:alice").root;
        assert!(s.resolve_query(&mut plain).is_empty());
        assert_eq!(plain.to_string(), "from:alice");
    }

    #[test]
    fn corrupt_or_unknown_version_file_is_set_aside() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = AnnotationStore::path_for(dir.path(), "0123456789abcdef");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, b"{not json").expect("write");
        let mut s = AnnotationStore::load(path.clone());
        assert!(s.data().tags.is_empty());
        assert!(!path.exists(), "fichier corrompu renommé");
        let backups = |dir: &Path| -> Vec<String> {
            std::fs::read_dir(dir)
                .expect("ls")
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("0123456789abcdef.json.bak-"))
                .collect()
        };
        let parent = path.parent().expect("parent").to_path_buf();
        assert_eq!(backups(&parent).len(), 1);
        assert_eq!(
            std::fs::read(parent.join(&backups(&parent)[0])).expect("bak"),
            b"{not json"
        );
        // Reprise normale.
        s.create_tag("Après", 0).expect("create");
        assert_eq!(store(&dir).data().tags.len(), 1);

        std::fs::write(&path, br#"{"version": 99, "tags": []}"#).expect("write");
        let s = AnnotationStore::load(path.clone());
        assert!(s.data().tags.is_empty());
        assert_eq!(backups(&parent).len(), 2, "seconde sauvegarde distincte");
    }

    #[test]
    fn loading_repairs_inconsistent_content() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = AnnotationStore::path_for(dir.path(), "0123456789abcdef");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let json = serde_json::json!({
            "version": 1,
            "tags": [
                {"id": "t_b", "name": "B", "color": 99, "created_at": 1},
                {"id": "t_a", "name": "A", "color": 2},
                {"id": "t_b", "name": "Doublon", "color": 1},
            ],
            "folders": [{"id": "f_1", "name": "F"}],
            "messages": {
                "mid:x": {"tags": ["t_a", "t_ghost", "t_b", "t_a"], "folders": ["f_ghost"]},
                "mid:y": {"tags": ["t_ghost"]},
                "seq:2": {"folders": ["f_1"]}
            }
        });
        std::fs::write(&path, json.to_string()).expect("write");
        let s = AnnotationStore::load(path);
        let data = s.data();
        assert_eq!(data.tags.len(), 2);
        assert_eq!(data.tags[0].color, 0, "couleur hors palette ramenée à 0");
        assert_eq!(data.messages["mid:x"].tags, keys(&["t_b", "t_a"]));
        assert!(data.messages["mid:x"].folders.is_empty());
        assert!(!data.messages.contains_key("mid:y"));
        assert_eq!(data.messages["seq:2"].folders, keys(&["f_1"]));
    }

    #[test]
    fn unreadable_file_is_never_overwritten() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = AnnotationStore::path_for(dir.path(), "0123456789abcdef");
        // Un dossier à la place du fichier : lecture en échec (ni absent ni corrompu).
        std::fs::create_dir_all(&path).expect("mkdir");
        let mut s = AnnotationStore::load(path.clone());
        let err = s.create_tag("x", 0).expect_err("refusé");
        assert!(err.to_string().contains("illisibles"), "{err}");
        assert!(path.is_dir());
        assert!(s.data().tags.is_empty());
    }

    #[test]
    fn failed_write_leaves_the_store_unchanged() {
        let dir = tempfile::tempdir().expect("tmp");
        // Le dossier parent est un fichier : création impossible.
        std::fs::write(dir.path().join(ANNOTATIONS_DIR), b"x").expect("write");
        let mut s = store(&dir);
        assert!(s.create_tag("x", 0).is_err());
        assert!(s.data().tags.is_empty());
    }

    #[test]
    fn file_is_compact_and_unchanged_assignments_are_not_rewritten() {
        // R4 : JSON compact ; une assignation sans effet ne réécrit pas le fichier.
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("T", 0).expect("t");
        let f = s.create_folder("F", None).expect("f");
        s.set_tags(&keys(&["mid:a", "mid:b"]), std::slice::from_ref(&t), &[])
            .expect("tags");
        s.add_to_folder(&f, &keys(&["mid:a"])).expect("folder");
        let bytes = std::fs::read(s.path()).expect("read");
        assert!(!bytes.contains(&b'\n'), "JSON compact attendu");
        assert_eq!(store(&dir).data(), s.data());
        std::fs::remove_file(s.path()).expect("rm");
        s.set_tags(&keys(&["mid:a"]), std::slice::from_ref(&t), &[])
            .expect("déjà taggé");
        s.add_to_folder(&f, &keys(&["mid:a"])).expect("déjà dans le dossier");
        s.remove_from_folder(&f, &keys(&["mid:zz"])).expect("absent");
        assert!(!s.path().exists(), "aucune écriture pour une assignation sans effet");
    }

    #[cfg(unix)]
    #[test]
    fn failed_assignment_write_restores_only_the_touched_keys() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t = s.create_tag("T", 0).expect("t");
        let f = s.create_folder("F", None).expect("f");
        s.set_tags(&keys(&["mid:a", "mid:b"]), std::slice::from_ref(&t), &[])
            .expect("tags");
        s.set_resolution(vec![(1, "mid:a".into()), (2, "mid:b".into())]);
        let before = s.data().clone();
        let parent = s.path().parent().expect("parent").to_path_buf();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).expect("chmod");
        let writable = std::fs::File::create(parent.join("probe")).is_ok();
        if !writable {
            assert!(s.set_tags(&keys(&["mid:a", "mid:new"]), &[], std::slice::from_ref(&t)).is_err());
            assert!(s.add_to_folder(&f, &keys(&["mid:b", "mid:c"])).is_err());
            assert!(s.remove_from_folder(&f, &keys(&["mid:b"])).is_ok(), "sans effet : pas d'écriture");
            assert!(s.create_tag("U", 2).is_err());
            assert!(s.update_tag(&t, Some("Renommé"), Some(4)).is_err());
            assert!(s.create_folder("G", Some("tag:T")).is_err());
            assert!(s.rename_folder(&f, "F2").is_err());
            assert_eq!(s.data(), &before);
            assert_eq!(s.ids_with_tag(&t), vec![1, 2]);
        }
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(store(&dir).data(), &before);
    }

    #[test]
    fn generated_ids_are_unique_and_prefixed() {
        let mut seen = HashSet::new();
        for _ in 0..2_000 {
            let id = new_id("t", |id| seen.contains(id));
            assert!(id.starts_with("t_"));
            assert!(id[2..].bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(seen.insert(id));
        }
        // Collisions systématiques sur 6 hex : bascule sur 16 hex.
        let long = new_id("f", |id| id.len() == 8);
        assert_eq!(long.len(), 18);
    }

    #[test]
    fn delete_file_is_idempotent() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        s.create_tag("x", 0).expect("create");
        assert!(s.path().is_file());
        s.delete_file().expect("delete");
        assert!(!s.path().exists());
        s.delete_file().expect("again");
    }

    fn parsed(message_id: Option<&str>, subject: &str, body: &str) -> ParsedMessage {
        ParsedMessage {
            message_id: message_id.map(str::to_string),
            subject: Some(subject.to_string()),
            date_raw: Some("Mon, 1 Jan 2024 00:00:00 +0000".into()),
            from: vec![crate::mbox::Address {
                name: Some("Alice".into()),
                address: Some("a@b.c".into()),
            }],
            text_body: Some(body.to_string()),
            ..ParsedMessage::default()
        }
    }

    #[test]
    fn message_key_prefers_message_id() {
        let key = |mid: Option<&str>| message_key(&parsed(mid, "S", "corps"));
        assert_eq!(key(Some(" ABC@x.fr ")), "mid:abc@x.fr");
        // Casse ASCII seulement : la clé est identique à celle indexée (champ `message_key`).
        assert_eq!(key(Some("<Ab@X>")), "mid:<ab@x>");
        // Sans Message-ID exploitable : clé de contenu, quelle que soit la raison.
        let content = content_key(&parsed(None, "S", "corps"));
        assert!(content.starts_with("h:") && content.len() == 34, "{content}");
        assert!(content[2..].bytes().all(|b| b.is_ascii_hexdigit()));
        let huge = "a".repeat(MAX_MESSAGE_ID_KEY_BYTES + 1);
        for absent in [None, Some(""), Some("   "), Some(huge.as_str())] {
            assert_eq!(key(absent), content, "{absent:?}");
        }
    }

    #[test]
    fn content_key_ignores_position_status_headers_and_line_endings() {
        // ANN-R1 : la clé ne dépend ni de la position, ni des en-têtes réécrits par les clients.
        let base = parsed(None, "Brouillon A", "ligne 1\nligne 2\n");
        let key = content_key(&base);
        let mut rewritten = base.clone();
        rewritten.size += 40;
        rewritten.headers.push(crate::mbox::Header {
            name: "X-Mozilla-Status".into(),
            value: "0001".into(),
        });
        rewritten.labels.push("Lus".into());
        rewritten.date = Some(1);
        rewritten.text_body = Some("ligne 1\r\nligne 2\r\n".into());
        assert_eq!(content_key(&rewritten), key);
        // Contenu différent : clé différente.
        for other in [
            parsed(None, "Brouillon B", "ligne 1\nligne 2\n"),
            parsed(None, "Brouillon A", "ligne 1\nautre\n"),
            ParsedMessage {
                date_raw: Some("Tue, 2 Jan 2024 00:00:00 +0000".into()),
                ..base.clone()
            },
            ParsedMessage {
                to: vec![crate::mbox::Address {
                    name: None,
                    address: Some("x@y.z".into()),
                }],
                ..base.clone()
            },
        ] {
            assert_ne!(content_key(&other), key);
        }
        // Champs adjacents non confondus (« ab » + « c » ≠ « a » + « bc »).
        let a = ParsedMessage {
            subject: Some("ab".into()),
            text_body: Some("c".into()),
            ..ParsedMessage::default()
        };
        let b = ParsedMessage {
            subject: Some("a".into()),
            text_body: Some("bc".into()),
            ..ParsedMessage::default()
        };
        assert_ne!(content_key(&a), content_key(&b));
    }

    #[test]
    fn rename_keys_merges_into_existing_targets() {
        let dir = tempfile::tempdir().expect("tmp");
        let mut s = store(&dir);
        let t1 = s.create_tag("T1", 0).expect("t1");
        let t2 = s.create_tag("T2", 1).expect("t2");
        let f = s.create_folder("F", None).expect("f");
        s.set_tags(&keys(&["seq:1"]), std::slice::from_ref(&t2), &[])
            .expect("seq1");
        s.add_to_folder(&f, &keys(&["seq:1", "seq:7"])).expect("seq");
        s.set_tags(&keys(&["h:aa"]), std::slice::from_ref(&t1), &[])
            .expect("h");
        s.set_tags(&keys(&["seq:x", "mid:seq:3"]), std::slice::from_ref(&t1), &[])
            .expect("autres");
        let mut legacy = s.legacy_position_keys();
        legacy.sort();
        assert_eq!(legacy, vec![("seq:1".to_string(), 1), ("seq:7".to_string(), 7)]);
        s.set_resolution(vec![(1, "seq:1".into())]);
        s.rename_keys(&[
            ("seq:1".into(), "h:aa".into()),
            ("seq:7".into(), "orphan:seq:7".into()),
        ])
        .expect("rename");
        assert!(!s.is_resolved(), "résolution à reconstruire");
        let data = s.data();
        assert!(!data.messages.contains_key("seq:1"));
        assert_eq!(data.messages["h:aa"].tags, vec![t1.clone(), t2.clone()]);
        assert_eq!(data.messages["h:aa"].folders, vec![f.clone()]);
        assert_eq!(data.messages["orphan:seq:7"].folders, vec![f.clone()]);
        assert!(s.legacy_position_keys().is_empty());
        assert_eq!(store(&dir).data(), s.data());
        assert!(s.file_mtime().is_some());
    }
}
