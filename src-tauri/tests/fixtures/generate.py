#!/usr/bin/env python3
"""Génère les fixtures mbox de src-tauri/tests/fixtures (déterministe, sans dépendance).

Usage (depuis la racine du dépôt) :  python3 -I src-tauri/tests/fixtures/generate.py

Les fichiers produits sont versionnés ; ce script sert à les régénérer à l'identique et
documente comment les octets particuliers (CRLF, ISO-8859-1, ligne > 1 Mo…) sont obtenus.
Voir README.md pour le contenu de chaque fixture.
"""

import base64
import datetime as dt
import os

HERE = os.path.dirname(os.path.abspath(__file__))

# Petits contenus binaires réalistes (en-têtes valides, contenu minimal).
PNG_1X1 = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
)
PDF_MIN = (
    b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n"
    b"2 0 obj<</Type/Pages/Kids[]/Count 0>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n"
)
JPEG_MIN = bytes.fromhex("ffd8ffe000104a46494600010100000100010000ffd9")


def b64(data: bytes) -> str:
    raw = base64.b64encode(data).decode("ascii")
    return "\n".join(raw[i : i + 76] for i in range(0, len(raw), 76))


def write(name: str, data, newline: str = "\n") -> None:
    if isinstance(data, str):
        data = data.replace("\n", newline).encode("utf-8")
    with open(os.path.join(HERE, name), "wb") as fh:
        fh.write(data)


def asctime(when: dt.datetime) -> str:
    # Format asctime des enveloppes : jour du mois sur 2 caractères complété par une espace.
    return when.strftime("%a %b ") + f"{when.day:2d}" + when.strftime(" %H:%M:%S %Y")


def rfc2822(when: dt.datetime) -> str:
    return when.strftime("%a, %d %b %Y %H:%M:%S ") + when.strftime("%z")


UTC = dt.timezone.utc


