---
title: Recherche par le sens
description: Un modèle facultatif de 149 Mo permet à Mbox Viewer de retrouver les messages sur un sujet sans les mots exacts, en français et en anglais.
section: search
order: 8
updated: 2026-12-03
published: 2026-12-03
related:
  - search/search-basics
  - reading/similar-messages
  - about/privacy
  - settings/reference
  - mcp/tools
  - about/command-line
faq:
  - q: Faut-il le modèle pour utiliser Mbox Viewer ?
    a: >-
      Non. Toutes les fonctions marchent sans lui, et la recherche par mots-clés reste identique.
      Le modèle ajoute seulement la recherche par le sens et de meilleurs messages similaires.
  - q: Quelle est la taille du téléchargement ?
    a: >-
      Le téléchargement fait 149 Mo et comprend deux fichiers. L'application stocke aussi environ
      28 Mo de données préparées pour 100 000 messages, dans le dossier d'index de chaque boîte.
  - q: La recherche par le sens envoie-t-elle mon courrier sur Internet ?
    a: >-
      Non. Le modèle tourne sur votre ordinateur, et vos messages n'en sortent jamais. En dehors
      des images que vous choisissez d'afficher, le téléchargement du modèle est la seule
      connexion que l'application établit d'elle-même, et il n'envoie rien sur votre courrier.
  - q: D'où vient le modèle ?
    a: >-
      Il vient de Hugging Face. Le modèle est potion-multilingual-128M de The Minish Lab, publié
      sous licence MIT, et l'application en télécharge une copie int8 quatre fois plus petite. Elle
      vérifie chaque fichier avec une somme SHA-256 inscrite dans son code avant d'installer quoi
      que ce soit.
  - q: Puis-je chercher en français et trouver des messages en anglais ?
    a: >-
      Oui. Le modèle rapproche les textes français et anglais qui parlent du même sujet, si bien
      qu'une requête dans une langue trouve des messages dans l'autre. Le modèle couvre une
      centaine de langues, et l'application est testée en français et en anglais.
  - q: Pourquoi un résultat porte-t-il le badge Par le sens ?
    a: >-
      Le badge signale un message qui ne contient pas vos mots au sens de la recherche par
      mots-clés. L'application l'a trouvé parce que son sujet est proche de votre requête.
  - q: Les opérateurs comme from ou after marchent-ils encore avec Sens activé ?
    a: >-
      Oui. Les opérateurs, les exclusions et les mots placés sous un opérateur filtrent toujours
      les résultats. Seuls les mots libres de la requête sont comparés par le sens.
  - q: Comment supprimer le modèle ?
    a: >-
      Ouvrez les **Paramètres**, allez dans **Modèle local** et cliquez sur **Supprimer le
      modèle…**. L'application efface le modèle et les données préparées de chaque boîte, et le
      bouton **Sens** propose de nouveau l'installation. La fenêtre du démarrage ne propose plus le
      modèle.
  - q: Pourquoi l'application ne trouve-t-elle pas un message que je sais présent ?
    a: >-
      Le modèle compare des sujets et peut manquer une reformulation qui ne partage aucune notion
      avec votre requête. Désactivez **Sens** et cherchez un mot que contient le message, ou
      ajoutez un synonyme.
  - q: Comment empêcher la fenêtre du démarrage de revenir ?
    a: >-
      Cliquez sur **Jamais** dans la fenêtre, ou décochez **Proposer l'installation au démarrage**
      dans les Paramètres. **Plus tard** masque la fenêtre pendant 7 jours. Après la suppression
      du modèle, la fenêtre ne revient plus tant que vous ne recochez pas la case.
  - q: Un agent IA peut-il chercher par le sens ?
    a: >-
      Oui, dès que le modèle est installé dans l'application. Les outils MCP `search_messages` et
      `search_all_mailboxes` acceptent `mode`, et le serveur ne télécharge jamais rien lui-même.
---

