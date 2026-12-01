//! Couche d'annotations de bout en bout, sans runtime Tauri : ouverture d'un export Gmail
//! Takeout, tags, dossier créé depuis une recherche, opérateurs `tag:` / `folder:`, suppression
//! d'un tag et contenu du fichier `annotations/<id>.json`.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use mbox_viewer_lib::annotations::AnnotationsView;
use mbox_viewer_lib::index::indexer::IndexingProgress;
use mbox_viewer_lib::index::{SearchResponse, SortOrder};
use mbox_viewer_lib::state::{AppState, Emitter, MailboxInfo, MailboxStatus};

#[derive(Default)]
struct Collector {
    mailboxes: Mutex<Vec<MailboxInfo>>,
    changed: Condvar,
}

impl Emitter for Collector {
    fn emit_progress(&self, _progress: &IndexingProgress) {}

    fn emit_mailbox(&self, mailbox: &MailboxInfo) {
        self.mailboxes.lock().expect("lock").push(mailbox.clone());
        self.changed.notify_all();
    }
}

impl Collector {
    /// Attend (Condvar, sans polling) la fin de l'indexation de `id`.
    fn wait_settled(&self, id: &str) -> MailboxInfo {
        let guard = self.mailboxes.lock().expect("lock");
        let (guard, timeout) = self
            .changed
            .wait_timeout_while(guard, Duration::from_secs(60), |m| {
                !m.iter().any(|m| m.id == id)
            })
            .expect("wait");
        assert!(!timeout.timed_out(), "indexation non terminée");
        guard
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

fn ids(resp: &SearchResponse) -> Vec<u64> {
    let mut ids: Vec<u64> = resp.items.iter().map(|s| s.id).collect();
    ids.sort_unstable();
    ids
}

fn tag_id(view: &AnnotationsView, name: &str) -> String {
    view.tags
        .iter()
        .find(|t| t.name == name)
        .map(|t| t.id.clone())
        .expect("tag")
}

#[test]
fn tag_folder_search_and_delete_round_trip() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data_dir = tmp.path().join("data");
    let state = AppState::new(data_dir.clone()).with_temp_dir(tmp.path().join("tmp"));
    let collector = Arc::new(Collector::default());
    let opened = state
        .open_mailbox(&fixture("gmail-takeout-sample.mbox"), collector.clone())
        .expect("open_mailbox");
    let ready = collector.wait_settled(&opened.id);
    assert_eq!(ready.status, MailboxStatus::Ready, "{ready:?}");
    let id = ready.id.as_str();

    // 1. Aucun fichier tant que rien n'est annoté.
    let file = data_dir.join("annotations").join(format!("{id}.json"));
    assert_eq!(state.annotations_path(id), file);
    let empty = state.get_annotations(id).expect("get_annotations");
    assert_eq!(empty.mailbox_id, id);
    assert!(empty.tags.is_empty() && empty.folders.is_empty());
    assert!(!file.exists());

    // 2. Tag appliqué au fil « Réunion projet Atlas » (messages 0 à 3).
    let view = state
        .create_tag(id, "Client Atlas", 11)
        .expect("create_tag");
    let atlas = tag_id(&view, "Client Atlas");
    let view = state
        .set_message_tags(id, &[0, 1, 2, 3], std::slice::from_ref(&atlas), &[])
        .expect("set_message_tags");
    assert_eq!(view.tags[0].count, 4);
    let tagged = state
        .search(id, "tag:\"client atlas\"", 0, 50, Some(SortOrder::DateAsc))
        .expect("search tag");
    assert_eq!(ids(&tagged), vec![0, 1, 2, 3]);
    assert!(
        tagged
            .items
            .iter()
            .all(|m| m.tag_ids == vec![atlas.clone()])
    );
    let with_pdf = state
        .search(id, "tag:\"Client Atlas\" has:attachment", 0, 50, None)
        .expect("search tag + has");
    assert_eq!(ids(&with_pdf), vec![2]);
    let not_tagged = state
        .search(id, "-tag:\"Client Atlas\"", 0, 50, None)
        .expect("search -tag");
    assert_eq!(not_tagged.total, 26);
    assert!(not_tagged.items.iter().all(|m| m.tag_ids.is_empty()));
    let detail = state.get_message(id, 1).expect("get_message");
    assert_eq!(detail.summary.tag_ids, vec![atlas.clone()]);
    assert_eq!(detail.thread.len(), 4);
    assert!(detail.thread.iter().all(|m| m.tag_ids == vec![atlas.clone()]));

    // Second tag (sur le message 2), qui survivra à la suppression du premier.
    let view = state.create_tag(id, "À relire", 3).expect("create_tag");
    let relire = tag_id(&view, "À relire");
    state
        .set_message_tags(id, &[2], std::slice::from_ref(&relire), &[])
        .expect("set_message_tags");
    let detail = state.get_message(id, 2).expect("get_message");
    // ordre de création des tags
    assert_eq!(detail.summary.tag_ids, vec![atlas.clone(), relire.clone()]);

    // 3. Dossier créé depuis une recherche (tous les résultats, pas seulement une page).
    let query = "label:Newsletters";
    let view = state
        .create_folder(id, "Lettres d'info", Some(query))
        .expect("create_folder");
    let folder = view.folders[0].id.clone();
    let view = state
        .add_search_to_folder(id, &folder, query)
        .expect("add_search_to_folder");
    assert_eq!(view.folders[0].count, 5);
    let in_folder = state
        .search(id, "folder:\"lettres d'info\"", 0, 50, None)
        .expect("search folder");
    assert_eq!(ids(&in_folder), vec![12, 13, 14, 15, 16]);
    assert!(
        in_folder
            .items
            .iter()
            .all(|m| m.folder_ids == vec![folder.clone()])
    );
    let combined = state
        .search(
            id,
            "folder:\"Lettres d'info\" OR tag:\"Client Atlas\"",
            0,
            50,
            None,
        )
        .expect("search or");
    assert_eq!(combined.total, 9);

    // 4. Suppression du tag : références retirées partout.
    let view = state.delete_tag(id, &atlas).expect("delete_tag");
    assert_eq!(view.tags.len(), 1);
    assert_eq!(view.tags[0].id, relire);
    assert_eq!(view.tags[0].count, 1);
    let gone = state
        .search(id, "tag:\"Client Atlas\"", 0, 50, None)
        .expect("search");
    assert_eq!(gone.total, 0);
    assert_eq!(
        gone.warnings,
        vec!["Tag inconnu : \"Client Atlas\"".to_string()]
    );
    let message = state.get_message(id, 2).expect("get_message");
    assert_eq!(message.summary.tag_ids, vec![relire.clone()]);
    assert!(message.thread.iter().all(|m| !m.tag_ids.contains(&atlas)));

    // 5. Fichier sur disque : format documenté (spec §3), clés `mid:` en minuscules.
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).expect("read")).expect("json");
    assert_eq!(json["version"], 1);
    assert_eq!(json["tags"].as_array().map(Vec::len), Some(1));
    assert_eq!(json["tags"][0]["id"], relire.as_str());
    assert_eq!(json["tags"][0]["name"], "À relire");
    assert_eq!(json["tags"][0]["color"], 3);
    assert_eq!(json["folders"][0]["id"], folder.as_str());
    assert_eq!(json["folders"][0]["name"], "Lettres d'info");
    assert_eq!(json["folders"][0]["query"], query);
    let messages = json["messages"].as_object().expect("messages");
    // 5 messages du dossier + le message 2 (tag « À relire »)
    assert_eq!(messages.len(), 6);
    let mut tagged_keys = 0;
    for (key, refs) in messages {
        assert!(key.starts_with("mid:"), "{key}");
        assert_eq!(key.to_lowercase(), *key);
        if refs["tags"] == serde_json::json!([relire.as_str()]) {
            tagged_keys += 1;
            assert_eq!(refs["folders"], serde_json::json!([]));
        } else {
            assert_eq!(refs["tags"], serde_json::json!([]));
            assert_eq!(refs["folders"], serde_json::json!([folder.as_str()]));
        }
    }
    assert_eq!(tagged_keys, 1);
    let before_restart = state.get_annotations(id).expect("get_annotations");

    // 6. Redémarrage (nouvel AppState sur le même dossier) : annotations relues et résolues.
    drop(state);
    let restarted = AppState::load(data_dir.clone());
    assert_eq!(
        restarted.get_annotations(id).expect("get_annotations"),
        before_restart
    );
    let again = restarted
        .search(id, "folder:\"Lettres d'info\"", 0, 50, None)
        .expect("search after restart");
    assert_eq!(ids(&again), vec![12, 13, 14, 15, 16]);
    let relu = restarted
        .search(id, "tag:\"à relire\"", 0, 50, None)
        .expect("search tag after restart");
    assert_eq!(ids(&relu), vec![2]);
    assert_eq!(
        restarted.get_message(id, 2).expect("get_message").summary.tag_ids,
        vec![relire.clone()]
    );

    // 7. Réindexation (nouvel index) : les annotations suivent les messages par Message-ID.
    let reindexed = Arc::new(Collector::default());
    restarted
        .reindex(id, reindexed.clone())
        .expect("reindex_mailbox");
    let ready = reindexed.wait_settled(id);
    assert_eq!(ready.status, MailboxStatus::Ready, "{ready:?}");
    assert!(ready.progress.is_none(), "{ready:?}");
    assert_eq!(
        restarted.get_annotations(id).expect("get_annotations"),
        before_restart
    );
    let relu = restarted
        .search(id, "tag:\"À relire\"", 0, 50, None)
        .expect("search tag after reindex");
    assert_eq!(ids(&relu), vec![2]);

    // 8. Retrait de la mailbox → fichier supprimé.
    restarted.remove(id).expect("remove");
    assert!(!file.exists());
}