def simple_fixtures() -> None:
    write("empty-file.mbox", b"")

    write(
        "mboxrd-escaped-from.mbox",
        """From alice@example.com Mon Jan  1 10:00:00 2024
From: Alice <alice@example.com>
To: bob@example.com
Subject: Citation mboxrd
Date: Mon, 01 Jan 2024 10:00:00 +0000
Message-ID: <mboxrd-1@example.com>

Voici une citation :
>From the beginning, it was escaped once.
>>From here, escaped twice.
>>>From three levels.
Not escaped: a line with >From in the middle.

From bob@example.com Mon Jan  1 11:00:00 2024
From: Bob <bob@example.com>
To: alice@example.com
Subject: Re: Citation mboxrd
Date: Mon, 01 Jan 2024 11:00:00 +0000
Message-ID: <mboxrd-2@example.com>
In-Reply-To: <mboxrd-1@example.com>

Bien reçu.
""",
    )

    write(
        "from-in-body.mbox",
        """From alice@example.com Tue Mar  5 08:00:00 2024
From: Alice <alice@example.com>
To: bob@example.com
Subject: Lignes From dans le corps
Date: Tue, 05 Mar 2024 08:00:00 +0000
Message-ID: <from-body-1@example.com>

Bonjour Bob,
From the archives of the project, here is the history.
Quoted envelope without a blank line before it:
From jane@example.org Wed Mar  6 09:00:00 2024
must stay in this message.

From here on, we do things differently (blank line before, but not an envelope).
Fin.

From bob@example.com Tue Mar  5 09:00:00 2024
From: Bob <bob@example.com>
To: alice@example.com
Subject: Second message
Date: Tue, 05 Mar 2024 09:00:00 +0000
Message-ID: <from-body-2@example.com>

Deuxième message.
""",
    )

    write(
        "crlf.mbox",
        """From a@example.com Wed Feb  7 10:00:00 2024
From: A <a@example.com>
To: b@example.com
Subject: CRLF un
Date: Wed, 07 Feb 2024 10:00:00 +0000
Message-ID: <crlf-1@example.com>

Corps un
deuxieme ligne

From b@example.com Wed Feb  7 11:00:00 2024
From: B <b@example.com>
To: a@example.com
Subject: CRLF deux
Date: Wed, 07 Feb 2024 11:00:00 +0000
Message-ID: <crlf-2@example.com>

Corps deux
>From escaped in CRLF

From c@example.com Wed Feb  7 12:00:00 2024
From: C <c@example.com>
To: a@example.com
Subject: CRLF trois
Date: Wed, 07 Feb 2024 12:00:00 +0000
Message-ID: <crlf-3@example.com>

Corps trois
""",
        newline="\r\n",
    )

    write(
        "multipart-nested.mbox",
        f"""From alice@example.com Thu Apr 11 15:00:00 2024
From: Alice Martin <alice.martin@example.fr>
To: Bob Dupont <bob.dupont@example.com>
Subject: Rapport imbriqué
Date: Thu, 11 Apr 2024 15:00:00 +0000
Message-ID: <nested-1@example.fr>
MIME-Version: 1.0
Content-Type: multipart/mixed; boundary="mixed-boundary"

This is a multi-part message in MIME format.

--mixed-boundary
Content-Type: multipart/alternative; boundary="alt-boundary"

--alt-boundary
Content-Type: text/plain; charset=utf-8
Content-Transfer-Encoding: quoted-printable

Bonjour Bob,

Voici le rapport d'activit=C3=A9 (version texte).

--alt-boundary
Content-Type: multipart/related; boundary="rel-boundary"

--rel-boundary
Content-Type: text/html; charset=utf-8

<html><head><style>p {{ color: red; }}</style></head><body>
<p>Bonjour Bob,</p><p>Voici le <b>rapport d'activité</b> (version HTML).</p>
<img src="cid:chart@example.fr" alt="graphique">
</body></html>

--rel-boundary
Content-Type: image/png; name="chart.png"
Content-Transfer-Encoding: base64
Content-ID: <chart@example.fr>

{b64(PNG_1X1)}
--rel-boundary--

--alt-boundary--

--mixed-boundary
Content-Type: application/pdf; name="rapport.pdf"
Content-Disposition: attachment; filename="rapport.pdf"
Content-Transfer-Encoding: base64

{b64(PDF_MIN)}
--mixed-boundary--
""",
    )

    write(
        "rfc2047-subjects.mbox",
        """From francois@example.fr Fri May 10 09:00:00 2024
From: =?UTF-8?Q?Fran=C3=A7ois_P=C3=A9rez?= <Francois.Perez@Example.FR>
To: =?ISO-8859-1?Q?Ren=E9e_Dub=F6is?= <renee@example.de>
Subject: =?UTF-8?B?UsOpdW5pb24gZGUgbCfDqXF1aXBlIOKAlCDDqXTDqSAyMDI0?=
Date: Fri, 10 May 2024 09:00:00 +0200
Message-ID: <rfc2047-1@example.fr>

Corps simple.

From renee@example.de Fri May 10 10:00:00 2024
From: renee@example.de
To: francois@example.fr
Subject: =?ISO-8859-1?Q?Caf=E9_cr=E8me_=E0_la_terrasse?=
Date: Fri, 10 May 2024 10:00:00 +0200
Message-ID: <rfc2047-2@example.de>

Corps simple.

From francois@example.fr Fri May 10 11:00:00 2024
From: =?utf-8?b?w4lsb8Ovc2U=?= <eloise@example.fr>
To: renee@example.de
Subject: =?UTF-8?Q?Premi=C3=A8re_partie?= =?UTF-8?Q?_et_suite_=E2=9C=93?=
Date: Fri, 10 May 2024 11:00:00 +0200
Message-ID: <rfc2047-3@example.fr>

Corps simple.
""",
    )

    latin1 = (
        b"From papa@example.fr Sat Jun  1 08:00:00 2024\n"
        b"From: Papa <papa@example.fr>\n"
        b"To: moi@example.net\n"
        b"Subject: Nouvelles de la maison\n"
        b"Date: Sat, 01 Jun 2024 08:00:00 +0200\n"
        b"Message-ID: <latin1-1@example.fr>\n"
        b"MIME-Version: 1.0\n"
        b"Content-Type: text/plain; charset=ISO-8859-1\n"
        b"Content-Transfer-Encoding: 8bit\n"
        b"\n" + "Voilà le résumé : l'été est arrivé, à bientôt.\n".encode("latin-1") + b"\n"
        b"From shop@example.com Sat Jun  1 09:00:00 2024\n"
        b"From: Boutique <shop@example.com>\n"
        b"To: moi@example.net\n"
        b"Subject: Votre facture\n"
        b"Date: Sat, 01 Jun 2024 09:00:00 +0200\n"
        b"Message-ID: <cp1252-1@example.com>\n"
        b"MIME-Version: 1.0\n"
        b"Content-Type: text/plain; charset=windows-1252\n"
        b"Content-Transfer-Encoding: 8bit\n"
        b"\n" + "Coût : 50 € — l’œuvre complète.\n".encode("cp1252")
    )
    write("legacy-charsets.mbox", latin1)

    def mime_word(text: str, charset: str, codec: str) -> str:
        return f"=?{charset}?B?{base64.b64encode(text.encode(codec)).decode('ascii')}?="

    def cjk_message(sender, when, msg_id, subject, name, charset, codec, body, cte) -> bytes:
        return (
            f"From {sender} {when}\n"
            f"From: {mime_word(name, charset, codec)} <{sender}>\n"
            "To: moi@example.net\n"
            f"Subject: {mime_word(subject, charset, codec)}\n"
            f"Message-ID: <{msg_id}>\n"
            "MIME-Version: 1.0\n"
            f"Content-Type: text/plain; charset={charset}\n"
            f"Content-Transfer-Encoding: {cte}\n"
            "\n"
        ).encode("ascii") + body.encode(codec) + b"\n"

    cjk = b"\n".join(
        [
            cjk_message("yamada@example.jp", "Mon Jun  3 08:00:00 2024", "iso2022jp-1@example.jp",
                        "件名", "山田", "ISO-2022-JP", "iso2022_jp", "こんにちは、世界。", "7bit"),
            cjk_message("wang@example.cn", "Mon Jun  3 09:00:00 2024", "gb2312-1@example.cn",
                        "主题", "王伟", "GB2312", "gb2312", "你好世界", "8bit"),
            cjk_message("sato@example.jp", "Mon Jun  3 10:00:00 2024", "sjis-1@example.jp",
                        "お知らせ", "佐藤", "Shift_JIS", "shift_jis", "ありがとうございます", "8bit"),
            cjk_message("kim@example.kr", "Mon Jun  3 11:00:00 2024", "euckr-1@example.kr",
                        "안내", "김민수", "EUC-KR", "euc_kr", "안녕하세요", "8bit"),
            cjk_message("chen@example.tw", "Mon Jun  3 12:00:00 2024", "big5-1@example.tw",
                        "通知", "陳美玲", "Big5", "big5", "謝謝你的幫忙", "8bit"),
        ]
    )
    write("cjk-charsets.mbox", cjk)

    write(
        "attachments.mbox",
        f"""From alice@example.com Mon Jul  1 10:00:00 2024
From: Alice <alice@example.com>
To: bob@example.com
Subject: CV et lettre
Date: Mon, 01 Jul 2024 10:00:00 +0000
Message-ID: <att-1@example.com>
MIME-Version: 1.0
Content-Type: multipart/mixed; boundary="b1"

--b1
Content-Type: text/plain; charset=utf-8

Ci-joint mon CV.

--b1
Content-Type: application/pdf
Content-Disposition: attachment;
 filename*=UTF-8''r%C3%A9sum%C3%A9%20annuel%202024.pdf
Content-Transfer-Encoding: base64

{b64(PDF_MIN)}
--b1
Content-Type: text/plain; charset=utf-8; name="notes.txt"
Content-Disposition: attachment; filename="notes.txt"

Des notes en texte brut, en pièce jointe.

--b1
Content-Type: application/octet-stream
Content-Disposition: attachment;
 filename*0*=UTF-8''lettre%20de%20;
 filename*1*=motivation%20%C3%A9t%C3%A9.docx
Content-Transfer-Encoding: base64

{b64(b"PK fake docx content")}
--b1--

From newsletter@example.com Mon Jul  1 11:00:00 2024
From: Newsletter <newsletter@example.com>
To: bob@example.com
Subject: Facture et logo inline
Date: Mon, 01 Jul 2024 11:00:00 +0000
Message-ID: <att-2@example.com>
MIME-Version: 1.0
Content-Type: multipart/related; boundary="r1"

--r1
Content-Type: text/html; charset=utf-8

<html><body><img src="cid:logo@example.com"><p>Votre facture du mois est disponible.</p></body></html>

--r1
Content-Type: image/png; name="logo.png"
Content-Transfer-Encoding: base64
Content-ID: <logo@example.com>

{b64(PNG_1X1)}
--r1
Content-Type: application/pdf; name="facture.pdf"
Content-Disposition: inline; filename="facture.pdf"
Content-ID: <facture@example.com>
Content-Transfer-Encoding: base64

{b64(PDF_MIN)}
--r1--
""",
    )

    write(
        "dates.mbox",
        """From someone@example.com Tue Aug 13 14:15:16 2024
From: Someone <someone@example.com>
To: other@example.com
Subject: Sans en-tete Date
Message-ID: <date-missing@example.com>

Pas de Date, on se replie sur l'enveloppe.

From someone@example.com Wed Aug 14 07:08:09 2024
From: Someone <someone@example.com>
To: other@example.com
Subject: Date invalide
Date: le 14 aout vers midi
Message-ID: <date-invalid@example.com>

Date illisible, on se replie sur l'enveloppe.

From someone@example.com Thu Aug 15 00:00:00 2024
From: Someone <someone@example.com>
To: other@example.com
Subject: Date valide avec fuseau
Date: Tue, 05 Mar 2024 14:30:00 +0100
Message-ID: <date-valid@example.com>

La date de l'en-tete prime sur l'enveloppe.
""",
    )

    write(
        "duplicate-message-id.mbox",
        """From a@example.com Thu Sep 12 10:00:00 2024
From: A <a@example.com>
To: b@example.com
Subject: Premier exemplaire
Date: Thu, 12 Sep 2024 10:00:00 +0000
Message-ID: <same-id@example.com>

Un.

From a@example.com Thu Sep 12 10:05:00 2024
From: A <a@example.com>
To: b@example.com
Subject: Second exemplaire
Date: Thu, 12 Sep 2024 10:05:00 +0000
Message-ID: <same-id@example.com>

Deux.
""",
    )

    write(
        "gmail-labels.mbox",
        """From 1790000000000000001@xxx Tue Oct  1 08:00:00 +0000 2024
X-GM-THRID: 1790000000000000001
X-Gmail-Labels: Inbox,Important,Catégorie: Réseaux sociaux
From: Réseau <notification@social.example>
To: moi@example.net
Subject: Vous avez 3 nouvelles notifications
Date: Tue, 01 Oct 2024 08:00:00 +0000
Message-ID: <labels-1@social.example>

Notifications.

From 1790000000000000002@xxx Tue Oct  1 09:00:00 +0000 2024
X-GM-THRID: 1790000000000000002
X-Gmail-Labels: Ouvert, Inbox,Inbox ,"Projets, perso",Envoyés,  ,Important
From: Moi <moi@example.net>
To: ami@example.org
Subject: Labels avec doublons et virgule citée
Date: Tue, 01 Oct 2024 09:00:00 +0000
Message-ID: <labels-2@example.net>

Labels.
""",
    )

    write(
        "empty-message.mbox",
        """From nobody@example.com Mon Nov  4 10:00:00 2024

From headers-only@example.com Mon Nov  4 11:00:00 2024
From: Headers Only <headers-only@example.com>
Subject: Pas de corps

From normal@example.com Mon Nov  4 12:00:00 2024
From: Normal <normal@example.com>
Subject: Normal
Date: Mon, 04 Nov 2024 12:00:00 +0000

Corps normal.
""",
    )

    write(
        "non-utf8.mbox",
        b"From weird@example.com Tue Nov  5 10:00:00 2024\n"
        b"From: Weird \xff\xfe <weird@example.com>\n"
        b"To: moi@example.net\n"
        b"Subject: Octets \xe9\xff invalides\n"
        b"Date: Tue, 05 Nov 2024 10:00:00 +0000\n"
        b"Message-ID: <non-utf8@example.com>\n"
        b"Content-Type: text/plain; charset=utf-8\n"
        b"\n"
        b"D\xe9but \xc3\x28 s\xc3\xa9quence invalide \xff\xfe\x00 fin.\n",
    )

    long_body = "a" * (1024 * 1024 + 4096)
    write(
        "long-line.mbox",
        f"""From big@example.com Wed Nov  6 10:00:00 2024
From: Big <big@example.com>
To: moi@example.net
Subject: Ligne geante
Date: Wed, 06 Nov 2024 10:00:00 +0000
Message-ID: <long-line@example.com>

{long_body}
END-OF-LONG-LINE

From small@example.com Wed Nov  6 11:00:00 2024
From: Small <small@example.com>
To: moi@example.net
Subject: Apres la ligne geante
Date: Wed, 06 Nov 2024 11:00:00 +0000
Message-ID: <after-long-line@example.com>

Petit.
""",
    )

    write(
        "leading-garbage.mbox",
        """This file was exported by SomeTool 1.0
X-Folder-Name: Archives

From a@example.com Thu Nov  7 10:00:00 2024
From: A <a@example.com>
Subject: Apres texte parasite
Date: Thu, 07 Nov 2024 10:00:00 +0000

Un.

From b@example.com Thu Nov  7 11:00:00 2024
From: B <b@example.com>
Subject: Deuxieme
Date: Thu, 07 Nov 2024 11:00:00 +0000

Deux.
""",
    )

    write(
        "bom.mbox",
        b"\xef\xbb\xbf"
        + """From a@example.com Fri Nov  8 10:00:00 2024
From: A <a@example.com>
Subject: Fichier avec BOM
Date: Fri, 08 Nov 2024 10:00:00 +0000

Corps.
""".encode(),
    )

    write(
        "no-final-newline.mbox",
        """From a@example.com Sat Nov  9 10:00:00 2024
From: A <a@example.com>
Subject: Premier
Date: Sat, 09 Nov 2024 10:00:00 +0000

Un.

From b@example.com Sat Nov  9 11:00:00 2024
From: B <b@example.com>
Subject: Dernier sans saut de ligne
Date: Sat, 09 Nov 2024 11:00:00 +0000

Pas de saut de ligne final""",
    )

    write(
        "envelope-variants.mbox",
        """From 1234567890123456789@xxx Mon Jan 01 00:00:00 +0000 2024
From: Gmail <g@example.com>
Subject: Enveloppe Gmail Takeout

Un.

From - Mon Jan 01 00:00:00 2024
From: Thunderbird <t@example.com>
Subject: Enveloppe Thunderbird

Deux.

From MAILER-DAEMON Fri Jul  8 12:08:34 2011
From: Mail Delivery System <MAILER-DAEMON@example.com>
Subject: Enveloppe MAILER-DAEMON

Trois.

From user@example.com Sat Jan  3 01:05:34 1996
From: User <user@example.com>
Subject: Enveloppe classique

Quatre.
""",
    )

    # Dossier Thunderbird non compacté : les messages supprimés restent dans le fichier avec
    # le bit 0x0008 (« expunged ») de X-Mozilla-Status.
    write(
        "thunderbird-expunged.mbox",
        """From - Mon Jan 01 00:00:00 2024
X-Mozilla-Status: 0001
X-Mozilla-Status2: 00800008
From: Gardé <garde@example.com>
Subject: Conservé lu
Message-ID: <tb-0@example.com>

Zéro : conservé (X-Mozilla-Status2 n'est pas X-Mozilla-Status).

From - Tue Jan 02 00:00:00 2024
X-Mozilla-Status: 0009
From: Supprimé <supprime@example.com>
Subject: Supprimé lu
Message-ID: <tb-1@example.com>

Un : supprimé (expunged + lu), mot-clé fantomedisparu.

From - Wed Jan 03 00:00:00 2024
From: Sans statut <sans@example.com>
Subject: Sans statut
Message-ID: <tb-2@example.com>

Deux : pas d'en-tête Mozilla, conservé.

From - Thu Jan 04 00:00:00 2024
x-mozilla-status:   0008\r
From: Supprimé <supprime@example.com>
Subject: Supprimé non lu
Message-ID: <tb-3@example.com>

Trois : supprimé (en-tête en minuscules), mot-clé fantomedisparu.

From - Fri Jan 05 00:00:00 2024
X-Mozilla-Status: zz08
From: Invalide <invalide@example.com>
Subject: Statut invalide
Message-ID: <tb-4@example.com>

Quatre : valeur illisible, conservé.
""",
    )


