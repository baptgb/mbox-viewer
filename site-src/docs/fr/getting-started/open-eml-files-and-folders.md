---
title: Ouvrir des fichiers .eml et des dossiers
description: Ouvrez un fichier .eml, un fichier .emlx d'Apple Mail ou tout un dossier. Mbox Viewer importe les messages dans une copie mbox et l'indexe.
section: getting-started
order: 7
updated: 2026-12-02
published: 2026-12-02
related:
  - getting-started/open-your-first-mbox
  - getting-started/export-from-apple-mail
  - getting-started/export-from-thunderbird
  - getting-started/where-your-data-lives
  - troubleshooting/indexing
faq:
  - q: Quels fichiers Mbox Viewer peut-il ouvrir ?
    a: >-
      Mbox Viewer ouvre les fichiers `.mbox` et `.mbx`, les fichiers `.eml` et `.emlx` isolés, et les
      dossiers qui contiennent des fichiers `.eml` ou `.emlx`. Un fichier `.eml`, un fichier `.emlx`
      ou un dossier est d'abord importé dans une copie mbox, puis indexé comme n'importe quel
      fichier mbox.
  - q: Mbox Viewer modifie-t-il mes fichiers .eml ?
    a: >-
      Non. L'application se contente de lire les fichiers `.eml` et `.emlx` et les dossiers qui les
      contiennent. Elle écrit la copie importée dans le dossier `imports` de son dossier de données.
  - q: Pourquoi un dossier importé occupe-t-il de la place dans le dossier de données ?
    a: >-
      L'import est une copie complète des messages au format mbox. L'application l'enregistre sous
      `imports/<identifiant de la boîte>.mbox`. Elle occupe à peu près la taille des fichiers de
      messages, et l'index de recherche s'y ajoute. Une réindexation écrit la nouvelle copie à côté
      de l'ancienne : il faut donc environ deux fois la taille de la source jusqu'à la fin.
  - q: Quels fichiers d'un dossier sont importés ?
    a: >-
      Tous les fichiers dont le nom se termine par `.eml` ou `.emlx` sont importés, dans le dossier
      comme dans tous ses sous-dossiers. Les fichiers et les dossiers cachés sont ignorés, tout comme
      les fichiers d'une autre extension. Les messages sont ajoutés dans l'ordre alphabétique de
      leurs chemins.
  - q: Pourquoi mon dossier est-il refusé ?
    a: >-
      Le dossier ne contient aucun fichier `.eml` ou `.emlx`, ou il en contient plus de 500 000. Dans
      les deux cas, rien n'est importé et l'application affiche une erreur qui en donne la raison.
  - q: Que se passe-t-il si j'ajoute des messages au dossier plus tard ?
    a: >-
      La boîte mail affiche **Fichier modifié** dès que l'application a vérifié le dossier de
      nouveau. Mbox Viewer le sait parce qu'il surveille le nombre de fichiers de messages du
      dossier, leur taille totale et leur date de modification la plus récente.
      Choisissez **Réindexer** pour importer de nouveau le dossier et chercher dans les nouveaux
      messages.
  - q: Les liens symboliques sont-ils suivis pendant l'import ?
    a: >-
      Pas quand ils mènent hors du dossier. Un lien symbolique qui pointe à l'extérieur du dossier
      ouvert n'est pas suivi : l'import ne lit donc jamais de fichiers situés ailleurs sur le disque.
  - q: Mes tags survivent-ils à un nouvel import ?
    a: >-
      Oui. Comme pour un fichier mbox, les tags et les dossiers virtuels sont rattachés au
      Message-ID de chaque message. Un message garde ses tags quand le dossier est importé de
      nouveau.
  - q: Quelle date reçoit un message sans en-tête Date ?
    a: >-
      Il reçoit la date de modification de son fichier. L'import inscrit cette date dans la ligne
      d'enveloppe du message, et l'index s'en sert pour le tri et pour `before:` et `after:`.
  - q: Un agent IA peut-il chercher dans un dossier importé ?
    a: >-
      Oui. Une source importée est une boîte mail ordinaire : vous pouvez la partager avec le serveur
      MCP comme les autres. L'agent la voit sous le nom affiché dans la barre latérale.
  - q: Retirer de la liste supprime-t-il mes fichiers .eml ?
    a: >-
      Non. **Retirer de la liste** supprime l'index et la copie importée dans `imports`. Les fichiers
      `.eml` et `.emlx` et leur dossier restent à leur place.
