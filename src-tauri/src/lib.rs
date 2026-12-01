//! Point d'assemblage Tauri : plugins, état, menu natif, événements système, commandes.

pub mod annotations;
pub mod commands;
pub mod error;
pub mod index;
pub mod links;
pub mod mbox;
pub mod query;
pub mod state;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::{AppHandle, Manager, RunEvent};

use crate::commands::{PendingOpenFiles, queue_open_files};
use crate::state::{AppState, Emitter};

/// Ancien identifiant de l'application (dossier de données des versions précédentes).
const LEGACY_IDENTIFIER: &str = "com.mboxviewer.app";

/// Verrou exclusif du dossier de données, gardé pendant toute la vie du processus.
struct InstanceLock {
    _file: std::fs::File,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let log_level = if cfg!(debug_assertions) {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    };
    let builder = tauri::Builder::default();
    // En premier : une seconde instance (double-clic sur un .mbox sous Windows) transmet ses
    // arguments à la première puis se termine, avant d'initialiser quoi que ce soit.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(on_second_instance));
    let builder = builder
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log_level)
                // tantivy est très bavard en debug (fusions de segments).
                .level_for("tantivy", log::LevelFilter::Info)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .manage(PendingOpenFiles::default())
        .menu(menu::build)
        .on_menu_event(menu::on_event)
        .setup(|app| {
            // Données locales (index volumineux régénérables : pas dans le profil itinérant
            // Windows `Roaming`).
            let data_dir = app.path().app_local_data_dir()?;
            // Garde-fou indépendant du plugin single-instance : deux processus sur le même
            // dossier de données s'écraseraient le registre et les index. Échec → l'application
            // s'arrête sans toucher au registre ni au dossier temporaire.
            let lock = state::acquire_instance_lock(&data_dir)?;
            app.manage(InstanceLock { _file: lock });
            let mut legacy = vec![app.path().app_data_dir()?];
            if let Ok(dir) = app.path().data_dir() {
                legacy.push(dir.join(LEGACY_IDENTIFIER));
            }
            state::migrate_data_dir(&legacy, &data_dir);
            log::info!(
                "Mbox Viewer {} — données : {}",
                state::APP_VERSION,
                data_dir.display()
            );
            let state = AppState::load(data_dir);
            state.set_status_emitter(Arc::new(app.handle().clone()));
            state.cleanup_orphan_indexes();
            state.cleanup_temp();
            app.manage(state.clone());
            // Après l'enregistrement de l'état : les premières commandes du frontend le trouvent.
            create_main_window(app)?;
            // Windows / Linux : association de fichiers et « Ouvrir avec » passent par argv.
            let cwd = std::env::current_dir().unwrap_or_default();
            let paths = mbox_args(std::env::args_os().skip(1), &cwd);
            open_paths_now(app.handle(), &state, &paths);
            if let Some(pending) = app.try_state::<PendingOpenFiles>() {
                queue_open_files(app.handle(), &pending, &paths);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_mailbox,
            commands::list_mailboxes,
            commands::remove_mailbox,
            commands::reindex_mailbox,
            commands::cancel_indexing,
            commands::search,
            commands::get_message,
            commands::get_raw_message,
            commands::save_attachment,
            commands::open_attachment,
            commands::suggest_senders,
            commands::get_annotations,
            commands::create_tag,
            commands::update_tag,
            commands::delete_tag,
            commands::create_folder,
            commands::rename_folder,
            commands::delete_folder,
            commands::set_message_tags,
            commands::add_to_folder,
            commands::remove_from_folder,
            commands::add_search_to_folder,
        ]);

    match builder.build(tauri::generate_context!()) {
        Ok(app) => app.run(on_run_event),
        Err(e) => {
            log::error!("démarrage de l'application impossible : {e}");
            eprintln!("démarrage de l'application impossible : {e}");
            std::process::exit(1);
        }
    }
}

/// Libellé de la fenêtre principale (capabilities, window-state, seconde instance).
const MAIN_WINDOW: &str = "main";

