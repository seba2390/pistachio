use super::sync::{mime, sync_problem};
use super::*;

#[gpui_kit::test]
fn logging_out_hides_the_accounts_shared_projects(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = projects::Store::new(dir.path().join("projects"));
    let account = |email: &str| Account {
        email: email.into(),
        name: "Ann".into(),
        refresh_token: "token".into(),
        gmail_declined: false,
    };
    cx.update(|cx| {
        cx.set_global(Projects::with_store(Some(store)));
        cx.set_global(Google::signed_in_for_test(account("ann@x.dk"), dir.path()));
        let local = Projects::create(cx, "Local").unwrap();
        let mine = Projects::create(cx, "Mine").unwrap();
        let theirs = Projects::create(cx, "Theirs").unwrap();
        let shared = |account: &str| Shared {
            account: account.into(),
            ..Shared::default()
        };
        Projects::set_shared(cx, &mine.id, Some(shared("ann@x.dk")));
        Projects::set_shared(cx, &theirs.id, Some(shared("bo@x.dk")));
        let shown_ids = |cx: &App| -> Vec<String> {
            let projects = cx.global::<Projects>();
            projects
                .list()
                .iter()
                .filter(|project| shown(project, cx))
                .map(|project| project.id.clone())
                .collect()
        };
        let mut ids = shown_ids(cx);
        ids.sort();
        let mut expected = vec![local.id.clone(), mine.id.clone()];
        expected.sort();
        assert_eq!(ids, expected);

        Google::sign_out(cx);
        assert!(cx.global::<Google>().logged_out());
        assert_eq!(shown_ids(cx), vec![local.id.clone()]);
    });
    // Still hidden after a restart, until someone signs in.
    assert!(dir.path().join("google").join("signed-out").exists());
}

#[gpui_kit::test]
fn each_account_has_its_own_copy_of_a_drive_folder(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = projects::Store::new(dir.path().join("projects"));
    cx.update(|cx| {
        cx.set_global(Projects::with_store(Some(store)));
        let ann = Projects::create(cx, "Lightning").unwrap();
        let bo = Projects::create(cx, "Lightning").unwrap();
        assert_ne!(ann.id, bo.id);
        let shared = |account: &str| Shared {
            folder_id: "folder".into(),
            account: account.into(),
            ..Shared::default()
        };
        Projects::set_shared(cx, &ann.id, Some(shared("ann@x.dk")));
        let projects = cx.global::<Projects>();
        let found = |email: &str| {
            projects
                .by_drive_folder("folder", email)
                .map(|project| project.id.clone())
        };
        assert_eq!(found("ann@x.dk"), Some(ann.id.clone()));
        // Bo on the same computer isn't in it yet, so his link joins him.
        assert_eq!(found("bo@x.dk"), None);
        Projects::set_shared(cx, &bo.id, Some(shared("bo@x.dk")));
        let projects = cx.global::<Projects>();
        let found = |email: &str| {
            projects
                .by_drive_folder("folder", email)
                .map(|project| project.id.clone())
        };
        assert_eq!(found("bo@x.dk"), Some(bo.id.clone()));
        assert_eq!(found("ann@x.dk"), Some(ann.id.clone()));
    });
}

#[gpui_kit::test]
fn a_conversation_is_shared_on_its_own(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = projects::Store::new(dir.path().join("projects"));
    let session = Path::new("/s/1.jsonl");
    cx.update(|cx| {
        cx.set_global(Projects::with_store(Some(store)));
        let ann = Account {
            email: "ann@x.dk".into(),
            name: "Ann".into(),
            refresh_token: "token".into(),
            gmail_declined: false,
        };
        cx.set_global(Google::signed_in_for_test(ann, dir.path()));
        let project = Projects::create(cx, "Trip").unwrap();
        Projects::add_session(cx, &project.id, session);
        // Not shared: nothing to share.
        assert_eq!(session_share(session, cx), None);
        Projects::set_shared(
            cx,
            &project.id,
            Some(Shared {
                account: "ann@x.dk".into(),
                ..Shared::default()
            }),
        );
        let share = session_share(session, cx).unwrap();
        assert!(!share.shared && !share.everything);
        Projects::set_session_shared(cx, &project.id, session, true);
        assert!(session_share(session, cx).unwrap().shared);
        let shared = cx.global::<Projects>().get(&project.id).unwrap().clone();
        assert_eq!(
            shared.shared_conversations(),
            Some(vec![session.to_path_buf()])
        );
        // Out of the project, it is no longer shared.
        Projects::remove_sessions(cx, &[session.to_path_buf()]);
        let left = cx.global::<Projects>().get(&project.id).unwrap().clone();
        assert_eq!(left.shared_sessions, Vec::<std::path::PathBuf>::new());
        assert_eq!(left.shared_conversations(), None);
    });
}

#[test]
fn says_why_a_sync_failed_plainly() {
    let offline = anyhow::Error::from(ureq::Error::HostNotFound).context("listing");
    assert_eq!(
        sync_problem(&offline),
        "Can't reach Google Drive. Pistachio keeps trying."
    );
    let gone = anyhow::Error::from(google::ApiError {
        status: 404,
        reason: "notFound".into(),
        message: "File not found".into(),
    });
    assert!(sync_problem(&gone).starts_with("Google Drive can't find this project."));
}

#[test]
fn tells_drive_the_type() {
    assert_eq!(mime(Path::new("a/B.PNG")), "image/png");
    assert_eq!(mime(Path::new("notes.md")), "text/markdown");
    assert_eq!(mime(Path::new("data")), "application/octet-stream");
}