# --------------------------------------------------------------------------------------
# gmail-takeout-sample.mbox : 30 messages plausibles (voir README.md)
# --------------------------------------------------------------------------------------

OWNER = ("Sam Owner", "sam.owner@example.net")
ALICE = ("Alice Martin", "alice.martin@example.fr")
BOB = ("Bob Dupont", "bob.dupont@example.com")
CLAIRE = ("Claire Lefèvre", "claire.lefevre@example.org")
DAVID = ("David Smith", "david.smith@example.co.uk")
EMMA = ("Emma García", "emma.garcia@example.es")
NEWS = ("Le Monde Tech", "newsletter@lemondetech.example")
GITHUB = ("GitHub", "notifications@github.example")
SOCIAL = ("Réseau Social", "notification@social.example")
SHOP = ("Boutique en ligne", "commandes@boutique.example")
SPAM = ("Winner Dept", "prize@lottery.example")


def fmt_addr(person) -> str:
    name, addr = person
    if all(ord(c) < 128 for c in name):
        return f"{name} <{addr}>"
    encoded = base64.b64encode(name.encode("utf-8")).decode("ascii")
    return f"=?UTF-8?B?{encoded}?= <{addr}>"


def encode_subject(subject: str) -> str:
    if all(ord(c) < 128 for c in subject):
        return subject
    return "=?UTF-8?B?" + base64.b64encode(subject.encode("utf-8")).decode("ascii") + "?="


