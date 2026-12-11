//! The whole way, for real: the server installed over SSH on a real device, as the app does,
//! and two Pistachios sharing a project through it over the Internet (n0's lookup and relays),
//! the server confined there.
//!
//! ```text
//! PISTACHIO_FILESHARE_SSH_HOST=<ssh alias> PISTACHIO_FILESHARE_BIN=<a build for that device> \
//!     cargo test -p fileshare --test over_ssh -- --ignored --nocapture
//! ```
//!
//! It leaves nothing on the device: the server is stopped and `~/.pistachio/fileshare` and its
//! test folder removed (don't run it on a device that hosts projects).

#![allow(clippy::unwrap_used)] // also in what the test shares

use std::time::{Duration, Instant};

use fileshare::client::load_or_create_key;
use fileshare::{Access, Client, ErrorCode, Request, Response, ServerError};
use remote::fileshare::FileshareSettings;
use remote::{Ssh, Target};

const FOLDER: &str = "~/.pistachio/fileshare-e2e";

fn code(error: &anyhow::Error) -> Option<ErrorCode> {
    error.downcast_ref::<ServerError>().map(|error| error.code)
}

#[test]
#[ignore = "installs on a real device over SSH (PISTACHIO_FILESHARE_SSH_HOST)"]
fn two_pistachios_share_a_project_through_a_device_over_ssh() {
    let host = std::env::var("PISTACHIO_FILESHARE_SSH_HOST").expect("PISTACHIO_FILESHARE_SSH_HOST");
    let binary =
        std::fs::read(std::env::var("PISTACHIO_FILESHARE_BIN").expect("PISTACHIO_FILESHARE_BIN"))
            .expect("the server built for the device");
    let ssh = Ssh::new(Target::Alias { alias: host });
    let keys = tempfile::tempdir().unwrap();
    let ann = Client::start(load_or_create_key(&keys.path().join("ann")).unwrap()).unwrap();
    let bo = Client::start(load_or_create_key(&keys.path().join("bo")).unwrap()).unwrap();

    let settings = FileshareSettings {
        folder: FOLDER.into(),
        autostart: false,
        max_file: Some(1 << 20),
        trash_days: Some(3),
    };
    let installed = ssh
        .install_fileshare(
            fileshare::VERSION,
            &ann.key(),
            &settings,
            Some(binary),
            |step| {
                eprintln!("  {step}");
            },
        )
        .expect("installed");
    eprintln!("installed: {installed:?}");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        share(&ssh, &ann, &bo, &installed.id);
    }));
    let _ = ssh.exec(
        "B=$HOME/.pistachio/fileshare/bin/pistachio-fileshare; pkill -f \"$B serve\"; sleep 1; \
         rm -rf \"$HOME/.pistachio/fileshare\" \"$HOME/.pistachio/fileshare-e2e\"",
    );
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

fn share(ssh: &Ssh, ann: &Client, bo: &Client, server: &str) {
    // A new server takes a moment to be found.
    let started = Instant::now();
    loop {
        match ann.call(server, &Request::Hello) {
            Ok(_) => break,
            Err(error) if started.elapsed() < Duration::from_secs(90) => {
                eprintln!("  not yet: {error:#}");
                std::thread::sleep(Duration::from_secs(3));
            }
            Err(error) => panic!("the server never answered: {error:#}"),
        }
    }
    eprintln!("answered after {:?}", started.elapsed());
    let log = ssh.exec("cat ~/.pistachio/fileshare/serve.log").unwrap();
    eprintln!("{log}");
    assert!(
        log.contains("confined to"),
        "the server isn't confined:\n{log}"
    );

    let Response::Project(project) = ann
        .call(
            server,
            &Request::CreateProject {
                name: "Thesis".into(),
                owner_name: "Ann".into(),
            },
        )
        .unwrap()
    else {
        panic!("no project");
    };
    let files = tempfile::tempdir().unwrap();
    let notes = files.path().join("notes.md");
    std::fs::write(&notes, b"# Notes\n").unwrap();
    ann.put(server, &project.id, "notes.md", &notes).unwrap();
    // Larger than the owner allowed.
    let big = files.path().join("big.bin");
    std::fs::write(&big, vec![7u8; 2 << 20]).unwrap();
    let refused = ann.put(server, &project.id, "big.bin", &big).unwrap_err();
    assert_eq!(code(&refused), Some(ErrorCode::TooLarge), "{refused:#}");

    // Not a member yet: nothing.
    let refused = bo
        .call(
            server,
            &Request::List {
                project: project.id.clone(),
                path: String::new(),
            },
        )
        .unwrap_err();
    assert_eq!(code(&refused), Some(ErrorCode::Forbidden), "{refused:#}");

    let Response::Invited { secret, .. } = ann
        .call(
            server,
            &Request::Invite {
                project: project.id.clone(),
                name: "Bo".into(),
                access: Access::Read,
            },
        )
        .unwrap()
    else {
        panic!("no invitation");
    };
    bo.call(
        server,
        &Request::Redeem {
            secret: secret.clone(),
            name: "Bo".into(),
        },
    )
    .unwrap();
    // Once only.
    let used = bo
        .call(
            server,
            &Request::Redeem {
                secret,
                name: "Bo".into(),
            },
        )
        .unwrap_err();
    eprintln!("a second use: {used:#}");

    let got = files.path().join("got.md");
    bo.get(server, &project.id, "notes.md", &got).unwrap();
    assert_eq!(std::fs::read(&got).unwrap(), b"# Notes\n");
    // Read only.
    let refused = bo.put(server, &project.id, "mine.md", &notes).unwrap_err();
    assert_eq!(code(&refused), Some(ErrorCode::Forbidden), "{refused:#}");

    // Removed: at once.
    ann.call(
        server,
        &Request::Remove {
            project: project.id.clone(),
            member: bo.key(),
        },
    )
    .unwrap();
    let refused = bo.get(server, &project.id, "notes.md", &got).unwrap_err();
    assert_eq!(code(&refused), Some(ErrorCode::Forbidden), "{refused:#}");
}
