---
title: Exporter vos e-mails Gmail avec Google Takeout
description: Exportez votre courrier Gmail en fichier mbox avec Google Takeout, puis ouvrez-le dans Mbox Viewer avec ses libellés, son état lu, ses suivis et ses fils.
section: getting-started
order: 4
updated: 2026-12-02
related:
  - getting-started/open-your-first-mbox
  - getting-started/export-from-apple-mail
  - getting-started/where-your-data-lives
  - sort-and-classify/virtual-folders
faq:
  - q: Google Takeout exporte-t-il Gmail au format mbox ?
    a: >-
      Oui. Takeout exporte la messagerie sous la forme d'un seul fichier `.mbox`, placé dans une
      archive `.zip` ou `.tgz`. Il se trouve dans le dossier du courrier de l'archive, qui s'appelle
      `Takeout/Mail/` pour un compte en anglais.
  - q: Mes libellés Gmail sont-ils conservés dans l'export ?
    a: >-
      Oui. Takeout écrit les libellés de chaque message dans un en-tête `X-Gmail-Labels`. Mbox
      Viewer les affiche sous **Libellés** dans la barre latérale avec leur nombre de messages, et
      l'opérateur `label:` permet de les rechercher.
  - q: Combien de temps Google met-il à préparer l'export ?
    a: >-
      Google fixe lui-même ce délai, qui va de quelques minutes pour une petite boîte à plusieurs
      heures ou jours pour une grande. Google vous envoie un e-mail avec le lien de téléchargement
      quand l'archive est prête.
  - q: L'export contient-il le spam et la corbeille ?
    a: >-
      Oui, si vous exportez tout le courrier. Ajoutez `-in:spam -in:trash` à une recherche dans Mbox
      Viewer pour écarter ces messages des résultats.
  - q: Puis-je exporter seulement certains libellés ?
    a: >-
      Oui. Dans Takeout, cliquez sur **Toutes les données de messagerie incluses** sous Messagerie,
      puis cochez uniquement les libellés voulus. L'export ne contient alors que les
      messages qui portent ces libellés.
  - q: Mbox Viewer sait-il quels messages étaient non lus ou suivis ?
    a: >-
      Oui. Takeout exporte ces états sous forme de libellés, comme Non lus, Suivis et Important dans
      un compte en français. Cherchez `is:unread`, `is:starred` ou `is:important` pour les
      retrouver, et `is:read` pour les messages sans le libellé des non lus.
  - q: Mbox Viewer peut-il ouvrir un export Gmail de plusieurs gigaoctets ?
    a: >-
      Oui. L'application lit le fichier en flux continu et a été conçue pour les exports Takeout de
      plusieurs gigaoctets. L'indexation n'a lieu qu'une fois, et les ouvertures suivantes du même
      fichier sont instantanées.
  - q: Ouvrir l'export modifie-t-il quelque chose dans mon compte Gmail ?
    a: >-
      Non. Mbox Viewer travaille sur le fichier présent sur votre ordinateur et ne se connecte
      jamais à Gmail. Ce que vous faites dans l'application, comme ajouter un tag ou classer un
      message, ne remonte pas jusqu'à votre compte.
  - q: Les conversations restent-elles regroupées ?
    a: >-
      Oui. Takeout écrit l'identifiant du fil Gmail dans chaque message. Mbox Viewer s'en sert pour
      lister les messages d'une conversation sous le message ouvert.
  - q: Mon Gmail est en français. Les libellés système fonctionnent-ils quand même ?
    a: >-
      Oui. Les opérateurs `is:` et `in:` reconnaissent les noms anglais et les noms français des
      libellés système. `in:inbox` trouve aussi « Boîte de réception » et `is:unread` trouve aussi
      « Non lus ».
---