/// Crée la fenêtre principale décrite dans `tauri.conf.json` (`"create": false` : Tauri ne la
/// crée pas lui-même) avec le gestionnaire des demandes de nouvelle fenêtre (liens du corps
/// HTML sous WebKit, voir [`links`]) : aucune fenêtre n'est jamais ouverte.
fn create_main_window(app: &tauri::App) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_WINDOW)
        .cloned()
        .ok_or("fenêtre « main » absente de tauri.conf.json")?;
    // Serveur de dev (`devUrl`) : origine de l'application en développement.
    let dev_origin = if cfg!(debug_assertions) {
        app.config().build.dev_url.clone()
    } else {
        None
    };
    let handle = app.handle().clone();
    tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?
        .on_new_window(move |url, _features| {
            links::handle_new_window(&handle, &url, dev_origin.as_ref());
            tauri::webview::NewWindowResponse::Deny
        })
        .build()?;
    log::debug!("fenêtre « {MAIN_WINDOW} » créée");
    Ok(())
}

/// Une seconde instance a été lancée (association `.mbox` sous Windows, ligne de commande) :
/// elle se termine aussitôt ; ses fichiers sont ouverts ici et la fenêtre passe au premier plan.
#[cfg(desktop)]
fn on_second_instance(app: &AppHandle, argv: Vec<String>, cwd: String) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    let paths = mbox_args(argv.into_iter().skip(1).map(OsString::from), Path::new(&cwd));
    if paths.is_empty() {
        return;
    }
    log::info!("ouverture demandée par une seconde instance : {paths:?}");
    open_in_background(app, paths);
}

/// Événements du cycle de vie de l'application.
fn on_run_event(app: &AppHandle, event: RunEvent) {
    match event {
        // macOS : fichier ouvert depuis le Finder (association `.mbox`, glisser sur l'icône).
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            let paths: Vec<PathBuf> = urls
                .iter()
                .filter_map(|url| url.to_file_path().ok())
                .collect();
            if paths.is_empty() {
                return;
            }
            log::info!("ouverture demandée par le système : {paths:?}");
            open_in_background(app, paths);
        }
        RunEvent::Exit => log::info!("fermeture de l'application"),
        _ => {
            let _ = app;
        }
    }
}

/// Enregistre (et indexe si besoin) les chemins hors du thread principal, puis notifie le
/// frontend (`open-files`, différé jusqu'à ce qu'il écoute) qui sélectionnera la mailbox.
fn open_in_background(app: &AppHandle, paths: Vec<PathBuf>) {
    let handle = app.clone();
    let to_open = paths.clone();
    tauri::async_runtime::spawn_blocking(move || match handle.try_state::<AppState>() {
        Some(state) => open_paths_now(&handle, &state, &to_open),
        None => log::warn!("état non initialisé : ouverture laissée au frontend"),
    });
    if let Some(pending) = app.try_state::<PendingOpenFiles>() {
        queue_open_files(app, &pending, &paths);
    }
}

/// Arguments de ligne de commande désignant des fichiers `.mbox` existants, résolus par
/// rapport à `cwd` (répertoire courant du processus qui les a reçus).
fn mbox_args(args: impl Iterator<Item = OsString>, cwd: &Path) -> Vec<PathBuf> {
    args.map(|arg| cwd.join(arg))
        .filter(|p| {
            p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mbox"))
                && p.is_file()
        })
        .collect()
}

/// Enregistre (et indexe si besoin) chaque chemin, en journalisant les échecs.
fn open_paths_now(app: &AppHandle, state: &AppState, paths: &[PathBuf]) {
    for path in paths {
        let emitter: Arc<dyn Emitter> = Arc::new(app.clone());
        match state.open_mailbox(path, emitter) {
            Ok(info) => log::info!("{} ouvert ({:?})", path.display(), info.status),
            Err(e) => log::warn!("ouverture de {} impossible : {e}", path.display()),
        }
    }
}

/// Langue des textes natifs (menus, dialogues).
pub(crate) mod locale {
    /// Français si la langue préférée du système commence par « fr », anglais sinon : même
    /// règle que le frontend (`detectLang(navigator.language)` dans `src/i18n.ts`).
    /// `sys-locale` lit la préférence système (Windows : `GetUserDefaultLocaleName`, macOS :
    /// `CFLocale`), contrairement à `LANG`, absente des applications lancées depuis
    /// l'Explorateur ou le Finder.
    pub fn is_french() -> bool {
        is_french_locale(sys_locale::get_locale().as_deref())
    }

