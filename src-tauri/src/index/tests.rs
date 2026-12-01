//! Tests de l'index (tempdir) : ~15 messages construits à la main puis recherche.

use std::collections::BTreeSet;

use rayon::prelude::*;
use tempfile::TempDir;

use super::*;
use crate::mbox::{Address, Attachment, ParsedMessage};
use crate::query::{Node, Query, Term, TextField};

const WRITER_HEAP: usize = 15_000_000;

fn ts(y: i32, m: u32, d: u32) -> i64 {
    chrono::NaiveDate::from_ymd_opt(y, m, d)
        .and_then(|d| d.and_hms_opt(12, 0, 0))
        .map(|dt| dt.and_utc().timestamp())
        .expect("date valide")
}

fn addr(name: Option<&str>, address: &str) -> Address {
    Address {
        name: name.map(str::to_string),
        address: Some(address.to_string()),
    }
}

fn attachment(index: usize, name: &str, inline_cid: bool) -> Attachment {
    Attachment {
        index,
        filename: Some(name.to_string()),
        mime_type: "application/octet-stream".to_string(),
        size: 1234,
        content_id: if inline_cid {
            Some("cid-1".to_string())
        } else {
            None
        },
        is_inline: inline_cid,
    }
}

fn big_body() -> String {
    // « début » = 6 octets + espace : les « é » (2 octets) commencent à un offset impair, donc
    // la limite de 65 536 octets tombe au milieu d'un caractère.
    format!("début {} terminus", "é".repeat(40_000))
}

/// Les 15 messages de la fixture, `id` = position.
fn fixture_messages() -> Vec<ParsedMessage> {
    vec![
        // 0
        ParsedMessage {
            message_id: Some("<m0@Example.com>".into()),
            from: vec![addr(Some("Jean Dupont"), "Jean.Dupont@Example.com")],
            to: vec![addr(Some("Alice Martin"), "alice@corp.fr")],
            subject: Some("Réunion budget 2024".into()),
            date: Some(ts(2024, 3, 1)),
            labels: vec!["Inbox".into(), "Important".into()],
            text_body: Some(
                "Bonjour,\n\nla réunion aura lieu demain.\nOrdre du jour : budget.".into(),
            ),
            attachments: vec![attachment(0, "Rapport_Final.pdf", false)],
            size: 5000,
            ..Default::default()
        },
        // 1
        ParsedMessage {
            message_id: Some("<m1@corp.fr>".into()),
            in_reply_to: Some("<m0@example.com>".into()),
            references: vec!["<m0@example.com>".into()],
            from: vec![addr(Some("Alice Martin"), "alice@corp.fr")],
            to: vec![addr(Some("Jean Dupont"), "jean.dupont@example.com")],
            subject: Some("Re: Réunion budget 2024".into()),
            date: Some(ts(2024, 3, 2)),
            labels: vec!["Inbox".into()],
            text_body: Some("Je serai présente. <script>alert(1)</script> merci".into()),
            size: 2000,
            ..Default::default()
        },
        // 2
        ParsedMessage {
            message_id: Some("<m2@other.org>".into()),
            from: vec![addr(Some("Bob"), "bob@other.org")],
            to: vec![addr(None, "alice@corp.fr")],
            subject: Some("Photos de vacances".into()),
            date: Some(ts(2023, 7, 15)),
            labels: vec!["Catégorie: Réseaux sociaux".into()],
            text_body: Some("Voici les photos de la plage.".into()),
            attachments: vec![
                attachment(0, "IMG_001.JPG", false),
                attachment(1, "plage.png", false),
            ],
            size: 3_000_000,
            ..Default::default()
        },
        // 3
        ParsedMessage {
            message_id: Some("<m3@shop.com>".into()),
            from: vec![addr(None, "newsletter@shop.com")],
            subject: Some("Promotions".into()),
            date: Some(ts(2022, 1, 10)),
            labels: vec!["Promotions".into()],
            text_body: Some("Soldes rapportées ; voir le rapport annuel.".into()),
            size: 10_000,
            ..Default::default()
        },
        // 4 : date inconnue
        ParsedMessage {
            from: vec![addr(None, "inconnu@nowhere.net")],
            subject: Some("Sans date".into()),
            date: None,
            text_body: Some("message sans date".into()),
            size: 300,
            ..Default::default()
        },
        // 5
        ParsedMessage {
            from: vec![addr(Some("Carol"), "carol@corp.fr")],
            subject: Some("Divers".into()),
            date: Some(ts(2024, 3, 5)),
            text_body: Some("le projet zephyr avance bien, rien d'autre".into()),
            size: 400,
            ..Default::default()
        },
        // 6
        ParsedMessage {
            from: vec![addr(Some("Dan"), "dan@corp.fr")],
            subject: Some("Projet Zephyr".into()),
            date: Some(ts(2020, 1, 1)),
            text_body: Some("rien à signaler".into()),
            size: 500,
            ..Default::default()
        },
        // 7
        ParsedMessage {
            gmail_thread_id: Some("1234567890".into()),
            message_id: Some("<m7@example.com>".into()),
            from: vec![addr(None, "jean.dupont@example.com")],
            subject: Some("Fil Gmail".into()),
            date: Some(ts(2024, 4, 1)),
            text_body: Some("premier message du fil".into()),
            size: 600,
            ..Default::default()
        },
        // 8
        ParsedMessage {
            gmail_thread_id: Some("1234567890".into()),
            message_id: Some("<m8@corp.fr>".into()),
            from: vec![addr(Some("Alice Martin"), "alice@corp.fr")],
            subject: Some("Re: Fil Gmail".into()),
            date: Some(ts(2024, 4, 2)),
            text_body: Some("réponse dans le fil".into()),
            size: 700,
            ..Default::default()
        },
        // 9 : corps > 64 Kio
        ParsedMessage {
            from: vec![addr(None, "gros@corp.fr")],
            subject: Some("Gros message".into()),
            date: Some(ts(2021, 5, 5)),
            text_body: Some(big_body()),
            size: 80_000,
            ..Default::default()
        },
        // 10 : image inline seulement
        ParsedMessage {
            from: vec![addr(None, "signature@corp.fr")],
            subject: Some("Signature".into()),
            date: Some(ts(2021, 6, 1)),
            text_body: Some("cordialement".into()),
            attachments: vec![attachment(0, "logo.png", true)],
            size: 800,
            ..Default::default()
        },
        // 11
        ParsedMessage {
            from: vec![addr(None, "chat@corp.fr")],
            subject: Some("Phrase test".into()),
            date: Some(ts(2021, 7, 1)),
            text_body: Some("le chat noir dort. le noir chat joue.".into()),
            size: 900,
            ..Default::default()
        },
        // 12
        ParsedMessage {
            from: vec![addr(None, "frank@corp.fr")],
            to: vec![addr(Some("Eve"), "eve@corp.fr")],
            cc: vec![addr(Some("Dave"), "dave@corp.fr")],
            bcc: vec![addr(None, "secret@hidden.fr")],
            subject: Some("Copie".into()),
            date: Some(ts(2021, 8, 1)),
            text_body: Some("pour information".into()),
            size: 1000,
            ..Default::default()
        },
        // 13
        ParsedMessage {
            from: vec![addr(None, "star@corp.fr")],
            subject: Some("Étoilé".into()),
            date: Some(ts(2021, 9, 1)),
            labels: vec!["Starred".into(), "Inbox".into()],
            text_body: Some("Réunion importante".into()),
            size: 1100,
            ..Default::default()
        },
        // 14
        ParsedMessage {
            from: vec![addr(None, "marketing@corp.fr")],
            subject: Some("E-mail marketing".into()),
            date: Some(ts(2021, 10, 1)),
            labels: vec!["Mes projets".into()],
            text_body: Some("campagne e-mail".into()),
            size: 100,
            ..Default::default()
        },
    ]
}