Google Takeout exporte votre courrier Gmail dans un seul fichier `.mbox`. Rendez-vous sur
[takeout.google.com](https://takeout.google.com), sélectionnez uniquement la messagerie, créez
l'export et téléchargez l'archive quand Google vous envoie le lien par e-mail. Décompressez
l'archive et ouvrez le fichier `.mbox` dans Mbox Viewer. Les libellés, l'état lu ou non lu, les
suivis et les conversations sont conservés.

## Comment créer l'export ?

1. Ouvrez [takeout.google.com](https://takeout.google.com) et connectez-vous au compte Google dont
   vous voulez le courrier.
2. Cliquez sur **Tout désélectionner**, puis cochez **Messagerie**.
3. Si vous le souhaitez, cliquez sur **Toutes les données de messagerie incluses** et gardez
   seulement les libellés voulus.
4. Cliquez sur **Étape suivante**.
5. Choisissez le mode de réception, comme un lien de téléchargement envoyé par e-mail, et
   demandez un export unique.
6. Choisissez le type de fichier (`.zip` ou `.tgz`) et la plus grande taille proposée, pour que le
   courrier tienne dans une seule archive.
7. Cliquez sur **Créer une exportation**.

Google prépare l'archive en arrière-plan. Pour une grande boîte, cela peut prendre des heures ou
des jours. Google vous prévient par e-mail quand l'archive est prête, et le téléchargement reste
disponible pendant une durée limitée.

> Remarque : Takeout est un service de Google, qui peut renommer ses boutons à tout moment. Les
> étapes ci-dessus correspondent à la page Takeout au moment de la rédaction.

## Où se trouve le fichier mbox dans l'archive ?

Décompressez l'archive. Le fichier mbox se trouve dans le dossier réservé au courrier, qui
s'appelle `Takeout/Mail/` pour un compte en anglais. Le nom exact du dossier et du fichier dépend
de la langue de votre compte Google. En anglais, le fichier s'appelle
`All mail Including Spam and Trash.mbox`.

Mbox Viewer donne à la boîte mail le nom du fichier sans son extension. Renommez le fichier avant de
l'ouvrir si vous préférez un nom plus court comme `Gmail 2026.mbox`. Ouvrez-le ensuite en suivant
la page [Ouvrir votre premier fichier mbox](/docs/getting-started/open-your-first-mbox).

> Attention : L'export contient toute votre boîte mail en clair. Gardez l'archive et le fichier
> décompressé dans un dossier qui n'est pas synchronisé avec un espace partagé. Supprimez le
> `.zip` ou le `.tgz` après l'extraction si vous n'en avez plus besoin.

## Que lit Mbox Viewer dans un export Gmail ?

| Donnée Gmail | Forme dans l'export Takeout | Dans Mbox Viewer |
|---|---|---|
| Libellés | En-tête `X-Gmail-Labels` | Section **Libellés** de la barre latérale, opérateur `label:` |
| Conversations | En-tête `X-GM-THRID` | Liste de la conversation sous le message ouvert |
| Non lus, suivis, importants | Libellés système | `is:unread`, `is:read`, `is:starred`, `is:important` |
| Boîte de réception, envoyés, brouillons, spam, corbeille | Libellés système | `in:inbox`, `in:sent`, `in:drafts`, `in:spam`, `in:trash` |
| Libellés imbriqués | Noms de libellés avec `/` | `label:Projets/Atlas` |

Un clic sur un libellé dans la barre latérale n'affiche que ses messages. Un second clic affiche de
nouveau tout. L'opérateur `in:anywhere` trouve tous les messages, spam et corbeille compris.

## Quels noms français les opérateurs reconnaissent-ils ?

Un compte Gmail en français exporte ses libellés système sous leur nom français. Les opérateurs
`is:` et `in:` acceptent les deux langues :

| Opérateur | Libellés trouvés |
|---|---|
| `is:unread` | Unread, Non lus |
| `is:starred` | Starred, Suivis |
| `is:important` | Important |
| `in:inbox` | Inbox, Boîte de réception |
| `in:sent` | Sent, Envoyés, Messages envoyés |
| `in:drafts` | Drafts, Draft, Brouillons |
| `in:spam` | Spam |
| `in:trash` | Trash, Corbeille |

## Quelles recherches servent souvent sur un export Gmail ?

| Objectif | Requête |
|---|---|
| Écarter le spam et la corbeille | `-in:spam -in:trash` |
| Retrouver les messages envoyés | `in:sent` |
| Retrouver les messages suivis avec une pièce jointe | `is:starred has:attachment` |
| Retrouver les non lus d'un expéditeur | `is:unread from:alice` |
| Parcourir un libellé sur une année | `label:Factures after:2025/01/01 before:2026/01/01` |

Pour garder un ensemble de résultats, cliquez sur **Enregistrer dans un dossier** au-dessus de la
liste des résultats et choisissez un dossier virtuel. La page
[Dossiers virtuels](/docs/sort-and-classify/virtual-folders) explique leur fonctionnement.

## Que faire si j'exporte de nouveau plus tard ?

Un nouvel export Takeout produit un nouveau fichier. Ouvrez-le comme une nouvelle boîte mail, ou
remplacez l'ancien fichier par celui-ci au même emplacement et choisissez **Réindexer**. Les tags
et les dossiers virtuels sont rattachés au Message-ID de chaque message. Ils reviennent donc sur
les messages encore présents dans le nouvel export.
