# Mbox Viewer

Application de bureau pour **macOS** et **Windows** qui ouvre des fichiers `.mbox` (y compris les
exports Gmail Takeout de plusieurs Go), indexe les emails sur votre ordinateur et offre une
recherche instantanée façon Gmail.

- Indexation persistante : rouvrir un mbox déjà indexé est immédiat (réindexation automatique
  proposée si le fichier a changé).
- Recherche plein texte insensible aux accents et à la casse, opérateurs Gmail, extraits surlignés.
- Lecture des messages : en-têtes, libellés Gmail, corps texte ou HTML, pièces jointes (ouvrir /
  enregistrer), source brute, messages du même fil. Liens ouverts dans le navigateur, adresses
  copiables en un clic.
- Dossiers virtuels et tags colorés pour classer l'archive sans jamais modifier le fichier `.mbox`.
- Vie privée : tout reste en local, aucune connexion réseau. Les images distantes des emails HTML
  sont bloquées par défaut (bouton « Afficher les images ») et aucun script d'email n'est exécuté.
- Interface en français ou en anglais selon la langue du système, thème clair/sombre automatique.

## Installation

### macOS (10.15 ou plus récent, Intel et Apple Silicon)

1. Ouvrez `Mbox Viewer_<version>_universal.dmg` et glissez **Mbox Viewer** dans **Applications**.
2. L'application est signée « ad hoc » (sans certificat Apple) : Gatekeeper bloque le premier
   lancement. Au choix :
   - Terminal (recommandé, surtout si macOS indique que l'application « est endommagée ») :
     ```sh
     xattr -cr "/Applications/Mbox Viewer.app"
     ```
   - ou clic droit (Ctrl-clic) sur l'application › **Ouvrir** › **Ouvrir** (macOS 14 et antérieurs) ;
   - ou, après une première tentative d'ouverture, **Réglages Système › Confidentialité et
     sécurité › Ouvrir quand même** (macOS 15 et suivants).

   Les lancements suivants se font normalement.

### Windows 10 / 11 (x64)

1. Lancez `Mbox Viewer_<version>_x64-setup.exe`. L'installation se fait pour l'utilisateur courant,
   sans droits administrateur.
2. L'installeur n'est pas signé : Windows SmartScreen affiche « Windows a protégé votre
   ordinateur ». Cliquez sur **Informations complémentaires**, puis **Exécuter quand même**.
3. Le moteur d'affichage **WebView2** (déjà présent sur Windows 11 et la plupart des Windows 10)
   est téléchargé par l'installeur s'il manque : une connexion Internet est alors nécessaire.

Les fichiers `.mbox` sont associés à l'application : un double-clic les ouvre.

## Utilisation

- **Ouvrir un mbox** : bouton **Ouvrir**, menu **Fichier › Ouvrir…** (`⌘O` / `Ctrl+O`),
  glisser-déposer sur la fenêtre, ou double-clic sur un fichier `.mbox`. Extensions acceptées :
  `.mbox` et `.mbx`.
- **Export Apple Mail** : un dossier `Boîte.mbox` contient un fichier nommé `mbox` sans
  extension. Copiez ce fichier en le renommant, par exemple `Boîte.mbox`, puis ouvrez la copie.
- Pendant l'indexation, une barre de progression s'affiche ; l'indexation peut être annulée.
- **Raccourcis** : `/` rechercher, `j`/`k` ou `↓`/`↑` message suivant/précédent, `Entrée`
  ouvrir, `Échap` fermer, `?` aide, `t` tags de la sélection, `Maj+F10` (ou touche Menu) menu
  contextuel de la sélection, `⌘A` / `Ctrl+A` sélectionner les messages chargés,
  `⌘`/`Ctrl`+clic et `Maj`+clic pour une sélection multiple.
- **Adresses et liens** : survolez une adresse (en-têtes, fil, corps) puis cliquez sur
  **Copier**. Les liens `http(s)` s'ouvrent dans le navigateur par défaut ; un lien `mailto:`
  copie l'adresse (l'archive est en lecture seule) ; les autres liens sont ignorés.

