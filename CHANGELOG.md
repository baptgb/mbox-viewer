# Journal des modifications

## 0.2.0 — 2026-12-01

### Nouveautés

- **Tags** : un nom et une couleur parmi 16, plusieurs par message. Pastilles dans la liste,
  chips dans le volet de lecture, section « Tags » dans la barre latérale avec compteurs.
- **Dossiers virtuels** : un message peut être dans plusieurs dossiers. « Enregistrer dans un
  dossier ▾ » ajoute tous les résultats d'une recherche (jusqu'à 500 000), puis on complète par
  clic droit ou glisser-déposer. Le dossier mémorise sa requête d'origine, qu'on peut relancer.
- Opérateurs de recherche `tag:"Nom"` et `folder:"Nom"`, combinables et négatifs (`-tag:`).
- Sélection multiple (`⌘`/`Ctrl`+clic, `Maj`+clic, `⌘A`/`Ctrl+A`), menus contextuels sur les
  messages, les tags et les dossiers (utilisables au clavier), raccourci `t` pour les tags.
- Annotations enregistrées à part (`annotations/<mailbox>.json`, écriture atomique) et
  rattachées au Message-ID : elles survivent à une réindexation. Un fichier corrompu est mis de
  côté (`.bak-<date>`) au lieu d'être écrasé.
- Copie en un clic de toute adresse affichée ; un lien `mailto:` copie l'adresse ; les liens
  `http(s)` s'ouvrent dans le navigateur, y compris depuis le corps HTML sous macOS.

### Corrections (suites de la revue adversariale)

- Liens du corps HTML (SEC-6) : la webview ne peut plus ouvrir de fenêtre. `http(s)` part dans
  le navigateur système, `mailto:` est transmis à l'interface, tout le reste est refusé.
- « Enregistrer la pièce jointe » (SEC-10) : le dialogue natif est ouvert par le backend, qui
  n'accepte plus de chemin venant de la webview.
- Indexations simultanées limitées à 2 (CONC-5) : les suivantes s'affichent « En attente » et
  restent annulables.
- Messages supprimés par Thunderbird mais encore présents dans un dossier non compacté
  (`X-Mozilla-Status`) : ils ne sont plus indexés (MBX-5).
- Messages de plus de 64 Mio (MBX-8) : seul leur début est indexé et affiché, avec un corps
  coupé à 8 Mio et marqué « [… contenu tronqué …] ». La source brute et les pièces jointes
  lisent toujours le message entier.
- Indexation annulée ou en échec sous Windows (WIN-3) : l'index partiel est libéré avant d'être
  supprimé.
- Pièces jointes : une partie marquée `inline` mais non affichée dans le corps est bien listée.
- Interface : le focus initial des menus est corrigé (Échap ne ferme plus le message en même
  temps que le menu), et le formulaire de création en place revient dans la vue.

### À savoir

- Le format d'index change (version 3) : les mailboxes déjà indexées sont reconstruites
  automatiquement à la première ouverture.
- Les identifiants de messages ne sont plus forcément contigus (messages Thunderbird supprimés).
