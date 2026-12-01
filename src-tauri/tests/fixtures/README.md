# Fixtures mbox

Fichiers de test utilisés par `src/mbox/` (et réutilisables par les autres modules et les
tests d'intégration). Tous sont générés de façon déterministe par `generate.py` :

```sh
python3 -I src-tauri/tests/fixtures/generate.py
```

Ne les modifiez pas à la main : changez le générateur puis régénérez (les tests
`mbox::splitter::tests::fixture_message_counts` et `mbox::message::tests::*` vérifient leur contenu).

## Cas limites (un fichier par cas)

| Fichier | Msgs | Ce qui est couvert |
|---|---:|---|
| `empty-file.mbox` | 0 | fichier vide (0 octet) |
| `mboxrd-escaped-from.mbox` | 2 | `>From`, `>>From`, `>>>From` en début de ligne (un niveau retiré à l'analyse), `>From` en milieu de ligne intact |
| `from-in-body.mbox` | 2 | lignes `From …` dans un corps sans ligne vide avant (y compris une enveloppe complète), et `From here on…` après une ligne vide mais qui n'est pas une enveloppe → aucun découpage |
| `crlf.mbox` | 3 | fins de ligne CRLF partout, `>From` échappé en CRLF |
| `multipart-nested.mbox` | 1 | `multipart/mixed` ⊃ `multipart/alternative` ⊃ (`text/plain` QP + `multipart/related` ⊃ (`text/html` + `image/png` `Content-ID` référencé par `cid:`)) + PDF en pièce jointe |
| `rfc2047-subjects.mbox` | 3 | sujets UTF-8 base64, ISO-8859-1 QP, mots encodés adjacents ; noms d'expéditeur/destinataire encodés ; adresse en majuscules (→ minuscules) |
| `legacy-charsets.mbox` | 2 | corps 8 bits `ISO-8859-1` puis `windows-1252` (`€`, `’`, `œ`) |
| `cjk-charsets.mbox` | 5 | sujets et noms RFC 2047 B + corps en `ISO-2022-JP` (7 bits), `GB2312`, `Shift_JIS`, `EUC-KR`, `Big5` (8 bits) |
| `attachments.mbox` | 2 | (1) noms RFC 2231 (`filename*=UTF-8''…` et continuation `filename*0*`/`filename*1*`), pièce jointe `text/plain` ; (2) HTML seul (texte dérivé du HTML), image inline `Content-ID` sans disposition, PDF `Content-Disposition: inline` avec `Content-ID` **non référencé** par `cid:` (donc vraie pièce jointe) |
| `dates.mbox` | 3 | `Date` absente → date d'enveloppe ; `Date` invalide → date d'enveloppe (`date_raw` conservé) ; `Date` valide avec fuseau `+0100` prioritaire |
| `duplicate-message-id.mbox` | 2 | deux messages avec le même `Message-ID` |
| `gmail-labels.mbox` | 2 | `X-Gmail-Labels: Inbox,Important,Catégorie: Réseaux sociaux`, `X-GM-THRID` ; doublons, espaces, label vide, label cité contenant une virgule (`"Projets, perso"`) |
| `empty-message.mbox` | 3 | message réduit à l'enveloppe ; message avec en-têtes sans corps ; message normal |
| `non-utf8.mbox` | 1 | octets invalides en UTF-8 dans `From:`/`Subject:` et dans le corps (dont `\0`) |
| `long-line.mbox` | 2 | ligne de corps de 1 052 672 octets (> 1 Mo), puis un message normal |
| `leading-garbage.mbox` | 2 | texte parasite avant la première enveloppe (ignoré) |
| `bom.mbox` | 1 | BOM UTF-8 avant la première enveloppe (ignoré) |
| `no-final-newline.mbox` | 2 | dernier message sans saut de ligne final |
| `thunderbird-expunged.mbox` | 5 | dossier Thunderbird non compacté : `X-Mozilla-Status` avec le bit `0x0008` (messages 1 et 3, dont un en-tête en minuscules terminé par `\r`) → non indexés, ids 0, 2, 4 conservés ; `X-Mozilla-Status2` ignoré ; valeur non hexadécimale → conservé |
| `envelope-variants.mbox` | 4 | enveloppes Gmail Takeout (`+0000` avant l'année), Thunderbird (`From - …`), `MAILER-DAEMON`, classique (`Sat Jan  3 01:05:34 1996`) ; aucun en-tête `Date` → date d'enveloppe |

## `gmail-takeout-sample.mbox` — échantillon réaliste (30 messages)

Format Gmail Takeout : enveloppes `From <id>@xxx Mon Jan 08 09:15:00 +0000 2024`, en-têtes
`X-GM-THRID` et `X-Gmail-Labels`, `Delivered-To: sam.owner@example.net`. Tous les messages ont
`Message-ID`, `Date` (fuseau `+0100`), `From`, `To`, `Subject` (non-ASCII encodé en RFC 2047 base64),
un corps non vide. Dates du 2024-01-08 au 2024-09-15, dans l'ordre du fichier.
Propriétaire de la boîte : **Sam Owner `<sam.owner@example.net>`**.

### Fils (`X-GM-THRID`, `In-Reply-To`/`References` chaînés)

| # (0-based) | Sujet | Messages | Participants | Labels | Pièces jointes |
|---|---|---:|---|---|---|
| 0–3 | Réunion projet Atlas | 4 | Alice Martin, Sam Owner, Bob Dupont (en Cc) | Inbox, Important, Projets/Atlas, Envoyés | `budget-atlas-2024.pdf` (msg 2) |
| 4–6 | Quarterly report Q3 (anglais) | 3 | David Smith, Sam Owner | Inbox, Work, Envoyés | `report-q3.pdf` (msg 4) |
| 7–8 | Photos des vacances | 2 | Claire Lefèvre, Sam Owner | Inbox, Famille, Envoyés | `photo-plage.jpg`, `coucher-soleil.png` (msg 7) |
| 9–11 | Dîner samedi ? | 3 | Emma García, Sam Owner | Inbox, Envoyés | — |
| 17–20 | [atlas] Fix crash on empty mbox (#42) | 4 | GitHub | Inbox, GitHub | — |

### Messages isolés

| # | Sujet | Expéditeur | Labels | Particularité |
|---|---|---|---|---|
| 12–16 | 5 newsletters (« Les 10 tendances tech de 2024 », « Cybersécurité : les bons réflexes », « Dossier spécial : le cloud souverain », « Rust 1.80 est sorti », « Votre récapitulatif hebdomadaire ») | Le Monde Tech `<newsletter@lemondetech.example>` | Catégorie: Promotions, Newsletters | HTML seul (avec `<style>`), texte dérivé du HTML |
| 21–23 | 3 notifications (« Emma García a aimé votre photo », …) | Réseau Social `<notification@social.example>` | Catégorie: Réseaux sociaux | `multipart/alternative` |
| 24 | Commande n° 1234 confirmée | Boutique en ligne `<commandes@boutique.example>` | Inbox, Achats | `facture-1234.pdf` |
| 25 | Votre colis est en route | Boutique en ligne | Achats | |
| 26 | Votre avis compte | Boutique en ligne | Achats, Catégorie: Promotions | HTML seul |
| 27 | You have WON 1,000,000 $$$ | Winner Dept `<prize@lottery.example>` | Spam | |
| 28 | Lunch tomorrow? | Sam Owner → David Smith | Brouillons | |
| 29 | Archive : contrat de location | Bob Dupont | Archivés, Important | `contrat-location.pdf` |

### Totaux (vérifiés par `mbox::message::tests::takeout_sample_*`)

- 30 messages, 19 valeurs distinctes de `X-GM-THRID` ; 10 messages ont un `html_body`.
- 5 messages avec pièces jointes, 6 pièces jointes au total (4 PDF, 1 JPEG, 1 PNG), aucune inline.
- Expéditeurs : Sam Owner 5, Le Monde Tech 5, GitHub 4, Réseau Social 3, Boutique en ligne 3,
  Alice Martin 2, Bob Dupont 2, David Smith 2, Emma García 2, Claire Lefèvre 1, Winner Dept 1.
- Labels (nombre de messages) : Inbox 13, Catégorie: Promotions 6, Newsletters 5, Projets/Atlas 4,
  Envoyés 4, GitHub 4, Important 3, Work 3, Catégorie: Réseaux sociaux 3, Achats 3, Famille 2,
  Spam 1, Brouillons 1, Archivés 1.
- Le message 2 contient une ligne de corps échappée mboxrd (`>From my side the budget is ready.`).
- Mots utiles pour les tests de recherche : « réunion » (accentué, sujets du fil Atlas), « Paella »,
  « Biarritz », « Revenue », « FR123456789 » (numéro de suivi), « casque ».
