use super::scan::{
    PROJECT_SCAN, find_skills, only_on_request, parse_scan, scan_project, write_trust,
};
use super::{PiPlace, Scope, Selection, SkillsView, TEMPLATE};
use std::fs;

#[test]
fn scan_finds_project_skills_and_trust_needs() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let home = root.join("home");
    let repo = root.join("repo");
    let cwd = repo.join("sub");
    for dir in [
        cwd.join(".pi/skills/one"),
        repo.join(".agents/skills/two"),
        repo.join(".agents/skills/node_modules/x"),
        home.join(".agents/skills/mine"),
        root.join(".agents/skills/outside"),
    ] {
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: n\ndescription: In {}\n---\n", dir.display()),
        )
        .unwrap();
    }
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success()
    );
    let place = PiPlace::Local {
        agent_dir: root.join("agent"),
    };
    let stdout = place
        .run_script(
            PROJECT_SCAN,
            &[cwd.to_str().unwrap(), home.to_str().unwrap()],
            None,
        )
        .unwrap();
    let scan = parse_scan(&stdout);
    assert_eq!(scan.cwd, cwd.to_str().unwrap());
    assert!(scan.needs_trust);
    let paths: Vec<&str> = scan.skills.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            cwd.join(".pi/skills/one/SKILL.md").to_str().unwrap(),
            repo.join(".agents/skills/two/SKILL.md").to_str().unwrap(),
        ],
        "stops at the repository root and skips node_modules"
    );
    assert!(
        scan.skills[0]
            .1
            .description
            .as_deref()
            .unwrap()
            .starts_with("In ")
    );

    // Outside a repository pi looks in every parent, like this scan.
    let plain = root.join("plain");
    fs::create_dir_all(&plain).unwrap();
    let stdout = place
        .run_script(
            PROJECT_SCAN,
            &[plain.to_str().unwrap(), home.to_str().unwrap()],
            None,
        )
        .unwrap();
    let scan = parse_scan(&stdout);
    let paths: Vec<&str> = scan.skills.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [root
            .join(".agents/skills/outside/SKILL.md")
            .to_str()
            .unwrap()]
    );

    // A folder with nothing of the kind anywhere above it needs no trust.
    let lone = tempfile::tempdir().unwrap();
    let stdout = place
        .run_script(
            PROJECT_SCAN,
            &[lone.path().to_str().unwrap(), home.to_str().unwrap()],
            None,
        )
        .unwrap();
    let scan = parse_scan(&stdout);
    assert!(!scan.needs_trust || !scan.skills.is_empty());
}

#[test]
fn skills_only_loaded_on_request_are_found() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, on_request: bool| {
        let path = dir.path().join(name);
        let text = pi_config::skills::render_skill(name, "Does it.", on_request, "Body.");
        fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let (by_itself, asked) = (file("by-itself", false), file("it's asked for", true));
    let missing = dir.path().join("missing").to_str().unwrap().to_owned();
    let place = PiPlace::Local {
        agent_dir: dir.path().into(),
    };
    let found = only_on_request(&place, vec![by_itself, missing, asked.clone()]).unwrap();
    assert_eq!(found.into_iter().collect::<Vec<_>>(), [asked]);
    assert!(only_on_request(&place, Vec::new()).unwrap().is_empty());
}

