---
title: Ligne de commande
description: Cherchez, comptez et exportez les messages des boîtes mail indexées par Mbox Viewer depuis un terminal. Cette page décrit chaque option.
section: about
order: 5
updated: 2026-12-03
published: 2026-12-02
related:
  - search/operators
  - mcp/tools
  - getting-started/where-your-data-lives
  - getting-started/install-linux
  - search/statistics-and-filters
  - search/meaning-search
faq:
  - q: La ligne de commande modifie-t-elle mes boîtes mail ?
    a: >-
      Non. Elle n'indexe jamais de fichier et n'écrit ni la liste des boîtes mail, ni les réglages,
      ni les tags, ni les dossiers, ni les journaux. Vos fichiers `.mbox`, `.eml` et `.emlx` restent
      intacts. Seule `--export` écrit quelque chose : un nouveau fichier dans le dossier passé avec
      `--out`.
  - q: Pourquoi la ligne de commande dit-elle qu'une boîte mail n'est pas prête ?
    a: >-
      La boîte mail n'a pas encore été indexée, ou son fichier a changé depuis l'indexation. Ouvrez
      la boîte mail dans la fenêtre de Mbox Viewer, laissez l'indexation se terminer, puis relancez
      la commande.
  - q: Faut-il le jeton MCP pour utiliser la ligne de commande ?
    a: >-
      Non. La ligne de commande tourne sous votre propre compte et lit directement le dossier de
      données de l'application. Elle n'a pas besoin de jeton et ignore les réglages MCP.
  - q: Quelles boîtes mail la ligne de commande voit-elle ?
    a: >-
      Elle voit toutes les boîtes mail de la barre latérale de l'application, que vous les ayez
      partagées avec un agent IA ou non. Les boîtes mail retirées de la liste n'apparaissent pas.
  - q: Peut-on lancer une commande pendant que l'application est ouverte ?
    a: >-
      Oui. La ligne de commande ne verrouille pas le dossier de données et n'ouvre aucune fenêtre :
      elle fonctionne que l'application soit ouverte ou fermée. Une boîte mail en cours
      d'indexation répond avec le statut `indexing`.
  - q: Quelle syntaxe de recherche --search accepte-t-il ?
    a: >-
      Il accepte le même langage que la barre de recherche de l'application. Les opérateurs comme
      `from:`, `has:attachment`, `after:`, `label:` et `tag:` fonctionnent, tout comme `OR`, le signe
      moins et les guillemets.
  - q: La ligne de commande peut-elle chercher par le sens ?
    a: >-
      Oui, si le modèle de recherche par le sens est installé dans l'application. Ajoutez
      `--mode hybrid` ou `--mode semantic` à `--search` ou `--search-all`. Sans le modèle, la
      commande s'arrête avec `model_not_installed` et le code de sortie 1, et elle ne télécharge
      jamais le modèle elle-même.
  - q: Comment exploiter les résultats dans un script ?
    a: >-
      Ajoutez `--json`. La commande écrit alors un seul document JSON sur la sortie standard, avec
      la même forme que l'outil MCP correspondant. Les erreurs partent sur la sortie d'erreur avec
      un code de sortie non nul.
  - q: Faut-il taper l'identifiant complet de la boîte mail ?
    a: >-
      Non. Vous pouvez donner le nom de la boîte mail ou son début, et la casse ne compte pas.
      Si ce début correspond à plusieurs boîtes mail, la commande les liste et s'arrête avec le
      code de sortie 2.
  - q: Peut-on chercher dans plusieurs boîtes mail à la fois ?
    a: >-
      Oui. `--search-all "<query>"` cherche dans toutes les boîtes mail prêtes de l'application et
      fusionne les résultats. Chaque résultat indique sa boîte mail. `--search` cherche toujours
      dans une seule boîte.
  - q: Comment exporter des messages dans un fichier ?
    a: >-
      Lancez `--export <mailbox>` avec `--query`, `--ids` ou `--folder`, un `--format` `mbox` ou
      `eml_zip` et un dossier `--out`. La commande écrit un fichier `.mbox` ou un zip de fichiers
      `.eml` dans ce dossier et affiche son chemin.
  - q: Puis-je exporter un dossier virtuel depuis la ligne de commande ?
    a: >-
      Oui. Passez à `--export` l'option `--folder` avec le nom ou l'identifiant du dossier. Un
      dossier dynamique exporte les messages de sa dernière actualisation dans l'application, car la
      ligne de commande ne relance jamais sa requête.
  - q: Où se trouve l'exécutable sur mon système ?
    a: >-
      Sur macOS, c'est `/Applications/Mbox Viewer.app/Contents/MacOS/mbox-viewer`. Sur Windows,
      c'est `mbox-viewer.exe` dans le dossier d'installation, et sur Linux, c'est
      `/usr/bin/mbox-viewer` ou le fichier AppImage.