---

En plus des fichiers `.mbox`, Mbox Viewer ouvre les fichiers `.eml`, les fichiers `.emlx` d'Apple
Mail et des dossiers entiers qui en contiennent. Il importe les messages dans un fichier mbox qui
lui appartient, puis indexe cette copie comme n'importe quel fichier mbox. La recherche, les tags,
les dossiers virtuels et le serveur MCP fonctionnent ensuite sur la boîte importée exactement comme
sur un fichier mbox.

## Quelles sources puis-je ouvrir ?

| Source | Ce que lit Mbox Viewer | Nom de la boîte mail |
|---|---|---|
| Un fichier `.eml` | Un message au format standard des e-mails, sans enveloppe mbox | Le nom du fichier sans son extension |
| Un fichier `.emlx` | Un message enregistré par Apple Mail. L'application lit le nombre d'octets de la première ligne et le message qui suit. Elle ignore la liste de propriétés placée à la fin. | Le nom du fichier sans son extension |
| Plusieurs fichiers `.eml` à la fois | Tous les fichiers sélectionnés, dans une seule boîte mail | Le nom du dossier qui les contient |
| Un dossier | Tous les fichiers `.eml` et `.emlx` du dossier et de ses sous-dossiers | Le nom du dossier |

La plupart des logiciels de messagerie enregistrent un message en fichier `.eml` quand vous le
glissez sur le bureau ou que vous choisissez **Enregistrer sous**. Apple Mail conserve chaque
message de son propre stockage dans un fichier `.emlx`.

## Comment ouvrir un fichier .eml ou un dossier ?

| Que voulez-vous ouvrir ? | Comment faire |
|---|---|
| Un fichier `.eml` ou `.emlx` | Cliquez sur **Ouvrir** et sélectionnez le fichier, ou déposez-le sur la fenêtre |
| Plusieurs fichiers `.eml` | Sélectionnez-les ensemble dans la fenêtre d'ouverture, ou déposez-les ensemble sur la fenêtre |
| Un dossier | Cliquez sur **Ouvrir un dossier de fichiers .eml** sur l'écran d'accueil ou dans le menu de la flèche à côté de **Ouvrir**, choisissez **Fichier › Ouvrir un dossier…** (`⌘⇧O` sur macOS, `Ctrl+Maj+O` sur Windows) ou déposez le dossier sur la fenêtre |

Mbox Viewer commence par importer les messages. L'import les écrit dans un fichier mbox du dossier
de données de l'application, puis l'indexation démarre comme l'explique la page
[Ouvrir votre premier fichier mbox](/docs/getting-started/open-your-first-mbox). La barre de
progression et l'état **Indexation… N %** fonctionnent de la même façon.

Plusieurs fichiers `.eml` sélectionnés ou déposés d'un coup donnent une seule boîte mail. Elle porte le nom du dossier qui les contient. Si les fichiers viennent de dossiers
différents, c'est le dossier le plus profond qui les contient tous.

## Quels fichiers l'import d'un dossier prend-il en compte ?

Mbox Viewer parcourt le dossier et tous ses sous-dossiers :

- Il importe chaque fichier dont le nom se termine par `.eml` ou `.emlx`.
- Il ignore les fichiers cachés, comme `.DS_Store`, et tous les fichiers d'une autre extension.
- Il ignore les dossiers cachés. Sur un Mac, cela comprend `~/Library` : ouvrir votre dossier
  personnel n'importe donc pas les messages qu'Apple Mail y range.