/// On the welcome screen no pi reports any skills; those that come with the app are listed
/// all the same, and can be read. On a host they are not: pi there does not get them.
#[gpui_kit::test]
fn built_in_skills_are_listed_before_pi_runs(cx: &mut gpui_kit::TestAppContext) {
    use crate::app::config::AppConfig;
    use crate::chat::session::PiSession;
    use gpui_kit::AppContext as _;

    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("skills/add-skill/SKILL.md");
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        let mut config = AppConfig::for_tests("pi".into());
        config.builtin_skills_dir = dir.path().join("skills");
        cx.set_global(config);
        let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
        cx.set_global(crate::hosts::HostsHandle(hosts));
    });
    let project = dir.path().to_path_buf();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let session = cx.new(|_| PiSession::idle(project, pi_sessions::Mode::Code));
        SkillsView::new(session, window, cx)
    });
    let entries = cx.read(|cx| view.read(cx).entries(cx));
    let shown: Vec<_> = entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.scope, entry.loaded))
        .collect();
    assert_eq!(shown, [("add-skill", Scope::BuiltIn, true)]);
    assert!(entries[0].description.starts_with("Create a new pi skill"));
    assert!(!entries[0].on_request);

    // Its card opens it, though no session has written it yet.
    assert!(!path.exists());
    view.update(cx, |view, _| {
        view.place = Some(PiPlace::Local {
            agent_dir: dir.path().into(),
        });
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let card = cx.debug_bounds("skill:add-skill").unwrap();
    assert!(
        card.size.height > gpui_kit::px(60.),
        "two lines of description"
    );
    cx.simulate_click(card.center(), gpui_kit::Modifiers::default());
    let selected = cx.read(|cx| view.read(cx).selection.clone());
    assert_eq!(selected, Selection::Skill(entries[0].path.clone()));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while cx.read(|cx| view.read(cx).loaded_text.is_none()) {
        assert!(std::time::Instant::now() < deadline, "it was not read");
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    let text = cx.read(|cx| view.read(cx).loaded_text.clone()).unwrap();
    assert!(text.unwrap().contains("# Adding a skill"));
    assert!(path.exists());

    let host = remote::HostId("box".into());
    let on_host = cx.new(|_| PiSession::idle_on_host(host));
    view.update(cx, |view, cx| view.set_session(on_host, cx));
    assert_eq!(cx.read(|cx| view.read(cx).entries(cx)), []);
}

/// The page in a window of 1100px, over a session without a pi.
fn page<'a>(
    dir: &std::path::Path,
    cx: &'a mut gpui_kit::TestAppContext,
) -> (
    gpui_kit::Entity<SkillsView>,
    &'a mut gpui_kit::VisualTestContext,
) {
    use gpui_kit::AppContext as _;
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        cx.set_reduce_motion(true);
        let mut config = crate::app::config::AppConfig::for_tests("pi".into());
        config.builtin_skills_dir = dir.join("built-in");
        cx.set_global(config);
        let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
        cx.set_global(crate::hosts::HostsHandle(hosts));
    });
    let project = dir.to_path_buf();
    let mut page = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let session =
            cx.new(|_| crate::chat::session::PiSession::idle(project, pi_sessions::Mode::Code));
        let view = cx.new(|cx| SkillsView::new(session, window, cx));
        page = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let page = page.unwrap();
    page.update(cx, |page, _| {
        page.place = Some(PiPlace::Local {
            agent_dir: dir.into(),
        });
    });
    page.update(cx, |page, cx| page.rescan(cx));
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1100.), gpui_kit::px(700.)));
    settle(cx);
    (page, cx)
}

/// Draws until nothing changes (the panels' widths, then how many cards fit).
fn settle(cx: &mut gpui_kit::VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
}

fn select(
    page: &gpui_kit::Entity<SkillsView>,
    selection: Selection,
    cx: &mut gpui_kit::VisualTestContext,
) {
    cx.update(|window, cx| {
        page.update(cx, |page, cx| page.select(selection, window, cx));
    });
    settle(cx);
}

/// Opens the skill file at `path` and waits until it is shown.
fn open(
    page: &gpui_kit::Entity<SkillsView>,
    path: &std::path::Path,
    cx: &mut gpui_kit::VisualTestContext,
) {
    select(page, Selection::Skill(path.to_str().unwrap().into()), cx);
    wait_for(cx, |cx| page.read(cx).loaded_text.is_some());
}