fn indexed(id: u64, parsed: ParsedMessage) -> IndexedMessage {
    IndexedMessage {
        id,
        offset: id * 1000,
        length: 900,
        parsed,
    }
}

fn fixture() -> (TempDir, MailboxIndex) {
    let dir = TempDir::new().expect("tempdir");
    let index = MailboxIndex::create(&dir.path().join("idx")).expect("create");
    let mut writer = index.writer(WRITER_HEAP).expect("writer");
    for (i, parsed) in fixture_messages().into_iter().enumerate() {
        writer.add(&indexed(i as u64, parsed)).expect("add");
    }
    writer.commit().expect("commit");
    writer.finish().expect("finish");
    (dir, index)
}

fn q(root: Node) -> Query {
    Query {
        root,
        highlight_terms: Vec::new(),
        warnings: Vec::new(),
    }
}

fn text(field: TextField, term: Term) -> Node {
    Node::Text { field, term }
}

fn word(field: TextField, w: &str) -> Node {
    text(field, Term::Word(w.to_string()))
}

fn any(w: &str) -> Node {
    word(TextField::Any, w)
}

fn opts(sort: SortOrder) -> SearchOptions {
    SearchOptions {
        offset: 0,
        limit: 200,
        sort,
        with_snippets: true,
    }
}

fn search(index: &MailboxIndex, root: Node, sort: SortOrder) -> SearchResponse {
    index.search(&q(root), &opts(sort)).expect("search")
}

/// Ensemble trié des ids correspondants.
fn ids(index: &MailboxIndex, root: Node) -> Vec<u64> {
    let resp = search(index, root, SortOrder::DateDesc);
    assert_eq!(
        resp.total as usize,
        resp.items.len(),
        "total ≠ items (fixture < 200)"
    );
    let set: BTreeSet<u64> = resp.items.iter().map(|s| s.id).collect();
    set.into_iter().collect()
}

fn ordered_ids(resp: &SearchResponse) -> Vec<u64> {
    resp.items.iter().map(|s| s.id).collect()
}

// ---------------------------------------------------------------------------------------------
// Texte libre
// ---------------------------------------------------------------------------------------------

#[test]
fn word_with_or_without_accent_matches() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, any("reunion")), vec![0, 1, 13]);
    assert_eq!(ids(&index, any("réunion")), vec![0, 1, 13]);
    assert_eq!(ids(&index, any("RÉUNION")), vec![0, 1, 13]);
}