- Il compte comme une erreur un sous-dossier qu'il ne peut pas lire. La boîte mail affiche alors son
  nombre d'erreurs.
- Il ajoute les messages dans l'ordre alphabétique de leurs chemins.
- Il ne suit pas un lien symbolique qui mène hors du dossier.
- Il lit les fichiers un par un : un gros dossier ne remplit donc pas la mémoire.

Un dossier sans aucun fichier `.eml` ou `.emlx` est refusé avec une erreur. Il en va de même pour
un dossier qui en contient plus de 500 000. Répartissez un dossier plus gros dans plusieurs
dossiers et ouvrez-les un par un.

## Comment la copie importée est-elle construite ?

L'import écrit chaque message dans `imports/<identifiant de la boîte>.mbox`, à l'intérieur du
[dossier de données de l'application](/docs/getting-started/where-your-data-lives). Chaque message
commence par une ligne d'enveloppe `From ` standard :

| Partie de l'enveloppe | Valeur |
|---|---|
| Expéditeur | L'adresse de l'expéditeur, ou `MAILER-DAEMON` quand le message n'en a pas |
| Date | L'en-tête `Date` du message, ou la date de modification du fichier quand cet en-tête manque |

L'import suit la convention mboxrd : il ajoute un `>` devant chaque ligne du corps qui commence par
`From `. L'application retire ce `>` à l'affichage, et vous lisez donc le texte d'origine. La copie
appartient à l'application, et vous n'avez jamais besoin de l'ouvrir ni de la modifier.

> Remarque : vos fichiers `.eml` et `.emlx` ne sont jamais modifiés. L'import se contente de les
> lire.

## Comment Mbox Viewer voit-il que la source a changé ?

L'application enregistre une signature de la source au moment de l'import. La signature d'un
fichier `.eml` ou `.emlx` est comparée au démarrage et à l'ouverture. Elle l'est aussi chaque fois
que vous lisez un message. Un dossier est vérifié en arrière-plan après chaque démarrage et chaque
ouverture. Une recherche le vérifie de nouveau au plus une fois par minute.

| Source | Signature |
|---|---|
| Fichier `.eml` ou `.emlx` | La taille et la date de modification du fichier |
| Dossier | Le nombre de fichiers `.eml` et `.emlx`, leur taille totale et la date de modification la plus récente |

Quand la signature diffère, la boîte mail affiche **Fichier modifié**. Rouvrir le dossier l'importe
de nouveau tout de suite. Sinon, choisissez **Réindexer** dans le menu de la boîte mail pour
importer de nouveau la source et reconstruire l'index. Un dossier qui ne contient plus aucun
fichier de messages affiche une erreur à la place. Vos tags
et vos dossiers virtuels restent sur leurs messages, car ils sont rattachés au Message-ID. Quand le
fichier ou le dossier a disparu, la boîte mail affiche **Fichier introuvable**.

## Que se passe-t-il quand je retire la boîte mail ?

**Retirer de la liste** supprime l'index et la copie importée dans `imports`. Vos fichiers `.eml`
et `.emlx` et leur dossier restent sur le disque. Si vous rouvrez la même source, elle est importée
de nouveau.

## Quelles sont les limites ?

| Élément | Limite |
|---|---|
| Fichiers de messages dans un dossier, sous-dossiers compris | 500 000 |
| Extensions lues dans un dossier | `.eml` et `.emlx` |
| Liens symboliques qui mènent hors du dossier | Non suivis |
| Place occupée par la copie importée | À peu près la taille totale des fichiers de messages |
| Drapeaux et couleurs posés dans Apple Mail | Non lus |

Les autres limites d'une boîte mail, comme les 64 Mio analysés par message, figurent dans
[Limites et problèmes connus](/docs/about/limits).