fn wait_for(cx: &mut gpui_kit::VisualTestContext, done: impl Fn(&gpui_kit::App) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !cx.read(&done) {
        assert!(std::time::Instant::now() < deadline, "nothing happened");
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    settle(cx);
}

/// The skills have the whole page until one is opened or added, which then gets most of it.
#[gpui_kit::test]
fn what_is_open_gets_the_space(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (page, cx) = page(dir.path(), cx);
    let widths = |cx: &mut gpui_kit::VisualTestContext| {
        ["skills-panel", "skill-detail"]
            .map(|name| f32::from(cx.debug_bounds(name).unwrap().size.width))
    };
    let [list, detail] = widths(cx);
    assert!(list > 1090. && detail < 1., "{list} {detail}");

    // Three equal libraries, and "+" centered below them.
    let panels = ["Comes with Pistachio", "Your library", "Folder libraries"].map(|title| {
        cx.debug_bounds(Box::leak(format!("library:{title}").into_boxed_str()))
            .unwrap()
    });
    assert!(panels.windows(2).all(|pair| {
        pair[0].right() < pair[1].left()
            && (pair[0].size.width - pair[1].size.width).abs() < gpui_kit::px(1.)
            && pair[0].size.height == pair[1].size.height
    }));
    let add = cx.debug_bounds("add-skill-button").unwrap();
    assert!(add.top() >= panels[1].bottom());
    assert!((add.center().x - panels[1].center().x).abs() < gpui_kit::px(1.));
    // The one that comes with the app is in the first.
    let card = cx.debug_bounds("skill:add-skill").unwrap();
    assert!(panels[0].contains(&card.center()));
    cx.simulate_click(add.center(), gpui_kit::Modifiers::default());
    settle(cx);
    assert_eq!(
        cx.read(|cx| page.read(cx).selection.clone()),
        Selection::New
    );
    let [list, detail] = widths(cx);
    assert!(list < 300. && detail > 800., "{list} {detail}");

    select(&page, Selection::None, cx);
    let [list, detail] = widths(cx);
    assert!(list > 1090. && detail < 1., "{list} {detail}");
}

/// A new skill is for every project, or for one that is chosen; the session's comes first.
#[gpui_kit::test]
fn a_new_skill_can_be_for_a_chosen_project(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let project = root.join("project");
    fs::create_dir(&project).unwrap();
    let (page, cx) = page(&root, cx);
    cx.update(|_, cx| {
        cx.set_global(crate::app::config::RecentFolders(vec![project.clone()]));
    });
    let project = project.to_str().unwrap().to_owned();
    select(&page, Selection::New, cx);
    cx.read(|cx| {
        let page = page.read(cx);
        // No session is open, so there is no project yet.
        assert_eq!(page.chosen_project(cx), None);
        assert_eq!(page.projects(cx), std::slice::from_ref(&project));
    });
    let create = |cx: &mut gpui_kit::VisualTestContext| {
        cx.update(|window, cx| {
            page.update(cx, |page, cx| {
                for (input, text) in [(&page.name, "my-skill"), (&page.description, "Does it.")] {
                    input.update(cx, |input, cx| input.set_value(text, window, cx));
                }
                page.instructions
                    .update(cx, |editor, cx| editor.set_value("Do it.", window, cx));
                page.create(cx);
            });
        });
    };
    page.update(cx, |page, _| page.new_scope = super::NewScope::Project);
    create(cx);
    let error = cx.read(|cx| page.read(cx).form_error.clone());
    assert!(error.unwrap().contains("Choose the folder"));

    // Chosen from the menu of the "One folder" card.
    page.update(cx, |page, _| page.new_scope = super::NewScope::Personal);
    settle(cx);
    let card = cx.debug_bounds("scope-project").unwrap();
    cx.simulate_click(card.center(), gpui_kit::Modifiers::default());
    settle(cx);
    let item = cx
        .debug_bounds("project:project")
        .expect("the menu lists it");
    cx.simulate_click(item.center(), gpui_kit::Modifiers::default());
    settle(cx);
    cx.read(|cx| {
        let page = page.read(cx);
        assert_eq!(page.chosen_project(cx).as_deref(), Some(project.as_str()));
        assert_eq!(page.new_scope, super::NewScope::Project);
    });
    create(cx);
    wait_for(cx, |cx| page.read(cx).loaded_text.is_some());
    let file = std::path::Path::new(&project).join(".pi/skills/my-skill/SKILL.md");
    assert!(file.exists());
    // It says where pi loads it, and the project is trusted, as asked.
    let notice = cx.read(|cx| page.read(cx).notice.clone());
    assert!(notice.unwrap().contains("project"));
    let trust = fs::read_to_string(root.join("trust.json")).unwrap();
    assert!(trust.contains(&project), "{trust}");
}

/// A new skill starts with a template, which has to be written over, and is kept while the
/// form is closed.
#[gpui_kit::test]
fn a_new_skill_starts_with_a_template(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (page, cx) = page(dir.path(), cx);
    let set = |text: &str, cx: &mut gpui_kit::VisualTestContext| {
        cx.update(|window, cx| {
            page.update(cx, |page, cx| {
                let text = text.to_owned();
                page.instructions
                    .update(cx, |editor, cx| editor.set_value(text, window, cx));
            });
        });
    };
    let instructions = |cx: &gpui_kit::VisualTestContext| {
        cx.read(|cx| page.read(cx).instructions.read(cx).value())
    };
    select(&page, Selection::New, cx);
    assert_eq!(instructions(cx).trim(), TEMPLATE.trim());
    cx.update(|window, cx| {
        page.update(cx, |page, cx| {
            for (input, text) in [(&page.name, "my-skill"), (&page.description, "Does it.")] {
                input.update(cx, |input, cx| input.set_value(text, window, cx));
            }
            page.create(cx);
        });
    });
    settle(cx);
    let error = cx.read(|cx| page.read(cx).form_error.clone());
    assert!(error.unwrap().contains("still the template"));

    set("Do the thing.", cx);
    select(&page, Selection::None, cx);
    select(&page, Selection::New, cx);
    assert_eq!(instructions(cx).trim(), "Do the thing.");

    // Created, it opens, and the next one starts over.
    page.update(cx, |page, cx| page.create(cx));
    let file = dir.path().join("skills/my-skill/SKILL.md");
    wait_for(cx, |cx| page.read(cx).loaded_text.is_some());
    assert!(fs::read_to_string(&file).unwrap().contains("Do the thing."));
    let opened = Selection::Skill(file.to_str().unwrap().into());
    assert_eq!(cx.read(|cx| page.read(cx).selection.clone()), opened);
    select(&page, Selection::New, cx);
    assert_eq!(instructions(cx).trim(), TEMPLATE.trim());
    assert!(cx.read(|cx| page.read(cx).name.read(cx).value().is_empty()));
}

/// A skill opens with its text whichever window is active. What was changed is not lost by
/// opening something else, and can be discarded or saved.
#[gpui_kit::test]
fn changes_are_kept_until_saved_or_discarded(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("SKILL.md");
    let text = pi_config::skills::render_skill("one", "Does it.", false, "Body.");
    fs::write(&file, &text).unwrap();
    let (page, cx) = page(dir.path(), cx);
    open(&page, &file, cx);
    let shown =
        |cx: &gpui_kit::VisualTestContext| cx.read(|cx| page.read(cx).editor.read(cx).value());
    let changed = |cx: &gpui_kit::VisualTestContext| cx.read(|cx| page.read(cx).is_changed(cx));
    assert_eq!(shown(cx), text);
    assert!(!changed(cx));

    let edit = |cx: &mut gpui_kit::VisualTestContext| {
        let text = format!("{text}More.\n");
        cx.update(|window, cx| {
            page.update(cx, |page, cx| {
                page.editor
                    .update(cx, |editor, cx| editor.set_value(text, window, cx));
            });
        });
        settle(cx);
    };
    edit(cx);
    assert!(changed(cx));
    select(&page, Selection::New, cx);
    let here = Selection::Skill(file.to_str().unwrap().into());
    assert_eq!(cx.read(|cx| page.read(cx).selection.clone()), here);
    let error = cx.read(|cx| page.read(cx).detail_error.clone());
    assert!(error.unwrap().contains("Save or discard"));

    cx.update(|window, cx| {
        page.update(cx, |page, cx| page.discard_changes(window, cx));
    });
    settle(cx);
    assert_eq!(shown(cx), text);
    assert!(!changed(cx));

    edit(cx);
    page.update(cx, |page, cx| {
        page.save_skill(file.to_str().unwrap().into(), cx);
    });
    wait_for(cx, |cx| !page.read(cx).busy);
    assert!(fs::read_to_string(&file).unwrap().ends_with("More.\n"));
    assert!(!changed(cx));
    select(&page, Selection::None, cx);
    assert_eq!(
        cx.read(|cx| page.read(cx).selection.clone()),
        Selection::None
    );
}

/// The libraries are known without pi: the user's own skills, and each project's.
#[test]
fn skills_are_found_in_every_library() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let home = root.join("home");
    let (one, two) = (root.join("one"), root.join("it's two"));
    for (dir, name) in [
        (root.join("agent/skills/notes"), "notes"),
        (home.join(".agents/skills/shared"), "shared"),
        (one.join(".pi/skills/guide"), "guide"),
        (one.join(".agents/skills/more"), "more"),
        (two.join(".pi/skills/plots"), "plots"),
        (two.join(".pi/skills/node_modules/x"), "x"),
    ] {
        fs::create_dir_all(&dir).unwrap();
        let text = pi_config::skills::render_skill(name, "Does it.", name == "plots", "B");
        fs::write(dir.join("SKILL.md"), text).unwrap();
    }
    let place = PiPlace::Local {
        agent_dir: root.join("agent"),
    };
    let text = |path: &std::path::Path| path.to_str().unwrap().to_owned();
    let projects = [
        text(&one),
        text(&two),
        text(&home),
        text(&root.join("gone")),
    ];
    let found = find_skills(&place, home.to_str(), &projects).unwrap();
    let mut shown: Vec<_> = found
        .iter()
        .map(|found| {
            (
                found.name(),
                found.project.clone(),
                found.front.only_on_request,
            )
        })
        .collect();
    shown.sort();
    assert_eq!(
        shown,
        [
            ("guide".into(), Some(text(&one)), false),
            ("more".into(), Some(text(&one)), false),
            ("notes".into(), None, false),
            ("plots".into(), Some(text(&two)), true),
            ("shared".into(), None, false),
        ]
    );
}