#[test]
fn word_search_covers_subject_body_from_and_attachment_names() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, any("budget")), vec![0, 1]);
    assert_eq!(ids(&index, any("plage")), vec![2]);
    assert_eq!(ids(&index, any("dupont")), vec![0, 1, 7]);
    assert_eq!(ids(&index, any("img")), vec![2]);
}

#[test]
fn word_with_several_tokens_becomes_phrase() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, any("e-mail")), vec![14]);
}

#[test]
fn bcc_is_not_part_of_free_text() {
    let (_d, index) = fixture();
    assert!(ids(&index, any("secret")).is_empty());
    assert_eq!(ids(&index, word(TextField::Bcc, "secret")), vec![12]);
}

#[test]
fn phrase_matches_exact_sequence_only() {
    let (_d, index) = fixture();
    let phrase = |p: &str| text(TextField::Body, Term::Phrase(p.to_string()));
    assert_eq!(ids(&index, phrase("chat noir")), vec![11]);
    assert_eq!(ids(&index, phrase("Noir Chat")), vec![11]);
    assert!(ids(&index, phrase("chat dort")).is_empty());
    assert_eq!(ids(&index, phrase("réunion aura lieu")), vec![0]);
}

#[test]
fn single_token_phrase_is_a_term() {
    let (_d, index) = fixture();
    assert_eq!(
        ids(&index, text(TextField::Any, Term::Phrase("plage".into()))),
        vec![2]
    );
}

#[test]
fn prefix_expands_terms() {
    let (_d, index) = fixture();
    let prefix = |f: TextField, p: &str| text(f, Term::Prefix(p.to_string()));
    // « rapport » (corps du 3, nom de fichier du 0) et « rapportées » (3).
    assert_eq!(ids(&index, prefix(TextField::Any, "rapport")), vec![0, 3]);
    assert_eq!(ids(&index, prefix(TextField::Subject, "promo")), vec![3]);
    assert_eq!(ids(&index, prefix(TextField::Any, "zeph")), vec![5, 6]);
    assert!(ids(&index, prefix(TextField::Any, "zzzz")).is_empty());
}

#[test]
fn multi_token_prefix_uses_phrase_prefix() {
    let (_d, index) = fixture();
    assert_eq!(
        ids(
            &index,
            text(TextField::Body, Term::Prefix("chat no".into()))
        ),
        vec![11]
    );
}

// ---------------------------------------------------------------------------------------------
// Adresses
// ---------------------------------------------------------------------------------------------

#[test]
fn from_by_name() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, word(TextField::From, "dupont")), vec![0, 7]);
    assert_eq!(ids(&index, word(TextField::From, "alice")), vec![1, 8]);
}

#[test]
fn from_by_full_address_case_insensitive() {
    let (_d, index) = fixture();
    assert_eq!(
        ids(&index, word(TextField::From, "jean.dupont@example.com")),
        vec![0, 7]
    );
    assert_eq!(
        ids(&index, word(TextField::From, "JEAN.DUPONT@EXAMPLE.COM")),
        vec![0, 7]
    );
    assert_eq!(
        ids(&index, word(TextField::From, "jean.dupont")),
        vec![0, 7]
    );
}

#[test]
fn from_by_domain() {
    let (_d, index) = fixture();
    assert_eq!(
        ids(&index, word(TextField::From, "example.com")),
        vec![0, 7]
    );
    assert_eq!(ids(&index, word(TextField::From, "other.org")), vec![2]);
    let corp = ids(&index, word(TextField::From, "corp.fr"));
    assert!(corp.contains(&1) && corp.contains(&5) && corp.contains(&8));
    assert!(!corp.contains(&0));
}

#[test]
fn from_phrase_on_name() {
    let (_d, index) = fixture();
    let phrase = text(TextField::From, Term::Phrase("Jean Dupont".into()));
    assert_eq!(ids(&index, phrase), vec![0, 7]);
}

#[test]
fn from_prefix_on_address() {
    let (_d, index) = fixture();
    assert_eq!(
        ids(
            &index,
            text(TextField::From, Term::Prefix("jean.dup".into()))
        ),
        vec![0, 7]
    );
    assert_eq!(
        ids(
            &index,
            text(TextField::From, Term::Prefix("newslet".into()))
        ),
        vec![3]
    );
}

#[test]
fn to_and_cc_fields() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, word(TextField::To, "eve")), vec![12]);
    assert_eq!(ids(&index, word(TextField::Cc, "dave@corp.fr")), vec![12]);
    assert_eq!(
        ids(&index, word(TextField::To, "alice@corp.fr")),
        vec![0, 2]
    );
}

// ---------------------------------------------------------------------------------------------
// Pièces jointes, labels, filtres
// ---------------------------------------------------------------------------------------------

#[test]
fn filename_search() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, word(TextField::Filename, "pdf")), vec![0]);
    assert_eq!(
        ids(&index, word(TextField::Filename, "rapport_final.pdf")),
        vec![0]
    );
    assert_eq!(
        ids(&index, word(TextField::Filename, "IMG_001.jpg")),
        vec![2]
    );
    assert_eq!(ids(&index, word(TextField::Filename, "final")), vec![0]);
    // Image inline référencée par Content-ID : pas une pièce jointe.
    assert!(ids(&index, word(TextField::Filename, "logo")).is_empty());
}

