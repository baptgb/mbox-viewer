// Données fictives du mode mock (navigateur, tests, E2E). Aucune donnée réelle.

import type { Address, Attachment, Header, InlineImage, MessageSummary } from "./types";

export const LOGO_PNG =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAAAUCAIAAACyFKxoAAAAPUlEQVR42mP4P8QBw6gHBo0H5OP3E4lGPTDqgVEPDC8PEK+RWmjUA6MeGFweGC2FRj0w6oHR5vSoB4YwAAD+55C1EJe7UAAAAABJRU5ErkJggg==";

export interface MockMessage {
  summary: MessageSummary;
  text_body: string | null;
  html_body: string | null;
  attachments: Attachment[];
  inline_images: InlineImage[];
  headers: Header[];
  in_reply_to: string | null;
  references: string[];
  date_raw: string | null;
  /** `MessageDetail.truncated` : message de plus de 64 Mio, analysé sur son seul début. */
  truncated: boolean;
}

interface SeedAttachment {
  filename: string;
  mime: string;
  size: number;
  cid?: string;
}

interface Seed {
  thread: string;
  from: Address;
  to: Address[];
  cc?: Address[];
  subject: string;
  /** Il y a combien d'heures. */
  hoursAgo: number;
  labels: string[];
  text: string;
  html?: string;
  attachments?: SeedAttachment[];
  /** Simule un message de plus de 64 Mio (bandeau de troncature dans le volet). */
  truncated?: boolean;
}

const a = (name: string | null, address: string): Address => ({ name, address });

/** Échappement de `html_escape::encode_text` (backend) : & < > uniquement. */
const escapeText = (s: string): string => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

const ME = a("Camille Martin", "camille.martin@gmail.com");
const JULIEN = a("Julien Moreau", "julien.moreau@atelier-nord.fr");
const SOPHIE = a("Sophie Bernard", "sophie.bernard@atelier-nord.fr");
const THOMAS = a("Thomas Petit", "thomas.petit@dev-collectif.example");
const LEA = a("Léa Dubois", "lea.dubois@gmail.com");
const HUGO = a("Hugo Lefèvre", "hugo.lefevre@gmail.com");
const MICHAEL = a("Michael Chen", "m.chen@northwind.example");
const EMMA = a("Emma Wilson", "emma.wilson@northwind.example");
const CLARA = a("Clara Nguyen", "clara.nguyen@gmail.com");
const MARIE = a("Marie Martin", "marie.martin@orange.example");
const LUMEN = a("Boutique Lumen", "offres@lumen-boutique.example");
const FORGE = a("Forge", "notifications@forge.example");

const PDF = "application/pdf";
const XLSX = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const JPEG = "image/jpeg";

const LUMEN_HTML = `<!doctype html>
<html><head><meta charset="utf-8"><title>Lumen</title>
<style>
  .wrap{max-width:560px;margin:0 auto;font-family:Georgia,serif;color:#2b2b2b}
  .hero{background:#1f2a44;color:#fff;padding:28px;text-align:center}
  .hero h1{margin:0 0 8px;font-size:28px}
  .cta{display:inline-block;background:#f2c14e;color:#1f2a44;padding:10px 18px;text-decoration:none;font-weight:bold}
  .foot{font-size:12px;color:#777;padding:16px;text-align:center}
</style></head>
<body>
<div class="wrap">
  <p style="text-align:center"><img src="cid:logo@lumen" alt="Lumen" width="64" height="20"></p>
  <div class="hero">
    <h1>−30 % sur la collection d'hiver</h1>
    <p>Pulls en laine mérinos, écharpes et bonnets : jusqu'à dimanche minuit.</p>
    <p><a class="cta" href="https://lumen-boutique.example/hiver?utm_source=mail">Découvrir la sélection</a></p>
  </div>
  <p><img src="https://images.lumen-boutique.example/hiver-2026/banniere.jpg" alt="Collection d'hiver" width="560"></p>
  <p>Bonjour Camille,</p>
  <p>Profitez de <strong>30 % de réduction</strong> avec le code <code>HIVER30</code>. Livraison offerte dès 49 €.</p>
  <p onclick="alert('xss')">Retours gratuits sous 30 jours.</p>
  <script>document.title = "pwned";</script>
  <div class="foot">Vous recevez cet email car vous êtes inscrite à la newsletter Lumen.<br>
  <a href="https://lumen-boutique.example/desinscription">Se désinscrire</a>
  <img src="https://track.lumen-boutique.example/open.gif?u=42" width="1" height="1" alt=""></div>
</div>
</body></html>`;

