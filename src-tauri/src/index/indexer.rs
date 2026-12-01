//! Pipeline d'indexation : mbox → `MboxSplitter` → `parse_message` (parallèle) → index.
//!
//! Contrat :
//! - Progression émise via `on_progress` au plus ~10 fois par seconde, puis une dernière fois
//!   avec la phase finale (`Done`, `Cancelled` ou `Failed`).
//! - `cancel` vérifié régulièrement ; si positionné → `Err(AppError::Cancelled)` et le dossier
//!   d'index est supprimé.
//! - Un message illisible n'interrompt jamais l'indexation : il est indexé dégradé et compté
//!   dans `errors`.
//!
//! Implémentation : les messages sont lus par lots (≤ 256 messages et ≤ 64 Mio) dans le
//! thread appelant, analysés et ajoutés à l'index en parallèle (rayon), avec un commit
//! intermédiaire toutes les ~20 000 messages ou ~20 s. En fin d'indexation, `META_FILE`
//! (`MailboxMeta`) est écrit dans `index_dir` : sa présence signifie « index complet ».
//! (Il ne s'appelle pas `meta.json` : ce nom est réservé par tantivy dans le même dossier.)

use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::{IndexWriterHandle, IndexedMessage, MailboxIndex};
use crate::error::{AppError, Result};
use crate::mbox::{MboxSplitter, ParsedMessage, RawMessage, parse_message};
use crate::state::{APP_VERSION, MailboxMeta, file_signature, write_json_atomic};

/// Nom du fichier de métadonnées écrit dans le dossier d'index une fois l'indexation terminée.
pub const META_FILE: &str = "mailbox-meta.json";
/// Budget mémoire du writer tantivy.
pub const WRITER_HEAP_BYTES: usize = 256 << 20;
/// Sujet attribué à un message dont aucun en-tête n'a pu être analysé.
pub const UNREADABLE_SUBJECT: &str = "(message illisible)";

