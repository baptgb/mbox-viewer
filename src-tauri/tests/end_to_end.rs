//! Scénario complet sans runtime Tauri : ouverture d'un export Gmail Takeout, indexation en
//! arrière-plan, recherche façon Gmail, lecture d'un message et de sa pièce jointe,
//! puis réouverture instantanée depuis le registre persistant.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use mbox_viewer_lib::index::SortOrder;
use mbox_viewer_lib::index::indexer::{IndexingPhase, IndexingProgress};
use mbox_viewer_lib::state::{AppState, Emitter, MailboxInfo, MailboxStatus};

#[derive(Default)]
struct Events {
    progress: Vec<IndexingProgress>,
    mailboxes: Vec<MailboxInfo>,
}

#[derive(Default)]
struct Collector {
    events: Mutex<Events>,
    changed: Condvar,
}

impl Emitter for Collector {
    fn emit_progress(&self, progress: &IndexingProgress) {
        self.events.lock().expect("lock").progress.push(progress.clone());
        self.changed.notify_all();
    }

    fn emit_mailbox(&self, mailbox: &MailboxInfo) {
        self.events.lock().expect("lock").mailboxes.push(mailbox.clone());
        self.changed.notify_all();
    }
}

impl Collector {
    /// Attend (Condvar, sans polling) la fin de l'indexation de `id`.
    fn wait_settled(&self, id: &str) -> MailboxInfo {
        let guard = self.events.lock().expect("lock");
        let (guard, timeout) = self
            .changed
            .wait_timeout_while(guard, Duration::from_secs(60), |e| {
                !e.mailboxes.iter().any(|m| m.id == id)
            })
            .expect("wait");
        assert!(!timeout.timed_out(), "indexation non terminée");
        guard
            .mailboxes
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .expect("mailbox-updated")
    }
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

#[test]
fn open_index_search_read_and_download_attachment() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data_dir = tmp.path().join("data");
    let state = AppState::new(data_dir.clone()).with_temp_dir(tmp.path().join("tmp"));
    let collector = Arc::new(Collector::default());

    // 1. Ouverture : retour immédiat en statut « indexing ».
    let opened = state
        .open_mailbox(&fixture("gmail-takeout-sample.mbox"), collector.clone())
        .expect("open_mailbox");
    assert_eq!(opened.status, MailboxStatus::Indexing);
    assert_eq!(opened.name, "gmail-takeout-sample");

    // 2. Fin d'indexation : « ready » avec compteurs et labels.
    let ready = collector.wait_settled(&opened.id);
    assert_eq!(ready.status, MailboxStatus::Ready, "{ready:?}");
    assert_eq!(ready.message_count, 30);
    assert_eq!(ready.error_count, 0);
    assert!(!ready.labels.is_empty());
    {
        let events = collector.events.lock().expect("lock");
        assert_eq!(events.progress.first().map(|p| p.phase), Some(IndexingPhase::Scanning));
        assert_eq!(events.progress.last().map(|p| p.phase), Some(IndexingPhase::Done));
    }

    // 3. Recherche façon Gmail.
    let id = ready.id.as_str();
    let from_alice = state
        .search(id, "from:alice", 0, 50, Some(SortOrder::DateAsc))
        .expect("search");
    assert_eq!(from_alice.total, 2);
    assert!(
        from_alice
            .items
            .iter()
            .all(|m| m.from.iter().any(|a| a.address.as_deref() == Some("alice.martin@example.fr")
                || a.name.as_deref().is_some_and(|n| n.contains("Alice"))))
    );
    let reunion = state.search(id, "reunion", 0, 50, None).expect("search");
    assert!(reunion.total >= 4, "insensible aux accents : {}", reunion.total);
    let with_pdf = state
        .search(id, "has:attachment filename:pdf -label:spam", 0, 50, None)
        .expect("search");
    assert_eq!(with_pdf.total, 4);
    let paella = state.search(id, "paella", 0, 50, None).expect("search");
    assert!(paella.items.iter().any(|m| m.snippet.as_deref().is_some_and(|s| s.contains("<b>"))));

    // 4. Lecture du message 2 (fil Atlas, PDF joint) et de sa pièce jointe.
    let message = state.get_message(id, 2).expect("get_message");
    assert_eq!(message.summary.id, 2);
    assert_eq!(message.thread.len(), 4);
    let attachment = message.attachments.first().expect("pièce jointe");
    assert_eq!(attachment.filename.as_deref(), Some("budget-atlas-2024.pdf"));
    let (_, bytes) = state.attachment(id, 2, 0).expect("attachment");
    assert!(bytes.starts_with(b"%PDF"));
    let dest = tmp.path().join("budget.pdf");
    let written = state
        .save_attachment(id, 2, 0, |name| {
            assert_eq!(name, "budget-atlas-2024.pdf");
            Some(dest.clone())
        })
        .expect("save_attachment");
    assert_eq!(written.as_deref(), Some(dest.as_path()));
    assert_eq!(std::fs::read(&dest).expect("read"), bytes);
    let raw = state.raw_message(id, 2).expect("raw");
    assert!(raw.starts_with("From "));

    // 5. Suggestions d'expéditeurs.
    let suggestions = state.suggest(id, "ali").expect("suggest");
    assert!(suggestions.iter().any(|s| s.value.starts_with("alice")));

    // 6. Redémarrage : le registre restaure la mailbox prête, sans réindexation.
    drop(state);
    let restarted = AppState::load(data_dir);
    let list = restarted.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, MailboxStatus::Ready);
    assert_eq!(restarted.search(id, "", 0, 10, None).expect("search").total, 30);
}