const SEEDS: Seed[] = [
  {
    thread: "atlas-kickoff",
    from: JULIEN,
    to: [ME],
    cc: [SOPHIE],
    subject: "Réunion de lancement — projet Atlas",
    hoursAgo: 30 * 24 + 5,
    labels: ["Inbox", "Important", "Opened", "Projets/Atlas"],
    text: `Bonjour Camille,

Je te propose la réunion de lancement du projet Atlas jeudi à 10h, salle Mont-Blanc.

Ordre du jour :
- périmètre et jalons du premier trimestre
- répartition des rôles (Sophie sur les maquettes, toi sur l'indexation)
- budget prévisionnel

Le planning prévisionnel est en pièce jointe.

À jeudi,
Julien`,
    attachments: [{ filename: "Atlas_planning.xlsx", mime: XLSX, size: 18_432 }],
  },
  {
    thread: "atlas-kickoff",
    from: ME,
    to: [JULIEN],
    cc: [SOPHIE],
    subject: "Re: Réunion de lancement — projet Atlas",
    hoursAgo: 30 * 24 + 2,
    labels: ["Sent", "Projets/Atlas"],
    text: `Parfait pour jeudi 10h. J'apporterai une première estimation pour l'indexation des archives.

Camille

> Je te propose la réunion de lancement du projet Atlas jeudi à 10h, salle Mont-Blanc.`,
  },
  {
    thread: "atlas-kickoff",
    from: SOPHIE,
    to: [JULIEN, ME],
    subject: "Re: Réunion de lancement — projet Atlas",
    hoursAgo: 28 * 24,
    labels: ["Inbox", "Opened", "Projets/Atlas"],
    text: `Bonjour à tous,

Voici le compte rendu de la réunion de lancement. Points clés : livraison d'un prototype de recherche fin janvier, revue des maquettes toutes les deux semaines.

Sophie`,
    attachments: [{ filename: "CR_reunion_Atlas.pdf", mime: PDF, size: 142_336 }],
  },
  {
    thread: "lumen-hiver",
    from: LUMEN,
    to: [ME],
    subject: "−30 % sur la collection d'hiver ❄️",
    hoursAgo: 5,
    labels: ["Inbox", "Unread", "Catégorie: Promotions"],
    text: "−30 % sur la collection d'hiver. Pulls en laine mérinos, écharpes et bonnets : jusqu'à dimanche minuit. Code HIVER30.",
    html: LUMEN_HTML,
    attachments: [{ filename: "logo.png", mime: "image/png", size: 118, cid: "logo@lumen" }],
  },
  {
    thread: "rust-links",
    from: THOMAS,
    to: [ME],
    subject: "Liens utiles pour la migration vers Rust",
    hoursAgo: 2 * 24 + 3,
    labels: ["Inbox", "Opened", "Starred"],
    text: `Salut Camille,

Comme promis, quelques liens pour la migration :

- le livre : https://doc.rust-lang.org/book/
- tantivy (moteur de recherche) : https://github.com/quickwit-oss/tantivy
- le guide Tauri 2 : www.tauri.app/start/
- la discussion sur les index inversés : https://fr.wikipedia.org/wiki/Index_inversé

Pour toute question sur la licence, écris à support@dev-collectif.example.

Bonne lecture !
Thomas`,
  },
  {
    thread: "facture-2024-118",
    from: a("Énergie Plus", "factures@energie-plus.example"),
    to: [ME],
    subject: "Votre facture n° 2024-118 est disponible",
    hoursAgo: 12 * 24,
    labels: ["Inbox", "Opened", "Factures"],
    text: `Bonjour Madame Martin,

Votre facture d'électricité n° 2024-118 d'un montant de 87,40 € est disponible. Elle sera prélevée le 15 du mois.

Le service client Énergie Plus`,
    // Content-ID sans référence cid: dans le corps (style Apple Mail) : vraie pièce jointe, listée.
    attachments: [{ filename: "Facture_2024-118.pdf", mime: PDF, size: 86_016, cid: "facture-2024-118@energie-plus.example" }],
  },
  {
    thread: "annecy",
    from: LEA,
    to: [ME, HUGO],
    subject: "Weekend à Annecy 🏔️",
    hoursAgo: 9 * 24 + 6,
    labels: ["Inbox", "Opened"],
    text: `Coucou vous deux !

On se fait ce weekend à Annecy dont on parle depuis des mois ? J'ai repéré un gîte près du lac pour le 12-13. Randonnée au Semnoz le samedi, marché le dimanche matin.

Bisous,
Léa`,
  },
  {
    thread: "annecy",
    from: HUGO,
    to: [LEA, ME],
    subject: "Re: Weekend à Annecy 🏔️",
    hoursAgo: 9 * 24 + 4,
    labels: ["Inbox", "Opened"],
    text: "Carrément partant ! Je peux conduire, il y a 4 places dans la voiture.",
  },
  {
    thread: "annecy",
    from: ME,
    to: [LEA, HUGO],
    subject: "Re: Weekend à Annecy 🏔️",
    hoursAgo: 8 * 24 + 22,
    labels: ["Sent"],
    text: "Super idée, je réserve le gîte ce soir. On partage les frais à trois ?",
  },
  {
    thread: "annecy",
    from: LEA,
    to: [ME, HUGO],
    subject: "Re: Weekend à Annecy 🏔️",
    hoursAgo: 3 * 24 + 2,
    labels: ["Inbox", "Unread", "Starred"],
    text: `Les photos du weekend ! Le lever de soleil sur le lac était incroyable.

Léa`,
    attachments: [
      { filename: "IMG_2041.jpg", mime: JPEG, size: 2_516_582 },
      { filename: "IMG_2042.jpg", mime: JPEG, size: 2_202_009 },
    ],
  },
  {
    thread: "q3-report",
    from: MICHAEL,
    to: [ME],
    subject: "Q3 report — draft for review",
    hoursAgo: 45 * 24,
    labels: ["Inbox", "Opened", "Important"],
    text: `Hi Camille,

Please find attached the draft of the Q3 report. Could you review the search performance section before Friday? Numbers are in the appendix.

Thanks,
Michael`,
    attachments: [{ filename: "Q3_report_draft.pdf", mime: PDF, size: 1_258_291 }],
  },
  {
    thread: "q3-report",
    from: ME,
    to: [MICHAEL],
    subject: "Re: Q3 report — draft for review",
    hoursAgo: 44 * 24,
    labels: ["Sent"],
    text: "Hi Michael, done. I left comments on slides 4 and 7: the p95 latency figure should be 84 ms, not 48 ms.",
  },
  {
    thread: "q3-report",
    from: MICHAEL,
    to: [ME],
    subject: "Re: Q3 report — draft for review",
    hoursAgo: 43 * 24,
    labels: ["Inbox", "Opened"],
    text: "Thanks Camille, I've updated slides 4 and 7. Final version goes to the board on Monday.",
  },
  {
    thread: "forge-pr-42",
    from: FORGE,
    to: [ME],
    subject: "[atlas/api] Pull request #42 : recherche plein texte",
    hoursAgo: 1,
    labels: ["Inbox", "Unread", "Catégorie: Mises à jour"],
    text: `julien-moreau a demandé votre relecture sur la pull request #42.

Ajout de la recherche plein texte (tantivy) avec opérateurs from:, to:, subject: et has:attachment.

Voir la pull request : https://forge.example/atlas/api/pull/42`,
  },
  {
    thread: "forge-ci-318",
    from: FORGE,
    to: [ME],
    subject: "[atlas/api] CI échouée sur main (build #318)",
    hoursAgo: 26,
    labels: ["Inbox", "Opened", "Catégorie: Mises à jour"],
    text: "Le build #318 a échoué : test index::search_accents (assertion failed). Détails : https://forge.example/atlas/api/builds/318",
  },
  {
    thread: "releve-fevrier",
    from: a("Banque Horizon", "no-reply@banque-horizon.example"),
    to: [ME],
    subject: "Votre relevé de compte de février est disponible",
    hoursAgo: 280 * 24,
    labels: ["Inbox", "Opened", "Factures"],
    text: "Votre relevé de compte de février est disponible dans votre espace client et en pièce jointe.",
    attachments: [{ filename: "Releve_2026-02.pdf", mime: PDF, size: 204_800 }],
  },
  {
    thread: "train-lyon",
    from: a("Rail Express", "billets@rail-express.example"),
    to: [ME],
    subject: "Confirmation de réservation : Paris → Lyon, vendredi 18:04",
    hoursAgo: 20 * 24,
    labels: ["Inbox", "Opened"],
    text: `Votre réservation est confirmée.

Paris Gare de Lyon → Lyon Part-Dieu, vendredi 18:04, voiture 14, place 62.
Référence de dossier : QXT4RM.`,
    attachments: [{ filename: "e-billet_QXT4RM.pdf", mime: PDF, size: 96_256 }],
  },
  {
    thread: "dentiste",
    from: a("Cabinet dentaire Rousseau", "rdv@cabinet-rousseau.example"),
    to: [ME],
    subject: "Rappel : rendez-vous le 4 décembre à 9h30",
    hoursAgo: 20,
    labels: ["Inbox", "Unread", "Important"],
    text: "Nous vous rappelons votre rendez-vous avec le Dr Anne Rousseau le 4 décembre à 9h30. En cas d'empêchement, merci de prévenir 48 h à l'avance.",
  },
  {
    thread: "noel",
    from: MARIE,
    to: [ME],
    subject: "Photos de Noël 🎄",
    hoursAgo: 340 * 24,
    labels: ["Inbox", "Opened", "Famille"],
    text: `Ma chérie,

Voici les photos du réveillon. Ton père a enfin réussi la bûche !

Gros bisous,
Maman`,
    attachments: [
      { filename: "Noel_bûche.jpg", mime: JPEG, size: 3_145_728 },
      { filename: "Noel_sapin.jpg", mime: JPEG, size: 2_831_155 },
    ],
    truncated: true,
  },
  {
    thread: "noel",
    from: ME,
    to: [MARIE],
    subject: "Re: Photos de Noël 🎄",
    hoursAgo: 339 * 24,
    labels: ["Sent"],
    text: "Merci Maman ! La bûche avait l'air délicieuse. On vous embrasse.",
  },
  {
    thread: "rustconf",
    from: a("RustConf Program Committee", "program@rustconf.example"),
    to: [ME],
    subject: "Your talk proposal has been accepted!",
    hoursAgo: 60 * 24,
    labels: ["Inbox", "Opened", "Starred", "Important"],
    text: `Dear Camille,

Congratulations! Your talk "Searching a million emails in under 100 ms" has been accepted. Please confirm your attendance by replying to this email.

The Program Committee`,
  },
  {
    thread: "devis-cuisine",
    from: a("Artisans Réunis", "devis@artisans-reunis.example"),
    to: [ME],
    subject: "Devis n° D-5521 : rénovation de la cuisine",
    hoursAgo: 75 * 24,
    labels: ["Inbox", "Opened", "Factures"],
    text: "Veuillez trouver ci-joint notre devis pour la rénovation de votre cuisine (plan de travail, crédence, électricité). Validité : 3 mois.",
    attachments: [{ filename: "Devis_D-5521.pdf", mime: PDF, size: 312_320 }],
  },
  {
    thread: "gazette-212",
    from: a("La Gazette du Code", "hebdo@gazette-du-code.example"),
    to: [ME],
    subject: "Hebdo #212 : tantivy, Tauri 2 et l'art des index inversés",
    hoursAgo: 6 * 24,
    labels: ["Inbox", "Unread", "Catégorie: Mises à jour"],
    text: `Au sommaire cette semaine :

1. Pourquoi les index inversés rendent la recherche instantanée
2. Tauri 2 : des applications desktop légères pour macOS et Windows
3. Pliage des accents : « réunion » = « reunion »

Lire en ligne : https://gazette-du-code.example/hebdo/212`,
  },
  {
    thread: "candidature-rust",
    from: CLARA,
    to: [ME],
    subject: "Candidature — Développeuse Rust (réf. 2026-RS-04)",
    hoursAgo: 15 * 24,
    labels: ["Inbox", "Opened", "Recrutement"],
    text: `Bonjour,

Je vous adresse ma candidature pour le poste de développeuse Rust. Vous trouverez ci-joint mon CV et ma lettre de motivation.

Cordialement,
Clara Nguyen`,
    attachments: [
      { filename: "CV_Clara_Nguyen.pdf", mime: PDF, size: 158_720 },
      { filename: "Lettre_motivation.pdf", mime: PDF, size: 64_512 },
    ],
  },
  {
    thread: "candidature-rust",
    from: ME,
    to: [CLARA],
    subject: "Re: Candidature — Développeuse Rust (réf. 2026-RS-04)",
    hoursAgo: 14 * 24,
    labels: ["Sent", "Recrutement"],
    text: "Bonjour Clara, merci pour votre candidature. Seriez-vous disponible pour un entretien mardi ou mercredi ?",
  },
  {
    thread: "candidature-rust",
    from: CLARA,
    to: [ME],
    subject: "Re: Candidature — Développeuse Rust (réf. 2026-RS-04)",
    hoursAgo: 13 * 24,
    labels: ["Inbox", "Opened", "Recrutement"],
    text: "Bonjour, je suis disponible mardi à 14h. Merci beaucoup !",
  },
  {
    thread: "conseil-ecole",
    from: a("École Jean-Macé", "ecole.jean-mace@ac-exemple.fr"),
    to: [ME],
    subject: "Compte rendu du conseil d'école du 14 novembre",
    hoursAgo: 16 * 24,
    labels: ["Inbox", "Opened", "Famille"],
    text: "Madame, Monsieur, veuillez trouver ci-joint le compte rendu du conseil d'école. Prochain conseil : mars.",
    attachments: [{ filename: "CR_conseil_ecole.pdf", mime: PDF, size: 98_304 }],
  },
  {
    thread: "reseau-pro",
    from: a("Réseau Pro", "notifications@reseau-pro.example"),
    to: [ME],
    subject: "Julien Moreau a commenté votre publication",
    hoursAgo: 4 * 24,
    labels: ["Inbox", "Unread", "Catégorie: Réseaux sociaux"],
    text: "Julien Moreau a commenté : « Bravo pour la conférence, hâte de voir la démo ! »",
  },
  {
    thread: "order-shipped",
    from: a("ShopMarket", "orders@shopmarket.example"),
    to: [ME],
    subject: "Your order #114-2289 has shipped",
    hoursAgo: 7 * 24,
    labels: ["Inbox", "Opened", "Catégorie: Mises à jour"],
    text: "Good news! Your order #114-2289 (mechanical keyboard) has shipped and will arrive Thursday. Track it at https://shopmarket.example/track/114-2289",
  },
  {
    thread: "lumen-livraison",
    from: LUMEN,
    to: [ME],
    subject: "Dernières heures : livraison offerte",
    hoursAgo: 40 * 24,
    labels: ["Archived", "Catégorie: Promotions"],
    text: "Dernières heures pour profiter de la livraison offerte sur toute la boutique Lumen.",
  },
  {
    thread: "atlas-maquettes",
    from: SOPHIE,
    to: [ME],
    subject: "Atlas — maquettes v2",
    hoursAgo: 22 * 24,
    labels: ["Inbox", "Opened", "Projets/Atlas", "Important"],
    text: `Camille,

Voici la v2 des maquettes : barre de recherche centrale, liste dense et volet de lecture à droite. Dis-moi ce que tu en penses avant vendredi.

Sophie`,
    attachments: [{ filename: "Maquettes_Atlas_v2.fig", mime: "application/octet-stream", size: 7_130_317 }],
  },
  {
    thread: "atlas-maquettes",
    from: ME,
    to: [SOPHIE],
    subject: "Re: Atlas — maquettes v2",
    hoursAgo: 21 * 24,
    labels: ["Sent", "Projets/Atlas"],
    text: "Très réussi ! Seule remarque : les puces de labels sont un peu grandes dans la liste.",
  },
  {
    thread: "atlas-budget",
    from: JULIEN,
    to: [ME],
    subject: "Atlas : point budget (confidentiel)",
    hoursAgo: 18 * 24,
    labels: ["Inbox", "Opened", "Projets/Atlas", "Important", "Starred"],
    text: "Ci-joint le budget prévisionnel 2027 (R&D comprise). Merci de ne pas le diffuser au-delà de l'équipe projet.",
    attachments: [{ filename: "Budget_Atlas_2027.xlsx", mime: XLSX, size: 45_056 }],
  },
  {
    thread: "assurance",
    from: a("Assurance Sereine", "contact@assurance-sereine.example"),
    to: [ME],
    subject: "Avis d'échéance 2027 — contrat habitation",
    hoursAgo: 25 * 24,
    labels: ["Inbox", "Opened", "Factures"],
    text: "Votre avis d'échéance pour le contrat habitation n° HB-88213 est disponible. Montant annuel : 312,00 €.",
    attachments: [{ filename: "Avis_echeance_2027.pdf", mime: PDF, size: 120_832 }],
  },
  {
    thread: "foot",
    from: HUGO,
    to: [ME],
    subject: "Match de foot dimanche ?",
    hoursAgo: 2.5,
    labels: ["Inbox", "Unread"],
    text: "On organise un five dimanche 11h au stade Gerland, tu viens ? Il nous manque une joueuse.",
  },
  {
    thread: "foot",
    from: ME,
    to: [HUGO],
    subject: "Re: Match de foot dimanche ?",
    hoursAgo: 1.5,
    labels: ["Sent"],
    text: "Je viens ! J'amène le ballon.",
  },
  {
    thread: "securite",
    from: a("Sécurité du compte", "security@compte-mail.example"),
    to: [ME],
    subject: "Nouvelle connexion depuis un Mac",
    hoursAgo: 50 * 24,
    labels: ["Inbox", "Opened", "Important"],
    text: "Une nouvelle connexion à votre compte a été détectée depuis un Mac (Lyon, France). Si ce n'était pas vous, changez votre mot de passe.",
  },
  {
    thread: "lunch",
    from: EMMA,
    to: [ME],
    subject: "Lunch next week?",
    hoursAgo: 33 * 24,
    labels: ["Inbox", "Opened"],
    text: "Hi Camille! I'll be in Lyon next week for the Northwind offsite. Lunch on Wednesday?",
  },
  {
    thread: "lunch",
    from: ME,
    to: [EMMA],
    subject: "Re: Lunch next week?",
    hoursAgo: 33 * 24 - 3,
    labels: ["Sent"],
    text: "With pleasure! There's a great bouchon near Bellecour, 12:30?",
  },
  {
    thread: "bibliotheque",
    from: a("Bibliothèque municipale", "bibliotheque@ville-exemple.fr"),
    to: [ME],
    subject: "Vos documents sont à rendre avant le 10 décembre",
    hoursAgo: 50,
    labels: ["Inbox", "Unread"],
    text: "Rappel : « L'Étranger » et « Le Petit Prince » sont à rendre avant le 10 décembre.",
  },
  {
    thread: "paie-novembre",
    from: a("Atelier Nord — RH", "rh@atelier-nord.fr"),
    to: [ME],
    subject: "Bulletin de paie — novembre 2026",
    hoursAgo: 30,
    labels: ["Inbox", "Opened", "Factures"],
    text: "Votre bulletin de paie de novembre est disponible en pièce jointe (document protégé par votre date de naissance).",
    attachments: [{ filename: "Bulletin_2026-11.pdf", mime: PDF, size: 75_776 }],
  },
  {
    thread: "cyrano",
    from: a("Billetterie Scène Ouverte", "billetterie@scene-ouverte.example"),
    to: [ME],
    subject: "Vos billets : « Cyrano de Bergerac », samedi 20h30",
    hoursAgo: 400 * 24,
    labels: ["Archived", "Opened"],
    text: "Merci pour votre réservation. Vos 2 billets (rang F, places 12-13) sont en pièce jointe.",
    attachments: [{ filename: "billets_cyrano.pdf", mime: PDF, size: 51_200 }],
  },
  {
    thread: "voeux-2026",
    from: JULIEN,
    to: [ME, SOPHIE],
    subject: "Vœux 2026 et projets de l'année",
    hoursAgo: 335 * 24,
    labels: ["Inbox", "Opened", "Projets/Atlas"],
    text: "Meilleurs vœux à toutes les deux ! 2026 sera l'année d'Atlas : on démarre les ateliers en janvier.",
  },
  {
    thread: "wifi",
    from: MARIE,
    to: [ME],
    subject: "Mot de passe de la box Wi-Fi",
    hoursAgo: 520 * 24,
    labels: ["Inbox", "Opened", "Famille", "Starred"],
    text: "Le nouveau mot de passe de la box est noté sur le frigo. Ton frère l'a changé dimanche.",
  },
  {
    thread: "resiliation",
    from: ME,
    to: [a(null, "resiliation@salle-sport.example")],
    subject: "Brouillon : lettre de résiliation",
    hoursAgo: 10 * 24,
    labels: ["Drafts"],
    text: "Madame, Monsieur, je souhaite résilier mon abonnement à compter du 1er janvier…",
  },
];

