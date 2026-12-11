//! Pistachio: a lean desktop GUI for the pi coding agent.
//!
//! The GUI is a pure view over `pi --mode rpc`: every agent behaviour comes from pi
//! itself; this binary only renders pi's event stream and forwards user input.

// A GUI app: no console window on Windows. (Pipes still work, e.g. for ssh's askpass.)
#![cfg_attr(windows, windows_subsystem = "windows")]

mod actions;
mod assets;
mod builtin_skills;
mod chat;
mod code_colors;
mod code_highlight;
mod config;
mod crash;
mod demo;
mod device_models;
mod devices;
mod document_parsers;
mod file_servers;
mod google;
mod hosted_projects;
mod hosts;
mod imaging;
mod local_models;
mod logfile;
mod model_lights;
mod model_store;
mod naming;
mod online;
mod panels;
mod perf;
mod persist;
mod pi_place;
mod project_files;
mod projects;
mod relay;
mod remote_ui;
mod search_server;
mod security;
mod settings;
mod shared_projects;
mod shell_env;
mod sidebar;
mod single_instance;
mod skills;
mod stt;
mod syntax;
mod theme;
mod ui;
mod ui_state;
mod updater;
mod updates;
mod whats_new;
mod window;

use gpui_kit::*;

fn main() {
    // Started by the deep search pi extension to run a web tool: do it and exit, no UI.
    if let Some(code) = deepsearch::cli::run_if_requested() {
        std::process::exit(code);
    }
    // Started by the chats' python tool to run the model's code in Monty.
    if let Some(code) = python_tool::cli::run_if_requested() {
        std::process::exit(code);
    }
    // Started by a chat, or by the pi extension of Code sessions, to read a document.
    if let Some(code) = documents::cli::run_if_requested() {
        std::process::exit(code);
    }
    // Started by the sandbox's pi extension (or the Security settings) to run a command in the
    // sandbox, or to say what it allows.
    if let Some(code) = sandbox::cli::run_if_requested() {
        std::process::exit(code);
    }
    // Started as the file server of shared projects on this device (hosted_projects).
    if let Some(code) = fileshare::cli::run_if_requested() {
        std::process::exit(code);
    }
    // Started by ssh as its askpass program (a password or passphrase prompt): hand the
    // question to the running app and exit, before any UI starts.
    if let Some(code) = remote::askpass::run_client_if_requested() {
        std::process::exit(code);
    }
    // A panic in the app leaves a report that the next start offers to send (helper modes
    // above have hooks of their own).
    crash::install_hook();
    // After the helper modes above: those runs are child processes of the app and must not
    // touch its PISTACHIO_PERF file.
    perf::init();
    // stderr as before, and the log file (held back until the setting below is read).
    logfile::init();
    // Settings saved before the rename from PI-gui move to the new folder, once.
    if let Some(agent) = pi_sessions::agent_dir()
        && let Err(error) = pi_sessions::migrate_legacy_app_dir(&agent)
    {
        log::warn!("could not move settings from the PI-gui folder: {error}");
    }
    let settings = settings::AppSettings::load(settings::AppSettings::path().as_deref());
    logfile::set_enabled(settings.keep_log);

    // Probing the login shell takes ~50–500 ms depending on the user's shell setup. Nothing
    // needs it until the first pi or terminal starts, so it runs in the background and
    // startup never waits for it.
    let child_env = config::ChildEnv::probe();

    let app = application().with_assets(assets::AppAssets);
    app.on_reopen(window::reopen);
    // Addresses Pistachio is asked to open (an invitation's `pistachio://join?...`): on macOS
    // from the system, elsewhere from the command line.
    let (urls_tx, urls_rx) = async_channel::unbounded::<String>();
    let args_tx = urls_tx.clone();
    app.on_open_urls(move |urls| {
        for url in urls {
            let _ = urls_tx.try_send(url);
        }
    });
    let links: Vec<String> = std::env::args()
        .skip(1)
        .filter(|arg| arg.starts_with("pistachio://"))
        .collect();
    // Windows and Linux start a new Pistachio for a link: hand it to the one running, if any.
    let app_dir = pi_sessions::app_dir();
    if !cfg!(target_os = "macos")
        && !links.is_empty()
        && app_dir
            .as_deref()
            .is_some_and(|dir| single_instance::hand_over(dir, &links))
    {
        std::process::exit(0);
    }
    if !cfg!(target_os = "macos")
        && let Some(dir) = &app_dir
    {
        let tx = args_tx.clone();
        if let Err(error) = single_instance::listen(dir, move |link| {
            let _ = tx.try_send(link);
        }) {
            log::warn!("links opened later will start another Pistachio: {error}");
        }
    }
    for link in links {
        let _ = args_tx.try_send(link);
    }
    app.run(move |cx| {
        perf::phase("app_run");
        let config = config::AppConfig::detect(child_env);
        // The proxy that lets sandboxed commands reach the sites the user allowed. It waits
        // on its sockets and costs nothing until a command connects.
        if sandbox::SUPPORTED
            && let Err(error) = sandbox::proxy::start(&config.sandbox_dir)
        {
            log::warn!("a limited network for sandboxed commands is unavailable: {error}");
        }
        init(cx);
        perf::phase("gpui_kit_init");
        cx.set_global(settings);
        // A clean quit says so: a log that ends without it ended in a crash or a kill.
        cx.on_app_quit(|_| async {
            log::info!("Pistachio quit");
            logfile::flush(std::time::Duration::from_millis(300));
        })
        .detach();
        theme::init(cx);
        syntax::init();
        stt::init(cx);
        naming::init(cx);
        settings::init_text_size(cx);
        actions::init(cx);
        cx.set_global(config);
        search_server::init(cx);
        local_models::init(cx);
        imaging::init(cx);
        settings::apply_pi_program(cx);
        cx.set_global(projects::Projects::load());
        shared_projects::init(cx);
        project_files::init(cx);
        cx.set_global(ui_state::UiState::load(
            ui_state::UiState::path().as_deref(),
        ));
        cx.set_global(chat::recall::Recall::load(
            chat::recall::Recall::path().as_deref(),
        ));
        cx.set_global(chat::thinking_notes::ThinkingNotes::load(
            chat::thinking_notes::ThinkingNotes::path().as_deref(),
        ));
        cx.set_global(chat::token_rate::TokenRates::load(
            chat::token_rate::TokenRates::path().as_deref(),
        ));
        window::init(cx);
        perf::phase("app_init");
        window::open_main_window(cx);
        perf::phase("window_opened");
        cx.spawn(async move |cx| {
            while let Ok(url) = urls_rx.recv().await {
                cx.update(|cx| {
                    cx.activate(true);
                    shared_projects::open_url(cx, &url);
                });
            }
        })
        .detach();
        // Scripted checks (`PISTACHIO_BACKGROUND=1`) open behind the app in front, so they take
        // no focus from someone working.
        if std::env::var_os("PISTACHIO_BACKGROUND").is_none() {
            cx.activate(true);
        }
    });
}