class Builder:
    def __init__(self) -> None:
        self.messages = []
        self.counter = 0

    def add(
        self,
        *,
        thread,
        sender,
        to,
        subject,
        when,
        labels,
        text=None,
        html=None,
        cc=(),
        msgid,
        reply_to_ids=(),
        attachments=(),
    ):
        self.counter += 1
        when = when.astimezone(UTC) if when.tzinfo else when.replace(tzinfo=UTC)
        envelope_id = 1_780_000_000_000_000_000 + self.counter
        envelope = f"From {envelope_id}@xxx " + when.strftime("%a %b %d %H:%M:%S +0000 %Y")
        headers = [
            f"X-GM-THRID: {thread}",
            "X-Gmail-Labels: " + ",".join(labels),
            "Delivered-To: " + OWNER[1],
            "MIME-Version: 1.0",
            "Date: " + rfc2822(when.astimezone(dt.timezone(dt.timedelta(hours=1)))),
            "From: " + fmt_addr(sender),
            "To: " + ", ".join(fmt_addr(p) for p in to),
        ]
        if cc:
            headers.append("Cc: " + ", ".join(fmt_addr(p) for p in cc))
        headers.append("Subject: " + encode_subject(subject))
        headers.append(f"Message-ID: <{msgid}>")
        if reply_to_ids:
            headers.append(f"In-Reply-To: <{reply_to_ids[-1]}>")
            headers.append("References: " + " ".join(f"<{i}>" for i in reply_to_ids))

        boundary_alt = f"alt-{self.counter:04d}"
        boundary_mix = f"mix-{self.counter:04d}"
        if text is not None and html is not None:
            body_ct = f'multipart/alternative; boundary="{boundary_alt}"'
            body = (
                f"--{boundary_alt}\nContent-Type: text/plain; charset=UTF-8\n"
                f"Content-Transfer-Encoding: 8bit\n\n{text}\n"
                f"--{boundary_alt}\nContent-Type: text/html; charset=UTF-8\n"
                f"Content-Transfer-Encoding: 8bit\n\n{html}\n"
                f"--{boundary_alt}--\n"
            )
        elif html is not None:
            body_ct = "text/html; charset=UTF-8"
            body = html + "\n"
        else:
            body_ct = "text/plain; charset=UTF-8"
            body = (text or "") + "\n"

        if attachments:
            headers.append(f'Content-Type: multipart/mixed; boundary="{boundary_mix}"')
            parts = [f"--{boundary_mix}\nContent-Type: {body_ct}\nContent-Transfer-Encoding: 8bit\n\n{body}"]
            for filename, mime, data in attachments:
                parts.append(
                    f"--{boundary_mix}\nContent-Type: {mime}; name=\"{filename}\"\n"
                    f"Content-Disposition: attachment; filename=\"{filename}\"\n"
                    f"Content-Transfer-Encoding: base64\n\n{b64(data)}\n"
                )
            body = "".join(parts) + f"--{boundary_mix}--\n"
        else:
            headers.append("Content-Type: " + body_ct)
            if not body_ct.startswith("multipart"):
                headers.append("Content-Transfer-Encoding: 8bit")

        # mboxrd : les lignes « From » du corps sont échappées.
        body = "\n".join((">" + line) if line.lstrip(">").startswith("From ") else line for line in body.split("\n"))
        self.messages.append(envelope + "\n" + "\n".join(headers) + "\n\n" + body + "\n")