---

Mbox Viewer propose une ligne de commande qui liste les boîtes mail indexées dans l'application,
y cherche et lit leurs messages. Elle affiche du texte lisible par défaut, ou un seul document JSON
avec `--json`, ce qui permet de l'utiliser depuis un script shell ou un autre programme. Elle
s'appuie sur les index construits par l'application : ouvrez et indexez donc chaque boîte mail
dans l'application avant de l'interroger ici. La version 0.5.1 l'a ajoutée. La version 0.6.0 y a
ajouté les statistiques, les messages similaires, le texte des pièces jointes, l'export et une
recherche dans toutes les boîtes. Avec la version 0.7.0 ou ultérieure, `--export` accepte aussi un
dossier virtuel, et `--tags-and-folders` indique si chaque dossier est statique ou dynamique. Toutes les commandes se contentent de lire, sauf `--export`, qui
écrit un nouveau fichier dans le dossier que vous indiquez.

## Où se trouve l'exécutable ?

La ligne de commande, c'est l'exécutable de l'application lancé avec une option de commande. Elle
n'ouvre aucune fenêtre.

| Système | Exécutable |
|---|---|
| macOS | `/Applications/Mbox Viewer.app/Contents/MacOS/mbox-viewer` |
| Windows | `%LOCALAPPDATA%\Mbox Viewer\mbox-viewer.exe` dans une installation par défaut |
| Linux, paquet `.deb` | `/usr/bin/mbox-viewer` |
| Linux, AppImage | Le fichier `.AppImage` lui-même, par exemple `~/Applications/mbox-viewer.AppImage` |

Les exemples de cette page écrivent `mbox-viewer`. Sur macOS, un alias évite de retaper le chemin :

```sh
alias mbox-viewer='/Applications/Mbox\ Viewer.app/Contents/MacOS/mbox-viewer'
```

> Remarque : Sur Windows, l'exécutable est un programme fenêtré. Une invite `cmd.exe` interactive
> ne l'attend pas et ne reporte pas son code de sortie dans `%ERRORLEVEL%`, si bien que l'invite peut
> revenir avant la sortie. PowerShell ne l'attend que si vous redirigez la sortie ou la passez dans
> un tube. Un fichier batch, Git Bash et les autres shells POSIX l'attendent d'eux-mêmes. La section
> suivante donne les formes qui attendent dans `cmd.exe` et dans PowerShell.

## Comment la lancer depuis cmd.exe ou PowerShell ?

Dans `cmd.exe`, lancez l'exécutable avec `start "" /wait`. Les guillemets vides `""` sont le titre
de fenêtre que `start` attend avant un chemin entre guillemets, et `/wait` fait attendre l'invite
jusqu'au code de sortie :

```bat
start "" /wait "%LOCALAPPDATA%\Mbox Viewer\mbox-viewer.exe" --list-mailboxes --json > out.json
echo %ERRORLEVEL%
```

Dans PowerShell, `Start-Process` attend la fin, écrit la sortie dans un fichier et renvoie le code
de sortie :

```powershell
$exe = "$env:LOCALAPPDATA\Mbox Viewer\mbox-viewer.exe"
$p = Start-Process -FilePath $exe -ArgumentList '--list-mailboxes','--json' -NoNewWindow -Wait -PassThru -RedirectStandardOutput out.json
$p.ExitCode
```