const ARCHIVE_SUBJECTS = [
  "Kick-off du site vitrine",
  "Maquette page d'accueil",
  "Retours client sur la v1",
  "Planning de recette",
  "Mise en production vendredi",
  "Facture acompte 30 %",
  "Bilan du projet",
  "Invitation : afterwork de l'équipe",
  "Hébergement : renouvellement du serveur",
];

function seedsForArchive(): Seed[] {
  const out: Seed[] = [];
  ARCHIVE_SUBJECTS.forEach((subject, i) => {
    const from = i % 2 === 0 ? JULIEN : SOPHIE;
    const base = (2026 - 2019) * 365 * 24 + (ARCHIVE_SUBJECTS.length - i) * 9 * 24;
    out.push({
      thread: `archive-${i}`,
      from,
      to: [ME],
      subject,
      hoursAgo: base,
      labels: ["Archived", "Opened"],
      text: `${subject}.\n\nMessage archivé de 2019 (projet site vitrine).`,
      attachments: i % 3 === 0 ? [{ filename: `piece_${i + 1}.pdf`, mime: PDF, size: 40_000 + i * 1000 }] : undefined,
    });
    out.push({
      thread: `archive-${i}`,
      from: ME,
      to: [from],
      subject: `Re: ${subject}`,
      hoursAgo: base - 4,
      labels: ["Sent"],
      text: "Bien reçu, merci !",
    });
  });
  return out;
}

