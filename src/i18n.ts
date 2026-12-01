// Chaînes d'interface fr + en. Langue détectée via navigator.language (fr si « fr* », sinon en).
// Aucune chaîne visible ne doit être écrite en dur dans les composants.

const fr = {
  "app.name": "Mbox Viewer",

  "toolbar.open": "Ouvrir",
  "toolbar.openTitle": "Ouvrir un fichier .mbox ({shortcut})",
  "toolbar.hideReader": "Masquer le volet de lecture",
  "toolbar.showReader": "Afficher le volet de lecture",

  "search.placeholder": "Rechercher dans les messages",
  "search.label": "Rechercher",
  "search.clear": "Effacer la recherche",
  "search.advanced": "Recherche avancée",
  "search.history": "Recherches récentes",
  "search.senders": "Expéditeurs",
  "search.warning": "Avertissement de recherche",
  "search.shortcut": "Appuyez sur / pour rechercher",

  "adv.title": "Recherche avancée",
  "adv.from": "De",
  "adv.to": "À",
  "adv.subject": "Objet",
  "adv.hasWords": "Contient les mots",
  "adv.notWords": "Ne contient pas",
  "adv.size": "Taille",
  "adv.larger": "supérieure à",
  "adv.smaller": "inférieure à",
  "adv.unitM": "Mo",
  "adv.unitK": "Ko",
  "adv.unitB": "octets",
  "adv.after": "Après le",
  "adv.before": "Avant le",
  "adv.hasAttachment": "Contenant une pièce jointe",
  "adv.search": "Rechercher",
  "adv.reset": "Effacer les critères",
  "adv.close": "Fermer",

  "sidebar.mailboxes": "Boîtes mail",
  "sidebar.labels": "Libellés",
  "sidebar.allMessages": "Tous les messages",
  "sidebar.help": "Aide sur la recherche",
  "sidebar.add": "Ouvrir un fichier .mbox",
  "sidebar.messages_one": "{count} message",
  "sidebar.messages_other": "{count} messages",
  "sidebar.actions": "Actions pour {name}",
  "sidebar.reindex": "Réindexer",
  "sidebar.remove": "Retirer de la liste",
  "sidebar.cancel": "Annuler l'indexation",
  "sidebar.indexing": "Indexation… {percent} %",
  "sidebar.status.missing": "Fichier introuvable",
  "sidebar.status.stale": "Fichier modifié",
  "sidebar.status.error": "Erreur",
  "sidebar.labelFilter": "Filtrer par le libellé {label}",

  "list.results_one": "{count} résultat",
  "list.results_other": "{count} résultats",
  "list.messages_one": "{count} message",
  "list.messages_other": "{count} messages",
  "list.took": "{ms} ms",
  "list.sort": "Trier par",
  "list.label": "Liste des messages",
  "sort.date_desc": "Plus récents",
  "sort.date_asc": "Plus anciens",
  "sort.relevance": "Pertinence",
  "list.empty": "Aucun message ne correspond à votre recherche.",
  "list.emptyHint": "Vérifiez l'orthographe, retirez un filtre ou consultez l'aide sur les opérateurs.",
  "list.emptyMailbox": "Cette boîte mail ne contient aucun message.",
  "list.loading": "Recherche…",
  "list.loadingMore": "Chargement de la suite…",
  "list.error": "La recherche a échoué : {message}",
  "list.retry": "Réessayer",
  "list.noSubject": "(sans objet)",
  "list.unknownSender": "(expéditeur inconnu)",
  "list.to": "À : {names}",
  "list.starred": "Suivi",
  "list.attachments_one": "{count} pièce jointe",
  "list.attachments_other": "{count} pièces jointes",
  "list.noMailbox": "Sélectionnez une boîte mail.",

  "index.title": "Indexation de « {name} »",
  "index.progress": "{messages} messages lus, {percent} %",
  "index.phase.scanning": "Lecture du fichier",
  "index.phase.indexing": "Indexation des messages",
  "index.phase.committing": "Finalisation de l'index",
  "index.phase.done": "Terminé",
  "index.phase.cancelled": "Annulée",
  "index.phase.failed": "Échec",
  "index.hint": "La recherche sera disponible dès la fin de l'indexation. Les prochaines ouvertures seront instantanées.",
  "index.cancel": "Annuler",
  "index.missing": "Le fichier est introuvable : {path}. Replacez-le à cet emplacement ou retirez la boîte mail.",
  "index.stale": "Le fichier a été modifié depuis la dernière indexation. Réindexez-le pour rechercher dans la version actuelle.",
  "index.error": "L'indexation a échoué : {message}",
  "index.errorUnknown": "L'indexation a échoué.",

  "reader.empty": "Sélectionnez un message pour l'afficher ici.",
  "reader.label": "Message",
  "reader.close": "Fermer (Échap)",
  "reader.prev": "Message précédent (k)",
  "reader.next": "Message suivant (j)",
  "reader.from": "De",
  "reader.to": "À",
  "reader.cc": "Cc",
  "reader.bcc": "Cci",
  "reader.replyTo": "Répondre à",
  "reader.date": "Date",
  "reader.showSource": "Afficher la source",
  "reader.showMessage": "Afficher le message",
  "reader.remoteBlocked_one": "{count} image distante a été bloquée pour protéger votre vie privée.",
  "reader.remoteBlocked_other": "{count} images distantes ont été bloquées pour protéger votre vie privée.",
  "reader.showImages": "Afficher les images",
  "reader.alwaysShowImages": "Toujours afficher les images",
  "reader.attachments_one": "{count} pièce jointe",
  "reader.attachments_other": "{count} pièces jointes",
  "reader.open": "Ouvrir",
  "reader.save": "Enregistrer…",
  "reader.saved": "{name} enregistré",
  "reader.thread": "Conversation ({count} messages)",
  "reader.current": "message affiché",
  "reader.loading": "Chargement du message…",
  "reader.error": "Impossible d'afficher ce message : {message}",
  "reader.noBody": "(message sans contenu)",
  "reader.htmlTitle": "Contenu du message",
  "reader.sourceLoading": "Chargement de la source…",
  "reader.attachment": "Pièce jointe",
  "reader.htmlTooLarge": "Ce message HTML est très volumineux ({size}) : sa version texte est affichée pour garder l'application réactive.",
  "reader.showHtmlAnyway": "Afficher le HTML (peut être lent)",

  "welcome.title": "Ouvrez une archive mail",
  "welcome.body":
    "Choisissez un fichier .mbox (export Gmail Takeout, Thunderbird, Apple Mail…). Il est indexé une fois, puis la recherche est instantanée.",
  "welcome.open": "Ouvrir un fichier .mbox",
  "welcome.drop": "ou déposez-le dans cette fenêtre",
  "welcome.recent": "Ouverts récemment",
  "welcome.privacy": "Vos emails restent sur cet ordinateur : rien n'est envoyé en ligne.",

  "toast.unsupported": "{name} n'est pas un fichier .mbox",
  "toast.indexed": "« {name} » est prêt : {count} messages",
  "toast.removed": "« {name} » retiré de la liste",
  "toast.cancelled": "Indexation de « {name} » annulée",
  "toast.dismiss": "Fermer la notification",

  "error.io": "Erreur de lecture du fichier",
  "error.mailbox_not_found": "Boîte mail introuvable",
  "error.message_not_found": "Message introuvable",
  "error.attachment_not_found": "Pièce jointe introuvable",
  "error.invalid_query": "Requête invalide",
  "error.index": "Erreur d'index",
  "error.parse": "Message illisible",
  "error.cancelled": "Opération annulée",
  "error.other": "Erreur",

  "help.title": "Opérateurs de recherche",
  "help.intro":
    "Les mots séparés par des espaces doivent tous être présents. La recherche ignore les accents et la casse : « reunion » trouve « Réunion ».",
  "help.operator": "Opérateur",
  "help.example": "Exemple",
  "help.meaning": "Effet",
  "help.textOp": "mots",
  "help.ex.text": "facture électricité",
  "help.ex.phrase": "\"compte rendu\"",
  "help.op.text": "Tous ces mots, dans l'objet, les adresses, le corps ou les noms de pièces jointes",
  "help.op.phrase": "Expression exacte",
  "help.op.from": "Expéditeur (nom ou adresse)",
  "help.op.to": "Destinataire",
  "help.op.cc": "En copie ou en copie cachée",
  "help.op.subject": "Mots dans l'objet",
  "help.op.body": "Mots dans le corps du message",
  "help.op.filename": "Nom ou extension d'une pièce jointe",
  "help.op.has": "Messages avec pièce jointe",
  "help.op.label": "Libellé Gmail",
  "help.op.is": "Non lus, lus, suivis, importants",
  "help.op.in": "Dossier : inbox, sent, drafts, spam, trash, anywhere",
  "help.op.dates": "Après (inclus) ou avant (exclu) une date",
  "help.op.age": "Plus récent ou plus ancien que (d jours, w semaines, m mois, y années)",
  "help.op.size": "Taille du message",
  "help.op.not": "Exclut un mot ou un opérateur",
  "help.op.or": "L'un ou l'autre",
  "help.op.group": "Groupe de termes",
  "help.op.prefix": "Mots commençant par…",
  "help.dates":
    "Formats de date : AAAA/MM/JJ, AAAA-MM-JJ, JJ/MM/AAAA (format français, ex. 12/03/2024), AAAA/MM ou AAAA. Tailles : 500K, 10M, 1G ou un nombre d'octets.",
  "help.shortcuts": "Raccourcis clavier",
  "help.sc.search": "Aller à la recherche",
  "help.sc.move": "Message précédent ou suivant",
  "help.sc.open": "Ouvrir le message sélectionné",
  "help.sc.close": "Fermer le message ou la fenêtre",
  "help.sc.file": "Ouvrir un fichier .mbox",
  "help.close": "Fermer",
  "help.useExample": "Essayer cet exemple",

  "units.enter": "Entrée",
  "units.escape": "Échap",
} as const;