def takeout_sample() -> None:
    b = Builder()
    d = lambda month, day, hour, minute=0: dt.datetime(2024, month, day, hour, minute, tzinfo=UTC)  # noqa: E731

    # Fil 1 — Réunion projet Atlas (4 messages)
    t1 = 1_781_000_000_000_000_001
    b.add(thread=t1, sender=ALICE, to=[OWNER], cc=[BOB], subject="Réunion projet Atlas",
          when=d(1, 8, 9, 15), labels=["Inbox", "Important", "Projets/Atlas"], msgid="atlas-1@example.fr",
          text="Bonjour Sam,\n\nPeux-tu confirmer ta présence à la réunion de lancement du projet Atlas\n"
               "jeudi à 14h ? Ordre du jour : budget, planning, recrutement.\n\nAlice")
    b.add(thread=t1, sender=OWNER, to=[ALICE], cc=[BOB], subject="Re: Réunion projet Atlas",
          when=d(1, 8, 10, 2), labels=["Envoyés", "Projets/Atlas"], msgid="atlas-2@example.net",
          reply_to_ids=["atlas-1@example.fr"],
          text="Bonjour Alice,\n\nC'est noté pour jeudi 14h, je serai présent.\n\nSam\n\n"
               "Le 8 janv. 2024 à 10:15, Alice Martin a écrit :\n> Peux-tu confirmer ta présence ?")
    b.add(thread=t1, sender=BOB, to=[ALICE, OWNER], subject="Re: Réunion projet Atlas",
          when=d(1, 8, 11, 30), labels=["Inbox", "Projets/Atlas"], msgid="atlas-3@example.com",
          reply_to_ids=["atlas-1@example.fr", "atlas-2@example.net"],
          text="Je ne pourrai venir qu'à partir de 15h, désolé.\nFrom my side the budget is ready.\nBob",
          attachments=[("budget-atlas-2024.pdf", "application/pdf", PDF_MIN)])
    b.add(thread=t1, sender=ALICE, to=[OWNER, BOB], subject="Re: Réunion projet Atlas",
          when=d(1, 9, 8, 45), labels=["Inbox", "Important", "Projets/Atlas"], msgid="atlas-4@example.fr",
          reply_to_ids=["atlas-1@example.fr", "atlas-2@example.net", "atlas-3@example.com"],
          text="Parfait, merci à tous. Compte rendu à suivre après la réunion.\nAlice",
          html="<p>Parfait, merci à tous.</p><p>Compte rendu à suivre après la <b>réunion</b>.</p><p>Alice</p>")

    # Fil 2 — Quarterly report Q3 (3 messages, anglais)
    t2 = 1_781_000_000_000_000_002
    b.add(thread=t2, sender=DAVID, to=[OWNER], subject="Quarterly report Q3",
          when=d(2, 12, 16, 0), labels=["Inbox", "Work"], msgid="q3-1@example.co.uk",
          text="Hi Sam,\n\nPlease find attached the quarterly report for Q3.\nRevenue is up 12%.\n\nBest,\nDavid",
          attachments=[("report-q3.pdf", "application/pdf", PDF_MIN)])
    b.add(thread=t2, sender=OWNER, to=[DAVID], subject="Re: Quarterly report Q3",
          when=d(2, 13, 9, 20), labels=["Envoyés", "Work"], msgid="q3-2@example.net",
          reply_to_ids=["q3-1@example.co.uk"],
          text="Thanks David, great numbers. Can we discuss the forecast on Friday?\nSam")
    b.add(thread=t2, sender=DAVID, to=[OWNER], subject="Re: Quarterly report Q3",
          when=d(2, 13, 17, 5), labels=["Inbox", "Work"], msgid="q3-3@example.co.uk",
          reply_to_ids=["q3-1@example.co.uk", "q3-2@example.net"],
          text="Friday works. I'll send an invite for 10am.\nDavid")

    # Fil 3 — Photos des vacances (2 messages)
    t3 = 1_781_000_000_000_000_003
    b.add(thread=t3, sender=CLAIRE, to=[OWNER], subject="Photos des vacances",
          when=d(3, 2, 19, 30), labels=["Inbox", "Famille"], msgid="photos-1@example.org",
          text="Coucou !\n\nVoici quelques photos de la plage à Biarritz. On s'est régalés !\n\nBises,\nClaire",
          attachments=[("photo-plage.jpg", "image/jpeg", JPEG_MIN), ("coucher-soleil.png", "image/png", PNG_1X1)])
    b.add(thread=t3, sender=OWNER, to=[CLAIRE], subject="Re: Photos des vacances",
          when=d(3, 3, 10, 0), labels=["Envoyés", "Famille"], msgid="photos-2@example.net",
          reply_to_ids=["photos-1@example.org"],
          text="Magnifiques ! Le coucher de soleil est superbe.\nSam")

    # Fil 4 — Dîner samedi ? (3 messages)
    t4 = 1_781_000_000_000_000_004
    b.add(thread=t4, sender=EMMA, to=[OWNER], subject="Dîner samedi ?",
          when=d(4, 10, 18, 0), labels=["Inbox"], msgid="diner-1@example.es",
          text="Salut Sam, ça te dit un dîner samedi soir chez nous ? Paella au menu.\nEmma")
    b.add(thread=t4, sender=OWNER, to=[EMMA], subject="Re: Dîner samedi ?",
          when=d(4, 10, 20, 15), labels=["Envoyés"], msgid="diner-2@example.net",
          reply_to_ids=["diner-1@example.es"],
          text="Avec plaisir ! J'apporte le dessert (tarte tatin).\nSam")
    b.add(thread=t4, sender=EMMA, to=[OWNER], subject="Re: Dîner samedi ?",
          when=d(4, 11, 8, 0), labels=["Inbox"], msgid="diner-3@example.es",
          reply_to_ids=["diner-1@example.es", "diner-2@example.net"],
          text="Super, rendez-vous à 20h. Adresse : 12 rue des Lilas, Lyon.\nEmma")

    # Newsletters (5 messages HTML seul, sans fil)
    topics = [
        ("Les 10 tendances tech de 2024", "intelligence artificielle, Rust et WebAssembly"),
        ("Cybersécurité : les bons réflexes", "mots de passe, double authentification"),
        ("Dossier spécial : le cloud souverain", "hébergement européen et RGPD"),
        ("Rust 1.80 est sorti", "nouveautés du compilateur et de Cargo"),
        ("Votre récapitulatif hebdomadaire", "les articles les plus lus de la semaine"),
    ]
    for i, (title, desc) in enumerate(topics, start=1):
        b.add(thread=1_781_000_000_000_000_100 + i, sender=NEWS, to=[OWNER], subject=title,
              when=d(5, i * 3, 7, 0), labels=["Catégorie: Promotions", "Newsletters"],
              msgid=f"news-{i}@lemondetech.example",
              html=f"<html><head><title>{title}</title><style>.x{{color:#333}}</style></head>"
                   f"<body><h1>{title}</h1><p>Au sommaire : {desc}.</p>"
                   f"<p><a href=\"https://lemondetech.example/unsubscribe\">Se désabonner</a></p></body></html>")

    # Notifications GitHub (4 messages, un fil)
    t6 = 1_781_000_000_000_000_006
    gh_ids = []
    for i, (who, txt) in enumerate([
        ("octocat", "Opening a mbox file with zero messages crashes the viewer."),
        ("alice-m", "I can reproduce on macOS 14 with an empty file."),
        ("bob-d", "Fixed in #43, the splitter now returns no message for empty input."),
        ("octocat", "Closed via #43. Thanks!"),
    ], start=1):
        msgid = f"atlas/issues/42/{i}@github.example"
        b.add(thread=t6, sender=GITHUB, to=[OWNER],
              subject=("" if i == 1 else "Re: ") + "[atlas] Fix crash on empty mbox (#42)",
              when=d(6, 1, 9 + i, 0), labels=["Inbox", "GitHub"], msgid=msgid,
              reply_to_ids=tuple(gh_ids),
              text=f"@{who} commented:\n\n{txt}\n\n-- \nReply to this email directly or view it on GitHub.")
        gh_ids.append(msgid)

    # Réseau social (3 messages)
    for i, txt in enumerate([
        "Emma García a aimé votre photo.",
        "Vous avez 3 nouvelles invitations.",
        "Bob Dupont a commenté votre publication : « Bravo ! »",
    ], start=1):
        b.add(thread=1_781_000_000_000_000_200 + i, sender=SOCIAL, to=[OWNER], subject=txt.split(".")[0][:60],
              when=d(7, 5 + i, 12, 0), labels=["Catégorie: Réseaux sociaux"], msgid=f"social-{i}@social.example",
              text=txt, html=f"<p>{txt}</p>")

    # Commandes (3 messages, une facture PDF)
    b.add(thread=1_781_000_000_000_000_301, sender=SHOP, to=[OWNER], subject="Commande n° 1234 confirmée",
          when=d(8, 20, 14, 0), labels=["Inbox", "Achats"], msgid="order-1234@boutique.example",
          text="Merci pour votre commande n° 1234 : casque audio sans fil, 89,90 €.\nLivraison prévue le 23 août.",
          attachments=[("facture-1234.pdf", "application/pdf", PDF_MIN)])
    b.add(thread=1_781_000_000_000_000_302, sender=SHOP, to=[OWNER], subject="Votre colis est en route",
          when=d(8, 21, 9, 0), labels=["Achats"], msgid="ship-1234@boutique.example",
          text="Votre commande n° 1234 a été expédiée. Numéro de suivi : FR123456789.")
    b.add(thread=1_781_000_000_000_000_303, sender=SHOP, to=[OWNER], subject="Votre avis compte",
          when=d(8, 25, 10, 0), labels=["Achats", "Catégorie: Promotions"], msgid="review-1234@boutique.example",
          html="<p>Que pensez-vous de votre <i>casque audio sans fil</i> ? Laissez un avis !</p>")

    # Divers (3 messages)
    b.add(thread=1_781_000_000_000_000_401, sender=SPAM, to=[OWNER], subject="You have WON 1,000,000 $$$",
          when=d(9, 1, 3, 33), labels=["Spam"], msgid="win-1@lottery.example",
          text="Congratulations! Send us your bank details to claim your prize.")
    b.add(thread=1_781_000_000_000_000_402, sender=OWNER, to=[DAVID], subject="Lunch tomorrow?",
          when=d(9, 10, 11, 0), labels=["Brouillons"], msgid="draft-1@example.net",
          text="Hi David, are you free for lunch tomorrow around noon?")
    b.add(thread=1_781_000_000_000_000_403, sender=BOB, to=[OWNER], subject="Archive : contrat de location",
          when=d(9, 15, 15, 45), labels=["Archivés", "Important"], msgid="lease-1@example.com",
          text="Voici le contrat de location signé, à conserver.",
          attachments=[("contrat-location.pdf", "application/pdf", PDF_MIN)])

    assert len(b.messages) == 30, len(b.messages)
    write("gmail-takeout-sample.mbox", "".join(b.messages))


if __name__ == "__main__":
    simple_fixtures()
    takeout_sample()
    print("fixtures générées dans", HERE)
