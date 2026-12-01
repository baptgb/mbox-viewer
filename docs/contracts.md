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
| `list_mailboxes` | — | `MailboxInfo[]` | Restaure `mailboxes.json` au démarrage ; fichiers absents → `missing`, modifiés → `stale`. Le frontend l'appelle **après** avoir branché ses écouteurs : le premier appel libère les `open-files` reçus avant (argv, seconde instance, ouverture Finder au lancement). |
| `remove_mailbox` | `mailboxId` | — | Annule l'indexation en cours, supprime l'index et l'entrée persistée. |
| `reindex_mailbox` | `mailboxId` | `MailboxInfo` | Reconstruit l'index (dans un dossier à part). Fichier inchangé : la mailbox reste `ready` et consultable avec `progress` renseigné jusqu'au remplacement ; annulation/échec → l'ancien index est conservé. Sinon statut `indexing`. |
| `cancel_indexing` | `mailboxId` | — | Idempotent. |
| `search` | `mailboxId, query, offset, limit, sort?` | `SearchResponse` | `query` vide → tous les messages ; `limit` borné à 200 ; `sort` défaut `date_desc`. |
| `get_message` | `mailboxId, id` | `MessageDetail` | Relit le message dans le fichier mbox. |
| `get_raw_message` | `mailboxId, id` | `string` | UTF-8 lossy. |
| `save_attachment` | `mailboxId, id, attachmentIndex, destPath` | — | Fichier marqué « téléchargé » (quarantaine macOS / Mark-of-the-Web Windows). |
| `open_attachment` | `mailboxId, id, attachmentIndex` | — | Fichier temporaire marqué « téléchargé » + `tauri_plugin_opener::open_path`. Exécutables / images disque refusés (erreur) ; archives, documents à macros, HTML/SVG : dialogue natif de confirmation (refus → résolution sans erreur, rien n'est ouvert). |
| `suggest_senders` | `mailboxId, prefix` | `Suggestion[]` | ≤ 10 résultats. |

Erreur : la promesse `invoke` est rejetée avec `AppError` (`{kind, message}`).

## Événements backend → frontend

| Nom | Payload | Quand |
|---|---|---|
| `indexing-progress` | `IndexingProgress` | ≤ 10×/s pendant l'indexation, puis phase finale |
| `mailbox-updated` | `MailboxInfo` | changement de statut (ready/error/cancelled/removed…), y compris fichier modifié (`stale`) ou disparu (`missing`) détecté en relisant un message |
| `open-files` | `string[]` | menu Fichier › Ouvrir (après dialogue natif côté Rust), association `.mbox` (macOS `RunEvent::Opened`, Windows argv au lancement ou d'une seconde instance — plugin single-instance), différé jusqu'au premier `list_mailboxes` |

Le drag-and-drop utilise l'événement natif de la webview (`onDragDropEvent`), pas un événement custom.

## Invariants

- `MessageSummary.id` est l'identifiant stable d'un message dans une mailbox (0..n-1, ordre du fichier).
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