/// With real pi (`pi` on PATH): a personal and a project skill written the way the page
/// writes them are not loaded by a running pi, but after trusting the project (as the page
/// does) and restarting pi, both are, with their files and scopes, and the page lists them.
/// `cargo test -p pistachio -- --ignored skills_load_after_restart`
#[cfg(unix)]
#[gpui_kit::test]
#[ignore = "needs pi on PATH"]
async fn skills_load_after_restart(cx: &mut gpui_kit::TestAppContext) {
    use crate::app::config::AppConfig;
    use crate::chat::session::{Lifecycle, PiSession};
    use gpui_kit::AppContext as _;
    use std::time::{Duration, Instant};

    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let agent = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let project = project.path().canonicalize().unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&project)
            .status()
            .unwrap()
            .success()
    );
    let mut config = AppConfig::for_tests("pi".into());
    config.child_env = vec![("PI_CODING_AGENT_DIR".into(), agent.path().into())].into();
    cx.update(|cx| cx.set_global(config));
    let place = PiPlace::Local {
        agent_dir: agent.path().into(),
    };

    async fn ready(session: &gpui_kit::Entity<PiSession>, cx: &mut gpui_kit::TestAppContext) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while cx.read(|cx| session.read(cx).lifecycle() == &Lifecycle::Starting)
            || cx.read(|cx| session.read(cx).commands().is_empty())
        {
            assert!(Instant::now() < deadline, "pi did not start");
            cx.background_executor
                .timer(Duration::from_millis(50))
                .await;
        }
    }
    let skill_names = |session: &gpui_kit::Entity<PiSession>, cx: &mut gpui_kit::TestAppContext| {
        cx.read(|cx| {
            let mut names: Vec<(String, String)> = session
                .read(cx)
                .commands()
                .iter()
                .filter(|command| command.source == "skill" && command.name != "skill:add-skill")
                .map(|command| {
                    (
                        command.name.clone(),
                        command.source_info.clone().unwrap_or_default().scope,
                    )
                })
                .collect();
            names.sort();
            names
        })
    };

    let personal = place.agent_path("skills/release-notes/SKILL.md");
    let project_skill = format!("{}/.pi/skills/repo-guide/SKILL.md", project.display());
    let first = cx.new(|cx| PiSession::new(project.clone(), None, None, cx));
    ready(&first, cx).await;
    assert_eq!(skill_names(&first, cx), Vec::<(String, String)>::new());

    place
        .write(
            &personal,
            &pi_config::skills::render_skill(
                "release-notes",
                "Write release notes. Use when preparing a release.",
                false,
                "Read git log.",
            ),
            false,
        )
        .unwrap();
    place
        .write(
            &project_skill,
            &pi_config::skills::render_skill(
                "repo-guide",
                "How this repository works. Use for any change here.",
                true,
                "",
            ),
            false,
        )
        .unwrap();
    // Before trusting: a restarted pi loads the personal skill only.
    drop(first);
    let second = cx.new(|cx| PiSession::new(project.clone(), None, None, cx));
    ready(&second, cx).await;
    assert_eq!(
        skill_names(&second, cx),
        [("skill:release-notes".to_owned(), "user".to_owned())]
    );
    let scan = scan_project(&place, project.to_str().unwrap()).unwrap();
    assert!(scan.needs_trust);
    assert!(!scan.trust.as_ref().unwrap().is_trusted());
    assert_eq!(scan.skills.len(), 1);

    write_trust(&place, &scan.cwd, Some(true)).unwrap();
    drop(second);
    let third = cx.new(|cx| PiSession::new(project.clone(), None, None, cx));
    ready(&third, cx).await;
    assert_eq!(
        skill_names(&third, cx),
        [
            ("skill:release-notes".to_owned(), "user".to_owned()),
            ("skill:repo-guide".to_owned(), "project".to_owned()),
        ]
    );
    let paths: Vec<String> = cx.read(|cx| {
        third
            .read(cx)
            .commands()
            .iter()
            .filter_map(|command| Some(command.source_info.clone()?.path))
            .collect()
    });
    assert!(
        paths.contains(&personal) && paths.contains(&project_skill),
        "{paths:?}"
    );

    // The page lists both as loaded, and the one that comes with the app.
    let (view, cx) = cx.add_window_view(|window, cx| SkillsView::new(third.clone(), window, cx));
    let entries = cx.read(|cx| view.read(cx).entries(cx));
    let shown: Vec<(&str, bool)> = entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.loaded))
        .collect();
    assert_eq!(
        shown,
        [
            ("repo-guide", true),
            ("release-notes", true),
            ("add-skill", true)
        ]
    );
}