La recherche par le sens retrouve les messages qui parlent d'un sujet, même quand ils ne
contiennent pas les mots que vous tapez. Une recherche sur `vol annulé` peut trouver « Votre
voyage à Lisbonne n'aura pas lieu », et une requête en français comme `facture impayée` peut
trouver une relance en anglais au sujet d'une facture non réglée. Elle demande un petit modèle de
langue, téléchargé une seule fois à votre demande, qui tourne sur votre ordinateur. Dans
Mbox Viewer {{version}}, ce modèle est facultatif : l'application fonctionne exactement comme avant
tant que vous ne l'installez pas.

## Qu'apporte la recherche par le sens ?

La recherche par mots-clés trouve les messages qui contiennent vos mots. La recherche par le sens
transforme chaque message et chaque requête en une suite de nombres qui décrit son sujet, puis
cherche les messages dont le sujet est le plus proche de la requête. Elle ajoute trois choses à
l'application.

- Le bouton **Sens** de la barre de recherche trouve les messages qui traitent du même sujet que
  votre requête. La requête et les messages peuvent être en français comme en anglais.
- La section **Messages similaires** du volet de lecture trouve les messages qui traitent du même
  sujet que le message affiché, même s'ils emploient d'autres mots.
- Un agent IA et la ligne de commande peuvent demander le même type de recherche avec un réglage
  `mode`.

Le modèle est potion-multilingual-128M de The Minish Lab. Il couvre une centaine de langues et est
publié sous licence MIT. Son vocabulaire vient de BAAI/bge-m3, qui est lui aussi publié sous licence MIT.

## Comment installer le modèle ?

Mbox Viewer propose le modèle dans une fenêtre une fois par démarrage, quand au moins une boîte
mail est ouverte. Lors de votre première utilisation, la fenêtre apparaît dès que votre première
boîte mail est prête. Voici son texte.

> **Activer la recherche par le sens avec un modèle local ?**
>
> Mbox Viewer pourra alors retrouver les messages qui parlent d'un sujet même s'ils ne contiennent
> pas les mots que vous tapez, en français comme en anglais, et proposer des messages similaires
> plus pertinents.
>
> Il faut pour cela un téléchargement unique de 149 Mo. Le modèle est enregistré dans le dossier de
> données de l'application sur cet ordinateur, et vous pouvez le supprimer à tout moment dans les
> Paramètres.
>
> Après ce téléchargement, le modèle fonctionne hors connexion. En dehors des images que vous
> choisissez d'afficher, Mbox Viewer n'établit aucune autre connexion de lui-même.

La fenêtre offre trois boutons.

| Bouton | Effet |
|---|---|
| **Installer** | Le téléchargement démarre, et la fenêtre affiche sa progression. Vous pouvez fermer la fenêtre, et le téléchargement continue en arrière-plan. |
| **Plus tard** | La fenêtre se ferme et revient dans 7 jours. |
| **Jamais** | La fenêtre ne revient plus. Vous pouvez toujours installer le modèle depuis les Paramètres. |

Le bouton **Sens** de la barre de recherche ouvre la même fenêtre à tout moment tant que le modèle
n'est pas installé. Sans le modèle, le bouton a un contour en pointillés, et son info-bulle indique
« Recherche par le sens : installer le modèle local (149 Mo, une fois) ». Pendant le
téléchargement, un trait fin sous son libellé montre la progression, et un clic ouvre la fenêtre
avec la progression et **Annuler**.

Vous pouvez aussi installer le modèle à tout moment depuis les Paramètres.

1. Cliquez sur le bouton en forme d'engrenage de la barre du haut pour ouvrir les **Paramètres**.
2. Dans la section **Modèle local**, cliquez sur **Installer**.
3. Attendez que l'état indique « Installé ». La section affiche la progression du
   téléchargement, et **Annuler** l'arrête.

Un téléchargement annulé ou interrompu reprend là où il s'était arrêté au prochain clic sur
**Installer**. Quand le modèle est installé, l'application prépare vos boîtes mail en
arrière-plan. Les sections suivantes décrivent cette étape.

## Que télécharge l'application, et depuis où ?