    pub fn is_french_locale(locale: Option<&str>) -> bool {
        locale.is_some_and(|l| l.trim().to_ascii_lowercase().starts_with("fr"))
    }
}

/// Barre de menus native.
mod menu {
    use tauri::menu::{
        AboutMetadata, Menu, MenuBuilder, MenuEvent, MenuItemBuilder, SubmenuBuilder,
    };
    use tauri::{AppHandle, Manager, Runtime};
    use tauri_plugin_dialog::DialogExt;

    use crate::commands::{PendingOpenFiles, queue_open_files};
    use crate::state::APP_VERSION;

    pub const ID_OPEN: &str = "file-open";
    /// Plein écran (hors macOS : l'élément prédéfini n'y est pas pris en charge).
    #[cfg(not(target_os = "macos"))]
    pub const ID_FULLSCREEN: &str = "view-fullscreen";
    const APP_NAME: &str = "Mbox Viewer";

    /// Libellés selon la langue du système (voir [`crate::locale`]).
    struct Labels {
        file: &'static str,
        open: &'static str,
        close_window: &'static str,
        quit: &'static str,
        edit: &'static str,
        undo: &'static str,
        redo: &'static str,
        cut: &'static str,
        copy: &'static str,
        paste: &'static str,
        select_all: &'static str,
        view: &'static str,
        fullscreen: &'static str,
        window: &'static str,
        minimize: &'static str,
        maximize: &'static str,
        help: &'static str,
        about: &'static str,
        about_comments: &'static str,
        dialog_title: &'static str,
        #[cfg(target_os = "macos")]
        services: &'static str,
        #[cfg(target_os = "macos")]
        hide: &'static str,
        #[cfg(target_os = "macos")]
        hide_others: &'static str,
        #[cfg(target_os = "macos")]
        show_all: &'static str,
        #[cfg(target_os = "macos")]
        bring_all_to_front: &'static str,
    }

    const FR: Labels = Labels {
        file: "Fichier",
        open: "Ouvrir…",
        close_window: "Fermer la fenêtre",
        quit: "Quitter Mbox Viewer",
        edit: "Édition",
        undo: "Annuler",
        redo: "Rétablir",
        cut: "Couper",
        copy: "Copier",
        paste: "Coller",
        select_all: "Tout sélectionner",
        view: "Affichage",
        fullscreen: "Plein écran",
        window: "Fenêtre",
        minimize: "Réduire",
        maximize: "Agrandir",
        help: "Aide",
        about: "À propos de Mbox Viewer",
        about_comments: "Ouvre, indexe et recherche des fichiers mbox.",
        dialog_title: "Ouvrir des fichiers mbox",
        #[cfg(target_os = "macos")]
        services: "Services",
        #[cfg(target_os = "macos")]
        hide: "Masquer Mbox Viewer",
        #[cfg(target_os = "macos")]
        hide_others: "Masquer les autres",
        #[cfg(target_os = "macos")]
        show_all: "Tout afficher",
        #[cfg(target_os = "macos")]
        bring_all_to_front: "Tout ramener au premier plan",
    };

    const EN: Labels = Labels {
        file: "File",
        open: "Open…",
        close_window: "Close Window",
        quit: "Quit Mbox Viewer",
        edit: "Edit",
        undo: "Undo",
        redo: "Redo",
        cut: "Cut",
        copy: "Copy",
        paste: "Paste",
        select_all: "Select All",
        view: "View",
        fullscreen: "Full Screen",
        window: "Window",
        minimize: "Minimize",
        maximize: "Maximize",
        help: "Help",
        about: "About Mbox Viewer",
        about_comments: "Opens, indexes and searches mbox files.",
        dialog_title: "Open mbox files",
        #[cfg(target_os = "macos")]
        services: "Services",
        #[cfg(target_os = "macos")]
        hide: "Hide Mbox Viewer",
        #[cfg(target_os = "macos")]
        hide_others: "Hide Others",
        #[cfg(target_os = "macos")]
        show_all: "Show All",
        #[cfg(target_os = "macos")]
        bring_all_to_front: "Bring All to Front",
    };

