---
title: Vérification de sécurité
description: Chaque jour, un workflow vérifie les dépendances de Mbox Viewer et son image Docker et publie un rapport daté. Voyez ce qu'il contrôle et comment on corrige.
section: about
order: 2
updated: 2026-12-08
related:
  - about/privacy
  - about/build-from-source
  - command-line/docker
faq:
  - q: La vérification modifie-t-elle l'application que j'ai installée ?
    a: >-
      Non. La vérification tourne sur les serveurs de GitHub et ne fait que lire les fichiers de
      verrouillage du dépôt et l'image Docker publiée. Une correction arrive sur votre ordinateur quand
      vous installez la version suivante.
  - q: Pourquoi un problème reste-t-il ouvert ?
    a: >-
      Soit aucune version corrigée de la dépendance n'est encore publiée, soit le mainteneur a
      accepté le problème. Un problème accepté porte une raison et une date d'expiration dans
      `accepted.json`, et le rapport le range sous son propre titre.
  - q: Puis-je lancer les mêmes vérifications ?
    a: >-
      Oui. Les commandes figurent dans le fichier du workflow, et la section
      [Comment lancer les mêmes vérifications ?](#comment-lancer-les-memes-verifications) les donne
      pour un terminal. Les quatre outils sont gratuits et ne demandent aucun compte.
  - q: À quelle fréquence la vérification tourne-t-elle ?
    a: >-
      Elle tourne une fois par jour à 05:17 UTC. Le mainteneur peut aussi la lancer à la main, et
      chaque exécution ajoute ou remplace la ligne de son jour dans le journal.
  - q: Un problème signalé veut-il dire que l'application est vulnérable ?
    a: >-
      Pas toujours. Il signifie qu'une version présente dans un fichier de verrouillage ou dans
      l'image correspond à un avis de sécurité publié. Reste à savoir si l'application utilise le
      code concerné, et c'est ce qu'explique la raison d'un problème accepté.
  - q: Pourquoi l'image Docker est-elle analysée à part ?
    a: >-
      Ses paquets système viennent de l'image de base Debian et n'apparaissent dans aucun fichier
      de verrouillage.
      L'exécutable qu'elle contient est compilé à partir du même `Cargo.lock` que lisent cargo-deny
      et OSV-Scanner, donc ses crates Rust sont couvertes par ces deux outils.
  - q: Que se passe-t-il quand un outil d'analyse échoue ?
    a: >-
      Le rapport indique l'échec de cet outil et conserve les problèmes que lui seul signalait, au
      lieu de les compter comme corrigés. Les autres outils tournent quand même, et le rapport est
      écrit.
  - q: Comment signaler une vulnérabilité ?
    a: >-
      Suivez le fichier `SECURITY.md` à la racine du dépôt. Ne décrivez pas le problème dans une
      issue publique : demandez d'abord un canal privé.
---

Un workflow GitHub Actions confronte chaque jour les dépendances de Mbox Viewer et son image Docker
aux bases publiques de vulnérabilités connues. Il écrit un rapport daté dans le dossier
[docs/security](https://github.com/baptgb/mbox-viewer/blob/main/docs/security/README.md) du dépôt.
La vérification lit et rend compte. Elle ne modifie jamais une dépendance et n'a aucun accès à
l'application installée sur votre ordinateur.

## Qu'analyse la vérification de sécurité ?

| Outil | Ce qu'il lit | Ce qu'il signale |
|---|---|---|
| cargo-deny | Les dépendances Rust, dans `src-tauri/Cargo.lock` | Les avis RustSec, les crates retirées (yanked) ou plus maintenues, les licences hors de la liste autorisée et les crates d'une source inconnue |
| OSV-Scanner | `src-tauri/Cargo.lock` et `package-lock.json` | Les vulnérabilités connues de la base OSV, qui inclut la GitHub Advisory Database |
| npm audit | `package-lock.json` | Les avis npm sur les dépendances de l'interface |
| Trivy | L'image Docker publiée, `ghcr.io/baptgb/mbox-viewer:latest` | Les vulnérabilités connues des paquets du système d'exploitation de l'image |
| Dependabot | Les pull requests que Dependabot ouvre sur le dépôt | Ses pull requests ouvertes et fusionnées, et ses alertes ouvertes quand le mainteneur donne au workflow un jeton qui les autorise |

L'exécutable Rust de l'image Docker est compilé à partir du même `Cargo.lock` que lisent
cargo-deny et OSV-Scanner, donc ces deux outils couvrent ses crates. Trivy couvre ce que les
fichiers de verrouillage ne montrent pas, c'est-à-dire les paquets système de l'image.

## Quand tourne-t-elle ?

Le workflow tourne une fois par jour à 05:17 UTC, et le mainteneur peut le lancer à la main à tout
moment. Seules les exécutions sur la branche `main` écrivent le rapport. Une pull request qui
modifie la vérification lance les analyses sans rien enregistrer dans le dépôt.

## Que ne fait-elle jamais ?

- Elle ne modifie jamais une dépendance. Elle ne lance ni `cargo update` ni `npm audit fix`, et
  n'enregistre aucun fichier de verrouillage.
- Elle n'installe et ne modifie jamais rien dans l'application que vous utilisez. Elle tourne sur
  les serveurs de GitHub et lit le dépôt et l'image Docker publique.
- Elle n'échoue jamais à cause d'un problème trouvé. Une exécution en échec veut dire que le
  workflow lui-même est cassé.

Le workflow télécharge les outils d'analyse et leurs bases de données, et récupère l'image
publique. Il n'envoie rien qui vous concerne ni rien de votre courrier, puisqu'il ne voit ni l'un ni
l'autre.

## Où se trouve le rapport ?

| Fichier | Ce qu'il contient |
|---|---|
| [docs/security/README.md](https://github.com/baptgb/mbox-viewer/blob/main/docs/security/README.md) | Chaque exécution réécrit ce fichier avec l'état actuel. Il liste chaque outil avec son statut et sa version, les problèmes ouverts, les pull requests de Dependabot, ce qui a été corrigé depuis le rapport précédent et les problèmes acceptés. |
| [docs/security/journal](https://github.com/baptgb/mbox-viewer/tree/main/docs/security/journal) | Le journal compte un fichier par mois (`AAAA-MM.md`) avec une ligne par jour. Chaque ligne donne le nombre de problèmes ouverts, nouveaux et corrigés, avec une courte note quand quelque chose a changé. |
| [docs/security/accepted.json](https://github.com/baptgb/mbox-viewer/blob/main/docs/security/accepted.json) | Il liste les problèmes que le mainteneur accepte. Chacun porte une raison et une date d'expiration. Le mainteneur modifie ce fichier à la main, et le workflow ne l'écrit jamais. |

Les fichiers du journal de plus de douze mois sont supprimés, et git en garde l'historique. La
ligne quotidienne du journal prouve que la vérification a tourné, même un jour où rien n'a changé. Le
rapport et le journal sont rédigés en anglais.

## Que devient un problème trouvé ?

1. Quand une version corrigée existe, Dependabot ouvre une pull request qui met la dépendance à
   jour. La CI lance les tests dessus, puis le mainteneur la relit et la fusionne.
2. Quand Dependabot n'y arrive pas, le mainteneur met la dépendance à jour à la main et les mêmes
   tests tournent.
3. Quand aucune correction n'existe, ou que l'application n'utilise pas le code concerné, le
   mainteneur peut accepter le problème dans `accepted.json` avec une raison et une date
   d'expiration. Passé cette date, le problème est de nouveau ouvert.

Le rapport suivant range le problème sous « Fixed since the previous report », quelle que soit la
façon dont il a disparu. La correction arrive sur votre ordinateur avec la version suivante de
Mbox Viewer, et la page [Journal des modifications et versions](/docs/about/changelog) liste
toutes les versions.

## Comment lancer les mêmes vérifications ?

Les commandes ci-dessous reprennent celles du
[fichier du workflow](https://github.com/baptgb/mbox-viewer/blob/main/.github/workflows/security.yml).
Elles laissent de côté ses options de sortie JSON. Lancez-les depuis un clone du dépôt, comme l'explique
[Compiler depuis les sources](/docs/about/build-from-source).

```sh
cargo deny --manifest-path src-tauri/Cargo.toml --config src-tauri/deny.toml check
osv-scanner scan source --lockfile src-tauri/Cargo.lock --lockfile package-lock.json
npm audit
trivy image --scanners vuln ghcr.io/baptgb/mbox-viewer:latest
```

La dernière commande analyse l'image que décrit
[Utiliser Mbox Viewer dans Docker](/docs/command-line/docker). Les connexions que l'application
elle-même peut ouvrir sont listées dans [Confidentialité](/docs/about/privacy).