#[test]
fn label_search_folds_case_and_accents() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, word(TextField::Label, "important")), vec![0]);
    assert_eq!(ids(&index, word(TextField::Label, "IMPORTANT")), vec![0]);
    assert_eq!(ids(&index, word(TextField::Label, "inbox")), vec![0, 1, 13]);
    let phrase = |p: &str| text(TextField::Label, Term::Phrase(p.to_string()));
    assert_eq!(ids(&index, phrase("Catégorie: Réseaux sociaux")), vec![2]);
    assert_eq!(ids(&index, phrase("categorie: reseaux SOCIAUX")), vec![2]);
}

#[test]
fn label_is_a_single_token() {
    let (_d, index) = fixture();
    assert!(ids(&index, word(TextField::Label, "reseaux")).is_empty());
    assert!(ids(&index, word(TextField::Label, "projets")).is_empty());
}

#[test]
fn label_dash_syntax_and_prefix() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, word(TextField::Label, "mes-projets")), vec![14]);
    assert_eq!(
        ids(&index, text(TextField::Label, Term::Prefix("categ".into()))),
        vec![2]
    );
}

#[test]
fn has_attachment_ignores_inline_images() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, Node::HasAttachment), vec![0, 2]);
}

#[test]
fn date_range_before_after_excludes_unknown_dates() {
    let (_d, index) = fixture();
    let after = Node::DateRange {
        from: Some(ts(2024, 1, 1)),
        to: None,
    };
    assert_eq!(ids(&index, after), vec![0, 1, 5, 7, 8]);
    let before = Node::DateRange {
        from: None,
        to: Some(ts(2021, 6, 1)),
    };
    // 4 (date inconnue) n'apparaît pas ; 10 est daté exactement de la borne exclusive.
    assert_eq!(ids(&index, before), vec![6, 9]);
    let window = Node::DateRange {
        from: Some(ts(2024, 3, 1)),
        to: Some(ts(2024, 3, 2)),
    };
    assert_eq!(ids(&index, window), vec![0]);
    let empty = Node::DateRange {
        from: Some(ts(2024, 3, 2)),
        to: Some(ts(2024, 3, 1)),
    };
    assert!(ids(&index, empty).is_empty());
}

#[test]
fn size_range_larger_smaller_are_strict() {
    let (_d, index) = fixture();
    assert_eq!(
        ids(
            &index,
            Node::SizeRange {
                larger_than: Some(1_000_000),
                smaller_than: None
            }
        ),
        vec![2]
    );
    assert_eq!(
        ids(
            &index,
            Node::SizeRange {
                larger_than: None,
                smaller_than: Some(300)
            }
        ),
        vec![14]
    );
    assert_eq!(
        ids(
            &index,
            Node::SizeRange {
                larger_than: Some(99),
                smaller_than: Some(101)
            }
        ),
        vec![14]
    );
    assert!(
        ids(
            &index,
            Node::SizeRange {
                larger_than: Some(100),
                smaller_than: Some(101)
            }
        )
        .is_empty()
    );
}

// ---------------------------------------------------------------------------------------------
// Booléens
// ---------------------------------------------------------------------------------------------

#[test]
fn or_and_combinations() {
    let (_d, index) = fixture();
    assert_eq!(
        ids(&index, Node::Or(vec![any("plage"), any("zephyr")])),
        vec![2, 5, 6]
    );
    assert_eq!(
        ids(&index, Node::And(vec![any("réunion"), any("budget")])),
        vec![0, 1]
    );
    assert_eq!(
        ids(
            &index,
            Node::And(vec![
                any("réunion"),
                Node::Or(vec![any("demain"), any("importante")])
            ])
        ),
        vec![0, 13]
    );
}

#[test]
fn not_inside_and_and_standalone() {
    let (_d, index) = fixture();
    let n = Node::And(vec![any("réunion"), Node::Not(Box::new(any("budget")))]);
    assert_eq!(ids(&index, n), vec![13]);
    let only_not = Node::Not(Box::new(Node::HasAttachment));
    let resp = search(&index, only_not, SortOrder::DateDesc);
    assert_eq!(resp.total, 13);
    let and_of_nots = Node::And(vec![
        Node::Not(Box::new(Node::HasAttachment)),
        Node::Not(Box::new(any("réunion"))),
    ]);
    assert_eq!(search(&index, and_of_nots, SortOrder::DateDesc).total, 11);
}

#[test]
fn neutral_nodes_do_not_restrict() {
    let (_d, index) = fixture();
    // Un mot sans aucun token (ponctuation) est neutre.
    assert_eq!(search(&index, any("!!!"), SortOrder::DateDesc).total, 15);
    assert_eq!(
        ids(&index, Node::And(vec![any("..."), any("plage")])),
        vec![2]
    );
}

// ---------------------------------------------------------------------------------------------
// Tri, pagination, pertinence
// ---------------------------------------------------------------------------------------------

#[test]
fn match_all_sorted_by_date_desc_with_unknown_last() {
    let (_d, index) = fixture();
    let resp = search(&index, Node::MatchAll, SortOrder::DateDesc);
    assert_eq!(resp.total, 15);
    let order = ordered_ids(&resp);
    assert_eq!(order[0], 8);
    assert_eq!(order[1], 7);
    assert_eq!(*order.last().expect("non vide"), 4);
    let dates: Vec<i64> = resp.items.iter().map(|s| s.date.unwrap_or(0)).collect();
    assert!(dates.windows(2).all(|w| w[0] >= w[1]), "{dates:?}");
    assert!(resp.items.iter().all(|s| s.snippet.is_none()));
}