L'application télécharge deux fichiers depuis Hugging Face en HTTPS. Leurs adresses désignent une
révision fixe, et leurs tailles et leurs sommes SHA-256 sont inscrites dans le code de
l'application.

| Fichier | Origine | Taille |
|---|---|---|
| `model.safetensors` | `huggingface.co/soubruno/potion-multilingual-128M-int8`, une copie int8 du modèle officiel | 130 Mo |
| `tokenizer.json` | `huggingface.co/minishlab/potion-multilingual-128M`, le dépôt officiel | 18,6 Mo |

L'application ne suit une redirection que vers `huggingface.co` et vers les serveurs de
téléchargement de Hugging Face, dont le nom se termine par `.hf.co`. Elle s'arrête dès qu'un
fichier dépasse sa taille prévue. Un fichier dont la taille ou la somme de contrôle diffère de la
valeur attendue est supprimé, et rien n'est installé. Les fichiers ne contiennent que des données :
l'application n'exécute jamais rien de ce qu'elle télécharge.

Si la copie int8 n'est plus disponible, l'application propose de télécharger le modèle d'origine à
la place. Ce téléchargement pèse 531 Mo. L'application le convertit ensuite sur votre ordinateur en un modèle
identique de 149 Mo. Elle ne lance ce téléchargement qu'après votre accord sur la nouvelle taille.

> Remarque : comme pour tout téléchargement, Hugging Face voit l'adresse IP de votre ordinateur et
> le nom des deux fichiers. La requête ne porte ni cookie, ni compte, ni rien qui concerne votre
> courrier.

## Où sont stockés le modèle et les données préparées ?

Le modèle va dans le dossier de données de l'application, où se trouvent aussi les index. Les
données préparées d'une boîte mail vont dans un fichier nommé `vectors.bin`, que l'application
range dans le dossier d'index de cette boîte.