const BATCH_MAX_MESSAGES: usize = 256;
const BATCH_MAX_BYTES: u64 = 64 << 20;
const COMMIT_EVERY_MESSAGES: u64 = 20_000;
const COMMIT_EVERY: Duration = Duration::from_secs(20);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndexingPhase {
    Scanning,
    Indexing,
    Committing,
    Done,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexingProgress {
    pub mailbox_id: String,
    pub phase: IndexingPhase,
    pub bytes_read: u64,
    pub total_bytes: u64,
    pub messages: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
    /// Message d'erreur en phase `Failed`.
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexingSummary {
    pub messages: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
    pub total_bytes: u64,
}

/// Indexe entièrement `mbox_path` dans `index_dir` (créé/vidé).
pub fn index_mailbox(
    mailbox_id: &str,
    mbox_path: &Path,
    index_dir: &Path,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(IndexingProgress),
) -> Result<IndexingSummary> {
    let mut reporter = Reporter::new(mailbox_id, on_progress);
    let mut index_created = false;
    let result = run(
        mailbox_id,
        mbox_path,
        index_dir,
        cancel,
        &mut reporter,
        &mut index_created,
    );
    // Ici, le writer, l'index et le mmap du fichier sont relâchés (indispensable sous Windows
    // avant de supprimer le dossier).
    match result {
        Ok(summary) => {
            reporter.emit(IndexingPhase::Done, None);
            Ok(summary)
        }
        Err(error) => {
            if index_created {
                remove_index_dir(index_dir);
            }
            match error {
                AppError::Cancelled => {
                    log::info!("indexation de {mailbox_id} annulée");
                    reporter.emit(IndexingPhase::Cancelled, None);
                }
                ref other => {
                    log::error!("indexation de {mailbox_id} en échec : {other}");
                    reporter.emit(IndexingPhase::Failed, Some(other.to_string()));
                }
            }
            Err(error)
        }
    }
}

/// Lit `META_FILE` dans `index_dir` (None si absent ou illisible).
pub fn read_meta(index_dir: &Path) -> Option<MailboxMeta> {
    let bytes = std::fs::read(index_dir.join(META_FILE)).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(meta) => Some(meta),
        Err(e) => {
            log::warn!("{} illisible : {e}", index_dir.join(META_FILE).display());
            None
        }
    }
}

fn run(
    mailbox_id: &str,
    mbox_path: &Path,
    index_dir: &Path,
    cancel: &AtomicBool,
    reporter: &mut Reporter<'_>,
    index_created: &mut bool,
) -> Result<IndexingSummary> {
    // Signature relevée AVANT la lecture : une modification pendant l'indexation rendra
    // l'index « obsolète » à la prochaine ouverture.
    let (size_bytes, modified_at) = file_signature(mbox_path)?;
    let mut splitter = MboxSplitter::open(mbox_path)?;
    reporter.total_bytes = splitter.total_bytes();
    reporter.emit(IndexingPhase::Scanning, None);
    check_cancel(cancel)?;

    *index_created = true;
    let index = MailboxIndex::create(index_dir)?;
    let mut writer = index.writer(WRITER_HEAP_BYTES)?;

    let mut batch: Vec<RawMessage> = Vec::with_capacity(BATCH_MAX_MESSAGES);
    let mut since_commit = 0u64;
    let mut last_commit = Instant::now();
    loop {
        check_cancel(cancel)?;
        fill_batch(&mut splitter, &mut batch)?;
        if batch.is_empty() {
            break;
        }
        let errors = index_batch(&writer, &batch)?;
        let count = batch.len() as u64;
        reporter.messages += count;
        reporter.errors += errors;
        reporter.bytes_read = splitter.bytes_read();
        since_commit += count;
        if since_commit >= COMMIT_EVERY_MESSAGES || last_commit.elapsed() >= COMMIT_EVERY {
            check_cancel(cancel)?;
            writer.commit()?;
            since_commit = 0;
            last_commit = Instant::now();
        }
        reporter.maybe_emit(IndexingPhase::Indexing);
    }
    reporter.bytes_read = splitter.total_bytes();
    drop(splitter);

    check_cancel(cancel)?;
    reporter.emit(IndexingPhase::Committing, None);
    writer.finish()?;
    drop(index);
    check_cancel(cancel)?;

    let meta = MailboxMeta {
        id: mailbox_id.to_string(),
        path: mbox_path.to_string_lossy().into_owned(),
        size_bytes,
        modified_at,
        message_count: reporter.messages,
        error_count: reporter.errors,
        indexed_at: chrono::Utc::now().timestamp(),
        app_version: APP_VERSION.to_string(),
    };
    write_json_atomic(&index_dir.join(META_FILE), &meta)?;
    log::info!(
        "indexation de {mailbox_id} terminée : {} messages, {} erreurs, {} ms",
        reporter.messages,
        reporter.errors,
        reporter.elapsed_ms()
    );
    Ok(IndexingSummary {
        messages: reporter.messages,
        errors: reporter.errors,
        elapsed_ms: reporter.elapsed_ms(),
        total_bytes: reporter.total_bytes,
    })
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::SeqCst) {
        Err(AppError::Cancelled)
    } else {
        Ok(())
    }
}

/// Remplit `batch` (vidé au préalable) avec au plus `BATCH_MAX_MESSAGES` messages / ~64 Mio.
fn fill_batch(splitter: &mut MboxSplitter, batch: &mut Vec<RawMessage>) -> Result<()> {
    batch.clear();
    let mut bytes = 0u64;
    while batch.len() < BATCH_MAX_MESSAGES && bytes < BATCH_MAX_BYTES {
        match splitter.next() {
            Some(Ok(raw)) => {
                bytes = bytes.saturating_add(raw.length);
                batch.push(raw);
            }
            Some(Err(e)) => return Err(e),
            None => break,
        }
    }
    Ok(())
}

/// Analyse et ajoute un lot en parallèle ; retourne le nombre de messages dégradés.
fn index_batch(writer: &IndexWriterHandle, batch: &[RawMessage]) -> Result<u64> {
    batch
        .par_iter()
        .map(|raw| {
            let (parsed, degraded) = parse_raw(raw);
            writer.add(&IndexedMessage {
                id: raw.index,
                offset: raw.offset,
                length: raw.length,
                parsed,
            })?;
            Ok(u64::from(degraded))
        })
        .try_reduce(|| 0, |a, b| Ok(a + b))
}