Un argument qui contient une espace doit garder ses propres guillemets doubles à l'intérieur des
guillemets simples. Écrivez par exemple `'"All mail"'` pour la boîte mail `All mail`. Vous pouvez
aussi passer la sortie à `Out-String`, comme le fait `& $exe --list-mailboxes | Out-String`.
PowerShell attend alors la fin et renseigne `$LASTEXITCODE`. Windows PowerShell 5.1 décode un tube
ou une redirection `>` avec la page de code de la console. Cette conversion abîme les lettres
accentuées. Lancez d'abord
`[Console]::OutputEncoding = [System.Text.Encoding]::UTF8` pour l'éviter. `-RedirectStandardOutput`
écrit les octets sans les modifier.

## Quelles commandes existe-t-il ?

Le premier argument choisit la commande. Ses arguments et ses options suivent dans n'importe quel
ordre. Les textes affichés par la ligne de commande restent en anglais.

| Commande | Arguments | Ce qu'elle affiche |
|---|---|---|
| `--list-mailboxes` | (aucun) | Chaque boîte mail de l'application avec son identifiant, son type, son statut, son nombre de messages, ses dates extrêmes et son chemin |
| `--search` | `<mailbox>`, puis une requête facultative | Une page de messages trouvés avec leurs identifiants |
| `--message` | `<mailbox> <id>` | Les en-têtes, la liste des pièces jointes et le texte d'un message |
| `--thread` | `<mailbox> <id>` | Les messages du fil qui contient ce message, dans l'ordre des dates |
| `--labels` | `<mailbox>` | Les libellés Gmail de la boîte mail avec leur nombre de messages |
| `--tags-and-folders` | `<mailbox>` | Les tags et les dossiers virtuels de la boîte mail avec leurs effectifs, et le type de chaque dossier |
| `--search-all` | Une requête facultative | Une page de messages trouvés dans toutes les boîtes mail, avec la boîte de chacun |
| `--stats` | `<mailbox>`, puis une requête facultative | Le nombre de messages par groupe, selon le critère de `--group-by` |
| `--similar` | `<mailbox> <id>` | Les messages les plus proches de ce message |
| `--attachment-text` | `<mailbox> <id> <index>` | Le texte extrait d'une pièce jointe du message |
| `--export` | `<mailbox>` | Le chemin du fichier `.mbox` ou `.zip` écrit avec les messages choisis |
| `--help` | (aucun) | L'usage de chaque commande et de chaque option |
| `--version` | (aucun) | La version, sous la forme `mbox-viewer {{version}}` |

Un premier argument qui ne commence pas par `--` ouvre l'application comme d'habitude :
`mbox-viewer Inbox.mbox` ouvre toujours un fichier dans la fenêtre. Tout autre premier argument
qui commence par `--` est une erreur d'usage, si bien qu'une faute de frappe n'ouvre jamais de
fenêtre.

## Quelles options existe-t-il ?

