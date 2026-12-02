---
title: Exporter depuis Apple Mail
description: Exportez une boîte aux lettres d'Apple Mail, sortez le fichier mbox du dossier exporté, renommez-le et ouvrez-le dans Mbox Viewer.
section: getting-started
order: 6
updated: 2026-12-02
related:
  - getting-started/open-your-first-mbox
  - getting-started/export-from-gmail
  - getting-started/install-macos
  - mcp/claude-desktop
faq:
  - q: Comment exporter une boîte aux lettres depuis Apple Mail ?
    a: >-
      Sélectionnez la boîte aux lettres dans la barre latérale de Mail et choisissez
      **Boîte aux lettres › Exporter la boîte aux lettres…**. Choisissez un dossier de destination
      et confirmez. Mail crée un dossier qui porte le nom de la boîte suivi de `.mbox`.
  - q: Pourquoi Mbox Viewer n'ouvre-t-il pas le dossier Nom.mbox exporté ?
    a: >-
      L'export est un dossier, alors que Mbox Viewer ouvre des fichiers. Les messages se trouvent
      dans un fichier nommé `mbox` à l'intérieur de ce dossier. Copiez ce fichier à l'extérieur et
      renommez-le avant de l'ouvrir.
  - q: Quel fichier prendre dans le dossier exporté ?
    a: >-
      Prenez le fichier nommé `mbox`, qui n'a pas d'extension. Il contient tous les messages de la
      boîte exportée. Laissez les autres fichiers du dossier à leur place.
  - q: Pourquoi faut-il renommer le fichier mbox ?
    a: >-
      Mbox Viewer n'ouvre que les fichiers dont le nom se termine par `.mbox` ou `.mbx`. Le nom
      choisi devant l'extension devient aussi le nom de la boîte mail dans la barre latérale.
  - q: Les pièces jointes sont-elles incluses dans un export Apple Mail ?
    a: >-
      Oui. Chaque message exporté garde ses pièces jointes dans le fichier. Mbox Viewer les liste
      dans le volet de lecture, où vous pouvez ouvrir ou enregistrer chacune d'elles.
  - q: Puis-je exporter un compte Gmail que j'utilise dans Apple Mail ?
    a: >-
      Oui, mais Mail exporte une boîte aux lettres à la fois. Google Takeout convient mieux pour
      Gmail, car il exporte tout le compte dans un seul fichier et conserve les libellés, l'état lu
      et les suivis.
  - q: L'export retire-t-il les messages d'Apple Mail ?
    a: >-
      Non. L'export écrit une copie de la boîte aux lettres et laisse les messages dans Mail. Mbox
      Viewer lit ensuite cette copie sans la modifier.
  - q: Puis-je exporter plusieurs boîtes aux lettres et les ouvrir toutes ?
    a: >-
      Oui. Exportez chaque boîte, sortez chaque fichier `mbox` et donnez à chaque copie un nom
      distinct. Sélectionnez toutes les copies dans la fenêtre d'ouverture de Mbox Viewer, et Mbox
      Viewer les indexe deux par deux.
  - q: Pourquoi macOS demande-t-il une autorisation quand un agent IA lit le fichier ?
    a: >-
      macOS protège les dossiers Documents, Bureau et Téléchargements. Quand un client MCP lit une
      boîte mail rangée dans l'un d'eux, macOS pose la question au nom de ce client, Claude par
      exemple, et non au nom de Mbox Viewer.
---

Apple Mail exporte une boîte aux lettres sous la forme d'un dossier nommé `Nom.mbox`, qui contient
un fichier nommé `mbox`. Choisissez **Boîte aux lettres › Exporter la boîte aux lettres…** dans
Mail et copiez le fichier `mbox` hors du dossier exporté. Renommez ensuite la copie avec
l'extension `.mbox` et ouvrez-la dans Mbox Viewer.

## Comment exporter la boîte aux lettres depuis Mail ?

1. Dans Apple Mail, sélectionnez la boîte aux lettres dans la barre latérale. L'exemple de cette
   page utilise un dossier nommé Travail.
2. Choisissez **Boîte aux lettres › Exporter la boîte aux lettres…**. La même commande se trouve
   aussi dans le menu qui s'ouvre d'un Contrôle-clic sur la boîte.
3. Choisissez un dossier de destination, le Bureau par exemple, et confirmez.

Mail crée un dossier nommé `Travail.mbox` à l'emplacement choisi. Les messages se trouvent dans le
fichier nommé `mbox` à l'intérieur.

## Comment sortir le fichier mbox ?

Mbox Viewer ouvre des fichiers et non des dossiers, et le nom du fichier doit se terminer par
`.mbox` ou `.mbx`.

1. Ouvrez le dossier exporté `Travail.mbox` dans le Finder. Si le Finder l'affiche comme un seul
   élément, faites un Contrôle-clic dessus et choisissez **Afficher le contenu du paquet**.
2. Copiez le fichier nommé `mbox` dans un autre dossier. Documents convient bien.
3. Renommez la copie en `Travail.mbox`. Le Finder vous demande si vous voulez ajouter l'extension,
   et vous confirmez.
4. Ouvrez la copie dans Mbox Viewer en suivant la page
   [Ouvrir votre premier fichier mbox](/docs/getting-started/open-your-first-mbox).

Une seule commande dans le Terminal fait les étapes 1 à 3 :

```sh
cp ~/Desktop/Travail.mbox/mbox ~/Documents/Travail.mbox
```

Dans le Terminal, le Bureau s'appelle `~/Desktop`, même quand macOS est en français.

> Remarque : Le nom de la copie devient le nom de la boîte mail dans la barre latérale de Mbox
> Viewer. Si vous avez plusieurs exports, donnez à chaque copie un nom distinct, comme
> `Travail 2025.mbox` et `Personnel.mbox`.

## Que montre Mbox Viewer d'un export Apple Mail ?

| Élément | Dans Mbox Viewer |
|---|---|
| En-têtes, texte et corps HTML | Le volet de lecture les affiche et bloque par défaut les images distantes. |
| Pièces jointes | Le volet de lecture les liste avec **Ouvrir** et **Enregistrer…**. |
| Photos insérées dans le texte d'un message | Elles apparaissent comme pièces jointes et peuvent être enregistrées. |
| Structure des boîtes aux lettres | Chaque boîte exportée donne un fichier mbox. |
| Drapeaux et couleurs posés dans Mail | Mbox Viewer ne les lit pas. Utilisez plutôt les tags de Mbox Viewer. |

L'export ne contient aucun libellé Gmail, et `label:` n'y trouve donc rien. Classez les messages
avec des [tags](/docs/sort-and-classify/tags) et des
[dossiers virtuels](/docs/sort-and-classify/virtual-folders).

## Où garder le fichier exporté ?

Gardez la copie à un emplacement stable. Mbox Viewer mémorise chaque boîte mail par son emplacement
et affiche **Fichier introuvable** si le fichier est déplacé. Rouvrir le fichier à son nouvel
emplacement ramène ses tags et ses dossiers.

Si vous comptez laisser un agent IA lire la boîte mail, évitez `~/Documents`, `~/Desktop` et
`~/Downloads`. Vous pouvez aussi autoriser le client dans **Réglages Système › Confidentialité et
sécurité › Fichiers et dossiers** quand macOS le demande. La page
[Configurer Claude Desktop](/docs/mcp/claude-desktop) explique la mise en place.