export type MessageKey = keyof typeof fr;

const en: Record<MessageKey, string> = {
  "app.name": "Mbox Viewer",

  "toolbar.open": "Open",
  "toolbar.openTitle": "Open an .mbox file ({shortcut})",
  "toolbar.hideReader": "Hide reading pane",
  "toolbar.showReader": "Show reading pane",

  "search.placeholder": "Search mail",
  "search.label": "Search",
  "search.clear": "Clear search",
  "search.advanced": "Advanced search",
  "search.history": "Recent searches",
  "search.senders": "Senders",
  "search.warning": "Search warning",
  "search.shortcut": "Press / to search",

  "adv.title": "Advanced search",
  "adv.from": "From",
  "adv.to": "To",
  "adv.subject": "Subject",
  "adv.hasWords": "Has the words",
  "adv.notWords": "Doesn't have",
  "adv.size": "Size",
  "adv.larger": "greater than",
  "adv.smaller": "less than",
  "adv.unitM": "MB",
  "adv.unitK": "KB",
  "adv.unitB": "bytes",
  "adv.after": "After",
  "adv.before": "Before",
  "adv.hasAttachment": "Has attachment",
  "adv.search": "Search",
  "adv.reset": "Clear criteria",
  "adv.close": "Close",

  "sidebar.mailboxes": "Mailboxes",
  "sidebar.labels": "Labels",
  "sidebar.allMessages": "All messages",
  "sidebar.help": "Search help",
  "sidebar.add": "Open an .mbox file",
  "sidebar.messages_one": "{count} message",
  "sidebar.messages_other": "{count} messages",
  "sidebar.actions": "Actions for {name}",
  "sidebar.reindex": "Reindex",
  "sidebar.remove": "Remove from list",
  "sidebar.cancel": "Cancel indexing",
  "sidebar.indexing": "Indexing… {percent}%",
  "sidebar.status.missing": "File not found",
  "sidebar.status.stale": "File changed",
  "sidebar.status.error": "Error",
  "sidebar.labelFilter": "Filter by label {label}",

  "list.results_one": "{count} result",
  "list.results_other": "{count} results",
  "list.messages_one": "{count} message",
  "list.messages_other": "{count} messages",
  "list.took": "{ms} ms",
  "list.sort": "Sort by",
  "list.label": "Message list",
  "sort.date_desc": "Newest",
  "sort.date_asc": "Oldest",
  "sort.relevance": "Relevance",
  "list.empty": "No messages match your search.",
  "list.emptyHint": "Check the spelling, remove a filter, or see the search operators help.",
  "list.emptyMailbox": "This mailbox has no messages.",
  "list.loading": "Searching…",
  "list.loadingMore": "Loading more…",
  "list.error": "Search failed: {message}",
  "list.retry": "Retry",
  "list.noSubject": "(no subject)",
  "list.unknownSender": "(unknown sender)",
  "list.to": "To: {names}",
  "list.starred": "Starred",
  "list.attachments_one": "{count} attachment",
  "list.attachments_other": "{count} attachments",
  "list.noMailbox": "Select a mailbox.",

  "index.title": "Indexing “{name}”",
  "index.progress": "{messages} messages read, {percent}%",
  "index.phase.scanning": "Reading the file",
  "index.phase.indexing": "Indexing messages",
  "index.phase.committing": "Finalizing the index",
  "index.phase.done": "Done",
  "index.phase.cancelled": "Cancelled",
  "index.phase.failed": "Failed",
  "index.hint": "Search becomes available as soon as indexing finishes. Opening this file again will be instant.",
  "index.cancel": "Cancel",
  "index.missing": "The file can't be found: {path}. Move it back to this location or remove the mailbox.",
  "index.stale": "The file changed since it was last indexed. Reindex it to search the current version.",
  "index.error": "Indexing failed: {message}",
  "index.errorUnknown": "Indexing failed.",

  "reader.empty": "Select a message to read it here.",
  "reader.label": "Message",
  "reader.close": "Close (Esc)",
  "reader.prev": "Previous message (k)",
  "reader.next": "Next message (j)",
  "reader.from": "From",
  "reader.to": "To",
  "reader.cc": "Cc",
  "reader.bcc": "Bcc",
  "reader.replyTo": "Reply to",
  "reader.date": "Date",
  "reader.showSource": "Show original",
  "reader.showMessage": "Show message",
  "reader.remoteBlocked_one": "{count} remote image was blocked to protect your privacy.",
  "reader.remoteBlocked_other": "{count} remote images were blocked to protect your privacy.",
  "reader.showImages": "Show images",
  "reader.alwaysShowImages": "Always show images",
  "reader.attachments_one": "{count} attachment",
  "reader.attachments_other": "{count} attachments",
  "reader.open": "Open",
  "reader.save": "Save…",
  "reader.saved": "{name} saved",
  "reader.thread": "Conversation ({count} messages)",
  "reader.current": "current message",
  "reader.loading": "Loading message…",
  "reader.error": "Can't display this message: {message}",
  "reader.noBody": "(empty message)",
  "reader.htmlTitle": "Message content",
  "reader.sourceLoading": "Loading original…",
  "reader.attachment": "Attachment",
  "reader.htmlTooLarge": "This HTML message is very large ({size}): its text version is shown to keep the app responsive.",
  "reader.showHtmlAnyway": "Show HTML (may be slow)",

  "welcome.title": "Open a mail archive",
  "welcome.body":
    "Choose an .mbox file (Gmail Takeout, Thunderbird, Apple Mail export…). It is indexed once, then search is instant.",
  "welcome.open": "Open an .mbox file",
  "welcome.drop": "or drop it onto this window",
  "welcome.recent": "Recently opened",
  "welcome.privacy": "Your email stays on this computer: nothing is sent online.",

  "toast.unsupported": "{name} is not an .mbox file",
  "toast.indexed": "“{name}” is ready: {count} messages",
  "toast.removed": "“{name}” removed from the list",
  "toast.cancelled": "Indexing of “{name}” cancelled",
  "toast.dismiss": "Dismiss notification",

  "error.io": "File read error",
  "error.mailbox_not_found": "Mailbox not found",
  "error.message_not_found": "Message not found",
  "error.attachment_not_found": "Attachment not found",
  "error.invalid_query": "Invalid query",
  "error.index": "Index error",
  "error.parse": "Unreadable message",
  "error.cancelled": "Operation cancelled",
  "error.other": "Error",

  "help.title": "Search operators",
  "help.intro":
    "Words separated by spaces must all appear. Search ignores accents and case: “reunion” finds “Réunion”.",
  "help.operator": "Operator",
  "help.example": "Example",
  "help.meaning": "Finds",
  "help.textOp": "words",
  "help.ex.text": "invoice report",
  "help.ex.phrase": "\"quarterly report\"",
  "help.op.text": "All these words, in the subject, addresses, body or attachment names",
  "help.op.phrase": "Exact phrase",
  "help.op.from": "Sender (name or address)",
  "help.op.to": "Recipient",
  "help.op.cc": "Cc or Bcc recipient",
  "help.op.subject": "Words in the subject",
  "help.op.body": "Words in the message body",
  "help.op.filename": "Attachment name or extension",
  "help.op.has": "Messages with attachments",
  "help.op.label": "Gmail label",
  "help.op.is": "Unread, read, starred, important",
  "help.op.in": "Folder: inbox, sent, drafts, spam, trash, anywhere",
  "help.op.dates": "After (inclusive) or before (exclusive) a date",
  "help.op.age": "Newer or older than (d days, w weeks, m months, y years)",
  "help.op.size": "Message size",
  "help.op.not": "Excludes a word or operator",
  "help.op.or": "Either one",
  "help.op.group": "Group terms",
  "help.op.prefix": "Words starting with…",
  "help.dates":
    "Date formats: YYYY/MM/DD, YYYY-MM-DD, DD/MM/YYYY (French order, e.g. 12/03/2024 is 12 March), YYYY/MM or YYYY. Sizes: 500K, 10M, 1G or a number of bytes.",
  "help.shortcuts": "Keyboard shortcuts",
  "help.sc.search": "Go to search",
  "help.sc.move": "Previous or next message",
  "help.sc.open": "Open the selected message",
  "help.sc.close": "Close the message or dialog",
  "help.sc.file": "Open an .mbox file",
  "help.close": "Close",
  "help.useExample": "Try this example",

  "units.enter": "Enter",
  "units.escape": "Esc",
};