    fn labels_for(french: bool) -> &'static Labels {
        if french { &FR } else { &EN }
    }

    fn labels() -> &'static Labels {
        labels_for(crate::locale::is_french())
    }

    fn about_metadata(l: &Labels) -> AboutMetadata<'static> {
        AboutMetadata {
            name: Some(APP_NAME.to_string()),
            version: Some(APP_VERSION.to_string()),
            comments: Some(l.about_comments.to_string()),
            ..Default::default()
        }
    }

    pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
        let l = labels();
        let open = MenuItemBuilder::with_id(ID_OPEN, l.open)
            .accelerator("CmdOrCtrl+O")
            .build(app)?;

        let file = SubmenuBuilder::new(app, l.file)
            .item(&open)
            .separator()
            .close_window_with_text(l.close_window);
        #[cfg(not(target_os = "macos"))]
        let file = file.separator().quit_with_text(l.quit);
        let file = file.build()?;

        let edit = SubmenuBuilder::new(app, l.edit)
            .undo_with_text(l.undo)
            .redo_with_text(l.redo)
            .separator()
            .cut_with_text(l.cut)
            .copy_with_text(l.copy)
            .paste_with_text(l.paste)
            .select_all_with_text(l.select_all)
            .build()?;
        #[cfg(target_os = "macos")]
        let view = SubmenuBuilder::new(app, l.view)
            .fullscreen_with_text(l.fullscreen)
            .build()?;
        #[cfg(not(target_os = "macos"))]
        let view = {
            let fullscreen = MenuItemBuilder::with_id(ID_FULLSCREEN, l.fullscreen)
                .accelerator("F11")
                .build(app)?;
            SubmenuBuilder::new(app, l.view).item(&fullscreen).build()?
        };
        let window = SubmenuBuilder::new(app, l.window)
            .minimize_with_text(l.minimize)
            .maximize_with_text(l.maximize);
        #[cfg(target_os = "macos")]
        let window = window
            .separator()
            .bring_all_to_front_with_text(l.bring_all_to_front);
        let window = window.build()?;
        let help = SubmenuBuilder::new(app, l.help);
        #[cfg(not(target_os = "macos"))]
        let help = help.about_with_text(l.about, Some(about_metadata(l)));
        let help = help.build()?;

        #[cfg(target_os = "macos")]
        {
            let app_menu = SubmenuBuilder::new(app, APP_NAME)
                .about_with_text(l.about, Some(about_metadata(l)))
                .separator()
                .services_with_text(l.services)
                .separator()
                .hide_with_text(l.hide)
                .hide_others_with_text(l.hide_others)
                .show_all_with_text(l.show_all)
                .separator()
                .quit_with_text(l.quit)
                .build()?;
            window.set_as_windows_menu_for_nsapp()?;
            help.set_as_help_menu_for_nsapp()?;
            MenuBuilder::new(app)
                .items(&[&app_menu, &file, &edit, &view, &window, &help])
                .build()
        }
        #[cfg(not(target_os = "macos"))]
        {
            MenuBuilder::new(app)
                .items(&[&file, &edit, &view, &window, &help])
                .build()
        }
    }

    pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
        #[cfg(not(target_os = "macos"))]
        if event.id() == ID_FULLSCREEN {
            if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) {
                let fullscreen = window.is_fullscreen().unwrap_or(false);
                if let Err(e) = window.set_fullscreen(!fullscreen) {
                    log::warn!("plein écran impossible : {e}");
                }
            }
            return;
        }
        if event.id() == ID_OPEN {
            let handle = app.clone();
            // Version non bloquante du dialogue (le gestionnaire tourne sur le thread principal),
            // rattachée à la fenêtre principale (feuille modale sous macOS).
            let mut dialog = app
                .dialog()
                .file()
                .set_title(labels().dialog_title)
                .add_filter("Mailbox", &["mbox", "mbx"]);
            if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) {
                dialog = dialog.set_parent(&window);
            }
            dialog.pick_files(move |picked| {
                let paths: Vec<std::path::PathBuf> = picked
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|p| p.into_path().ok())
                    .collect();
                if let Some(pending) = handle.try_state::<PendingOpenFiles>() {
                    queue_open_files(&handle, &pending, &paths);
                }
            });
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn labels_follow_language() {
            assert_eq!(labels_for(true).file, "Fichier");
            assert_eq!(labels_for(true).undo, "Annuler");
            assert_eq!(labels_for(false).file, "File");
            assert_eq!(labels_for(false).fullscreen, "Full Screen");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mbox_args_keeps_existing_mbox_files_only() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let a = tmp.path().join("a.mbox");
        let b = tmp.path().join("B.MBOX");
        let c = tmp.path().join("c.txt");
        for p in [&a, &b, &c] {
            std::fs::write(p, b"").expect("write");
        }
        let elsewhere = tempfile::tempdir().expect("tempdir");
        let args = [
            a.clone().into_os_string(),
            "-psn_0_12345".into(),
            b.clone().into_os_string(),
            c.into_os_string(),
            tmp.path().join("absent.mbox").into_os_string(),
        ];
        // Chemins absolus : le répertoire courant n'intervient pas.
        assert_eq!(mbox_args(args.into_iter(), elsewhere.path()), vec![a, b]);
    }

    #[test]
    fn mbox_args_resolves_relative_paths_against_cwd() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(tmp.path().join("sub")).expect("mkdir");
        let rel = tmp.path().join("sub").join("Rel.MBOX");
        std::fs::write(&rel, b"").expect("write");
        let args: Vec<OsString> = vec![
            "sub/Rel.MBOX".into(),
            "sub/absent.mbox".into(),
            "Rel.MBOX".into(), // n'existe pas relativement à `cwd`
        ];
        assert_eq!(mbox_args(args.into_iter(), tmp.path()), vec![tmp.path().join("sub/Rel.MBOX")]);
        // Avec un autre répertoire courant, rien n'est retenu.
        let other = tempfile::tempdir().expect("tempdir");
        assert!(mbox_args(["sub/Rel.MBOX".into()].into_iter(), other.path()).is_empty());
    }

    #[test]
    fn main_window_is_created_by_setup_with_its_configuration() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        let windows = config["app"]["windows"].as_array().expect("app.windows");
        let main = windows
            .iter()
            .find(|w| w["label"] == MAIN_WINDOW)
            .expect("fenêtre main");
        // Créée par `create_main_window` (gestionnaire `on_new_window`), pas par Tauri.
        assert_eq!(main["create"], false);
        assert_eq!(main["dragDropEnabled"], true);
        assert_eq!(main["width"], 1280);
        assert_eq!(main["height"], 820);
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).expect("capability");
        assert!(capability["windows"]
            .as_array()
            .expect("windows")
            .iter()
            .any(|w| w == MAIN_WINDOW));
    }

    #[test]
    fn webview_permissions_are_least_privilege() {
        // SEC2-4 : la webview n'utilise que `open` (dialog), `openUrl` http(s) (opener) et
        // `writeText` (presse-papiers) ; « Enregistrer sous » et les confirmations sont ouverts
        // côté Rust, qui n'a pas besoin de permission.
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).expect("capability");
        let permissions = capability["permissions"].as_array().expect("permissions");
        let identifiers: Vec<&str> = permissions
            .iter()
            .filter_map(|p| p.as_str().or_else(|| p["identifier"].as_str()))
            .collect();
        for forbidden in [
            "opener:default",
            "opener:allow-reveal-item-in-dir",
            "opener:allow-open-path",
            "opener:allow-default-urls",
            "dialog:default",
            "dialog:allow-save",
            "dialog:allow-message",
            "clipboard-manager:default",
            "clipboard-manager:allow-read-text",
        ] {
            assert!(!identifiers.contains(&forbidden), "{forbidden}");
        }
        assert!(identifiers.contains(&"dialog:allow-open"));
        assert!(identifiers.contains(&"clipboard-manager:allow-write-text"));
        let open_url = permissions
            .iter()
            .find(|p| p["identifier"] == "opener:allow-open-url")
            .expect("opener:allow-open-url avec portée");
        let mut urls: Vec<&str> = open_url["allow"]
            .as_array()
            .expect("allow")
            .iter()
            .filter_map(|u| u["url"].as_str())
            .collect();
        urls.sort_unstable();
        assert_eq!(urls, vec!["http://*", "https://*"]);
    }

    #[test]
    fn native_language_follows_frontend_rule() {
        assert!(locale::is_french_locale(Some("fr-FR")));
        assert!(locale::is_french_locale(Some("FR_ca")));
        assert!(locale::is_french_locale(Some("fr")));
        assert!(!locale::is_french_locale(Some("en-US")));
        assert!(!locale::is_french_locale(Some("de-DE")));
        assert!(!locale::is_french_locale(None));
    }
}