/// Analyse un message ; `true` si le message est illisible (aucun en-tête exploitable).
fn parse_raw(raw: &RawMessage) -> (ParsedMessage, bool) {
    // `parse_message` ne doit pas paniquer ; on se protège tout de même d'un bogue de
    // mail-parser sur une entrée pathologique (sans effet si panic = "abort").
    match std::panic::catch_unwind(AssertUnwindSafe(|| parse_message(&raw.bytes))) {
        Ok(mut parsed) => {
            let degraded = parsed.headers.is_empty();
            if degraded && parsed.subject.is_none() {
                parsed.subject = Some(UNREADABLE_SUBJECT.to_string());
            }
            (parsed, degraded)
        }
        Err(_) => {
            log::warn!(
                "analyse du message {} (octet {}) impossible : indexé dégradé",
                raw.index,
                raw.offset
            );
            let parsed = ParsedMessage {
                size: raw.length,
                subject: Some(UNREADABLE_SUBJECT.to_string()),
                ..ParsedMessage::default()
            };
            (parsed, true)
        }
    }
}

fn remove_index_dir(index_dir: &Path) {
    match std::fs::remove_dir_all(index_dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!(
            "suppression de l'index partiel {} impossible : {e}",
            index_dir.display()
        ),
    }
}

/// Construit et émet les `IndexingProgress`, avec limitation de fréquence.
struct Reporter<'a> {
    mailbox_id: &'a str,
    started: Instant,
    last_emit: Option<Instant>,
    last_phase: Option<IndexingPhase>,
    on_progress: &'a mut dyn FnMut(IndexingProgress),
    total_bytes: u64,
    bytes_read: u64,
    messages: u64,
    errors: u64,
}

impl<'a> Reporter<'a> {
    fn new(mailbox_id: &'a str, on_progress: &'a mut dyn FnMut(IndexingProgress)) -> Self {
        Reporter {
            mailbox_id,
            started: Instant::now(),
            last_emit: None,
            last_phase: None,
            on_progress,
            total_bytes: 0,
            bytes_read: 0,
            messages: 0,
            errors: 0,
        }
    }

    fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Émission inconditionnelle (changement de phase, phase finale).
    fn emit(&mut self, phase: IndexingPhase, message: Option<String>) {
        let progress = IndexingProgress {
            mailbox_id: self.mailbox_id.to_string(),
            phase,
            bytes_read: self.bytes_read,
            total_bytes: self.total_bytes,
            messages: self.messages,
            errors: self.errors,
            elapsed_ms: self.elapsed_ms(),
            message,
        };
        self.last_emit = Some(Instant::now());
        self.last_phase = Some(phase);
        (self.on_progress)(progress);
    }

    /// Émission immédiate à chaque changement de phase, sinon une au plus toutes les
    /// `PROGRESS_INTERVAL`.
    fn maybe_emit(&mut self, phase: IndexingPhase) {
        let due = self
            .last_emit
            .is_none_or(|last| last.elapsed() >= PROGRESS_INTERVAL);
        if due || self.last_phase != Some(phase) {
            self.emit(phase, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::PathBuf;

    use super::*;
    use crate::index::SearchOptions;
    use crate::query;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    fn run_index(
        mbox: &Path,
        index_dir: &Path,
        cancel: &AtomicBool,
    ) -> (Result<IndexingSummary>, Vec<IndexingProgress>) {
        let mut events = Vec::new();
        let result = index_mailbox("test-id", mbox, index_dir, cancel, &mut |p| events.push(p));
        (result, events)
    }

    fn count_all(index_dir: &Path) -> u64 {
        let index = MailboxIndex::open(index_dir).expect("open");
        let opts = SearchOptions {
            limit: 0,
            ..SearchOptions::default()
        };
        index.search(&query::parse(""), &opts).expect("search").total
    }

    /// Génère un mbox synthétique de `n` messages.
    fn synthetic_mbox(dir: &Path, n: usize) -> PathBuf {
        let path = dir.join("synthetic.mbox");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path).expect("create"));
        for i in 0..n {
            write!(
                f,
                "From sender{i}@example.com Mon Jan  8 09:15:00 2024\n\
                 From: Sender {i} <sender{i}@example.com>\n\
                 To: owner@example.net\n\
                 Subject: Message numero {i}\n\
                 Message-ID: <msg-{i}@example.com>\n\
                 Date: Mon, 8 Jan 2024 09:15:00 +0000\n\
                 \n\
                 Corps du message {i}, avec un peu de texte pour la recherche.\n\n"
            )
            .expect("write");
        }
        f.flush().expect("flush");
        path
    }

    #[test]
    fn indexes_takeout_sample_completely() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let index_dir = tmp.path().join("idx");
        let mbox = fixture("gmail-takeout-sample.mbox");
        let (result, events) = run_index(&mbox, &index_dir, &AtomicBool::new(false));
        let summary = result.expect("indexation");
        assert_eq!(summary.messages, 30);
        assert_eq!(summary.errors, 0);
        let total = std::fs::metadata(&mbox).expect("meta").len();
        assert_eq!(summary.total_bytes, total);

        // Phases : Scanning en premier, Done en dernier, progression finale complète.
        assert_eq!(events.first().map(|e| e.phase), Some(IndexingPhase::Scanning));
        let last = events.last().expect("au moins un événement");
        assert_eq!(last.phase, IndexingPhase::Done);
        assert_eq!(last.messages, 30);
        assert_eq!(last.bytes_read, total);
        assert_eq!(last.total_bytes, total);
        assert_eq!(last.mailbox_id, "test-id");
        assert!(events.iter().any(|e| e.phase == IndexingPhase::Committing));

        // meta.json complet et index exploitable.
        let meta = read_meta(&index_dir).expect("meta.json");
        assert_eq!(meta.id, "test-id");
        assert_eq!(meta.message_count, 30);
        assert_eq!(meta.error_count, 0);
        assert_eq!(meta.size_bytes, total);
        assert_eq!(meta.app_version, APP_VERSION);
        assert!(meta.indexed_at > 0);
        assert_eq!(count_all(&index_dir), 30);

        let index = MailboxIndex::open(&index_dir).expect("open");
        let resp = index
            .search(&query::parse("from:alice paella OR réunion"), &SearchOptions::default())
            .expect("search");
        assert!(resp.total >= 1);
        // L'identifiant d'un message est sa position dans le fichier.
        let loc = index.location(2).expect("location").expect("message 2");
        assert!(loc.1 > 0);
    }

