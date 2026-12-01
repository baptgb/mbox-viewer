# Contrats d'interface

**Source de vérité = le code squelette** (signatures publiques, doc-commentaires de contrat) :

| Couche | Fichier | Rôle |
|---|---|---|
| Erreurs | `src-tauri/src/error.rs` | `AppError` → `{kind, message}` |
| mbox | `src-tauri/src/mbox/splitter.rs`, `message.rs` | `MboxSplitter`, `RawMessage`, `ParsedMessage`, `parse_message`, `attachment_bytes` |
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
| `list_mailboxes` | — | `MailboxInfo[]` | Restaure `mailboxes.json` au démarrage ; fichiers absents → `missing`, modifiés → `stale`. |
| `remove_mailbox` | `mailboxId` | — | Annule l'indexation en cours, supprime l'index et l'entrée persistée. |
| `reindex_mailbox` | `mailboxId` | `MailboxInfo` | Reconstruit l'index. |
| `cancel_indexing` | `mailboxId` | — | Idempotent. |
| `search` | `mailboxId, query, offset, limit, sort?` | `SearchResponse` | `query` vide → tous les messages ; `limit` borné à 200 ; `sort` défaut `date_desc`. |
| `get_message` | `mailboxId, id` | `MessageDetail` | Relit le message dans le fichier mbox. |
| `get_raw_message` | `mailboxId, id` | `string` | UTF-8 lossy. |
| `save_attachment` | `mailboxId, id, attachmentIndex, destPath` | — | |
| `open_attachment` | `mailboxId, id, attachmentIndex` | — | Fichier temporaire + `tauri_plugin_opener::open_path`. |
| `suggest_senders` | `mailboxId, prefix` | `Suggestion[]` | ≤ 10 résultats. |

Erreur : la promesse `invoke` est rejetée avec `AppError` (`{kind, message}`).

## Événements backend → frontend

| Nom | Payload | Quand |
|---|---|---|
| `indexing-progress` | `IndexingProgress` | ≤ 10×/s pendant l'indexation, puis phase finale |
| `mailbox-updated` | `MailboxInfo` | changement de statut (ready/error/cancelled/removed…) |
| `open-files` | `string[]` | menu Fichier › Ouvrir (après dialogue natif côté Rust), association `.mbox` (macOS `RunEvent::Opened`, Windows argv) |

Le drag-and-drop utilise l'événement natif de la webview (`onDragDropEvent`), pas un événement custom.

## Invariants

- `MessageSummary.id` est l'identifiant stable d'un message dans une mailbox (0..n-1, ordre du fichier).
- Dates : secondes Unix UTC partout ; l'UI formate en heure locale.
- `snippet` et `preview` : texte brut échappé HTML ; seul `<b>` est autorisé dans `snippet`.
- `html_body` est brut : **le frontend doit** l'assainir (DOMPurify) et le rendre dans un
  `<iframe sandbox>` sans `allow-scripts`, images distantes bloquées par défaut.
- Les labels Gmail sont indexés tels quels (casse conservée dans `labels`/facettes ; comparaison pliée dans la recherche).