export type Lang = "fr" | "en";

export const MESSAGES: Record<Lang, Record<MessageKey, string>> = { fr, en };

type PluralBase = { [K in MessageKey]: K extends `${infer B}_one` ? B : never }[MessageKey];
type Params = Record<string, string | number>;

export function detectLang(language: string | undefined): Lang {
  return language?.toLowerCase().startsWith("fr") ? "fr" : "en";
}

function navigatorLanguage(): string | undefined {
  return typeof navigator !== "undefined" ? navigator.language : undefined;
}

let lang: Lang = detectLang(navigatorLanguage());
let intlLocale: string = navigatorLanguage() && detectLang(navigatorLanguage()) === lang ? (navigatorLanguage() ?? lang) : lang;

export function getLang(): Lang {
  return lang;
}

/** Étiquette BCP 47 utilisée pour Intl (dates, nombres). */
export function getLocale(): string {
  return intlLocale;
}

/** Change la langue (tests ; l'application suit la langue système). */
export function setLang(next: Lang, locale: string = next) {
  lang = next;
  intlLocale = locale;
  if (typeof document !== "undefined") document.documentElement.lang = next;
}

function formatParam(v: string | number): string {
  if (typeof v !== "number") return v;
  try {
    return new Intl.NumberFormat(intlLocale).format(v);
  } catch {
    return String(v);
  }
}

function interpolate(template: string, params?: Params): string {
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (whole, name: string) => {
    const v = params[name];
    return v === undefined ? whole : formatParam(v);
  });
}

export function t(key: MessageKey, params?: Params): string {
  return interpolate(MESSAGES[lang][key] ?? MESSAGES.fr[key] ?? key, params);
}

/** Pluriel : utilise `${base}_one` / `${base}_other` selon Intl.PluralRules, avec `{count}`. */
export function tn(base: PluralBase, count: number, params?: Params): string {
  let category: string;
  try {
    category = new Intl.PluralRules(lang).select(count);
  } catch {
    category = count === 1 ? "one" : "other";
  }
  const key = (category === "one" ? `${base}_one` : `${base}_other`) as MessageKey;
  return t(key, { count, ...params });
}

/** Raccourci d'ouverture affiché (⌘O sur macOS, Ctrl+O ailleurs). */
export function isMac(): boolean {
  return typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
}