    #[test]
    fn empty_file_yields_empty_index() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let index_dir = tmp.path().join("idx");
        let (result, events) = run_index(
            &fixture("empty-file.mbox"),
            &index_dir,
            &AtomicBool::new(false),
        );
        let summary = result.expect("indexation");
        assert_eq!(summary.messages, 0);
        assert_eq!(events.last().map(|e| e.phase), Some(IndexingPhase::Done));
        assert_eq!(read_meta(&index_dir).expect("meta").message_count, 0);
        assert_eq!(count_all(&index_dir), 0);
    }

    #[test]
    fn exact_message_counts_on_all_fixtures() {
        let cases = [
            ("mboxrd-escaped-from.mbox", 2),
            ("from-in-body.mbox", 2),
            ("crlf.mbox", 3),
            ("multipart-nested.mbox", 1),
            ("rfc2047-subjects.mbox", 3),
            ("legacy-charsets.mbox", 2),
            ("attachments.mbox", 2),
            ("dates.mbox", 3),
            ("duplicate-message-id.mbox", 2),
            ("gmail-labels.mbox", 2),
            ("empty-message.mbox", 3),
            ("non-utf8.mbox", 1),
            ("long-line.mbox", 2),
            ("leading-garbage.mbox", 2),
            ("bom.mbox", 1),
            ("no-final-newline.mbox", 2),
            ("envelope-variants.mbox", 4),
        ];
        for (name, expected) in cases {
            let tmp = tempfile::tempdir().expect("tempdir");
            let index_dir = tmp.path().join("idx");
            let (result, _) = run_index(&fixture(name), &index_dir, &AtomicBool::new(false));
            let summary = result.unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(summary.messages, expected, "{name}");
            assert_eq!(count_all(&index_dir), expected, "{name}");
        }
    }

    #[test]
    fn unreadable_messages_are_indexed_degraded_and_counted() {
        // Message 0 de empty-message.mbox = enveloppe seule : aucun en-tête.
        let tmp = tempfile::tempdir().expect("tempdir");
        let index_dir = tmp.path().join("idx");
        let (result, events) = run_index(
            &fixture("empty-message.mbox"),
            &index_dir,
            &AtomicBool::new(false),
        );
        let summary = result.expect("indexation");
        assert_eq!(summary.messages, 3);
        assert_eq!(summary.errors, 1);
        assert_eq!(events.last().map(|e| e.errors), Some(1));
        assert_eq!(read_meta(&index_dir).expect("meta").error_count, 1);

        let index = MailboxIndex::open(&index_dir).expect("open");
        let summary0 = index.summary(0).expect("summary").expect("message 0");
        assert_eq!(summary0.subject, UNREADABLE_SUBJECT);
        let resp = index
            .search(&query::parse("illisible"), &SearchOptions::default())
            .expect("search");
        assert_eq!(resp.items.iter().map(|m| m.id).collect::<Vec<_>>(), vec![0]);
    }

    #[test]
    fn garbage_file_never_fails() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mbox = tmp.path().join("garbage.mbox");
        let mut data = b"From x@y Mon Jan  8 09:15:00 2024\n".to_vec();
        data.extend((0..200_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8));
        std::fs::write(&mbox, &data).expect("write");
        let index_dir = tmp.path().join("idx");
        let (result, _) = run_index(&mbox, &index_dir, &AtomicBool::new(false));
        let summary = result.expect("indexation");
        assert!(summary.messages >= 1);
    }

    #[test]
    fn cancel_before_start_removes_index_and_reports_cancelled() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let index_dir = tmp.path().join("idx");
        let (result, events) = run_index(
            &fixture("gmail-takeout-sample.mbox"),
            &index_dir,
            &AtomicBool::new(true),
        );
        assert!(matches!(result, Err(AppError::Cancelled)));
        assert_eq!(events.last().map(|e| e.phase), Some(IndexingPhase::Cancelled));
        assert!(!index_dir.exists());
    }

    #[test]
    fn cancel_during_indexing_stops_and_removes_partial_index() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mbox = synthetic_mbox(tmp.path(), 3_000);
        let index_dir = tmp.path().join("idx");
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        // Annulation dès le premier lot indexé.
        let result = index_mailbox("test-id", &mbox, &index_dir, &cancel, &mut |p| {
            if p.phase == IndexingPhase::Indexing {
                cancel.store(true, Ordering::SeqCst);
            }
            events.push(p);
        });
        assert!(matches!(result, Err(AppError::Cancelled)));
        let last = events.last().expect("événements");
        assert_eq!(last.phase, IndexingPhase::Cancelled);
        assert!(last.messages < 3_000, "arrêt effectif : {} messages", last.messages);
        assert!(!index_dir.exists());
    }

    #[test]
    fn missing_file_fails_with_io_error_and_keeps_existing_dir() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let index_dir = tmp.path().join("idx");
        std::fs::create_dir_all(&index_dir).expect("mkdir");
        let (result, events) = run_index(
            &tmp.path().join("absent.mbox"),
            &index_dir,
            &AtomicBool::new(false),
        );
        assert!(matches!(result, Err(AppError::Io(_))));
        let last = events.last().expect("événement Failed");
        assert_eq!(last.phase, IndexingPhase::Failed);
        assert!(last.message.is_some());
        assert!(index_dir.exists(), "rien n'a été créé : le dossier existant est conservé");
    }

    #[test]
    fn reindexing_into_same_dir_is_idempotent() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let index_dir = tmp.path().join("idx");
        let mbox = fixture("gmail-takeout-sample.mbox");
        for _ in 0..2 {
            let (result, _) = run_index(&mbox, &index_dir, &AtomicBool::new(false));
            assert_eq!(result.expect("indexation").messages, 30);
            assert_eq!(count_all(&index_dir), 30);
        }
    }

    #[test]
    fn progress_is_throttled_and_monotonic() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mbox = synthetic_mbox(tmp.path(), 5_000);
        let index_dir = tmp.path().join("idx");
        let started = Instant::now();
        let (result, events) = run_index(&mbox, &index_dir, &AtomicBool::new(false));
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).expect("ms");
        assert_eq!(result.expect("indexation").messages, 5_000);
        // ≤ 10/s pour la phase Indexing, plus Scanning, Committing et Done.
        let indexing = events
            .iter()
            .filter(|e| e.phase == IndexingPhase::Indexing)
            .count() as u64;
        // +1 pour l'émission immédiate au passage en phase Indexing.
        assert!(indexing <= elapsed_ms / 100 + 2, "{indexing} événements en {elapsed_ms} ms");
        for pair in events.windows(2) {
            assert!(pair[0].messages <= pair[1].messages);
            assert!(pair[0].bytes_read <= pair[1].bytes_read);
        }
        let last = events.last().expect("Done");
        assert_eq!(last.phase, IndexingPhase::Done);
        assert_eq!(last.messages, 5_000);
        assert_eq!(count_all(&index_dir), 5_000);
    }
}