| Option | Valeurs | Commande | Effet |
|---|---|---|---|
| `--limit N` | De 1 à 1000 | `--search`, `--search-all` | Elle fixe le nombre de résultats de la page. La valeur par défaut est 50. |
| `--limit N` | De 1 à 100 | `--stats` | Elle fixe le nombre de groupes affichés. La valeur par défaut est 20. |
| `--limit N` | De 1 à 50 | `--similar` | Elle fixe le nombre de messages affichés. La valeur par défaut est 10. |
| `--offset N` | De 0 à 10000 | `--search`, `--search-all` | Elle saute ce nombre de résultats pour afficher la page suivante. La valeur par défaut est 0. |
| `--sort ORDER` | `date_desc`, `date_asc` ou `relevance` | `--search`, `--search-all` | Elle trie les résultats. La valeur par défaut est `date_desc`. Elle place le message le plus récent en tête. |
| `--mode MODE` | `keyword`, `semantic` ou `hybrid` | `--search`, `--search-all` | Elle choisit la façon de comparer la requête aux messages. La valeur par défaut est `keyword`. Les autres modes demandent le modèle de recherche par le sens. |
| `--max-chars N` | De 1000 à 20000 | `--message` | Elle coupe le texte du message à N caractères. La valeur par défaut est 20000. |
| `--max-chars N` | De 1000 à 200000 | `--attachment-text` | Elle coupe le texte de la pièce jointe à N caractères. La valeur par défaut est 20000. |
| `--group-by DIM` | `sender`, `domain`, `month`, `label` ou `weekday` | `--stats` | Elle choisit le critère de regroupement. Elle est obligatoire. |
| `--query Q` | Une requête | `--export` | Elle exporte tous les messages qui correspondent à la requête. Une requête vide choisit tous les messages. |
| `--ids LISTE` | Des identifiants de messages séparés par des virgules | `--export` | Elle exporte ces messages. |
| `--folder D` | Le nom ou l'identifiant d'un dossier virtuel | `--export` | Elle exporte tous les messages de ce dossier. Donnez une seule des options `--query`, `--ids` et `--folder`. |
| `--format F` | `mbox` ou `eml_zip` | `--export` | Elle écrit un seul fichier `.mbox` ou un zip de fichiers `.eml`. La valeur par défaut est `mbox`. |
| `--out DOSSIER` | Un dossier existant | `--export` | Elle désigne le dossier qui reçoit le fichier. Elle est obligatoire. |
| `--file-name NOM` | Un nom de fichier simple | `--export` | Elle nomme le fichier. La valeur par défaut est `<nom de la boîte> export.mbox` ou `<nom de la boîte> export.zip`. |
| `--overwrite` | (aucune) | `--export` | Elle remplace un fichier du même nom. Sans elle, un fichier existant arrête la commande. |
| `--json` | (aucune) | Toutes les commandes de données | Elle affiche un document JSON au lieu du texte. |
| `--` | (aucune) | Toutes les commandes | Elle termine les options, pour qu'un mot de la requête puisse commencer par `--`. |

Une option qui prend une valeur accepte `--limit 20` comme `--limit=20`. Un nombre hors de sa plage
est refusé au lieu d'être ramené à la limite la plus proche. Une option donnée deux fois, une
option d'une autre commande, un argument manquant ou un argument en trop arrêtent aussi la commande
avec le code de sortie 2.

## Comment désigner une boîte mail ?

Toutes les commandes sauf `--list-mailboxes`, `--help` et `--version` prennent un argument
`<mailbox>`. Mbox Viewer le cherche dans cet ordre, sans tenir compte de la casse pour les noms :

1. Il prend la boîte mail dont l'identifiant de 16 caractères est exactement l'argument.
2. Il prend la seule boîte mail dont le nom est égal à l'argument.
3. Il prend la seule boîte mail dont le nom commence par l'argument.

Le nom est celui de la barre latérale. Le fichier `All mail.mbox` y apparaît par exemple sous le
nom `All mail`. Les lettres accentuées correspondent, que le nom de fichier les stocke en un seul
caractère ou en une lettre suivie d'un accent, comme le font souvent les archives venues d'un Mac.
Quand le début d'un nom correspond à plusieurs boîtes mail, la commande affiche
chaque candidate avec son identifiant, son type et son chemin. Elle s'arrête ensuite avec le code
de sortie 2. Donnez alors l'identifiant ou un début de nom plus long.

## Comment lister mes boîtes mail ?

```sh
mbox-viewer --list-mailboxes
```

```text
ID                NAME               KIND    STATUS  MESSAGES  FIRST       LAST        PATH
3f9a1c0d5b7e2a64  All mail           mbox    ready      48213  2009-04-02  2024-11-28  /home/alex/Mail/All mail.mbox
a07c6e19d2f4b851  Thunderbird Inbox  mbox    stale       9120                          /home/alex/Mail/Inbox.mbox
5d2e8b3f0a9c6714  invoices           folder  ready        312  2021-01-04  2024-10-30  /home/alex/Mail/invoices
```

La colonne `KIND` contient `mbox`, `eml`, `emlx` ou `folder`. Le statut indique si l'on peut lire la boîte mail :