#[test]
fn date_asc_sort() {
    let (_d, index) = fixture();
    let resp = search(&index, Node::MatchAll, SortOrder::DateAsc);
    let dates: Vec<i64> = resp.items.iter().map(|s| s.date.unwrap_or(0)).collect();
    assert!(dates.windows(2).all(|w| w[0] <= w[1]), "{dates:?}");
    assert_eq!(resp.items.last().map(|s| s.id), Some(8));
}

#[test]
fn equal_dates_are_ordered_by_id() {
    let dir = TempDir::new().expect("tempdir");
    let index = MailboxIndex::create(dir.path()).expect("create");
    let writer = index.writer(WRITER_HEAP).expect("writer");
    for id in [3u64, 1, 2, 0] {
        let parsed = ParsedMessage {
            date: Some(1000),
            ..Default::default()
        };
        writer.add(&indexed(id, parsed)).expect("add");
    }
    writer.finish().expect("finish");
    let desc = search(&index, Node::MatchAll, SortOrder::DateDesc);
    assert_eq!(ordered_ids(&desc), vec![3, 2, 1, 0]);
    let asc = search(&index, Node::MatchAll, SortOrder::DateAsc);
    assert_eq!(ordered_ids(&asc), vec![0, 1, 2, 3]);
}

#[test]
fn pagination_and_total() {
    let (_d, index) = fixture();
    let page = |offset: usize, limit: usize| {
        let o = SearchOptions {
            offset,
            limit,
            sort: SortOrder::DateDesc,
            with_snippets: false,
        };
        index.search(&q(Node::MatchAll), &o).expect("search")
    };
    let full = ordered_ids(&page(0, 200));
    let mut joined = Vec::new();
    for offset in [0, 5, 10] {
        let p = page(offset, 5);
        assert_eq!(p.total, 15);
        joined.extend(ordered_ids(&p));
    }
    assert_eq!(joined, full);
    let beyond = page(1000, 5);
    assert_eq!(beyond.total, 15);
    assert!(beyond.items.is_empty());
    let zero = page(0, 0);
    assert_eq!(zero.total, 15);
    assert!(zero.items.is_empty());
    assert_eq!(page(0, 10_000).items.len(), 15);
    assert_eq!(page(usize::MAX, usize::MAX).total, 15);
}

#[test]
fn limit_is_capped_at_200() {
    let dir = TempDir::new().expect("tempdir");
    let index = MailboxIndex::create(dir.path()).expect("create");
    let writer = index.writer(WRITER_HEAP).expect("writer");
    for id in 0..250u64 {
        writer
            .add(&indexed(
                id,
                ParsedMessage {
                    date: Some(id as i64 + 1),
                    ..Default::default()
                },
            ))
            .expect("add");
    }
    writer.finish().expect("finish");
    let o = SearchOptions {
        offset: 0,
        limit: 1000,
        sort: SortOrder::DateDesc,
        with_snippets: false,
    };
    let resp = index.search(&q(Node::MatchAll), &o).expect("search");
    assert_eq!(resp.total, 250);
    assert_eq!(resp.items.len(), MAX_SEARCH_LIMIT);
}

#[test]
fn relevance_puts_subject_match_before_body_match() {
    let (_d, index) = fixture();
    let resp = search(&index, any("zephyr"), SortOrder::Relevance);
    assert_eq!(ordered_ids(&resp), vec![6, 5]);
    // En tri par date, le plus récent (5) passe devant.
    let resp = search(&index, any("zephyr"), SortOrder::DateDesc);
    assert_eq!(ordered_ids(&resp), vec![5, 6]);
}

// ---------------------------------------------------------------------------------------------
// Extraits
// ---------------------------------------------------------------------------------------------

#[test]
fn snippet_highlights_and_escapes_html() {
    let (_d, index) = fixture();
    let resp = search(&index, any("alert"), SortOrder::DateDesc);
    assert_eq!(ordered_ids(&resp), vec![1]);
    let snippet = resp.items[0].snippet.clone().expect("extrait");
    assert!(snippet.contains("<b>alert</b>"), "{snippet}");
    assert!(snippet.contains("&lt;script&gt;"), "{snippet}");
    assert!(!snippet.contains("<script>"), "{snippet}");
    // Seul <b> subsiste comme balise.
    let stripped = snippet.replace("<b>", "").replace("</b>", "");
    assert!(
        !stripped.contains('<') && !stripped.contains('>'),
        "{snippet}"
    );
}

#[test]
fn snippet_highlights_folded_matches_and_prefixes() {
    let (_d, index) = fixture();
    let resp = search(&index, any("reunion"), SortOrder::DateDesc);
    let s13 = resp
        .items
        .iter()
        .find(|s| s.id == 13)
        .and_then(|s| s.snippet.clone())
        .expect("extrait");
    assert!(s13.contains("<b>Réunion</b>"), "{s13}");
    let resp = search(
        &index,
        text(TextField::Body, Term::Prefix("rappor".into())),
        SortOrder::DateDesc,
    );
    let s3 = resp.items[0].snippet.clone().expect("extrait");
    assert!(
        s3.contains("<b>rapportées</b>") && s3.contains("<b>rapport</b>"),
        "{s3}"
    );
}

