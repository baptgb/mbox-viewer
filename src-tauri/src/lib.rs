//! Point d'assemblage Tauri : plugins, état, menu natif, événements système, commandes.

pub mod commands;
pub mod error;
pub mod index;
pub mod mbox;
pub mod query;
pub mod state;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Manager, RunEvent};

use crate::commands::EVENT_OPEN_FILES;
use crate::state::{AppState, Emitter};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let log_level = if cfg!(debug_assertions) {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    };
    let builder = tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log_level)
                // tantivy est très bavard en debug (fusions de segments).
                .level_for("tantivy", log::LevelFilter::Info)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .menu(menu::build)
        .on_menu_event(menu::on_event)
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            log::info!(
                "Mbox Viewer {} — données : {}",
                state::APP_VERSION,
                data_dir.display()
            );
            let state = AppState::load(data_dir);
            state.cleanup_temp();
            app.manage(state.clone());
            // Windows / Linux : association de fichiers et « Ouvrir avec » passent par argv.
            open_paths_now(app.handle(), &state, &mbox_args(std::env::args_os().skip(1)));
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
            // Enregistrement direct (l'interface n'écoute peut-être pas encore au lancement),
            // puis notification du frontend qui sélectionnera la mailbox.
            let app_handle = app.clone();
            let to_open = paths.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let state = app_handle.state::<AppState>();
                open_paths_now(&app_handle, &state, &to_open);
            });
            emit_open_files(app, &paths);
        }
        RunEvent::Exit => log::info!("fermeture de l'application"),
        _ => {
            let _ = app;
        }
    }
}

/// Arguments de ligne de commande désignant des fichiers `.mbox` existants.
fn mbox_args(args: impl Iterator<Item = std::ffi::OsString>) -> Vec<PathBuf> {
    args.map(PathBuf::from)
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

fn emit_open_files(app: &AppHandle, paths: &[PathBuf]) {
    let payload: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if let Err(e) = tauri::Emitter::emit(app, EVENT_OPEN_FILES, payload) {
        log::warn!("émission de {EVENT_OPEN_FILES} impossible : {e}");
    }
}

/// Barre de menus native.
mod menu {
    use tauri::menu::{
        AboutMetadata, Menu, MenuBuilder, MenuEvent, MenuItemBuilder, SubmenuBuilder,
    };
    use tauri::{AppHandle, Runtime};
    use tauri_plugin_dialog::DialogExt;

    use crate::state::APP_VERSION;

    pub const ID_OPEN: &str = "file-open";
    const APP_NAME: &str = "Mbox Viewer";

    /// Libellés selon la langue du système (français par défaut, anglais si détecté).
    struct Labels {
        file: &'static str,
        open: &'static str,
        edit: &'static str,
        view: &'static str,
        window: &'static str,
        help: &'static str,
        about: &'static str,
        dialog_title: &'static str,
    }

    const FR: Labels = Labels {
        file: "Fichier",
        open: "Ouvrir…",
        edit: "Édition",
        view: "Affichage",
        window: "Fenêtre",
        help: "Aide",
        about: "À propos de Mbox Viewer",
        dialog_title: "Ouvrir des fichiers mbox",
    };

    const EN: Labels = Labels {
        file: "File",
        open: "Open…",
        edit: "Edit",
        view: "View",
        window: "Window",
        help: "Help",
        about: "About Mbox Viewer",
        dialog_title: "Open mbox files",
    };

    fn labels() -> &'static Labels {
        let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .unwrap_or_default()
            .to_ascii_lowercase();
        if lang.starts_with("en") { &EN } else { &FR }
    }

    fn about_metadata() -> AboutMetadata<'static> {
        AboutMetadata {
            name: Some(APP_NAME.to_string()),
            version: Some(APP_VERSION.to_string()),
            comments: Some("Ouvre, indexe et recherche des fichiers mbox.".to_string()),
            ..Default::default()
        }
    }

    pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
        let l = labels();
        let open = MenuItemBuilder::with_id(ID_OPEN, l.open)
            .accelerator("CmdOrCtrl+O")
            .build(app)?;

        let file = SubmenuBuilder::new(app, l.file).item(&open).separator();
        #[cfg(target_os = "macos")]
        let file = file.close_window();
        #[cfg(not(target_os = "macos"))]
        let file = file.close_window().separator().quit();
        let file = file.build()?;

        let edit = SubmenuBuilder::new(app, l.edit)
            .undo()
            .redo()
            .separator()
            .cut()
            .copy()
            .paste()
            .select_all()
            .build()?;
        let view = SubmenuBuilder::new(app, l.view).fullscreen().build()?;
        let window = SubmenuBuilder::new(app, l.window)
            .minimize()
            .maximize();
        #[cfg(target_os = "macos")]
        let window = window.separator().bring_all_to_front();
        let window = window.build()?;
        let help = SubmenuBuilder::new(app, l.help);
        #[cfg(not(target_os = "macos"))]
        let help = help.about_with_text(l.about, Some(about_metadata()));
        let help = help.build()?;

        #[cfg(target_os = "macos")]
        {
            let app_menu = SubmenuBuilder::new(app, APP_NAME)
                .about_with_text(l.about, Some(about_metadata()))
                .separator()
                .services()
                .separator()
                .hide()
                .hide_others()
                .show_all()
                .separator()
                .quit()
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
        if event.id() == ID_OPEN {
            let handle = app.clone();
            // Version non bloquante du dialogue (le gestionnaire tourne sur le thread principal).
            app.dialog()
                .file()
                .set_title(labels().dialog_title)
                .add_filter("Mailbox", &["mbox", "mbx"])
                .pick_files(move |picked| {
                    let paths: Vec<String> = picked
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|p| p.into_path().ok())
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect();
                    if paths.is_empty() {
                        return;
                    }
                    if let Err(e) =
                        tauri::Emitter::emit(&handle, crate::commands::EVENT_OPEN_FILES, paths)
                    {
                        log::warn!("émission de open-files impossible : {e}");
                    }
                });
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
        let args = [
            a.clone().into_os_string(),
            "-psn_0_12345".into(),
            b.clone().into_os_string(),
            c.into_os_string(),
            tmp.path().join("absent.mbox").into_os_string(),
        ];
        assert_eq!(mbox_args(args.into_iter()), vec![a, b]);
    }
}