| Statut | Signification |
|---|---|
| `ready` | L'index correspond au fichier : toutes les commandes fonctionnent sur la boîte mail. |
| `indexing` | L'application indexe la boîte mail en ce moment. |
| `stale` | Le fichier a changé depuis l'indexation, ou le format d'index est périmé. Réindexez-la dans l'application. |
| `missing` | Le fichier ou le dossier n'est plus à son emplacement. |
| `error` | L'index est illisible. Réindexez la boîte mail dans l'application. |

Avec `--json`, la commande affiche le résultat de l'outil MCP `list_mailboxes` pour chaque boîte
mail. Les champs vides sont omis : `date_min`, `date_max` et `labels` n'apparaissent que si la
boîte mail en a.

```json
{
  "mailboxes": [
    {
      "id": "3f9a1c0d5b7e2a64",
      "name": "All mail",
      "path": "/home/alex/Mail/All mail.mbox",
      "kind": "mbox",
      "status": "ready",
      "message_count": 48213,
      "date_min": "2009-04-02T10:15:00+02:00",
      "date_max": "2024-11-28T18:40:12+01:00",
      "labels": [{ "name": "Inbox", "count": 20114 }]
    }
  ]
}
```

Quand l'application n'a encore aucune boîte mail, la sortie texte le signale et la sortie JSON
contient une liste `mailboxes` vide. Dans les deux cas, le code de sortie est 0.

## Comment chercher dans une boîte mail ?

Donnez d'abord la boîte mail, puis la requête :

```sh
mbox-viewer --search "All mail" 'from:olivia has:attachment after:2024/01/01' --limit 3
```

```text
     ID  DATE              FROM                                SUBJECT
1834217  2024-03-14 09:12  Olivia Martin <olivia@example.com>  Mockups for the Atlas launch
1790544  2024-02-27 16:48  Olivia Martin <olivia@example.com>  Re: Brand guide, second draft
1722091  2024-01-09 11:03  Olivia Martin <olivia@example.com>  Signed contract
Messages 1 to 3 of 14. Use --offset 3 for the next page.
```

Mettez la requête entre guillemets, car le shell interprète `(`, `)`, `$` et `!`. Les guillemets
simples les protègent dans bash et zsh. Dans PowerShell et `cmd.exe`, utilisez des guillemets
doubles. Plusieurs mots sans guillemets sont réunis avec des espaces, et une commande sans requête
liste tous les messages. Une requête compte au plus 2000 caractères, la même limite que l'outil MCP.
La colonne ID contient l'identifiant de message qu'acceptent `--message`
et `--thread`.

Avec `--json`, la commande affiche le résultat de l'outil MCP `search_messages` :

```json
{
  "total": 14,
  "offset": 0,
  "limit": 3,
  "next_offset": 3,
  "items": [
    {
      "id": 1834217,
      "date": "2024-03-14T09:12:40+01:00",
      "from": ["Olivia Martin <olivia@example.com>"],
      "to": ["Alex Moreau <alex@example.com>"],
      "subject": "Mockups for the Atlas launch",
      "snippet": "Here are the three mockups we discussed on Tuesday",
      "has_attachment": true,
      "labels": ["Projects/Atlas"],
      "tags": ["Client Atlas"]
    }
  ]
}
```

`next_offset` vaut `null` sur la dernière page. `snippet` contient du texte brut de 200 caractères
au plus, et les listes vides comme `folders` sont omises. Une requête qui ne trouve rien affiche
`No message matches the query.` et sort avec le code 0. Avec `--json`, le champ `total` est alors à 0. Quand
la requête pose un problème que l'application signalerait par un avertissement, comme un opérateur
inconnu, l'avertissement part sur la sortie d'erreur sous la forme
`mbox-viewer: warning: <code>: <message>`. C'est aussi le cas avec `--json`, et le document JSON
contient alors les mêmes avertissements dans sa liste `warnings`.

## Comment lire un message ou un fil ?

```sh
mbox-viewer --message "All mail" 1834217
```

```text
Id: 1834217
Date: 2024-03-14T09:12:40+01:00
From: Olivia Martin <olivia@example.com>
To: Alex Moreau <alex@example.com>
Subject: Mockups for the Atlas launch
Message-ID: a1b2c3@example.com
Labels: Projects/Atlas
Tags: Client Atlas
Attachments:
  0. atlas-mockups.pdf (application/pdf, 2.4 MB)

Here are the three mockups we discussed on Tuesday.
```

