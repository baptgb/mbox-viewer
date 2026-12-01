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
use crate::query::Node;
use crate::state::write_json_atomic;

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
/// au-delà, la clé `seq:<id>` est utilisée (un terme d'index est borné à ~64 Ko).
pub const MAX_MESSAGE_ID_KEY_BYTES: usize = 998;

/// Clé stable d'un message : `mid:<message_id>` si présent, sinon `seq:<id>`.
pub fn message_key(message_id: Option<&str>, id: u64) -> String {
    match message_id
        .map(str::trim)
        .filter(|m| !m.is_empty() && m.len() <= MAX_MESSAGE_ID_KEY_BYTES)
    {
        Some(mid) => format!("mid:{}", mid.to_ascii_lowercase()),
        None => format!("seq:{id}"),
    }
}

// ---------------------------------------------------------------------------------------------
// Fichier persistant

/// Sous-dossier de `app_local_data_dir` contenant un fichier `<mailbox_id>.json` par mailbox.
pub const ANNOTATIONS_DIR: &str = "annotations";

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
    fn insert(&mut self, id: u64, key: String) {
        let ids = self.key_ids.entry(key.clone()).or_default();
        if !ids.contains(&id) {
            ids.push(id);
            ids.sort_unstable();
        }
        self.id_key.insert(id, key);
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

    /// Remplace la résolution par `pairs` (`(id, clé)` issus de l'index) ; les clés non
    /// annotées sont ignorées.
    pub fn set_resolution(&mut self, pairs: Vec<(u64, String)>) {
        let mut resolution = Resolution::default();
        for (id, key) in pairs {
            if self.data.messages.contains_key(&key) {
                resolution.insert(id, key);
            }
        }
        self.resolution = Some(resolution);
    }

    /// Ajoute des correspondances (clés nouvellement annotées) à la résolution courante.
    pub fn extend_resolution(&mut self, pairs: Vec<(u64, String)>) {
        let resolution = self.resolution.get_or_insert_with(Resolution::default);
        for (id, key) in pairs {
            if self.data.messages.contains_key(&key) {
                resolution.insert(id, key);
            }
        }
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
        if let Some(e) = &self.load_error {
            return Err(AppError::Other(format!(
                "annotations illisibles ({e}) : modification refusée pour ne pas écraser {}",
                self.path.display()
            )));
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        write_json_atomic(&self.path, &next)?;
        self.data = next;
        Ok(())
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
        let mut next = self.data.clone();
        next.tags.push(StoredTag {
            id: id.clone(),
            name,
            color,
            created_at: chrono::Utc::now().timestamp(),
        });
        self.commit(next)?;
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
        let mut next = self.data.clone();
        if let Some(tag) = next.tags.get_mut(index) {
            if let Some(name) = name {
                tag.name = name;
            }
            if let Some(color) = color {
                tag.color = color;
            }
        }
        self.commit(next)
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
        let mut next = self.data.clone();
        next.folders.push(StoredFolder {
            id: id.clone(),
            name,
            query: query
                .map(str::trim)
                .filter(|q| !q.is_empty())
                .map(str::to_string),
            created_at: chrono::Utc::now().timestamp(),
        });
        self.commit(next)?;
        Ok(id)
    }

    pub fn rename_folder(&mut self, folder_id: &str, name: &str) -> Result<()> {
        let index = self.folder_index(folder_id)?;
        let name = validate_name(name)?;
        self.check_unique_folder(&name, Some(folder_id))?;
        let mut next = self.data.clone();
        if let Some(folder) = next.folders.get_mut(index) {
            folder.name = name;
        }
        self.commit(next)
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
        let mut next = self.data.clone();
        let mut added_keys = Vec::new();
        for key in keys {
            let existed = next.messages.contains_key(key);
            if !existed && add.is_empty() {
                continue;
            }
            let refs = next.messages.entry(key.clone()).or_default();
            refs.tags.extend(add.iter().cloned());
            refs.tags.retain(|t| !remove.contains(t));
            normalize_refs(&mut refs.tags, &rank);
            if !existed && !refs.is_empty() {
                added_keys.push(key.clone());
            }
        }
        let emptied = drop_empty(&mut next);
        self.commit(next)?;
        self.forget_keys(&emptied);
        Ok(added_keys)
    }

    /// Ajoute les clés `keys` au dossier (idempotent). Retourne les clés nouvellement annotées.
    pub fn add_to_folder(&mut self, folder_id: &str, keys: &[String]) -> Result<Vec<String>> {
        self.folder_index(folder_id)?;
        let rank = rank_of(self.data.folders.iter().map(|f| f.id.as_str()));
        let mut next = self.data.clone();
        let mut added_keys = Vec::new();
        for key in keys {
            let existed = next.messages.contains_key(key);
            let refs = next.messages.entry(key.clone()).or_default();
            if !refs.folders.iter().any(|f| f == folder_id) {
                refs.folders.push(folder_id.to_string());
                normalize_refs(&mut refs.folders, &rank);
            }
            if !existed {
                added_keys.push(key.clone());
            }
        }
        self.commit(next)?;
        Ok(added_keys)
    }

    /// Retire les clés `keys` du dossier (idempotent).
    pub fn remove_from_folder(&mut self, folder_id: &str, keys: &[String]) -> Result<()> {
        self.folder_index(folder_id)?;
        let mut next = self.data.clone();
        for key in keys {
            if let Some(refs) = next.messages.get_mut(key) {
                refs.folders.retain(|f| f != folder_id);
            }
        }
        let emptied = drop_empty(&mut next);
        self.commit(next)?;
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

    #[test]
    fn message_key_prefers_message_id() {
        assert_eq!(message_key(Some(" ABC@x.fr "), 7), "mid:abc@x.fr");
        assert_eq!(message_key(Some(""), 7), "seq:7");
        assert_eq!(message_key(None, 7), "seq:7");
        // Casse ASCII seulement : la clé est identique à celle indexée (champ `message_key`).
        assert_eq!(message_key(Some("<Ab@X>"), 1), "mid:<ab@x>");
        assert_eq!(message_key(Some("   "), 3), "seq:3");
        let huge = "a".repeat(MAX_MESSAGE_ID_KEY_BYTES + 1);
        assert_eq!(message_key(Some(&huge), 4), "seq:4");
    }
}