function rfc2822(d: Date): string {
  return d.toUTCString().replace("GMT", "+0000");
}

function formatAddr(addr: Address): string {
  return addr.name ? `"${addr.name}" <${addr.address ?? ""}>` : (addr.address ?? "");
}

function build(seeds: Seed[], domain: string, now: number): MockMessage[] {
  const threadRoots = new Map<string, string>();
  const lastInThread = new Map<string, string>();
  return seeds.map((s, id) => {
    const date = Math.floor(now / 1000 - s.hoursAgo * 3600);
    const messageId = `<m${id}.${s.thread}@${domain}>`;
    const root = threadRoots.get(s.thread) ?? messageId;
    threadRoots.set(s.thread, root);
    const parent = lastInThread.get(s.thread) ?? null;
    lastInThread.set(s.thread, messageId);
    // Comme le backend : `is_inline` = image dont le Content-ID est référencé par `cid:` dans le HTML.
    const attachments: Attachment[] = (s.attachments ?? []).map((att, index) => ({
      index,
      filename: att.filename,
      mime_type: att.mime,
      size: att.size,
      content_id: att.cid ? `<${att.cid}>` : null,
      is_inline: Boolean(att.cid && att.mime.startsWith("image/") && s.html?.includes(`cid:${att.cid}`)),
    }));
    const listed = attachments.filter((att) => !att.is_inline);
    const inline_images: InlineImage[] = attachments
      .filter((att) => att.is_inline && att.content_id)
      .map((att) => ({ content_id: att.content_id ?? "", mime_type: att.mime_type, data_url: LOGO_PNG }));
    const body = s.text;
    const size = body.length + (s.html?.length ?? 0) + attachments.reduce((n, att) => n + att.size, 0) + 900;
    const dateRaw = rfc2822(new Date(date * 1000));
    const headers: Header[] = [
      { name: "From", value: formatAddr(s.from) },
      { name: "To", value: s.to.map(formatAddr).join(", ") },
      ...(s.cc?.length ? [{ name: "Cc", value: s.cc.map(formatAddr).join(", ") }] : []),
      { name: "Subject", value: s.subject },
      { name: "Date", value: dateRaw },
      { name: "Message-ID", value: messageId },
      ...(parent ? [{ name: "In-Reply-To", value: parent }] : []),
      { name: "X-Gmail-Labels", value: s.labels.join(",") },
      { name: "MIME-Version", value: "1.0" },
      {
        name: "Content-Type",
        value: attachments.length ? "multipart/mixed; boundary=mock" : s.html ? "text/html; charset=utf-8" : "text/plain; charset=utf-8",
      },
    ];
    const summary: MessageSummary = {
      id,
      message_id: messageId,
      thread_id: root,
      date,
      from: [s.from],
      to: s.to,
      cc: s.cc ?? [],
      subject: s.subject,
      // comme le backend (html_escape::encode_text) : aperçu en texte brut échappé HTML
      preview: escapeText(body.replace(/\s+/g, " ").trim().slice(0, 160)),
      snippet: null,
      has_attachment: listed.length > 0,
      attachment_count: listed.length,
      attachment_names: listed.map((att) => att.filename ?? ""),
      labels: s.labels,
      size,
      // remplis par la couche d'annotations (mock.ts), comme la couche état du backend
      tag_ids: [],
      folder_ids: [],
    };
    return {
      summary,
      text_body: body,
      html_body: s.html ?? null,
      attachments,
      inline_images,
      headers,
      in_reply_to: parent,
      references: parent ? [root] : [],
      date_raw: dateRaw,
      truncated: s.truncated ?? false,
    };
  });
}

export function buildMainMessages(now: number): MockMessage[] {
  return build(SEEDS, "mail.example", now);
}

export function buildArchiveMessages(now: number): MockMessage[] {
  return build(seedsForArchive(), "archives.example", now);
}

export const MAIN_MAILBOX_PATH = "/Users/camille/Takeout/Mail/Tous les messages.mbox";
export const ARCHIVE_MAILBOX_PATH = "/Users/camille/Archives/Projets 2019.mbox";