Le texte provient de la partie texte brut du message. Si cette partie manque, la commande lit la
partie HTML et la transforme en texte. La
commande n'affiche jamais de HTML, d'en-têtes bruts ni le contenu d'une pièce jointe. `--max-chars`
coupe un texte long, et une ligne finale le signale. Avec `--json`, la commande affiche le résultat
de l'outil MCP `get_message`.

`--thread "All mail" 1834217` affiche le fil de ce message, un bloc par message dans l'ordre des
dates. Il montre au plus 50 messages autour de celui que vous avez désigné, et chaque texte est
coupé à 2000 caractères. Quand le fil est plus long, la première ligne indique combien de messages
sont affichés. Relancez `--thread` avec le premier ou le dernier identifiant affiché pour voir les
messages plus anciens ou plus récents. Utilisez `--message` pour en lire un en entier. Avec `--json`, la commande
affiche le résultat de l'outil MCP `get_thread`.

## Comment lister les libellés, les tags et les dossiers ?

```sh
mbox-viewer --labels "All mail"
mbox-viewer --tags-and-folders "All mail"
```

```text
KIND     NAME          COUNT  DETAIL
tag      Client Atlas     12  color blue
folder   Invoices         48  query subject:invoice
dynamic  Unpaid            9  query folder:Invoices -tag:paid
```

`--labels` affiche une ligne par libellé Gmail avec son nombre de messages. Elle liste tous les
libellés de la boîte mail, alors que l'outil MCP s'arrête à 100 libellés. `--tags-and-folders` liste d'abord les tags et ensuite les dossiers virtuels. La colonne `KIND`
indique `folder` pour un dossier statique et `dynamic` pour un dossier dynamique, et `DETAIL` donne
la requête enregistrée. L'effectif d'un
dossier dynamique est celui de sa dernière actualisation dans l'application. Quand le fichier des tags et des dossiers est illisible, la
commande s'arrête avec le code de sortie 1. Ouvrez alors la boîte mail dans l'application pour
réparer le fichier. Avec `--json`, ces commandes affichent les résultats des outils MCP `list_labels` et
`list_tags_and_folders`. La [Référence des outils](/docs/mcp/tools) décrit chaque champ JSON de
ces résultats.

## Comment chercher dans toutes les boîtes mail à la fois ?

```sh
mbox-viewer --search-all 'subject:"rapport annuel"'
```

`--search-all` lance la requête sur chaque boîte mail de l'application qui est `ready`. Elle
fusionne les résultats et place les plus récents en tête. Chaque ligne indique la boîte mail du
message. Passez cette boîte et l'identifiant à `--message` pour lire le message. Avec `--json`, la
commande affiche le résultat de l'outil MCP `search_all_mailboxes`, où chaque élément porte
l'identifiant `mailbox` de sa boîte. Contrairement à l'outil MCP, la ligne de commande parcourt
toutes les boîtes de la barre latérale, qu'elles soient partagées avec un agent ou non.

## Comment chercher par le sens ?

```sh
mbox-viewer --search "All mail" 'from:olivia renouvellement du contrat' --mode hybrid
mbox-viewer --search-all 'unpaid invoice' --mode semantic --sort relevance
```

`--mode` fonctionne avec `--search` et `--search-all`. Il demande le
[modèle de recherche par le sens](/docs/search/meaning-search) installé dans l'application. La
ligne de commande ne télécharge jamais le modèle et ne prépare jamais une boîte mail. Elle charge
le modèle installé, calcule le vecteur de la requête et lit les données préparées par
l'application.

| Mode | Ce qu'affiche la commande |
|---|---|
| `keyword` | La commande affiche les messages qui contiennent les mots de la requête. C'est le mode par défaut. |
| `semantic` | La commande affiche les messages dont le sujet est le plus proche des mots libres de la requête. `--sort relevance` les classe par proximité. |
| `hybrid` | La commande fusionne les résultats par mots-clés et les résultats par le sens, comme le bouton **Sens** de l'application. |

