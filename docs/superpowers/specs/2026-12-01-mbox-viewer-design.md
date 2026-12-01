# Mbox Viewer — spécification de conception

Date : 2026-12-01. Statut : validée pour implémentation (mode autonome, décisions
documentées ci-dessous ; l'utilisateur a demandé un pilotage sans interruption).

## 1. Objectif

Une application desktop pour **macOS et Windows** qui :

1. ouvre des fichiers `.mbox` (y compris très gros : exports Gmail Takeout de plusieurs Go) ;
2. **indexe correctement** chaque message (en-têtes décodés, corps texte, pièces jointes,
   labels Gmail) de façon persistante — réouvrir un mbox déjà indexé est instantané ;
3. fournit une **recherche façon Gmail** : rapide (< 100 ms), opérateurs `from:` `to:` `subject:`
   `has:attachment` `filename:` `label:` `before:` `after:` `older_than:` `newer_than:`
   `larger:` `smaller:` `is:` `in:`, phrases exactes, négation `-`, `OR`, parenthèses,
   insensible aux accents et à la casse, extraits surlignés ;
4. est livrée sous forme d'**exécutables distribuables** : `.dmg` macOS (universel) et
   installeur `.exe` Windows (NSIS), plus un workflow GitHub Actions pour reproduire les builds.

Hors périmètre v1 : envoi/réponse d'emails, modification du mbox, synchronisation IMAP,
indexation incrémentale (un mbox modifié est réindexé entièrement), signature/notarisation
Apple et signature Authenticode (pas de certificat disponible — voir §9).

## 2. Choix de stack et justification

| Choix | Alternative écartée | Pourquoi |
|---|---|---|
| **Tauri 2** (fenêtre, menus, dialogues natifs ; UI dans la webview système) | Electron (lourd, non natif), SwiftUI + WinUI (deux bases de code), Flutter/Qt (toolchains lourdes) | Binaire ~10 Mo, menus/dialogues/associations de fichiers natifs, build `.dmg` + `.exe` intégré, compilation croisée Windows depuis macOS possible (`cargo-xwin` + NSIS) |
| **Rust** backend | Node côté backend | Parsing de Go de mbox en streaming et indexation multithread sans bloquer l'UI |
| **tantivy 0.27** (moteur plein texte type Lucene, pur Rust) | SQLite FTS5 (C, moins bon ranking, pas de facettes), Meilisearch (serveur) | Index persistant sur disque, BM25, champs rapides pour tri par date et plages, facettes pour les labels, extraits surlignés, 100 % Rust (pas de C à cross-compiler) |
| **mail-parser 1.0** (pur Rust, feature `full_encoding` : charsets CJK ISO-2022-JP, Shift_JIS, GB2312/GBK, Big5, EUC-KR) | mailparse | Décodage RFC 2047/2231, charsets, MIME imbriqué, HTML→texte intégré |
| **React 19 + TS + Vite**, `zustand`, `@tanstack/react-virtual`, `dompurify` | Svelte | Écosystème maîtrisé, liste virtualisée indispensable pour 1 M de messages |

Interprétation de « interface native » : fenêtre, barre de menus, raccourcis, dialogues de
fichiers, drag-and-drop et association `.mbox` sont natifs (Tauri) ; le rendu de l'UI utilise
la webview du système (WebKit sur macOS, WebView2 sur Windows) avec une police système et un
thème clair/sombre suivant l'OS.

## 3. Architecture

```
src-tauri/src/
  main.rs            point d'entrée
  lib.rs             Builder Tauri : plugins, état, menu, événements, enregistrement des commandes
  error.rs           AppError (thiserror) sérialisée vers le front {kind, message}
  mbox/              lecture du fichier mbox
    splitter.rs      découpage en streaming → RawMessage {offset, length, bytes}
    message.rs       RawMessage → ParsedMessage (mail-parser), dé-échappement mboxrd, pièces jointes
  query/             langage de recherche façon Gmail → AST (Query)
  index/             tantivy : schéma, écriture, recherche, extraits, facettes labels
    indexer.rs       pipeline mbox → index, parallélisé (rayon), progression, annulation
  state.rs           AppState : registre des mailboxes, index ouverts, jobs d'indexation
  commands/          commandes Tauri (fines : validation + délégation)
src/
  api/types.ts       miroir TS des DTO Rust (voir docs/contracts.md)
  api/index.ts       sélection tauri.ts (invoke) ou mock.ts (navigateur / E2E)
  store.ts           état global zustand
  i18n.ts            chaînes fr/en
  components/        Sidebar, SearchBar, MessageList, MessageView, Welcome, …
```

### 3.1 Flux « ouvrir un mbox »

1. Front : menu Fichier › Ouvrir (Cmd/Ctrl+O), bouton, drag-and-drop, ou association `.mbox`
   → `open_mailbox(path)`.
2. Rust : `mailbox_id = blake3(chemin canonique)[..16]`. Dossier d'index :
   `app_data_dir/indexes/<id>/`. Si `meta.json` existe avec la même taille + mtime du fichier
   → statut `Ready` immédiat. Sinon → statut `Indexing`, job en arrière-plan.
3. Job : `MboxSplitter` lit le fichier en streaming (lecture bufferisée + `memchr`, sans mmap : un
   fichier tronqué pendant la lecture donne une erreur, pas un SIGBUS) et émet des
   `RawMessage` ; les messages sont parsés par lots en parallèle (rayon) puis ajoutés à
   l'`IndexWriter` tantivy (heap 256 Mo, commit toutes les ~20 000 msgs). Événement
   `indexing-progress` au plus 10×/s. Un message illisible est compté dans `errors` et indexé
   avec ce qui a pu être extrait (sujet « (message illisible) » au pire) : **jamais de panic**.
4. Fin : `mailbox-meta.json` écrit (taille, mtime, nb messages, erreurs, date, version de l'app), événement
   `mailbox-updated` avec `MailboxInfo` (statut `Ready`), facettes labels calculées.
5. Annulation : `cancel_indexing(id)` positionne un `AtomicBool` ; l'index partiel est supprimé.

### 3.2 Flux « rechercher »

1. Front : saisie dans la barre (déclenchement à Entrée + debounce 250 ms), filtres avancés
   (popover) qui produisent du texte de requête (comme Gmail).
2. `search(mailbox_id, query, offset, limit, sort)` → `query::parse` → AST → requête tantivy
   (BooleanQuery ; texte libre = `subject^3 OR from^2 OR to OR body OR attachment_names`) →
   tri par `date` (champ rapide) desc par défaut, ou pertinence BM25 → champs stockés →
   `SearchResponse {total, items, matched_terms, warnings, took_ms}` avec extraits surlignés
   (`<b>…</b>`, échappés HTML côté Rust).
3. Requête vide → tous les messages triés par date desc (vue « boîte »).
4. Pagination par `offset/limit` (50 par page), défilement infini côté front.

### 3.3 Flux « lire un message »

`get_message(mailbox_id, id)` → position `(offset, length)` lue dans l'index → lecture
directe des octets dans le fichier mbox (seek, pas de rechargement) → `parse_message` →
`MessageDetail` (en-têtes, corps texte, corps HTML brut, pièces jointes, messages du même fil).
Le front affiche le HTML **assaini par DOMPurify** dans un `<iframe sandbox>` (`srcdoc`,
sans scripts, images distantes bloquées par défaut avec bouton « Afficher les images »),
sinon le texte avec liens détectés. Pièces jointes : `save_attachment` (dialogue natif) et
`open_attachment` (fichier temporaire + application par défaut).

## 4. Schéma d'index (tantivy)

| Champ | Type | Options | Usage |
|---|---|---|---|
| `id` | u64 | INDEXED, STORED, FAST | identifiant séquentiel dans le mbox |
| `offset`, `length` | u64 | STORED | position dans le fichier |
| `message_id`, `thread_id` | STRING | STORED (+ INDEXED pour `thread_id`) | fil de discussion |
| `date` | i64 (s UTC) | INDEXED, STORED, FAST | tri, `before:`/`after:` ; fallback ligne `From_`, sinon 0 |
| `from`, `to`, `cc`, `bcc` | TEXT | tokenizer `email`, STORED (JSON `[{name,address}]`) | `from:` cherche nom ou adresse ; `john.doe@ex.com` → `john` `doe` `john.doe@ex.com` `ex.com` |
| `from_addr` | STRING | INDEXED, FAST | suggestions d'expéditeurs, filtre exact |
| `subject` | TEXT | tokenizer `text`, STORED | |
| `body` | TEXT | tokenizer `text`, STORED (tronqué à 64 Ko pour les extraits) | texte brut ou HTML→texte |
| `attachment_names` | TEXT | tokenizer `filename`, STORED | `filename:` |
| `has_attachment` | u64 0/1 | INDEXED, FAST | `has:attachment` |
| `attachment_count`, `size` | u64 | STORED, FAST (`size` INDEXED) | `larger:`/`smaller:` |
| `labels` | TEXT (tokenizer `label` : un label = un token, plus sa forme slug `a-b` ; casse/accents pliés) | STORED | `label:`, `is:`, `in:` |
| `label_facet` | FACET `/label/<nom>` | | compteurs de la barre latérale |
| `preview` | STORED uniquement | | 160 premiers caractères du corps |

Tokenizer `text` : `SimpleTokenizer` → troncature des tokens à 64 octets → `LowerCaser` →
`AsciiFoldingFilter` (« réunion » = « reunion »). Pas de stemming (précision type Gmail).
Tokenizer `email` : découpe sur `[^a-z0-9@._-]` puis émet aussi les sous-tokens séparés par
`.` `@` `_` `-`, plus le domaine. Tokenizer `filename` : découpe sur `[^alnum]` + le nom
complet en minuscules.

## 5. Langage de requête

```
query    := or_expr
or_expr  := and_expr ( ('OR' | '|') and_expr )*
and_expr := unary+                             -- AND implicite ; 'AND' accepté et ignoré
unary    := '-' atom | atom
atom     := '(' or_expr ')' | '{' unary+ '}'   -- {a b} = a OR b (syntaxe Gmail)
          | field ':' value | '"' phrase '"' | word
value    := '(' or_expr ')' | '"' phrase '"' | word
```

Opérateurs : `from: to: cc: bcc: subject: body: filename: label: has:attachment
before: after: older_than: newer_than: larger: smaller: is:(unread|read|starred|important)
in:(inbox|sent|drafts|spam|trash|anywhere) thread:`. `is:`/`in:` sont des alias de labels
Gmail, noms anglais et français (`Unread`/`Non lus`, `Starred`/`Suivis`, `Inbox`/`Boîte de
réception`, `Sent`/`Envoyés`/`Messages envoyés`…). Mot avec `*` final → préfixe (tous les termes
correspondants, sans limite ; seul le surlignage des extraits est borné). Dates acceptées :
`YYYY/MM/DD`, `YYYY-MM-DD`, `DD/MM/YYYY` (convention française, documentée dans l'aide),
`YYYY/MM`, `YYYY` ; `older_than:`/`newer_than:` avec `d`, `w`, `m`, `y`. Tailles : `10M`,
`500K`, `1G`, octets nus. Bornes de dates en fuseau local, `after:` inclusif, `before:`
exclusif. Opérateur inconnu (`foo:bar`) → texte libre + avertissement. Le parseur **ne lève
jamais d'erreur** : il retourne une `Query` au mieux + `warnings`.

## 6. Interface utilisateur (façon Gmail)

- **Barre supérieure** : barre de recherche centrale large (loupe, effacer, chevron → popover
  « Recherche avancée » : De, À, Objet, Contient les mots, Ne contient pas, Taille, Date,
  Pièce jointe → génère la requête texte), bouton Ouvrir.
- **Barre latérale** : mailboxes ouvertes (nom, nb messages, barre de progression
  d'indexation, menu contextuel : réindexer / retirer), labels de la mailbox active avec
  compteurs (facettes), aide des opérateurs.
- **Liste** virtualisée : expéditeur, objet + extrait surligné, date relative, trombone,
  puces de labels ; compteur de résultats, tri date/pertinence, défilement infini.
- **Volet de lecture** (droite ; masquable) : en-têtes, labels, pièces jointes (ouvrir /
  enregistrer), corps, « Afficher les images », « Afficher la source », messages du même fil,
  navigation précédent/suivant.
- **Accueil** : état vide avec bouton Ouvrir + zone de dépôt + fichiers récents.
- Raccourcis : `/` focus recherche, `↑/↓` ou `j/k`, `Entrée`, `Échap`, `Cmd/Ctrl+O`.
- Thème clair/sombre automatique, police système, densité compacte. Textes fr/en selon la
  langue système (`src/i18n.ts`).
- Mode mock (hors Tauri) avec ~40 messages fictifs réalistes → dev navigateur + Playwright.

## 7. Gestion des erreurs

`AppError {kind, message}` sérialisée vers le front, affichée en toast. Fichier manquant à la
réouverture → statut `Missing` dans la barre latérale (action : retirer). Fichier modifié →
`Stale` → réindexation automatique proposée. Message individuel illisible → indexé dégradé,
compté, consultable (« Afficher la source » montre les octets bruts en UTF-8 lossy).

## 8. Performance (objectifs mesurés en §10)

- Indexation ≥ 50 Mo/s sur Apple Silicon (1 Go ≈ 100 k messages en < 30 s), mémoire < 600 Mo.
- Recherche < 100 ms sur 1 M de messages (p95), affichage de la première page < 200 ms.
- UI fluide pendant l'indexation (travail hors thread principal, événements throttlés).

## 9. Packaging et distribution

- macOS : `tauri build --target universal-apple-darwin` → `Mbox Viewer.app` + `.dmg`.
  Signature ad hoc (pas de compte développeur) : au premier lancement, clic droit › Ouvrir
  ou `xattr -cr "/Applications/Mbox Viewer.app"`. Documenté dans `README.md`.
- Windows : depuis macOS, `tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc
  --bundles nsis` → `Mbox Viewer_x.y.z_x64-setup.exe` (WebView2 téléchargé par l'installeur
  si absent). Non signé : avertissement SmartScreen « Informations complémentaires › Exécuter
  quand même », documenté.
- `.github/workflows/release.yml` : `tauri-apps/tauri-action` sur `macos-latest` et
  `windows-latest`, déclenché par tag `v*` ou manuellement → artefacts téléchargeables.
- `scripts/package.sh` : enchaîne les builds et copie les artefacts dans `release/`.
- Association de fichiers `.mbox` déclarée dans `tauri.conf.json`.

## 10. Tests

- Rust : tests unitaires par module ; fixtures `src-tauri/tests/fixtures/*.mbox` couvrant
  mboxrd (`>From`), « From » en début de ligne dans un corps sans ligne vide avant, CRLF,
  multipart imbriqué, RFC 2047 (UTF-8/ISO-8859-1, base64/QP), corps ISO-8859-1/Windows-1252, charsets CJK (ISO-2022-JP, GB2312, Shift_JIS, EUC-KR, Big5),
  pièces jointes (nom RFC 2231), Date absente/invalide, Message-ID dupliqué, labels Gmail,
  message vide, octets non UTF-8, ligne géante. Générateur de mbox synthétique (100 k msgs)
  pour un test de performance `#[ignore]`.
- Front : vitest (store, i18n, surlignage) ; E2E Playwright sur le mode mock.
- Revue adversariale (correction, sécurité du rendu HTML, robustesse mbox, perf, portabilité
  Windows) avant packaging.