#[test]
fn snippet_is_bounded_and_whitespace_compacted() {
    let (_d, index) = fixture();
    let resp = search(&index, any("debut"), SortOrder::DateDesc);
    let s = resp.items[0].snippet.clone().expect("extrait");
    assert!(s.contains("<b>début</b>"), "{s}");
    let plain = s.replace("<b>", "").replace("</b>", "");
    assert!(plain.chars().count() <= 160, "{}", plain.chars().count());
    let resp = search(&index, any("demain"), SortOrder::DateDesc);
    let s0 = resp.items[0].snippet.clone().expect("extrait");
    assert!(!s0.contains('\n'), "{s0}");
    assert!(s0.contains("<b>demain</b>"), "{s0}");
    // Mot situé au-delà des 64 Kio stockés : trouvé, mais pas d'extrait possible.
    let resp = search(&index, any("terminus"), SortOrder::DateDesc);
    assert_eq!(ordered_ids(&resp), vec![9]);
    assert!(resp.items[0].snippet.is_none());
}

#[test]
fn snippet_absent_when_disabled_or_no_body_match() {
    let (_d, index) = fixture();
    let o = SearchOptions {
        with_snippets: false,
        ..opts(SortOrder::DateDesc)
    };
    let resp = index.search(&q(any("plage")), &o).expect("search");
    assert!(resp.items[0].snippet.is_none());
    let resp = search(
        &index,
        word(TextField::Subject, "promotions"),
        SortOrder::DateDesc,
    );
    assert!(resp.items[0].snippet.is_none());
    // Terme exclu : jamais surligné.
    let n = Node::And(vec![any("plage"), Node::Not(Box::new(any("photos")))]);
    assert!(search(&index, n, SortOrder::DateDesc).items.is_empty());
    let n = Node::And(vec![
        Node::HasAttachment,
        Node::Not(Box::new(any("demain"))),
    ]);
    let resp = search(&index, n, SortOrder::DateDesc);
    assert_eq!(ordered_ids(&resp), vec![2]);
    assert!(resp.items[0].snippet.is_none());
}

#[test]
fn response_carries_query_metadata() {
    let (_d, index) = fixture();
    let query = Query {
        root: any("plage"),
        highlight_terms: vec!["plage".into()],
        warnings: vec!["opérateur inconnu".into()],
    };
    let resp = index
        .search(&query, &SearchOptions::default())
        .expect("search");
    assert_eq!(resp.highlight_terms, vec!["plage".to_string()]);
    assert_eq!(resp.warnings, vec!["opérateur inconnu".to_string()]);
    assert!(resp.took_ms < 10_000);
}

// ---------------------------------------------------------------------------------------------
// Fils, labels, stats, suggestions, résumé
// ---------------------------------------------------------------------------------------------

#[test]
fn compute_thread_id_priority_and_normalization() {
    let mut p = ParsedMessage {
        gmail_thread_id: Some(" 987 ".into()),
        references: vec!["<Root@X>".into(), "<b@x>".into()],
        in_reply_to: Some("<Parent@X>".into()),
        message_id: Some("<Self@X>".into()),
        ..Default::default()
    };
    assert_eq!(compute_thread_id(&p, 7), "987");
    p.gmail_thread_id = None;
    assert_eq!(compute_thread_id(&p, 7), "root@x");
    p.references.clear();
    assert_eq!(compute_thread_id(&p, 7), "parent@x");
    p.in_reply_to = Some("  <> ".into());
    assert_eq!(compute_thread_id(&p, 7), "self@x");
    p.message_id = None;
    assert_eq!(compute_thread_id(&p, 7), "msg-7");
}

