use std::sync::Arc;

use fileshare::store::Store;
use pretty_assertions::assert_eq;

use super::*;

fn key() -> [u8; 32] {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).expect("random");
    key
}

/// A file server on the loopback address and two Pistachios: the owner makes a project,
/// a file syncs up, an invitation lets the other in, and it syncs down there.
#[test]
fn a_project_syncs_through_a_server_of_ones_own() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ann = Arc::new(Client::start_local(key()).expect("client"));
    let bo = Arc::new(Client::start_local(key()).expect("client"));
    let store = Arc::new(Store::open(&dir.path().join("server")).expect("store"));
    store.add_owner(&ann.key()).expect("owner");
    let server = fileshare::client::LocalServer::start(ann.runtime(), store).expect("server");
    ann.remember(server.addr.clone());
    bo.remember(server.addr.clone());
    let host = server.host();

    let ann_share = Fileshare::with_client(ann.clone());
    let shared = create_there(
        &ann_share,
        "Trip",
        "Ann",
        Server {
            host: host.clone(),
            device: "nas".into(),
            ssh: Some("nas".into()),
        },
    )
    .expect("made");
    assert!(shared.is_mine());

    let ann_dir = dir.path().join("ann");
    let artifacts = ann_dir.join("artifacts");
    std::fs::create_dir_all(&artifacts).expect("mkdir");
    std::fs::write(artifacts.join("plan.md"), "# Plan").expect("write");
    let state = ann_dir.join("sync.json");
    let job = |shared, artifacts, state, folder| Job {
        shared,
        artifacts,
        state,
        folder,
        conversations: None,
        who: "Ann",
    };
    let (round, members) =
        sync_one(&ann_share, &job(&shared, &artifacts, &state, &ann_dir)).expect("synced");
    assert_eq!(round.uploaded, 1);
    assert_eq!(members.len(), 1);

    // The invitation, as Ann's invite dialog makes it.
    let remote = HostedRemote {
        client: ann.clone(),
        host: host.clone(),
        project: shared.hosted.as_ref().expect("hosted").project.clone(),
    };
    let Ok(Response::Invited { secret, .. }) = remote.call(&Request::Invite {
        project: remote.project.clone(),
        name: "Bo".into(),
        access: Access::Read,
    }) else {
        panic!("no invitation")
    };
    let url = link(&host, &secret);
    let parsed = fileshare::invite::parse(&url).expect("a link");
    assert!(members_of(&remote).iter().any(|member| !member.joined));

    let bo_share = Fileshare::with_client(bo.clone());
    let bo_shared = redeem(&bo_share, &parsed, "Bo").expect("joined");
    assert_eq!(bo_shared.owner, ann.key());
    assert!(!bo_shared.can_write(""));
    let bo_dir = dir.path().join("bo");
    let (bo_artifacts, bo_state) = (bo_dir.join("artifacts"), bo_dir.join("sync.json"));
    let (round, members) = sync_one(
        &bo_share,
        &job(&bo_shared, &bo_artifacts, &bo_state, &bo_dir),
    )
    .expect("synced");
    assert_eq!(round.downloaded, 1);
    assert_eq!(
        std::fs::read_to_string(bo_artifacts.join("plan.md")).expect("read"),
        "# Plan"
    );
    let names: Vec<&str> = members.iter().map(|member| member.name.as_str()).collect();
    assert_eq!(names, ["Ann", "Bo"]);
    // A reader's own files stay here.
    std::fs::write(bo_artifacts.join("mine.txt"), "mine").expect("write");
    let (round, _) = sync_one(
        &bo_share,
        &job(&bo_shared, &bo_artifacts, &bo_state, &bo_dir),
    )
    .expect("synced");
    assert_eq!(round.uploaded, 0);

    ann.close();
    bo.close();
    server.stop(ann.runtime());
}

fn members_of(remote: &HostedRemote) -> Vec<Member> {
    members(remote).expect("members")
}