/// The scan, skill files and trust writes over SSH, in a scratch folder on the host (not
/// its real pi settings). `PISTACHIO_SSH_TEST_HOST=<alias> cargo test -p pistachio -- --ignored skills_over_ssh`
#[test]
#[ignore = "needs PISTACHIO_SSH_TEST_HOST"]
fn skills_over_ssh() {
    let Ok(alias) = std::env::var("PISTACHIO_SSH_TEST_HOST") else {
        return;
    };
    let ssh = std::sync::Arc::new(remote::Ssh::new(remote::Target::Alias {
        alias: alias.clone(),
    }));
    ssh.connect(false).unwrap();
    let root = ssh
        .exec("d=$(mktemp -d /tmp/pistachio-skills.XXXXXX) && cd \"$d\" && mkdir proj && (cd proj && git init -q) && pwd -P")
        .unwrap()
        .trim()
        .to_owned();
    let place = PiPlace::Remote {
        label: alias,
        ssh: ssh.clone(),
        agent_dir: format!("{root}/agent"),
        home: format!("{root}/home"),
    };
    let result = std::panic::catch_unwind(|| {
        let cwd = format!("{root}/proj");
        let skill = format!("{cwd}/.pi/skills/repo-guide/SKILL.md");
        place
            .write(
                &skill,
                &pi_config::skills::render_skill("repo-guide", "Guide. Use here.", false, ""),
                false,
            )
            .unwrap();
        let scan = scan_project(&place, &cwd).unwrap();
        assert_eq!(scan.cwd, cwd);
        assert!(scan.needs_trust);
        assert!(!scan.trust.as_ref().unwrap().is_trusted());
        assert_eq!(scan.skills[0].0, skill);
        assert_eq!(scan.skills[0].1.name.as_deref(), Some("repo-guide"));
        write_trust(&place, &cwd, Some(true)).unwrap();
        assert!(
            scan_project(&place, &cwd)
                .unwrap()
                .trust
                .unwrap()
                .is_trusted()
        );
        place
            .trash(&format!("{cwd}/.pi/skills/repo-guide"))
            .unwrap();
        assert_eq!(scan_project(&place, &cwd).unwrap().skills.len(), 0);
    });
    let _ = ssh.exec(&format!("rm -rf {}", remote::sh_quote(&root)));
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn trust_round_trip_through_the_store() {
    let root = tempfile::tempdir().unwrap();
    let place = PiPlace::Local {
        agent_dir: root.path().join("agent"),
    };
    write_trust(&place, "/srv/app", Some(true)).unwrap();
    write_trust(&place, "/other", Some(false)).unwrap();
    let text = fs::read_to_string(root.path().join("agent/trust.json")).unwrap();
    assert_eq!(text, "{\n  \"/other\": false,\n  \"/srv/app\": true\n}\n");
    assert!(!root.path().join("agent/trust.json.lock").exists());
    let scan = scan_project(&place, "/srv/app/sub").unwrap();
    assert!(scan.trust.unwrap().is_trusted());
}