#[test]
fn thread_lists_messages_by_date_asc() {
    let (_d, index) = fixture();
    let t = index.thread("<M0@example.com>", 50).expect("thread");
    assert_eq!(t.iter().map(|s| s.id).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(t[0].thread_id, "m0@example.com");
    let g = index.thread("1234567890", 50).expect("thread");
    assert_eq!(g.iter().map(|s| s.id).collect::<Vec<_>>(), vec![7, 8]);
    assert_eq!(index.thread("1234567890", 1).expect("thread").len(), 1);
    assert!(index.thread("1234567890", 0).expect("thread").is_empty());
    assert!(index.thread("inexistant", 10).expect("thread").is_empty());
    assert_eq!(ids(&index, Node::Thread("<1234567890>".into())), vec![7, 8]);
    // Fil par défaut d'un message isolé.
    assert_eq!(
        index.summary(4).expect("summary").map(|s| s.thread_id),
        Some("msg-4".into())
    );
}

#[test]
fn label_counts_sorted_by_count_then_name() {
    let (_d, index) = fixture();
    let counts = index.label_counts().expect("labels");
    let pairs: Vec<(String, u64)> = counts.into_iter().map(|c| (c.label, c.count)).collect();
    assert_eq!(
        pairs,
        vec![
            ("Inbox".to_string(), 3),
            ("Catégorie: Réseaux sociaux".to_string(), 1),
            ("Important".to_string(), 1),
            ("Mes projets".to_string(), 1),
            ("Promotions".to_string(), 1),
            ("Starred".to_string(), 1),
        ]
    );
}

#[test]
fn label_with_slash_stays_a_single_facet() {
    let dir = TempDir::new().expect("tempdir");
    let index = MailboxIndex::create(dir.path()).expect("create");
    let writer = index.writer(WRITER_HEAP).expect("writer");
    let parsed = ParsedMessage {
        labels: vec!["Parent/Enfant".into(), " ".into()],
        ..Default::default()
    };
    writer.add(&indexed(0, parsed)).expect("add");
    writer.finish().expect("finish");
    let counts = index.label_counts().expect("labels");
    assert_eq!(
        counts,
        vec![LabelCount {
            label: "Parent/Enfant".into(),
            count: 1
        }]
    );
}

#[test]
fn stats_ignore_unknown_dates() {
    let (_d, index) = fixture();
    let stats = index.stats().expect("stats");
    assert_eq!(stats.num_docs, 15);
    assert_eq!(stats.date_min, Some(ts(2020, 1, 1)));
    assert_eq!(stats.date_max, Some(ts(2024, 4, 2)));
}

#[test]
fn suggest_senders_by_prefix_and_frequency() {
    let (_d, index) = fixture();
    let s = index.suggest_senders("JEAN", 10).expect("suggest");
    assert_eq!(
        s,
        vec![Suggestion {
            value: "jean.dupont@example.com".into(),
            count: 2
        }]
    );
    let top = index.suggest_senders("", 2).expect("suggest");
    assert_eq!(
        top,
        vec![
            Suggestion {
                value: "alice@corp.fr".into(),
                count: 2
            },
            Suggestion {
                value: "jean.dupont@example.com".into(),
                count: 2
            },
        ]
    );
    assert!(
        index
            .suggest_senders("zzz", 10)
            .expect("suggest")
            .is_empty()
    );
    assert!(index.suggest_senders("a", 0).expect("suggest").is_empty());
}

#[test]
fn summary_and_location() {
    let (_d, index) = fixture();
    let s = index.summary(0).expect("summary").expect("présent");
    assert_eq!(s.id, 0);
    assert_eq!(s.message_id.as_deref(), Some("<m0@Example.com>"));
    assert_eq!(s.thread_id, "m0@example.com");
    assert_eq!(s.date, Some(ts(2024, 3, 1)));
    assert_eq!(
        s.from,
        vec![addr(Some("Jean Dupont"), "Jean.Dupont@Example.com")]
    );
    assert_eq!(s.to, vec![addr(Some("Alice Martin"), "alice@corp.fr")]);
    assert!(s.cc.is_empty());
    assert_eq!(s.subject, "Réunion budget 2024");
    assert_eq!(
        s.preview,
        "Bonjour, la réunion aura lieu demain. Ordre du jour : budget."
    );
    assert!(s.snippet.is_none());
    assert!(s.has_attachment);
    assert_eq!(s.attachment_count, 1);
    assert_eq!(s.attachment_names, vec!["Rapport_Final.pdf".to_string()]);
    assert_eq!(s.labels, vec!["Inbox".to_string(), "Important".to_string()]);
    assert_eq!(s.size, 5000);
    assert_eq!(index.location(0).expect("location"), Some((0, 900)));
    assert_eq!(index.location(3).expect("location"), Some((3000, 900)));
    assert!(index.summary(999).expect("summary").is_none());
    assert!(index.location(999).expect("location").is_none());
    let unknown = index.summary(4).expect("summary").expect("présent");
    assert_eq!(unknown.date, None);
    assert!(
        !index
            .summary(10)
            .expect("summary")
            .expect("présent")
            .has_attachment
    );
}

#[test]
fn preview_is_html_escaped() {
    let (_d, index) = fixture();
    let s = index.summary(1).expect("summary").expect("présent");
    assert!(s.preview.contains("&lt;script&gt;"), "{}", s.preview);
    assert!(!s.preview.contains("<script>"));
}

// ---------------------------------------------------------------------------------------------
// Cycle de vie, robustesse
// ---------------------------------------------------------------------------------------------

#[test]
fn large_body_truncated_on_utf8_boundary_but_fully_searchable() {
    let (_d, index) = fixture();
    assert_eq!(ids(&index, any("terminus")), vec![9]);
    let searcher = index.reader.searcher();
    let hits = searcher
        .search(
            &tantivy::query::TermQuery::new(
                tantivy::Term::from_field_u64(index.fields.id, 9),
                IndexRecordOption::Basic,
            ),
            &TopDocs::with_limit(1).order_by_score(),
        )
        .expect("search");
    let doc: TantivyDocument = searcher.doc(hits[0].1).expect("doc");
    let stored = document::stored_body(&index.fields, &doc);
    assert!(stored.len() <= document::BODY_STORED_MAX_BYTES);
    assert!(stored.len() >= document::BODY_STORED_MAX_BYTES - 4);
    assert!(big_body().starts_with(&stored));
    assert!(!stored.contains("terminus"));
}

#[test]
fn reopen_after_finish() {
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("idx");
    {
        let index = MailboxIndex::create(&path).expect("create");
        let writer = index.writer(WRITER_HEAP).expect("writer");
        for (i, parsed) in fixture_messages().into_iter().enumerate() {
            writer.add(&indexed(i as u64, parsed)).expect("add");
        }
        writer.finish().expect("finish");
    }
    let index = MailboxIndex::open(&path).expect("open");
    assert_eq!(index.stats().expect("stats").num_docs, 15);
    // Tokenizers custom ré-enregistrés à l'ouverture.
    assert_eq!(ids(&index, any("réunion")), vec![0, 1, 13]);
    assert_eq!(
        ids(&index, word(TextField::From, "example.com")),
        vec![0, 7]
    );
    assert_eq!(ids(&index, word(TextField::Label, "important")), vec![0]);
}

#[test]
fn open_missing_dir_fails_cleanly() {
    let dir = TempDir::new().expect("tempdir");
    let err = MailboxIndex::open(&dir.path().join("absent"))
        .err()
        .expect("erreur");
    assert_eq!(err.kind(), "index");
    // Dossier existant mais sans index.
    assert!(MailboxIndex::open(dir.path()).is_err());
}

#[test]
fn create_wipes_existing_directory() {
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("idx");
    {
        let index = MailboxIndex::create(&path).expect("create");
        let writer = index.writer(WRITER_HEAP).expect("writer");
        writer
            .add(&indexed(0, ParsedMessage::default()))
            .expect("add");
        writer.finish().expect("finish");
    }
    std::fs::write(path.join("intrus.txt"), b"x").expect("write");
    let index = MailboxIndex::create(&path).expect("recreate");
    assert_eq!(index.stats().expect("stats").num_docs, 0);
    assert!(!path.join("intrus.txt").exists());
}

#[test]
fn commit_makes_documents_visible_and_reload_is_ok() {
    let dir = TempDir::new().expect("tempdir");
    let index = MailboxIndex::create(dir.path()).expect("create");
    let mut writer = index.writer(1).expect("writer (budget borné au minimum)");
    assert_eq!(
        index
            .search(&q(Node::MatchAll), &SearchOptions::default())
            .expect("search")
            .total,
        0
    );
    writer
        .add(&indexed(0, ParsedMessage::default()))
        .expect("add");
    writer.commit().expect("commit");
    assert_eq!(index.stats().expect("stats").num_docs, 1);
    index.reload().expect("reload");
    let stats = index.stats().expect("stats");
    assert_eq!((stats.date_min, stats.date_max), (None, None));
    // Un seul writer à la fois.
    assert!(index.writer(WRITER_HEAP).is_err());
    writer.finish().expect("finish");
}

#[test]
fn parallel_add_from_rayon_threads() {
    let dir = TempDir::new().expect("tempdir");
    let index = MailboxIndex::create(dir.path()).expect("create");
    let mut writer = index.writer(60_000_000).expect("writer");
    (0..600u64)
        .into_par_iter()
        .try_for_each(|id| {
            let parsed = ParsedMessage {
                from: vec![addr(None, &format!("user{}@corp.fr", id % 7))],
                subject: Some(format!("sujet {id}")),
                date: Some(1_600_000_000 + id as i64),
                text_body: Some(format!("corps numéro {id} réunion")),
                ..Default::default()
            };
            writer.add(&indexed(id, parsed))
        })
        .expect("add parallèle");
    writer.commit().expect("commit");
    assert_eq!(index.stats().expect("stats").num_docs, 600);
    let resp = search(&index, any("reunion"), SortOrder::DateDesc);
    assert_eq!(resp.total, 600);
    assert_eq!(resp.items.len(), MAX_SEARCH_LIMIT);
    assert_eq!(resp.items[0].id, 599);
    writer.finish().expect("finish");
    assert_eq!(
        index.summary(123).expect("summary").map(|s| s.subject),
        Some("sujet 123".into())
    );
}

#[test]
fn degraded_message_is_indexed_without_panic() {
    let dir = TempDir::new().expect("tempdir");
    let index = MailboxIndex::create(dir.path()).expect("create");
    let writer = index.writer(WRITER_HEAP).expect("writer");
    let weird = ParsedMessage {
        message_id: Some("<>".into()),
        from: vec![
            Address {
                name: Some("<<@@>>".into()),
                address: None,
            },
            Address::default(),
        ],
        subject: Some("\u{0}\u{fffd}".into()),
        labels: vec!["\u{0}".into(), "a,b".into()],
        text_body: Some("x".repeat(200_000)),
        attachments: vec![Attachment {
            index: 0,
            filename: None,
            mime_type: String::new(),
            size: 0,
            content_id: None,
            is_inline: false,
        }],
        ..Default::default()
    };
    writer.add(&indexed(0, weird)).expect("add");
    writer.finish().expect("finish");
    let s = index.summary(0).expect("summary").expect("présent");
    assert_eq!(s.thread_id, "msg-0");
    assert!(s.has_attachment);
    assert!(s.attachment_names.is_empty());
    assert_eq!(search(&index, any("<<@@>>"), SortOrder::Relevance).total, 1);
    assert_eq!(
        search(
            &index,
            text(TextField::From, Term::Prefix("".into())),
            SortOrder::DateDesc
        )
        .total,
        1
    );
}

#[test]
fn index_types_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<MailboxIndex>();
    assert_send_sync::<IndexWriterHandle>();
}
