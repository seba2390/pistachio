//! The server on this device, for real: set up, running, started again with new limits, and
//! stopped.

use fileshare::local::{self, Program, Setup};

#[test]
fn sets_up_starts_again_with_new_limits_and_stops() {
    let base = tempfile::tempdir().unwrap();
    let folder = base.path().join("data");
    let program = Program {
        exe: env!("CARGO_BIN_EXE_pistachio-fileshare").into(),
        prefix: Vec::new(),
    };
    let owner = "ab".repeat(32);
    let mut setup = Setup {
        folder: folder.clone(),
        autostart: None,
        max_file: Some(1 << 20),
        trash_days: Some(7),
    };
    let id = local::install(&program, base.path(), &owner, &setup).unwrap();
    let folder = folder.canonicalize().unwrap();
    let pid = || std::fs::read_to_string(folder.join("serve.pid")).unwrap();
    let first = pid();
    let status = local::status(&program, base.path()).unwrap().unwrap();
    assert!(status.running);
    assert_eq!(status.id.as_deref(), Some(id.as_str()));
    assert_eq!((status.max_file, status.trash_days), (1 << 20, 7));
    // The same again: it keeps running as it is.
    assert_eq!(
        local::install(&program, base.path(), &owner, &setup).unwrap(),
        id
    );
    assert_eq!(pid(), first);
    // New limits: it starts again, with the same key.
    setup.trash_days = Some(9);
    assert_eq!(
        local::install(&program, base.path(), &owner, &setup).unwrap(),
        id
    );
    assert_ne!(pid(), first);
    let status = local::status(&program, base.path()).unwrap().unwrap();
    assert_eq!(status.trash_days, 9);
    local::stop(&folder);
    assert!(!local::running(&folder));
}
