# Contrats d'interface

**Source de vérité = le code squelette** (signatures publiques, doc-commentaires de contrat) :

| Couche | Fichier | Rôle |
|---|---|---|
| Erreurs | `src-tauri/src/error.rs` | `AppError` → `{kind, message}` |
| mbox | `src-tauri/src/mbox/splitter.rs`, `message.rs` | `MboxSplitter`, `RawMessage`, `ParsedMessage`, `parse_message`, `attachment_bytes`, `attachments_bytes` (plusieurs pièces jointes en une seule analyse) |
| Requête | `src-tauri/src/query/mod.rs` | `parse`, `parse_with`, AST `Node`/`Term`/`TextField`, `Query` |
| Index | `src-tauri/src/index/mod.rs`, `indexer.rs` | `MailboxIndex`, `IndexWriterHandle`, `SearchOptions`, `MessageSummary`, `SearchResponse`, `index_mailbox`, `IndexingProgress` |
| État | `src-tauri/src/state.rs` | `AppState`, `MailboxInfo`, `MailboxMeta`, `MailboxStatus` |
| Commandes | `src-tauri/src/commands/mod.rs` | commandes Tauri + `MessageDetail` |
| Front | `src/api/types.ts`, `src/api/index.ts` | miroir TS des DTO + interface `Api` |

Les corps `todo!()` sont à remplacer ; les **signatures, noms de champs serde et sémantiques
documentées ne changent pas** sans mise à jour coordonnée des deux côtés (Rust + TS).

## Commandes Tauri (nom Rust → paramètres JS camelCase)

