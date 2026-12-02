---
title: Référence des outils
description: Le serveur MCP de Mbox Viewer propose 13 outils. Cette page donne leurs paramètres, leurs limites, leurs codes d'erreur et indique lesquels écrivent.
section: mcp
order: 6
updated: 2026-12-02
related:
  - mcp/overview
  - mcp/permissions
  - mcp/audit-log
faq:
  - q: Quel outil un agent doit-il appeler en premier ?
    a: >-
      L'agent doit commencer par `list_mailboxes`. Tous les autres outils demandent l'identifiant
      d'une boîte mail, long de 16 caractères hexadécimaux, et seul cet outil renvoie les
      identifiants des boîtes partagées.
  - q: Quelle syntaxe de requête search_messages accepte-t-il ?
    a: >-
      Il accepte le même langage de requête que la barre de recherche de l'application. Les
      opérateurs `from:`, `subject:`, `has:attachment`, `label:`, `after:`, `newer_than:`,
      `larger:`, `tag:` et `folder:` fonctionnent, tout comme `-terme`, `OR` et les expressions
      entre guillemets.
  - q: Combien de résultats une recherche renvoie-t-elle ?
    a: >-
      Une recherche renvoie 20 résultats par défaut et 50 au maximum. L'agent lit la page suivante
      en passant la valeur de `next_offset` dans `offset`. Le décalage peut aller jusqu'à 10 000.
  - q: get_message renvoie-t-il le HTML d'un e-mail ?
    a: >-
      Non. L'outil convertit le HTML en texte brut et renvoie au plus 20 000 caractères. Il ne
      répond jamais avec du HTML, des en-têtes bruts, des images ou le contenu binaire des pièces
      jointes.
  - q: Quels outils modifient quelque chose ?
    a: >-
      Six outils modifient quelque chose. `create_tag`, `set_message_tags`, `create_folder`,
      `add_to_folder` et `remove_from_folder` modifient les tags et les dossiers, et
      `save_attachment` écrit un fichier.
  - q: Pourquoi un outil d'écriture répond-il writes_not_allowed ?
    a: >-
      La case **Autoriser les modifications des tags et des dossiers** est décochée dans les
      Paramètres. Cochez-la dans la section **Serveur MCP (agents IA)**, et l'appel suivant
      fonctionne sans redémarrer le client.
  - q: L'agent peut-il supprimer un tag ou un dossier ?
    a: >-
      Non. Le serveur ne propose aucun outil pour renommer ou supprimer un tag ou un dossier, ni
      aucun outil qui supprime un message. Ces opérations se font dans l'application.
  - q: Que sont les ressources mbox:// ?
    a: >-
      Chaque boîte mail partagée est une ressource nommée `mbox://<mailbox id>`, et chaque message
      se lit en texte brut à l'adresse `mbox://<mailbox id>/messages/<id>`. Les ressources
      appliquent les mêmes contrôles d'autorisation que les outils.
  - q: Combien d'appels peuvent tourner en même temps ?
    a: >-
      Deux appels tournent en même temps dans un processus serveur. Chaque client démarre son
      propre processus.
---

Le serveur MCP de Mbox Viewer propose 13 outils. Sept lisent les données des boîtes mail
partagées. Cinq modifient les tags et les dossiers virtuels et demandent
**Autoriser les modifications des tags et des dossiers**. Le dernier, `save_attachment`, écrit un
fichier et demande un dossier d'export. Tous les outils sauf `list_mailboxes` prennent un
paramètre `mailbox`, qui est l'identifiant de 16 caractères hexadécimaux que renvoie
`list_mailboxes`.

## Quels sont les outils ?

| Outil | Rôle | Accès |
|---|---|---|
| `list_mailboxes` | Donne la liste des boîtes mail partagées avec leur identifiant, leur nom, leur chemin, leur état, leur nombre de messages, leur plage de dates et leurs libellés. | Lecture |
| `search_messages` | Cherche dans une boîte mail avec le langage de requête de l'application et renvoie une page de résumés. | Lecture |
| `get_message` | Donne les en-têtes, le texte brut et la liste des pièces jointes d'un message. | Lecture |
| `get_thread` | Donne les messages d'une conversation dans l'ordre chronologique et raccourcit leur texte. | Lecture |
| `list_labels` | Liste les libellés Gmail d'une boîte mail avec leur nombre de messages. | Lecture |
| `list_tags_and_folders` | Liste les tags et les dossiers virtuels d'une boîte mail avec leurs effectifs. | Lecture |
| `suggest_senders` | Propose jusqu'à 10 adresses d'expéditeurs qui commencent par un préfixe et place les plus fréquentes en tête. | Lecture |
| `create_tag` | Crée un tag, ou renvoie le tag existant avec `created: false`. | Écriture |
| `set_message_tags` | Ajoute des tags à des messages ou les leur retire. | Écriture |
| `create_folder` | Crée un dossier virtuel, ou renvoie le dossier existant avec `created: false`. | Écriture |
| `add_to_folder` | Ajoute des messages à un dossier virtuel. | Écriture |
| `remove_from_folder` | Retire des messages d'un dossier virtuel. | Écriture |
| `save_attachment` | Enregistre une pièce jointe dans le dossier d'export et renvoie le chemin écrit. | Export |