| Élément | macOS | Windows | Linux |
|---|---|---|---|
| Modèle (149 Mo) | `~/Library/Application Support/com.mboxviewer.viewer/models/` | `%LOCALAPPDATA%\com.mboxviewer.viewer\models\` | `~/.local/share/com.mboxviewer.viewer/models/` |
| Données préparées d'une boîte | `indexes/<id de la boîte>/vectors.bin` dans le même dossier | `indexes\<id de la boîte>\vectors.bin` dans le même dossier | `indexes/<id de la boîte>/vectors.bin` dans le même dossier |

Les données préparées occupent environ 28 Mo pour 100 000 messages. Une boîte de 500 000 messages
demande donc environ 140 Mo. Elles sont supprimées avec l'index quand vous retirez la boîte de la
liste. Le modèle occupe environ 200 Mo de mémoire pendant que l'application s'en sert, et
l'application le décharge après 5 minutes sans recherche par le sens ni préparation.

La page [Où sont stockées vos données](/docs/getting-started/where-your-data-lives) décrit les
autres fichiers du dossier de données.

## Comment l'application prépare-t-elle une boîte mail ?

L'application calcule un vecteur par message. Elle lit l'objet et les 2 000 premiers caractères du
corps. Elle laisse de côté les lignes citées et tout ce qui suit une ligne de signature. Le texte
des pièces jointes n'est pas utilisé.

- Une boîte ouverte après l'installation est préparée juste après son indexation.
- Une boîte indexée avant l'installation est préparée en arrière-plan. L'application prépare une
  boîte à la fois, et une recherche par le sens fait passer sa boîte en tête de la file.
- Une préparation interrompue reprend au démarrage suivant.
- Après une réindexation, l'application vérifie chaque message avec son vecteur et ne prépare que
  les messages qui ont changé. Tant que cette vérification n'est pas terminée, la recherche par le
  sens affiche son avertissement de couverture et les résultats viennent des mots-clés.

La préparation est rapide : dans les tests des développeurs, une boîte de 50 000 messages courts a
pris environ une seconde sur un Apple M1 Pro. La section **Modèle local** des Paramètres indique
combien de boîtes sont prêtes et où en est la boîte en cours de préparation. Vous
pouvez chercher pendant la préparation d'une boîte. Un avertissement sous la barre de recherche
indique alors combien de messages la recherche par le sens couvre déjà. Il peut par exemple
afficher « La recherche par le sens couvre 12 000 messages sur 50 000 pour l'instant ».

## Comment chercher par le sens ?

1. Sélectionnez une boîte mail et tapez votre requête dans la barre **Rechercher dans les
   messages**.
2. Cliquez sur le bouton **Sens** à droite de la barre. Il reste activé jusqu'au clic suivant.
3. Parcourez les résultats. Les messages qui contiennent vos mots viennent d'abord, et les messages
   trouvés uniquement par le sens portent le badge **Par le sens**.

Sans le modèle, un clic sur **Sens** ouvre la fenêtre qui installe le modèle. Une fois le modèle
installé, le bouton active et désactive la recherche par le sens. Quand vous l'activez, la liste passe
au tri **Pertinence**, et vous pouvez toujours choisir **Plus récents** ou **Plus anciens**. Le
bouton garde son état jusqu'à la fermeture de l'application.

Décrivez le sujet en quelques mots, comme vous le feriez à quelqu'un. La requête marche le mieux
avec des noms et des verbes qui nomment le sujet, comme `renouvellement du contrat` ou
`delivery delay`. Les opérateurs filtrent toujours les résultats : `from:olivia réunion budget`
compare « réunion budget » par le sens et ne garde que les messages d'Olivia.

| Partie de la requête | Avec **Sens** activé |
|---|---|
| Mots libres et expressions entre guillemets | Ils sont comparés par le sens et correspondent aussi comme mots-clés. |
| `from:`, `label:`, `after:`, `has:attachment`, `tag:` et les autres opérateurs | Ils filtrent les résultats comme d'habitude. |
| Un mot précédé d'un signe moins, comme `-newsletter` | Il exclut les messages qui le contiennent. |
| Une requête faite seulement d'opérateurs | Elle est lancée comme une recherche par mots-clés, et un avertissement le signale. |

## Comment le bouton Sens classe-t-il les résultats ?

Avec **Sens** activé, l'application lance deux recherches et fusionne leurs résultats.

1. La recherche par mots-clés de la requête complète classe les messages qui contiennent vos mots.
2. La recherche par le sens classe les messages qui passent les filtres de la requête selon la
   proximité de leur sujet avec les mots libres de la requête. Elle garde les 1 000 messages les
   plus proches et écarte ceux qui sont trop éloignés de la requête.
3. L'application fusionne les deux listes par fusion des rangs réciproques. Chaque message reçoit
   la somme de 1 / (60 + son rang) sur les listes qui le contiennent, et la somme la plus haute
   passe en tête. À égalité, le message le plus récent passe devant.

Un message bien classé dans les deux listes arrive en tête. Les correspondances exactes par
mots-clés restent donc en haut de la liste, et les messages trouvés uniquement par le sens les
suivent. Le total affiché en tête de liste compte les messages des deux listes.

La fusion utilise les 1 000 meilleures correspondances par mots-clés. Quand une requête en trouve
davantage, les autres suivent la liste fusionnée par pertinence, et toutes les correspondances
exactes restent donc dans les résultats. Un tri par date les range toutes par date.

## Qu'est-ce qui change pour les messages similaires ?

Quand le modèle est installé et que le message affiché est préparé, la section **Messages
similaires** fusionne deux listes de la même façon. Une liste réunit les messages qui partagent le
plus de mots distinctifs avec le message affiché. L'autre réunit les messages dont le sujet est le
plus proche du sien. La section écarte toujours le message lui-même, sa conversation et ses copies
qui portent le même Message-ID. Quand le modèle est absent, la section ne compare que des mots. La page
[Messages similaires](/docs/reading/similar-messages) décrit cette méthode.

## Un agent IA ou la ligne de commande peuvent-ils chercher par le sens ?

Oui. Tous deux utilisent le modèle installé dans l'application, et aucun des deux ne télécharge
quoi que ce soit.

| Outil | Réglage | Valeurs |
|---|---|---|
| Outils MCP `search_messages` et `search_all_mailboxes` | `mode` | `keyword` (par défaut), `semantic` ou `hybrid` |
| Ligne de commande `--search` et `--search-all` | `--mode` | `keyword` (par défaut), `semantic` ou `hybrid` |

Le mode `hybrid` fonctionne comme le bouton **Sens**. Le mode `semantic` ne renvoie que les
messages trouvés par le sens, et il les classe par proximité ou par date. Sans le modèle, `semantic` et
`hybrid` échouent avec le code `model_not_installed`. Les pages
[Référence des outils](/docs/mcp/tools) et [Ligne de commande](/docs/about/command-line) donnent
les détails.

## Comment supprimer ou réinstaller le modèle ?

1. Ouvrez les **Paramètres** et allez dans la section **Modèle local**.
2. Cliquez sur **Supprimer le modèle…** et confirmez.

L'application arrête les préparations, supprime le dossier `models` et supprime le fichier
`vectors.bin` de chaque boîte. Le bouton **Sens** propose de nouveau l'installation, et la
recherche ne porte plus que sur
les mots-clés. Vos boîtes mail, vos index, vos tags et vos dossiers restent tels quels.

**Télécharger de nouveau** remplace les fichiers du modèle par une copie neuve et garde les données
préparées. Servez-vous-en quand l'état indique que le modèle est illisible.

## Quelles sont les limites de la recherche par le sens ?

Le modèle est petit et rapide, et il compare le sujet général de textes courts. Les limites
suivantes découlent de ce choix.

- Il ignore l'ordre des mots et la négation : « le paiement est arrivé » et « le paiement n'est
  jamais arrivé » se ressemblent pour lui.
- Il peut manquer une reformulation qui ne partage aucune notion avec votre requête. Dans les
  tests des développeurs, il a classé le message attendu en tête pour 10 requêtes sur 12.
- Il lit l'objet et les 2 000 premiers caractères du corps. Le texte des pièces jointes et la fin
  des longs messages ne sont pas comparés.
- Les noms propres rares, les numéros de référence et les codes portent peu de sens. Cherchez-les
  comme mots-clés.
- Un mot seul donne peu de matière au modèle. Décrivez plutôt le sujet en quelques mots.

La recherche par mots-clés garde toutes les correspondances exactes dans les résultats, ce qui
couvre la plupart de ces cas. Le badge **Par le sens** vous indique quels résultats viennent
uniquement du modèle.

## Que signifient les avertissements et les erreurs ?

| Message | Ce qui s'est passé | Que faire |
|---|---|---|
| La recherche par le sens couvre 12 000 messages sur 50 000 pour l'instant | La boîte est encore en préparation. | Attendez la fin de la préparation. Les correspondances par mots-clés sont complètes. |
| La recherche par le sens a besoin de mots à comparer | La requête ne contient que des opérateurs. | Ajoutez quelques mots qui décrivent le sujet. |
| Le modèle de recherche par le sens n'est pas installé | Un agent ou la ligne de commande a demandé une recherche par le sens. | Installez le modèle dans les Paramètres, ou cherchez par mots-clés. |
| Le téléchargement du modèle de recherche par le sens a échoué | Le réseau ou le serveur a interrompu le téléchargement. | Vérifiez la connexion et cliquez de nouveau sur **Installer**. Le téléchargement reprend. |
| Le fichier téléchargé … n'est pas celui attendu, donc rien n'a été installé | Un fichier ne correspond pas à sa somme de contrôle. | Cliquez de nouveau sur **Installer**. Si l'erreur revient, signalez-la. |
| Il n'y a pas assez d'espace disque pour installer le modèle de recherche par le sens | Le disque du dossier de données a moins d'espace libre que le téléchargement n'en demande. | Libérez de l'espace et cliquez de nouveau sur **Installer**. |
| Le modèle de recherche par le sens est illisible | Un fichier du modèle manque ou est abîmé. | Cliquez sur **Télécharger de nouveau** dans les Paramètres. |
