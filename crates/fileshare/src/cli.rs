//! The server's commands: of `pistachio-fileshare` (installed on another device), and of the
//! app itself as `pistachio --fileshare <command>` (the server on this device).
//!
//! ```text
//! pistachio-fileshare init --dir <folder> --owner <key>   let a Pistachio make projects here
//!     [--max-file <bytes>] [--trash-days <days>]           and set the limits (from its next start)
//! pistachio-fileshare serve --dir <folder>                 answer (until stopped)
//! pistachio-fileshare status --dir <folder>                its key and whether it runs (JSON)
//! pistachio-fileshare version
//! ```

use std::path::PathBuf;
use std::sync::Arc;

use crate::client::{load_or_create_key, public_key};
use crate::confine::{self, Confined};
use crate::store::{MAX_FILE, Settings, Store, TRASH_DAYS};

/// The running server's process id, in its folder.
pub const PID_FILE: &str = "serve.pid";

/// What the app is started with to run a command of the server's.
pub const FLAG: &str = "--fileshare";

/// Runs the server's command when the process was started with [`FLAG`], returning its exit
/// code.
pub fn run_if_requested() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(FLAG) {
        return None;
    }
    Some(run(&args.collect::<Vec<_>>()))
}

/// Runs the command `args` (`init`, `serve`, `status` or `version` and its options).
pub fn run(args: &[String]) -> i32 {
    let command = args.first().map_or("", String::as_str);
    let value = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|ix| args.get(ix + 1))
            .cloned()
    };
    let dir = value("--dir").map(PathBuf::from);
    let result = match (command, dir) {
        ("version" | "--version", _) => {
            println!("{}", crate::VERSION);
            Ok(())
        }
        ("init", Some(dir)) => {
            let number = |name: &str| value(name).and_then(|value| value.parse::<u64>().ok());
            let settings = Settings {
                max_file: number("--max-file"),
                trash_days: number("--trash-days"),
            };
            init(&dir, value("--owner"), settings)
        }
        ("serve", Some(dir)) => serve(&dir),
        ("status", Some(dir)) => {
            status(&dir);
            Ok(())
        }
        _ => {
            eprintln!(
                "usage: {} init|serve|status --dir <folder> [--owner <key>] [--max-file <bytes>] \
                 [--trash-days <days>] | version",
                crate::BIN
            );
            return 2;
        }
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{}: {error:#}", crate::BIN);
            1
        }
    }
}

/// Makes the folder and the server's key, lets `owner` make projects, and sets the limits.
/// Prints the server's key, and whether the limits changed (they hold from the next start).
fn init(dir: &std::path::Path, owner: Option<String>, settings: Settings) -> anyhow::Result<()> {
    let store = Store::open(dir)?;
    let (key_path, _) = confine::paths(dir);
    let key = load_or_create_key(&key_path)?;
    if let Some(owner) = owner {
        store.add_owner(&owner.to_ascii_lowercase())?;
    }
    let changed = store.set_settings(settings)?;
    println!(
        "{}",
        serde_json::json!({
            "id": public_key(&key),
            "version": crate::VERSION,
            "changed": changed,
        })
    );
    Ok(())
}

fn status(dir: &std::path::Path) {
    let (key_path, lock_path) = confine::paths(dir);
    let id = std::fs::metadata(&key_path)
        .ok()
        .and_then(|_| load_or_create_key(&key_path).ok())
        .map(|key| public_key(&key));
    // The running server holds the lock.
    let running = std::fs::File::options()
        .read(true)
        .write(true)
        .open(&lock_path)
        .is_ok_and(|file| file.try_lock().is_err());
    let settings = Store::settings_in(dir);
    println!(
        "{}",
        serde_json::json!({
            "id": id,
            "running": running,
            "version": crate::VERSION,
            "max_file": settings.max_file.unwrap_or(MAX_FILE),
            "trash_days": settings.trash_days.unwrap_or(TRASH_DAYS),
        })
    );
}

fn serve(dir: &std::path::Path) -> anyhow::Result<()> {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,iroh=warn,tracing=warn"),
    )
    .format_timestamp_secs()
    .init();
    std::fs::create_dir_all(dir)?;
    let dir = dir.canonicalize()?;
    // Before anything else: on macOS this starts the server again, confined.
    match confine::confine(&dir) {
        Confined::Yes(how) => log::info!("confined to {} by {how}", dir.display()),
        Confined::No(why) => log::warn!("running without the sandbox: {why}"),
    }
    let (key_path, lock_path) = confine::paths(&dir);
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)?;
    if lock.try_lock().is_err() {
        log::info!("already running");
        return Ok(());
    }
    // Who to stop to start it again (see [`crate::local`]).
    std::fs::write(dir.join(PID_FILE), std::process::id().to_string())?;
    let key = load_or_create_key(&key_path)?;
    let store = Arc::new(Store::open(&dir)?);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(crate::server::run(store, iroh::SecretKey::from_bytes(&key)))?;
    drop(lock);
    Ok(())
}