## Quels paramètres prend chaque outil ?

Les entiers acceptent aussi une chaîne de chiffres comme `"20"`. Une valeur bornée qui sort de sa
plage y est ramenée, et la réponse indique la valeur utilisée. Toute autre valeur hors plage
répond `invalid_argument`.

| Outil | Obligatoires | Facultatifs |
|---|---|---|
| `list_mailboxes` | Aucun | Aucun |
| `search_messages` | `mailbox` | `query` (2 000 caractères au plus, vide pour tous les messages), `limit` (de 1 à 50, 20 par défaut, borné), `offset` (de 0 à 10 000), `sort` (`date_desc` par défaut, `date_asc` ou `relevance`) |
| `get_message` | `mailbox`, `id` | `max_chars` (de 1 000 à 20 000, 20 000 par défaut, borné) |
| `get_thread` | `mailbox`, `id` | `limit` (de 1 à 50, 10 par défaut, borné) |
| `list_labels` | `mailbox` | Aucun |
| `list_tags_and_folders` | `mailbox` | Aucun |
| `suggest_senders` | `mailbox` | `prefix` (200 caractères au plus, vide pour les expéditeurs les plus fréquents) |
| `create_tag` | `mailbox`, `name` (60 caractères au plus, sans guillemets) | `color` (de 0 à 15 ou un nom de couleur, 0 par défaut) |
| `set_message_tags` | `mailbox`, `ids` (de 1 à 200 identifiants de messages) | `add` et `remove` (20 noms ou identifiants de tags au plus pour chacun, au moins l'un des deux) |
| `create_folder` | `mailbox`, `name` (60 caractères au plus, sans guillemets) | `query` (la recherche d'origine du dossier) |
| `add_to_folder` | `mailbox`, `folder` (nom ou identifiant), `ids` (de 1 à 200) | Aucun |
| `remove_from_folder` | `mailbox`, `folder` (nom ou identifiant), `ids` (de 1 à 200) | Aucun |
| `save_attachment` | `mailbox`, `id`, `attachment_index` (fourni par `get_message`) | `file_name` (un nom simple de 255 caractères au plus), `overwrite` (`false` par défaut) |

Les 16 noms de couleur de `create_tag` sont red, orange, amber, yellow, lime, green, emerald, teal,
cyan, sky, blue, indigo, violet, purple, pink et rose. Ils suivent l'ordre de la palette de 0 à 15.

Une référence de tag ou de dossier cherche d'abord un identifiant exact. Sinon, elle cherche un
nom sans tenir compte de la casse. Un tag ou un dossier inconnu répond `not_found` et rien n'est
modifié. Créez d'abord le tag avec `create_tag`.

## Que renvoie chaque outil ?

Chaque réponse est un seul bloc de JSON compact. Les champs vides n'y figurent pas. Les adresses ont la forme
`Nom <adresse>` et les dates suivent la RFC 3339 avec le décalage horaire local.

| Outil | Principaux champs de la réponse |
|---|---|
| `list_mailboxes` | `mailboxes` avec `id`, `name`, `path`, `status`, `message_count`, `date_min`, `date_max` et `labels`, plus un `hint` quand aucune boîte mail n'est partagée |
| `search_messages` | `total`, `offset`, `limit`, `next_offset` (null à la fin) et `items` avec `id`, `date`, `from`, `to`, `subject`, `snippet`, `has_attachment`, `labels`, `tags`, `folders` et `flags` |
| `get_message` | Les en-têtes, `message_id`, `attachments` (index, nom de fichier, type et taille), `text`, `text_source` (`plain` ou `html`), `truncated`, `max_chars` et `flags` |
| `get_thread` | `thread_id`, `total`, `limit`, `omitted` et `messages`, chacun avec son résumé et son texte |
| `list_labels` | `labels` avec `name` et `count` |
| `list_tags_and_folders` | `tags` avec `id`, `name`, `color` et `count`, puis `folders` avec `id`, `name`, `count` et `query` |
| `suggest_senders` | `senders` avec `address` et `count` |
| `create_tag`, `create_folder` | Le tag ou le dossier, et `created` |
| `set_message_tags`, `add_to_folder`, `remove_from_folder` | `updated` (le nombre de messages trouvés) et `unknown_ids` |
| `save_attachment` | `path`, `file_name` et `size` |

Une boîte mail a l'un des cinq états suivants.

| État | Signification |
|---|---|
| `ready` | Les outils peuvent utiliser la boîte mail. |
| `indexing` | L'application construit son index. |
| `stale` | Le fichier a changé depuis l'indexation. |
| `missing` | Le fichier a disparu. |
| `error` | Ce code couvre les autres cas. |

## Quelles limites s'appliquent aux réponses ?

Le serveur borne chaque réponse pour garder le contexte de l'agent léger.

| Élément | Limite |
|---|---|
| Résultats de recherche par page | 20 par défaut, 50 au maximum |
| Extrait de recherche | 200 caractères, sans balisage |
| Texte d'un message | 20 000 caractères, avec `truncated: true` au-delà |
| Messages d'une conversation | 10 par défaut, 50 au maximum |
| Texte par message d'une conversation | 2 000 caractères, et 40 000 pour toute la conversation |
| Pièces jointes listées par message | 100, images intégrées non comprises |
| Champ d'en-tête | 1 000 caractères |
| Adresses par liste | 50, avec un compteur `from_more` ou `to_more` au-delà |
| Libellés par message | 100, avec un compteur `labels_more` au-delà |
| Messages par appel d'écriture | 200 |
| Réponse entière | 120 000 caractères, avec `truncated: true` au-delà |
| Appels simultanés | 2 par processus serveur |

## Que signifient les indicateurs ?

| Indicateur | Signification |
|---|---|
| `invisible_chars_removed` | Le serveur a retiré des caractères invisibles ou bidirectionnels du message. |
| `hidden_html_suspected` | Le HTML contient du texte caché, par exemple avec `display:none`, une police minuscule ou un texte de la couleur du fond. |
| `alternative_mismatch` | La version texte brut diffère du HTML que vous voyez dans l'application. Le champ `text` vient alors du HTML et `text_source` vaut `html`. |

## Que signifient les codes d'erreur ?

Une réponse d'erreur commence par un code stable, suivi d'une phrase et de l'étape suivante.

| Code | Cause | Solution |
|---|---|---|
| `mcp_disabled` | Le serveur est éteint dans les Paramètres. | Cochez **Activer le serveur MCP**. Le client n'a pas besoin de redémarrer. |
| `invalid_token` | Le client détient un jeton ancien ou erroné. | Copiez de nouveau le jeton ou la configuration, puis redémarrez le client. |
| `mailbox_not_allowed` | La boîte mail n'est pas cochée, ou l'identifiant n'existe pas. | Cochez la boîte mail sous **Boîtes mail visibles par l'agent**. |
| `mailbox_not_ready` | La boîte mail est en cours d'indexation, ou son fichier a changé ou a disparu. | Ouvrez la boîte mail dans Mbox Viewer et laissez l'indexation se terminer. |
| `writes_not_allowed` | Un outil d'écriture a été appelé alors que les modifications sont interdites. | Cochez **Autoriser les modifications des tags et des dossiers**. |
| `export_dir_not_set` | Aucun dossier d'export utilisable n'est défini. | Choisissez un **Dossier d'export des pièces jointes**. |
| `not_found` | Le message, la pièce jointe, le tag ou le dossier n'existe pas. | Vérifiez l'identifiant, ou créez d'abord le tag ou le dossier. |
| `invalid_argument` | Un paramètre manque, a le mauvais type ou sort de sa plage. | Le message nomme le paramètre et la plage autorisée. |
| `internal` | Le serveur n'a pas pu terminer l'appel. | Réessayez une fois, puis consultez le journal du serveur. |

## Quelles ressources le serveur expose-t-il ?

Certains clients lisent les ressources MCP en plus des outils.

| Ressource | Contenu |
|---|---|
| `mbox://<mailbox id>` | Une boîte mail partagée, en JSON, avec les mêmes champs qu'un élément de `list_mailboxes` |
| `mbox://<mailbox id>/messages/<id>` | Un message en texte brut, entre des marqueurs de contenu non fiable |

Les ressources appliquent les mêmes contrôles d'autorisation et le même nettoyage que les outils,
et le journal d'audit les consigne. Une boîte mail partagée plus tard n'apparaît dans la liste des
ressources qu'après un redémarrage du client, alors que les outils la voient tout de suite.
