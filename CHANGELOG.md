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
- Vues `tag:`, `-tag:`, `folder:`, `-folder:` (FE2-1) : après avoir retiré ou ajouté un tag, ou
  ajouté un message à un dossier, la liste est relancée en place (sélection et défilement
  conservés). Plus aucun message sauté en faisant défiler, et les lignes qui ne correspondent
  plus disparaissent.
- Lien `mailto:` du corps HTML sous Windows (SEC2-1) : l'adresse copiée ne contient plus de
  retour à la ligne ni de caractère invisible, et sa longueur est bornée (2 048 octets). Cette
  règle s'applique à toute adresse copiée.
- « Enregistrer dans un dossier › Nouveau dossier… » (FE2-2) : le nom proposé est accepté tel
  quel. Plus de guillemets ; pour une requête d'un seul terme, c'est le nom du tag ou du libellé.
- Menu contextuel d'un message au clavier (FE2-3) : `Maj+F10` ou touche Menu. Le focus revient
  à la liste à la fermeture des menus et du sélecteur de tags.
- Erreurs de nom de tag ou de dossier (doublon, guillemets, longueur…) traduites en anglais
  (FE2-4).
- Dialogues (FE2-5) : `Tab` reste dans le dialogue, et `Échap` le ferme même si le focus en est
  sorti.
- Nouveau tag ou dossier créé, mais impossible à appliquer (FE2-6) : le dialogue le signale, et
  « Réessayer » ne fait que l'application (plus de « existe déjà »).
- Compteurs des tags et dossiers rechargés après la réindexation d'un fichier modifié (FE2-7).
- Les menus contextuels et le sélecteur de tags se ferment quand on fait défiler la page
  derrière eux (FE2-8).
- Index d'un format précédent ou indexation interrompue (LC-1) : le vrai motif est affiché
  (« Index à reconstruire »), et non plus « Fichier modifié ». La reconstruction démarre dès
  qu'on ouvre la mailbox.
- Messages sans Message-ID (brouillons, notifications…) (ANN-R1) : leurs tags et dossiers
  restent sur le bon message quand le fichier change (message ajouté en tête, suppression,
  compactage par Thunderbird). Ils étaient rattachés à la position du message dans le fichier et
  pouvaient passer sans bruit sur un autre message. Les annotations de ce type déjà posées sont
  reprises si le fichier n'a pas changé depuis, sinon mises de côté (jamais réattribuées).
- Archive déplacée ou renommée (ANN-R2) : en rouvrant le fichier à son nouvel emplacement, ses
  tags et dossiers sont repris. Retirer une mailbox ne supprime plus ses annotations : elles sont
  mises de côté et reviennent si le même fichier est rouvert.
- Renommer un tag ou un dossier met à jour les requêtes mémorisées des dossiers (ANN-R3) :
  « Relancer la recherche d'origine » reste juste.
- Taguer ou classer un message reste rapide avec beaucoup d'annotations (ANN-R4) : fichier
  d'annotations deux fois plus compact, et une action sans effet n'écrit plus rien.
- Fin d'une réindexation (ANN-R5) : taguer, classer ou chercher pendant le remplacement de
  l'index attend quelques millisecondes au lieu d'échouer (« n'est pas prête »).
- Messages dont le Message-ID est partagé par des milliers d'autres (SEC2-3) : la première
  recherche et chaque tag ne bloquent plus la mailbox pendant des secondes.
- Lien `mailto:` du corps HTML sous macOS (SEC2-2) : les caractères invisibles ou d'inversion de
  sens d'écriture sont retirés de l'adresse avant le toast et la copie.
- Permissions de l'interface réduites au strict nécessaire (SEC2-4) : ouverture de liens
  `http(s)` uniquement, dialogue d'ouverture de fichiers, copie de texte.
- Messages de plus de 64 Mio (LC-2) : toutes les pièces jointes sont listées et enregistrables,
  même situées après les 64 premiers Mio (jusqu'à 256 Mio), avec leur taille réelle ; la
  troncature de l'affichage est signalée à l'interface.
- Mailboxes en attente d'indexation (LC-3) : elles démarrent dans l'ordre d'ouverture.
- Dialogues « Enregistrer sous », de confirmation d'ouverture et « Ouvrir… » (LC-4) : rattachés
  à la fenêtre (feuille modale sous macOS), on ne peut plus en empiler plusieurs.

### À savoir

- Le format d'index change (version 4) : chaque mailbox déjà indexée est reconstruite
  automatiquement la première fois qu'on l'ouvre (le fichier n'est pas relu ailleurs).
- Les identifiants de messages ne sont plus forcément contigus (messages Thunderbird supprimés).