### Dossiers virtuels et tags

Chaque mailbox a ses propres dossiers et tags, listés dans la barre latérale sous les libellés
avec leur nombre de messages.

- **Tag** : un nom et une couleur parmi 16. Un message peut porter plusieurs tags (pastilles sur
  la ligne et chips dans le volet de lecture). Créez-en un avec le **+** de la section Tags, ou
  depuis le menu **Tags** d'un clic droit sur un message (**Nouveau tag…**).
- **Dossier virtuel** : un ensemble de messages ; un message peut être dans plusieurs dossiers.
  Après une recherche, **Enregistrer dans un dossier ▾** ajoute **tous** les résultats (pas
  seulement la page affichée, jusqu'à 500 000 messages) à un dossier existant ou nouveau. Le
  dossier mémorise sa requête d'origine, mais son contenu reste figé : il n'est pas réévalué.
  Complétez-le ensuite par clic droit (**Ajouter au dossier**) ou en glissant un ou plusieurs
  messages sur le dossier ; **Retirer du dossier** est proposé quand le dossier est affiché.
- **Retrouver** : cliquer sur un tag ou un dossier lance `tag:"Nom"` / `folder:"Nom"`. Ces
  opérateurs se combinent avec les autres (`tag:"Client Atlas" has:attachment`,
  `-folder:Archivés`). Casse ignorée ; un nom inconnu ne donne aucun résultat et un avertissement.
- **Gérer** : clic droit sur un tag ou un dossier de la barre latérale → renommer, changer la
  couleur, relancer la recherche d'origine, supprimer (après confirmation ; les messages ne sont
  pas touchés, seule l'annotation disparaît). Renommer un tag ou un dossier met à jour les
  requêtes d'origine des dossiers qui le citent (`tag:"Ancien"` devient `tag:"Nouveau"`).
- **Noms** : 60 caractères au plus, uniques par mailbox (casse ignorée), sans guillemets
  (`"` `“` `”` `«` `»` `„`) pour pouvoir s'écrire `tag:"…"`.

Les annotations sont enregistrées à part, dans `annotations/<identifiant>.json` (voir
[Données](#données-index-et-journaux)). Un message y est désigné par son en-tête
**Message-ID** : les annotations survivent donc à une réindexation, même si le fichier a été
modifié ou si des messages ont été ajoutés avant lui.

Limites :

- un message sans Message-ID (ou avec un Message-ID démesuré) est désigné par sa position dans le
  fichier : si le fichier change, son annotation peut être perdue ou passer à un autre message ;
- des messages qui partagent le même Message-ID (doublons) partagent aussi leurs tags et dossiers ;
- tags et dossiers ne sont ni partagés entre mailboxes, ni exportables ;
- pendant la première indexation (ou si le fichier est introuvable), on peut créer, renommer ou
  supprimer tags et dossiers, mais pas les appliquer aux messages ;
- un fichier d'annotations illisible est mis de côté (`.bak-<date>`) et l'application repart d'un
  ensemble vide.

### Syntaxe de recherche

Plusieurs termes = tous requis (ET implicite). `OR` (ou `|`) pour l'alternative, `-` pour
exclure, parenthèses pour grouper, `"…"` pour une expression exacte, `mot*` pour un préfixe.

| Opérateur | Exemple |
|---|---|
| `from:` `to:` `cc:` `bcc:` | `from:julien`, `to:lea.dubois@gmail.com` |
| `subject:` `body:` | `subject:"compte rendu"` |
| `has:attachment`, `filename:` | `filename:pdf`, `filename:facture` |
| `label:`, `is:`, `in:` | `label:Projets/Atlas`, `is:unread`, `is:starred`, `in:sent` |
| `after:` `before:` | `after:2024/01/01 before:2024/07/01` (aussi `2024-01-01`, `01/01/2024`, `2024/01`, `2024`) |
| `older_than:` `newer_than:` | `newer_than:7d` (`d` jours, `w` semaines, `m` mois de 30 jours, `y` ans) |
| `larger:` `smaller:` | `larger:5M`, `smaller:500K` (entiers ; `K`, `M`, `G` = puissances de 1024) |
| `thread:` | messages d'un même fil |
| `tag:` `folder:` | `tag:"Client Atlas"`, `folder:Factures -tag:payé` (voir ci-dessus) |

Les dates s'entendent en heure locale ; `after:` est inclusif, `before:` exclusif. Un opérateur
inconnu est cherché comme du texte et signalé par un avertissement. Le chevron de la barre de
recherche ouvre un formulaire de recherche avancée qui génère cette syntaxe.

## Données, index et journaux

| Quoi | macOS | Windows |
|---|---|---|
| Registre des mailboxes et index | `~/Library/Application Support/com.mboxviewer.viewer/` | `%LOCALAPPDATA%\com.mboxviewer.viewer\` |
| Dossiers virtuels et tags | même dossier, sous-dossier `annotations/` | même dossier, sous-dossier `annotations\` |
| Journaux | `~/Library/Logs/com.mboxviewer.viewer/` | `%LOCALAPPDATA%\com.mboxviewer.viewer\logs\` |
| Pièces jointes ouvertes (temporaire) | dossier temporaire du système, sous-dossier `mbox-viewer-attachments` | `%TEMP%\mbox-viewer-attachments\` |

Les fichiers `.mbox` ne sont jamais modifiés. Les index sont régénérables (une nouvelle version
de l'application peut les reconstruire au premier lancement) ; les annotations, elles, ne le sont
pas : sauvegardez le dossier `annotations` si vous y tenez. « Retirer » une mailbox (menu
contextuel de la barre latérale) supprime son index **et ses dossiers et tags**.

### Désinstallation

- macOS : supprimez `/Applications/Mbox Viewer.app`, puis les dossiers ci-dessus.
- Windows : **Paramètres › Applications › Mbox Viewer › Désinstaller**, puis supprimez
  `%LOCALAPPDATA%\com.mboxviewer.viewer\` pour effacer les index.

## Développement

Stack : [Tauri 2](https://tauri.app) + Rust (`src-tauri/` : découpage et analyse du mbox,
langage de requête, index [tantivy](https://github.com/quickwit-oss/tantivy)) et React 19 +
TypeScript + Vite (`src/`). Spécification : `docs/superpowers/specs/2026-12-01-mbox-viewer-design.md`,
contrats d'interface : `docs/contracts.md`.

Prérequis : Node 22, Rust stable (via `rustup`), puis `npm install`.

| Quoi | Commande |
|---|---|
| Application en développement | `npm run tauri dev` |
| Interface seule dans le navigateur (données fictives) | `npm run dev` puis http://localhost:1420 |
| Tests Rust / lint | `cd src-tauri && cargo test` / `cargo clippy -- -D warnings` |
| Tests frontend / types | `npx vitest run` / `npx tsc --noEmit` |
| Tests E2E (Playwright, mode mock) | `npm run e2e` |

### Construire les installeurs

Depuis macOS, `scripts/package.sh [mac|win|all]` produit dans `release/` :

- macOS : `.app` universel (`aarch64` + `x86_64`) puis `.dmg` créé avec `hdiutil`. Prérequis :
  `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
- Windows (compilation croisée) : installeur NSIS `.exe`. Prérequis :
  `rustup target add x86_64-pc-windows-msvc`, `cargo install cargo-xwin`,
  `brew install nsis llvm` (et `/opt/homebrew/opt/llvm/bin` dans le `PATH`).

Commandes équivalentes : `npm run tauri build -- --target universal-apple-darwin` et
`npm run tauri build -- --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis`.

Le workflow GitHub Actions `.github/workflows/release.yml` construit les deux plateformes sur un
tag `v*` (brouillon de release) ou à la demande, et publie les installeurs comme artefacts.