Les opérateurs comme `from:` et `after:`, ainsi que les mots précédés d'un signe moins, filtrent
les résultats dans tous les modes. Avec `--json`, un élément trouvé uniquement par le sens porte
`semantic_match: true`. Tant qu'une boîte mail est en préparation, la commande écrit
l'avertissement `semantic_index_incomplete` sur la sortie d'erreur. Sans le modèle, `semantic` et
`hybrid` s'arrêtent avec cette erreur et le code de sortie 1.

```text
mbox-viewer: model_not_installed: The meaning search model is not installed: install it in Settings
```

## Comment compter les messages ?

```sh
mbox-viewer --stats "All mail" 'after:2024/01/01' --group-by sender
```

`--stats` compte les messages qui correspondent à la requête et les regroupe par expéditeur,
domaine, mois, libellé ou jour de la semaine. Les groupes les plus gros arrivent en tête. Les mois
et les jours suivent au contraire l'ordre du calendrier. Les mois s'écrivent `YYYY-MM` et les
jours vont de `1` pour lundi à `7` pour dimanche. Les deux sont comptés dans le fuseau horaire de
l'ordinateur, comme `after:` et `before:`. La sortie affiche une ligne par groupe avec son compte, puis elle donne le nombre de messages trouvés. Avec `--json`, la
commande affiche le résultat de l'outil MCP `get_statistics`. La page
[Statistiques et filtres](/docs/search/statistics-and-filters) explique ces comptes.

## Comment trouver des messages similaires ?

```sh
mbox-viewer --similar "All mail" 1834217
```

La commande affiche les messages les plus proches du message 1834217 et place le plus proche en
tête. Elle écarte le message lui-même, les autres messages de sa conversation et chaque copie qui
porte le même Message-ID. Quand le modèle de recherche par le sens est installé et que le message
est préparé, la commande tient aussi compte du sujet du message. Avec
`--json`, elle affiche le résultat de l'outil MCP `search_similar`. La page
[Messages similaires](/docs/reading/similar-messages) explique la comparaison.

## Comment lire le texte d'une pièce jointe ?

```sh
mbox-viewer --attachment-text "All mail" 1834217 0
```

Le dernier argument est le numéro de la pièce jointe dans la liste qu'affiche `--message`. La
première pièce jointe porte le numéro 0. La commande extrait le texte de cette pièce jointe avec
le même lecteur que l'indexation de l'application. Un format que l'application ne lit pas, une
page scannée, ou un fichier PDF, Office ou OpenDocument de plus de 20 Mio n'a pas de texte, et la
commande le signale. Un fichier texte de plus de 20 Mio est lu sur ses 20 premiers Mio. Avec
`--json`, elle affiche le résultat de l'outil MCP `get_attachment_text`. La page
[Chercher dans les pièces jointes](/docs/search/attachments-content) liste les formats.

## Comment exporter des messages ?

```sh
mbox-viewer --export "All mail" --query 'label:Projects/Atlas' --format mbox --out ~/Exports
mbox-viewer --export "All mail" --ids 1834217,1790544 --format eml_zip --out ~/Exports
mbox-viewer --export "All mail" --folder Invoices --out ~/Exports
```

`--export` écrit les messages choisis dans le dossier indiqué par `--out` et affiche le chemin du
fichier. Le format `mbox` écrit un seul fichier `.mbox` qui contient les octets d'origine de chaque
message. Une ligne `From ` précède chacun d'eux (la variante mboxrd). Le format `eml_zip` écrit un seul
fichier zip avec un fichier `.eml` par message, nommé d'après l'identifiant du message et son
objet. Tout logiciel de messagerie qui lit les fichiers mbox ou `.eml` peut ouvrir le résultat.

- `--folder` accepte le nom ou l'identifiant d'un dossier, et la casse ne compte pas dans le nom.
  Un dossier dynamique exporte les messages de sa dernière actualisation dans l'application. Quand
  cette actualisation n'est peut-être plus à jour, la commande affiche un avertissement sur stderr
  avec sa date.