| Commande | Paramètres | Retour | Notes |
|---|---|---|---|
| `open_mailbox` | `path` | `MailboxInfo` | Enregistre, démarre l'indexation si index absent/obsolète ; retourne immédiatement (statut `indexing` ou `ready`). Ouvrir deux fois le même chemin = même `id`, pas de double indexation. |
| `list_mailboxes` | — | `MailboxInfo[]` | Restaure `mailboxes.json` au démarrage ; fichiers absents → `missing`, modifiés → `stale`. Le motif d'un `stale` est dans `status_message` (constantes `MSG_*` de `state.rs`, lues par `src/lib/mailbox.ts` : ne pas les reformuler sans mettre ce fichier à jour) : « Fichier modifié depuis l'indexation » (réindexation à l'initiative de l'utilisateur), « Format d'index obsolète » et « Indexation incomplète » (fichier inchangé : le frontend relance `reindex_mailbox` dès l'ouverture), « Index illisible ». Le frontend l'appelle **après** avoir branché ses écouteurs : le premier appel libère les `open-files` reçus avant (argv, seconde instance, ouverture Finder au lancement). |
| `remove_mailbox` | `mailboxId` | — | Annule l'indexation en cours, supprime l'index et l'entrée persistée. Le fichier d'annotations est mis de côté (voir « Persistance »), pas supprimé. |
| `reindex_mailbox` | `mailboxId` | `MailboxInfo` | Reconstruit l'index (dans un dossier à part). Fichier inchangé : la mailbox reste `ready` et consultable avec `progress` renseigné jusqu'au remplacement ; pendant la substitution finale (quelques ms), les commandes qui lisent l'index ou les annotations attendent le nouvel index au lieu d'échouer ; annulation/échec → l'ancien index est conservé. Sinon statut `indexing`. |
| `cancel_indexing` | `mailboxId` | — | Idempotent. |
| `search` | `mailboxId, query, offset, limit, sort?` | `SearchResponse` | `query` vide → tous les messages ; `limit` borné à 200 ; `sort` défaut `date_desc`. |
| `get_message` | `mailboxId, id` | `MessageDetail` | Relit le message dans le fichier mbox (au plus ses 64 premiers Mio). `text_body` / `html_body` coupés à 8 Mio, terminés par le marqueur `[… contenu tronqué …]` (texte : après une ligne vide ; HTML : paragraphe `<p>` final, sans balise entamée). Message de plus de 64 Mio : `truncated: true` (l'UI le signale) ; `attachments` (et `summary.attachment_*`) lus sur le message entier s'il fait au plus 256 Mio (`state::MAX_ATTACHMENT_SCAN_BYTES`), sinon sur ses 64 premiers Mio. |
| `get_raw_message` | `mailboxId, id` | `string` | UTF-8 lossy. |
| `save_attachment` | `mailboxId, id, attachmentIndex` | `string \| null` | Dialogue natif « Enregistrer sous » ouvert côté Rust (dossier Téléchargements, nom assaini) ; `null` si annulé, sinon le chemin écrit. Fichier marqué « téléchargé » (quarantaine macOS / Mark-of-the-Web Windows). Voir v0.2 ci-dessous. |
| `open_attachment` | `mailboxId, id, attachmentIndex` | — | Fichier temporaire marqué « téléchargé » + `tauri_plugin_opener::open_path`. Exécutables / images disque refusés (erreur) ; archives, documents à macros, HTML/SVG : dialogue natif de confirmation (refus → résolution sans erreur, rien n'est ouvert). |
| `suggest_senders` | `mailboxId, prefix` | `Suggestion[]` | ≤ 10 résultats. |

Erreur : la promesse `invoke` est rejetée avec `AppError` (`{kind, message}`).

## Événements backend → frontend

| Nom | Payload | Quand |
|---|---|---|
| `indexing-progress` | `IndexingProgress` | ≤ 10×/s pendant l'indexation, puis phase finale. Phase `queued` : au plus 2 indexations simultanées (`state::MAX_CONCURRENT_INDEXING`), les suivantes attendent et démarrent dans l'ordre d'arrivée (annulables par `cancel_indexing` / `remove_mailbox`) ; l'UI affiche « En attente ». |
| `mailbox-updated` | `MailboxInfo` | changement de statut (ready/error/cancelled/removed…), y compris fichier modifié (`stale`) ou disparu (`missing`) détecté en relisant un message |
| `open-files` | `string[]` | menu Fichier › Ouvrir (après dialogue natif côté Rust), association `.mbox` (macOS `RunEvent::Opened`, Windows argv au lancement ou d'une seconde instance — plugin single-instance), différé jusqu'au premier `list_mailboxes` |

Le drag-and-drop utilise l'événement natif de la webview (`onDragDropEvent`), pas un événement custom.

## Invariants

- `MessageSummary.id` est l'identifiant stable d'un message dans une mailbox : sa position dans le fichier
  (0-based, ordre du fichier). **Les ids ne sont pas forcément contigus** : les messages supprimés par
  Thunderbird mais encore présents dans un dossier non compacté (`X-Mozilla-Status` avec le bit `0x0008`)
  ne sont pas indexés et laissent un trou ; `message_count` compte les messages indexés.
- Un message de plus de 64 Mio est indexé sur ses 64 premiers Mio (en-têtes + début du corps), avec sa
  taille réelle, et compté dans `error_count` (« message tronqué » dans le journal).
- Dates : secondes Unix UTC partout ; l'UI formate en heure locale.
- `snippet` et `preview` : texte brut échappé HTML ; seul `<b>` est autorisé dans `snippet`.
- `html_body` est brut : **le frontend doit** l'assainir (DOMPurify) et le rendre dans un
  `<iframe sandbox>` sans `allow-scripts`, images distantes bloquées par défaut.
- Liens du corps HTML : ouverts hors de l'application (http, https, mailto uniquement), jamais
  dans l'iframe. Le frontend intercepte le clic quand le moteur exécute ses écouteurs dans
  l'iframe (WebView2/Chromium) et appelle `openUrl` (plugin opener). WebKit (WKWebView) ne les
  exécute pas dans une iframe sans scripts : le lien (`target=_blank`, iframe `allow-popups`)
  émet une demande de nouvelle fenêtre que le **backend** traite (`on_new_window` de la fenêtre
  principale : URL filtrée sur ces schémas → opener, puis refus de la fenêtre).
- Les labels Gmail sont indexés tels quels (casse conservée dans `labels`/facettes ; comparaison pliée dans la recherche).
  Un label est une valeur entière (jamais découpée sur les virgules) ; `label:a-b` désigne aussi
  `A/B`, `A b`, `A: b`… (forme slug). `is:`/`in:` couvrent les noms anglais **et français** des
  libellés système (`in:sent` = `Sent` | `Envoyés` | `Messages envoyés`, etc.) : table `SENT`,
  `UNREAD`… de `src-tauri/src/query/parser.rs`, miroir de `SYSTEM` dans `src/lib/labels.ts`.
- `Attachment.is_inline` (Rust et TS) = image `image/*` dont le `Content-ID` est référencé par
  `cid:` dans le HTML du corps (affichée dans le corps). Une partie `Content-Disposition: inline`
  non référencée, ou qui n'est pas une image, est une vraie pièce jointe (`is_inline = false`) :
  listée dans l'UI et comptée par `has:attachment` / `filename:`. Les index créés avant ce
  changement doivent être reconstruits.

## Couche d'annotations (v0.2) — dossiers virtuels, tags, confort de lecture

Spec : `docs/superpowers/specs/2026-12-01-annotations-design.md`. Implémentation : `src-tauri/src/annotations.rs`
(DTO `TagInfo`, `FolderInfo`, `AnnotationsView`, constantes, `message_key`, `AnnotationStore`), méthodes
d'`AppState` (`src-tauri/src/state.rs`) appelées par les commandes de `src-tauri/src/commands/mod.rs`, miroir TS
dans `src/api/types.ts` + `src/api/index.ts` (interface `Api`). Le mock (`src/api/mockAnnotations.ts`) reproduit
les mêmes règles, messages d'erreur, avertissements et tris.

### Commandes (toutes retournent `AnnotationsView` à jour ; erreurs `AppError`)

Les messages d'erreur ci-dessous (en français) sont reconnus et traduits par l'UI
(`src/lib/errors.ts::errorMessage`, motifs ancrés) : toute reformulation côté Rust ou mock doit y être reportée.

| Commande | Paramètres JS | Règles |
|---|---|---|
| `get_annotations` | `mailboxId` | mailbox inconnue → `mailbox_not_found` (toutes les commandes) |
| `create_tag` | `mailboxId, name, color` | nom trim non vide ≤ 60 car., sans caractère de contrôle ni guillemet (`"` `“` `”` `«` `»` `„` : le nom doit pouvoir s'écrire `tag:"…"`), unique (casse ignorée), sinon erreur `other` (« Le nom ne peut pas être vide », « Le nom ne doit pas dépasser 60 caractères », « … contenir de caractère de contrôle », « … contenir de guillemets », « Un tag nommé « X » existe déjà ») ; `color` ∈ 0..15, sinon « Couleur invalide : N (attendu : 0 à 15) ». Ordre des contrôles : nom, couleur, unicité |
| `update_tag` | `mailboxId, tagId, name?: string\|null, color?: number\|null` | champs `null` = inchangés ; id inconnu → `other` « Tag introuvable : <id> ». Renommage : les termes `tag:<ancien nom>` des requêtes mémorisées des dossiers (`FolderInfo.query`) deviennent `tag:"<nouveau nom>"` (`query::rename_annotation_term`), dans la même écriture |
| `delete_tag` | `mailboxId, tagId` | retire le tag de tous les messages |
| `create_folder` | `mailboxId, name, query?: string\|null` | mêmes règles de nom (« Un dossier nommé « X » existe déjà ») ; `query` trim, vide → `null` |
| `rename_folder` | `mailboxId, folderId, name` | id inconnu → `other` « Dossier introuvable : <id> ». Les termes `folder:<ancien nom>` des requêtes mémorisées des dossiers sont réécrits (comme `update_tag`) |
| `delete_folder` | `mailboxId, folderId` | retire le dossier de tous les messages |
| `set_message_tags` | `mailboxId, ids: number[], add: string[], remove: string[]` | `add` puis `remove` ; ids inconnus ignorés ; tag inconnu → erreur `other` « Tag introuvable : <id> », rien n'est modifié |
| `add_to_folder` / `remove_from_folder` | `mailboxId, folderId, ids: number[]` | idempotents |
| `add_search_to_folder` | `mailboxId, folderId, query` | exécute la requête (`tag:`/`folder:` compris) pour tous les ids ; > 500 000 (`annotations::FOLDER_ADD_CAP`) → erreur `other` « Trop de résultats (612 345) pour un dossier (max 500 000) » sans rien ajouter. `add_to_folder` n'a pas de plafond |
| `save_attachment` (**modifiée**) | `mailboxId, id, attachmentIndex` → `string \| null` | le dialogue natif « Enregistrer sous » est ouvert côté Rust (`tauri_plugin_dialog`, dossier Téléchargements, nom assaini) ; `null` si annulé ; le chemin écrit sinon. `destPath` disparaît du contrat (défense en profondeur, SEC-10). |

### Recherche

- Opérateurs `tag:"Nom"` et `folder:"Nom"` (valeur = mot ou phrase ; casse ignorée). AST : `Node::Tag(String)`,
  `Node::Folder(String)` produits par `query::parse` ; la couche état les résout en `Node::IdSet(Vec<u64>)`
  (nom inconnu → `IdSet(vec![])` + avertissement `Tag inconnu : "Nom"` / `Dossier inconnu : "Nom"`, une seule fois
  par nom) avant `MailboxIndex::search` ; l'index traduit `IdSet` en `TermSetQuery` sur le champ `id`. `-tag:x` =
  messages sans ce tag (tous les messages si le tag est inconnu). Valeur vide → avertissement, opérateur ignoré.
  `highlight_terms` n'inclut pas les noms de tags/dossiers.
- `MessageSummary.tag_ids` / `folder_ids` : remplis par la couche état sur chaque résultat de `search`,
  `get_message` (summary + thread), dans l'ordre de création des tags / dossiers. Vides côté index.
- `AnnotationsView.tags` / `folders` : triés par nom en minuscules (ordre des points de code), puis par id ; l'UI
  re-trie selon la langue (`Intl.Collator`). `count` = nombre de messages (ids) de l'index courant ; des doublons
  de Message-ID partagent leurs annotations et comptent chacun.
- Résolution clé ↔ `id` : champ tantivy `message_key` (STRING | FAST) contenant `annotations::message_key`
  de chaque message (`message_id`, déjà indexé tel quel en STRING mais sensible à la casse, est inchangé).
  Tout changement de schéma ou du contenu indexé incrémente `index::schema::INDEX_FORMAT_VERSION` (= 4), stocké dans
  `mailbox-meta.json` (`index_format`, absent = 0) et comparé à la réouverture (≠ → `stale` « Format d'index
  obsolète », réindexation) ; `app_version` reste informatif.

### Persistance

`app_local_data_dir/annotations/<mailbox_id>.json`, écriture atomique, JSON compact, `version: 1`, clés
`mid:<message-id en minuscules ASCII>` ou `h:<32 hex>` (`annotations::message_key` ; Message-ID absent ou de plus de
998 octets → `annotations::content_key`, empreinte BLAKE3 de l'en-tête `Date` brut, du sujet, de `From`/`To`/`Cc`,
des corps texte et HTML sans `\r` et des noms/types/tailles des pièces jointes : indépendante de la position du
message et des en-têtes d'état réécrits par les clients ; deux messages de contenu identique partagent leurs
annotations, comme des Message-ID dupliqués). Les clés de position `seq:<id>` de la v0.2.0 sont migrées à la première
résolution vers la clé `h:` du message à cette position si le fichier mbox indexé n'a pas été modifié depuis la
dernière écriture des annotations ; sinon (ou position vide / occupée par un message à Message-ID) elles deviennent
`orphan:seq:<id>`, conservées mais jamais résolues.
Le fichier n'est créé qu'à la première modification ; une clé sans plus aucune annotation en est retirée ; une
assignation sans effet n'écrit rien.
Fichier illisible pour une autre raison (droits…) : modifications refusées pour ne pas l'écraser. Fichier corrompu → renommé `.bak-<horodatage>`, store vide,
avertissement journalisé. `remove_mailbox` déplace le fichier dans `annotations/removed/<mailbox_id>.<taille>.<mtime>.json`
(signature du fichier mbox au retrait). `open_mailbox` d'un chemin jamais enregistré et sans annotations reprend celles
d'un fichier déplacé ou renommé, reconnu à sa signature (taille + date de modification) : copie du fichier d'une
mailbox `missing` de même signature, sinon la sauvegarde `removed/` la plus récente de même signature (déplacée).
Après (ré)indexation (`ready`), les clés sont
résolues en ids ; une clé introuvable est conservée dans le fichier mais ignorée (count exclut les introuvables).
Mailbox sans index (`missing`, `stale`, première indexation) : CRUD tags/dossiers possible, `count` = nombre de clés
annotées ; les assignations (`set_message_tags`, `*_folder`) exigent une mailbox prête (erreur `index` sinon).

### Événements et liens

- Fenêtre `main` : `"create": false` dans `tauri.conf.json` ; créée dans `setup` (`lib.rs::create_main_window`,
  `WebviewWindowBuilder::from_config`, après `app.manage(AppState)`) pour y poser le gestionnaire `on_new_window`
  (`links::classify_new_window`). Toute option de fenêtre se déclare toujours dans `tauri.conf.json`.
- `mailto-requested` `{ address }` : émis par le backend quand la webview demande une nouvelle fenêtre vers
  `mailto:` (clic dans l'iframe sandbox sous WebKit/macOS) ; l'UI copie l'adresse et affiche un toast.
- Nouvelle fenêtre vers `http(s)` : ouverte par le backend via `tauri_plugin_opener::open_url`, puis refusée
  (`NewWindowResponse::Deny`). L'origine de l'application (`tauri://localhost`, `tauri.localhost`, `ipc.localhost`,
  `asset.localhost`, serveur de dev en debug) et tout autre schéma sont refusés silencieusement (journal `debug`).
  Adresse `mailto:` : partie avant `?`, `%XX` décodés, sans caractère de contrôle (Cc), de mise en forme invisible
  (Cf : bidi, largeur nulle, BOM) ni U+2028/U+2029, ≤ 2 048 octets.
  Le frontend applique la même règle (plus stricte : contrôles `\p{Cc}`, formats `\p{Cf}`, U+2028/U+2029)
  à toute adresse copiée (`lib/annotations.ts::cleanAddress`, appelée par `copyAddress`), y compris
  un `mailto:` intercepté dans l'iframe (WebView2) ou reçu par `mailto-requested`.
- `Api.copyText` : plugin `clipboard-manager` (`clipboard-manager:allow-write-text`) ; mock → `navigator.clipboard`.
- Permissions de la webview (`src-tauri/capabilities/default.json`, moindre privilège) : `dialog:allow-open`,
  `opener:allow-open-url` limité à `http://*` / `https://*`, `clipboard-manager:allow-write-text`, `core:default`,
  `core:window:allow-set-title`, `log:default`. Les dialogues « Enregistrer sous » et de confirmation sont ouverts
  côté Rust, rattachés à la fenêtre appelante (modaux).
- `Api.openExternal` : `http`/`https` uniquement côté front (toast sinon).
