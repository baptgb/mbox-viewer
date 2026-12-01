# Mbox Viewer — couche d'annotations : dossiers virtuels, tags, confort de lecture

Date : 2026-12-01. Complète la spec principale (`2026-12-01-mbox-viewer-design.md`). Statut :
validée pour implémentation (demande de l'utilisateur, décisions de détail prises en autonomie).

## 1. Besoin

L'archive est en lecture seule ; l'utilisateur veut **enrichir sa lecture** sans modifier le
fichier :

1. copier n'importe quelle adresse email affichée en un clic (survol → bouton copier) ;
2. cliquer les liens des emails (HTML et texte) → navigateur système ;
3. **dossiers virtuels** : créés à partir des résultats d'une recherche, complétés manuellement
   par glisser-déposer ou menu contextuel ; un message peut être dans plusieurs dossiers ;
4. **tags** : un tag = un nom + une couleur parmi 16 ; plusieurs tags par message ; retrouver
   les messages taggés ;
5. la barre latérale liste dossiers et tags (avec compteurs) ; renommer/supprimer via clic
   droit ; clic droit sur un message → appliquer des tags / ajouter à un dossier.

Hors périmètre : partage/export des annotations, dossiers dynamiques (requêtes enregistrées
réévaluées en continu — un dossier mémorise sa requête d'origine, mais son contenu est statique),
tags globaux inter-mailboxes.

## 2. Décisions

| Sujet | Décision | Raison |
|---|---|---|
| Portée | Dossiers et tags **par mailbox** | Un dossier = ensemble de messages d'un fichier ; simple et prévisible |
| Persistance | `app_data_dir/annotations/<mailbox_id>.json`, écriture atomique, versionné | Indépendant de l'index (qui peut être reconstruit) |
| Clé de message | `mid:<Message-ID normalisé>` si présent, sinon `h:<empreinte du contenu>` (la position `seq:<id>` de la v0.2.0 suivait la place dans le fichier, pas le message : migrée) | Survit à une réindexation si le fichier a changé (ajout, suppression, compaction) ; les doublons de Message-ID ou de contenu partagent leurs annotations (accepté) |
| Résolution clé → id | À l'ouverture (mailbox `ready`), `message_id` devient un champ **indexé** de tantivy ; une recherche par terme par clé ; cache en mémoire mis à jour incrémentalement | O(N annotés) à l'ouverture, instantané ensuite |
| Recherche | Nouveaux opérateurs `tag:"Nom"` et `folder:"Nom"` (combinables, négation OK) ; l'AST porte `Tag(String)` / `Folder(String)`, résolus par la couche état en `IdSet(Vec<u64>)` que l'index traduit en `TermSetQuery` sur `id` | Zéro re-indexation quand on tague ; dossiers de 100 k messages restent rapides |
| Dossier depuis une recherche | Commande serveur qui exécute la requête pour **tous** les ids (plafond 500 000) et les ajoute | Pas limité à la page chargée |
| Menus contextuels | Composant HTML maison (pas de menu natif) | Cases à cocher colorées, identique macOS/Windows |
| Glisser-déposer interne | **Pointer events** maison (pas l'API HTML5 DnD) | L'interception native du drop de fichiers par Tauri casse le DnD HTML5 sur WebView2 |
| Liens | Iframe `sandbox="allow-same-origin"` (toujours sans scripts) ; le parent intercepte les clics et ouvre `http(s)` via le plugin opener ; `mailto:` → **copie l'adresse** (archive en lecture seule) | Sécurité conservée, UX cohérente |
| Presse-papiers | Plugin `clipboard-manager` côté Tauri, `navigator.clipboard` en mock, via `Api.copyText` | Fiabilité dans la webview |

## 3. Modèle de données (fichier `annotations/<mailbox_id>.json`)

```json
{
  "version": 1,
  "tags":    [{ "id": "t_8f3a", "name": "Client Atlas", "color": 11, "created_at": 1764600000 }],
  "folders": [{ "id": "f_1c2d", "name": "Factures 2026", "query": "label:Factures after:2026", "created_at": 1764600000 }],
  "messages": { "mid:abc@example.fr": { "tags": ["t_8f3a"], "folders": ["f_1c2d"] } }
}
```

Couleurs : index `0..15` → palette fixe (identique Rust/TS) : rouge, orange, ambre, jaune, lime,
vert, émeraude, sarcelle, cyan, ciel, bleu, indigo, violet, pourpre, rose, rose vif. Noms de tags
et de dossiers : non vides, ≤ 60 caractères, uniques (insensible à la casse) dans leur mailbox.

## 4. Contrats (ajouts)

Rust : `src-tauri/src/annotations.rs` (store + runtime), `query::Node::{Tag, Folder, IdSet}`,
`MessageSummary.tag_ids: Vec<String>` et `MessageSummary.folder_ids: Vec<String>` remplis par
la couche état après chaque recherche / `get_message`. Champ tantivy `message_id` indexé
(STRING) → `APP_VERSION`/version de schéma incrémentée (les index existants sont reconstruits).

Commandes Tauri (toutes retournent `AnnotationsView` après mutation) :

| Commande | Paramètres |
|---|---|
| `get_annotations` | `mailboxId` |
| `create_tag` / `update_tag` / `delete_tag` | `mailboxId, name, color` / `mailboxId, tagId, name?, color?` / `mailboxId, tagId` |
| `create_folder` / `rename_folder` / `delete_folder` | `mailboxId, name, query?` / `mailboxId, folderId, name` / `mailboxId, folderId` |
| `set_message_tags` | `mailboxId, ids: number[], add: string[], remove: string[]` |
| `add_to_folder` / `remove_from_folder` | `mailboxId, folderId, ids: number[]` |
| `add_search_to_folder` | `mailboxId, folderId, query` (plafond 500 000 ids, erreur claire au-delà) |

```ts
interface TagInfo { id: string; name: string; color: number; count: number }
interface FolderInfo { id: string; name: string; query: string | null; count: number; created_at: number }
interface AnnotationsView { mailbox_id: string; tags: TagInfo[]; folders: FolderInfo[] }
```

`Api` (front) : `copyText(text)`, `openUrl(url)` (schémas `http`, `https` uniquement ; le reste est
refusé avec toast), et les méthodes miroir des commandes ci-dessus. Mock : persistance en mémoire
(+ `localStorage` facultatif).

## 5. Interface

- **Barre latérale** : sections « Dossiers » et « Tags » sous « Labels », chacune avec un bouton
  « + » (création inline : nom ; pour un tag, grille des 16 couleurs). Lignes : icône dossier /
  pastille de couleur, nom, compteur. Clic → requête `folder:"…"` / `tag:"…"`. Clic droit →
  Renommer, Changer la couleur (tag), Relancer la recherche d'origine (dossier avec requête),
  Supprimer (confirmation ; supprimer un tag/dossier retire ses références). Cible de dépôt
  surlignée pendant un glisser.
- **Liste** : sélection multiple (Cmd/Ctrl+clic, Maj+clic, Cmd/Ctrl+A), pastilles de tags sur chaque
  ligne (3 max + « +n »). Clic droit sur une ligne (agit sur la sélection si la ligne en fait
  partie) → « Tags » (cases à cocher colorées + « Nouveau tag… »), « Ajouter au dossier »
  (liste + « Nouveau dossier… »), « Retirer du dossier » (quand la requête courante est un
  `folder:`), « Copier l'adresse de l'expéditeur ». Glisser une ou plusieurs lignes (fantôme avec
  le nombre) vers un dossier ou un tag de la barre latérale.
- **En-tête de liste** : quand une requête est active, bouton « Enregistrer dans un dossier ▾ »
  (dossier existant ou « Nouveau dossier… », nom proposé = requête) → `add_search_to_folder`.
- **Volet de lecture** : sous le sujet, chips des tags (avec « + » qui ouvre le sélecteur) et
  des dossiers ; chaque adresse (De/À/Cc/Cci/Répondre à, fil, corps texte linkifié, `mailto:`
  HTML) affiche au survol un bouton « Copier » → toast « Adresse copiée ». Liens `http(s)` →
  navigateur système ; autres schémas ignorés avec toast.
- **Aide** : les deux opérateurs ajoutés au tableau. Tout est traduit fr/en.

## 6. Tests

Rust : store (CRUD, unicité, atomicité, fichier corrompu → sauvegarde `.bak` + reprise vide),
résolution clé → id (avec et sans Message-ID, doublons), `tag:`/`folder:` dans le parseur et
l'index (TermSetQuery, négation, combinaison), `add_search_to_folder` avec plafond, remap
après réindexation d'un fichier modifié. Front : store (sélection multiple), menu contextuel,
sélecteur de tags, DnD pointer (simulation d'événements), copie d'adresse, interception des
liens, mock des commandes. E2E Playwright : créer un tag, l'appliquer via clic droit, le
retrouver via la barre latérale, créer un dossier depuis une recherche, glisser un message dedans.