- Une commande exporte 10 000 messages et 2 Gio de messages au plus.
- Le fichier n'apparaît sous son nom final qu'une fois complet.
- La commande ne modifie jamais la boîte mail source, ses tags ou ses dossiers. Même avec
  `--overwrite`, elle refuse un fichier d'export qui serait le fichier d'une boîte mail. Elle refuse
  aussi un dossier `--out` situé dans un dossier de messages ouvert comme boîte mail.

## Quels codes de sortie renvoie-t-elle ?

| Code | Signification | Exemple |
|---|---|---|
| 0 | La commande a réussi, même quand une recherche ne trouve rien. | `--search` sans résultat, ou un lecteur comme `head` qui s'arrête tôt |
| 1 | La boîte mail, le message, le dossier ou la pièce jointe est introuvable, la boîte mail est illisible, ou il n'y a rien à exporter. | Une boîte mail inconnue, une boîte mail qui n'est pas `ready`, un `--mode` autre que `keyword` sans le modèle de recherche par le sens, un identifiant de message inconnu, un numéro de pièce jointe inconnu, un `--folder` inconnu ou vide, un fichier de tags illisible, une requête d'export qui ne trouve rien, ou un fichier d'export qui remplacerait le courrier d'une boîte mail ou irait dedans |
| 2 | La ligne de commande est fausse, ou l'export est trop gros. | Une option inconnue, un argument manquant, un nombre hors plage, un nom qui correspond à plusieurs boîtes mail, un `--out` ou un `--file-name` invalide, ou plus de 10 000 messages ou 2 Gio à exporter |
| 3 | Le dossier de données de l'application est illisible. | Un dossier de données inaccessible ou un fichier `mailboxes.json` corrompu |
| 4 | La sortie ne peut pas être écrite. | Un disque plein alors que la sortie standard va dans un fichier, ou un fichier d'export qui existe déjà sans `--overwrite` |

Chaque erreur écrit son texte sur la sortie d'erreur après `mbox-viewer:` et laisse la sortie
standard vide. C'est vrai aussi avec `--json` : un script peut donc tester le code de sortie et ne
lire la sortie standard qu'en cas de succès. Cela fonctionne dans un shell POSIX, dans un fichier
batch et avec les formes Windows données plus haut.

```sh
if mbox-viewer --search invoices 'label:paid' --json > paid.json; then
  echo "saved"
else
  echo "search failed with code $?" >&2
fi
```

Voici les principaux textes d'erreur :

| Texte après `mbox-viewer:` | Code de sortie |
|---|---|
| `mailbox not found: <argument>` | 1 |
| `mailbox_not_ready: mailbox "<name>" is not ready (<status>)` | 1 |
| `message not found: <id>` | 1 |
| `model_not_installed: The meaning search model is not installed: install it in Settings` | 1 |
| `the tags and folders of mailbox "<name>" cannot be read.` | 1 |
| `"<argument>" matches several mailboxes:` suivi des candidates | 2 |
| `unknown command <flag>` ou `unknown option <flag>` | 2 |

## Que ne fait pas la ligne de commande ?

- Elle n'indexe ni ne réindexe jamais de fichier. Ouvrez la boîte mail dans l'application pour
  cela.
- Elle ne télécharge jamais le modèle de recherche par le sens et ne prépare jamais une boîte mail
  pour cette recherche. Installez le modèle dans l'application.
- Elle ne modifie jamais les tags, les dossiers virtuels, les réglages ou la liste des boîtes mail.
- Elle n'écrit aucun fichier, sauf celui que `--export` crée dans le dossier indiqué.
- Elle lit uniquement le dossier de données de l'application installée, celui que décrit la page
  [Où sont stockées vos données](/docs/getting-started/where-your-data-lives).

La ligne de commande répond à la personne devant le clavier. Elle n'utilise ni le jeton MCP ni la
liste des boîtes mail partagées avec les agents, et elle n'écrit rien dans le journal d'audit MCP.
Pour un agent IA, utilisez [le serveur MCP](/docs/mcp/overview), qui applique ces autorisations et
consigne chaque requête.
