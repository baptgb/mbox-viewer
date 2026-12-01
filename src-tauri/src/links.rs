//! Demandes de nouvelle fenêtre émises par la webview (SEC-6).
//!
//! Sous WebKit (macOS), l'iframe `sandbox` sans `allow-scripts` du volet de lecture n'exécute
//! pas les écouteurs posés par le parent : un clic sur un lien (`target=_blank`, iframe
//! `allow-popups`) devient une demande de nouvelle fenêtre adressée à la webview principale.
//! Le gestionnaire `on_new_window` de la fenêtre principale ne crée jamais de fenêtre :
//!
//! - `http`/`https` (hors origine de l'application) → navigateur système
//!   (`tauri_plugin_opener::open_url`), puis refus ;
//! - `mailto:` → événement [`EVENT_MAILTO_REQUESTED`] `{ address }` (adresse décodée, sans
//!   paramètres `?subject=…`), puis refus ;
//! - tout autre schéma, y compris l'origine de l'application (`tauri://localhost`,
//!   `http(s)://tauri.localhost`, serveur de dev) → refus (journal `debug`).

use serde::Serialize;
use tauri::{AppHandle, Runtime, Url};
use tauri_plugin_opener::OpenerExt;

/// Événement `mailto-requested` (payload [`MailtoRequested`]).
pub const EVENT_MAILTO_REQUESTED: &str = "mailto-requested";

/// Longueur maximale (octets) d'une adresse `mailto:` transmise au frontend.
const MAX_MAILTO_BYTES: usize = 2048;

/// Hôtes internes de Tauri (origine de l'application sous Windows, IPC, protocole d'assets).
const APP_HOSTS: &[&str] = &["tauri.localhost", "ipc.localhost", "asset.localhost"];

/// Payload de [`EVENT_MAILTO_REQUESTED`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailtoRequested {
    pub address: String,
}

/// Suite à donner à une demande de nouvelle fenêtre (la fenêtre est toujours refusée).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewWindowAction {
    /// Ouvrir l'URL dans le navigateur système.
    OpenExternal(String),
    /// Transmettre l'adresse au frontend (copie dans le presse-papiers).
    Mailto(String),
    /// Ignorer.
    Deny,
}

/// Classe une URL de nouvelle fenêtre. `app_origin` : origine supplémentaire à considérer
/// comme interne (serveur de dev).
pub fn classify_new_window(url: &Url, app_origin: Option<&Url>) -> NewWindowAction {
    match url.scheme() {
        "http" | "https" => {
            // Nom pleinement qualifié (`tauri.localhost.`) = même hôte.
            let host = url
                .host_str()
                .unwrap_or_default()
                .trim_end_matches('.')
                .to_ascii_lowercase();
            let internal = host.is_empty()
                || APP_HOSTS.contains(&host.as_str())
                || app_origin.is_some_and(|origin| origin.origin() == url.origin());
            if internal {
                NewWindowAction::Deny
            } else {
                NewWindowAction::OpenExternal(url.as_str().to_string())
            }
        }
        "mailto" => mailto_address(url).map_or(NewWindowAction::Deny, NewWindowAction::Mailto),
        _ => NewWindowAction::Deny,
    }
}

/// Adresse(s) d'une URL `mailto:` : partie avant `?`, `%XX` décodés, sans caractère de
/// contrôle (Cc), de mise en forme invisible (Cf : contrôles bidirectionnels, largeur nulle,
/// BOM) ni séparateur de ligne ou de paragraphe (U+2028/U+2029), sans espaces de bord.
/// `None` si vide ou démesurée.
pub fn mailto_address(url: &Url) -> Option<String> {
    if url.scheme() != "mailto" {
        return None;
    }
    let decoded = crate::state::percent_decode(url.path());
    let cleaned: String = decoded
        .chars()
        .filter(|&c| {
            !c.is_control()
                && !crate::state::is_invisible_format_char(c)
                && !matches!(c, '\u{2028}' | '\u{2029}')
        })
        .collect();
    let address = cleaned.trim();
    (!address.is_empty() && address.len() <= MAX_MAILTO_BYTES).then(|| address.to_string())
}

/// Traite une demande de nouvelle fenêtre (voir le module) ; l'appelant la refuse ensuite.
pub fn handle_new_window<R: Runtime>(app: &AppHandle<R>, url: &Url, app_origin: Option<&Url>) {
    match classify_new_window(url, app_origin) {
        NewWindowAction::OpenExternal(target) => {
            if let Err(e) = app.opener().open_url(target, None::<&str>) {
                log::warn!("ouverture du lien dans le navigateur impossible : {e}");
            }
        }
        NewWindowAction::Mailto(address) => {
            let payload = MailtoRequested { address };
            if let Err(e) = tauri::Emitter::emit(app, EVENT_MAILTO_REQUESTED, payload) {
                log::warn!("émission de {EVENT_MAILTO_REQUESTED} impossible : {e}");
            }
        }
        NewWindowAction::Deny => {
            log::debug!("nouvelle fenêtre refusée (schéma « {} »)", url.scheme());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).expect("url")
    }

    fn classify(s: &str) -> NewWindowAction {
        classify_new_window(&url(s), None)
    }

    #[test]
    fn web_links_open_in_the_system_browser() {
        assert_eq!(
            classify("https://example.com/a?b=c#d"),
            NewWindowAction::OpenExternal("https://example.com/a?b=c#d".to_string())
        );
        assert_eq!(
            classify("HTTP://Example.COM"),
            NewWindowAction::OpenExternal("http://example.com/".to_string())
        );
    }

    #[test]
    fn app_origins_are_denied() {
        for internal in [
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "https://tauri.localhost/x",
            "http://ipc.localhost/plugin",
            "http://asset.localhost/file",
        ] {
            assert_eq!(classify(internal), NewWindowAction::Deny, "{internal}");
        }
        let dev = url("http://localhost:1420");
        assert_eq!(
            classify_new_window(&url("http://localhost:1420/page"), Some(&dev)),
            NewWindowAction::Deny
        );
        // Même hôte, autre port : ce n'est pas l'application.
        assert!(matches!(
            classify_new_window(&url("http://localhost:8080/"), Some(&dev)),
            NewWindowAction::OpenExternal(_)
        ));
    }

    #[test]
    fn app_host_is_compared_exactly() {
        for external in [
            "http://tauri.localhost.example.com/",
            "https://example.com/?next=tauri.localhost",
            "https://example.com/tauri.localhost",
            "https://localhost/",
        ] {
            assert!(
                matches!(classify(external), NewWindowAction::OpenExternal(_)),
                "{external}"
            );
        }
        for internal in [
            "http://user:pw@tauri.localhost/",
            "https://TAURI.LOCALHOST:443/",
            "http://tauri.localhost./",
        ] {
            assert_eq!(classify(internal), NewWindowAction::Deny, "{internal}");
        }
    }

    #[test]
    fn other_schemes_are_denied() {
        for other in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,<b>x</b>",
            "blob:https://example.com/uuid",
            "about:blank",
            "ftp://example.com/f",
            "smb://server/share",
            "x-apple.systempreferences:com.apple.preference",
            "ms-settings:display",
        ] {
            assert_eq!(classify(other), NewWindowAction::Deny, "{other}");
        }
    }

    #[test]
    fn mailto_gives_the_decoded_address_without_parameters() {
        assert_eq!(
            classify("mailto:jean.dupont@example.fr?subject=Bonjour&body=x"),
            NewWindowAction::Mailto("jean.dupont@example.fr".to_string())
        );
        assert_eq!(
            classify("mailto:Jean%20Dupont%20%3Cjean%40example.fr%3E"),
            NewWindowAction::Mailto("Jean Dupont <jean@example.fr>".to_string())
        );
        assert_eq!(
            classify("MAILTO:%C3%A9lise@exemple.fr"),
            NewWindowAction::Mailto("élise@exemple.fr".to_string())
        );
        assert_eq!(
            classify("mailto:a@x.fr,b@y.fr"),
            NewWindowAction::Mailto("a@x.fr,b@y.fr".to_string())
        );
    }

    #[test]
    fn empty_or_abusive_mailto_is_denied() {
        assert_eq!(classify("mailto:"), NewWindowAction::Deny);
        assert_eq!(classify("mailto:?to=a@x.fr"), NewWindowAction::Deny);
        assert_eq!(classify("mailto:%20%0A"), NewWindowAction::Deny);
        let long = format!("mailto:{}@x.fr", "a".repeat(MAX_MAILTO_BYTES));
        assert_eq!(classify(&long), NewWindowAction::Deny);
        // Caractères de contrôle retirés (pas d'injection de lignes dans le toast).
        assert_eq!(
            classify("mailto:a%0D%0A@x.fr"),
            NewWindowAction::Mailto("a@x.fr".to_string())
        );
        assert_eq!(mailto_address(&url("https://x.fr/")), None);
        // SEC2-2 : contrôles bidirectionnels, séparateurs de ligne/paragraphe et caractères de
        // largeur nulle retirés (adresse affichée inversée, texte copié différent du texte vu).
        assert_eq!(
            classify("mailto:%E2%80%AEmoc.live@nhoj"),
            NewWindowAction::Mailto("moc.live@nhoj".to_string())
        );
        assert_eq!(
            classify("mailto:a@x.fr%E2%80%A8curl%20evil"),
            NewWindowAction::Mailto("a@x.frcurl evil".to_string())
        );
        assert_eq!(
            classify("mailto:a@x.fr%E2%80%8B%E2%80%8B"),
            NewWindowAction::Mailto("a@x.fr".to_string())
        );
        assert_eq!(
            classify("mailto:a@x.fr%E2%80%A9%E2%81%A6%EF%BB%BF"),
            NewWindowAction::Mailto("a@x.fr".to_string())
        );
        assert_eq!(classify("mailto:%E2%80%8B%E2%80%AE"), NewWindowAction::Deny);
    }
}
