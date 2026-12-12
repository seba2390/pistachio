use std::path::{Path, PathBuf};

use gpui_kit::component::{Root, WindowExt as _};
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, Window};
use pi_rpc::protocol::ImageContent;
use pi_sessions::Mode;

use super::render::waiting_line;
use super::{
    AttachedDocument, Attachment, Composer, Dictation, Draft, InlineText, PiSession, Preview,
    prompt,
};
use crate::app::config::AppConfig;
use crate::hosts::{Hosts, HostsHandle};

/// `N` composers (of sessions without a pi) in one window.
fn composers<const N: usize>(
    sessions: [PiSession; N],
    cx: &mut TestAppContext,
) -> ([Entity<Composer>; N], &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        cx.set_global(AppConfig::for_tests("pi".into()));
        cx.set_global(crate::app::settings::AppSettings::default());
        crate::stt::init(cx);
        let hosts = cx.new(|_| Hosts::for_tests(Vec::new()));
        cx.set_global(HostsHandle(hosts));
    });
    let mut built = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let composers = sessions.map(|session| {
            let session = cx.new(|_| session);
            cx.new(|cx| Composer::new(session, window, cx))
        });
        let first = composers[0].clone();
        built = Some(composers);
        Root::new(first, window, cx)
    });
    (built.unwrap(), cx)
}

fn code() -> PiSession {
    PiSession::idle(std::env::temp_dir(), Mode::Code)
}

fn on_host() -> PiSession {
    PiSession::idle_on_host(remote::HostId("box".into()))
}

fn file(path: &Path, inline: Option<&str>) -> Attachment {
    Attachment {
        order: 0,
        path: path.to_path_buf(),
        name: path.to_string_lossy().into_owned().into(),
        preview: Preview::None,
        image: None,
        inline: inline
            .map(|text| InlineText::Document(AttachedDocument::plain(path, text.to_owned()))),
        id: None,
    }
}

fn names(composer: &Entity<Composer>, cx: &VisualTestContext) -> Vec<String> {
    cx.read(|cx| {
        let attachments = &composer.read(cx).attachments;
        attachments.iter().map(|a| a.name.to_string()).collect()
    })
}

fn act<R>(
    composer: &Entity<Composer>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut Composer, &mut Window, &mut gpui_kit::Context<Composer>) -> R,
) -> R {
    let result = cx.update(|window, cx| composer.update(cx, |this, cx| f(this, window, cx)));
    cx.run_until_parked();
    result
}

/// Lets files be read on the background threads.
fn settle(composer: &Entity<Composer>, cx: &mut VisualTestContext) {
    for _ in 0..500 {
        cx.run_until_parked();
        if cx.read(|cx| composer.read(cx).loading.is_empty()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the attachments were not read");
}

#[gpui_kit::test]
fn a_draft_moves_with_its_attachments(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, "text").unwrap();
    let ([from, to], cx) = composers([code(), code()], cx);
    assert!(act(&from, cx, |from, window, cx| from.take_draft(window, cx)).is_empty());
    assert!(!cx.read(|cx| from.read(cx).has_draft(cx)));

    let draft = act(&from, cx, |from, window, cx| {
        from.set_text("fix this ", window, cx);
        from.attach(Attachment {
            order: 0,
            path: "pasted.png".into(),
            name: "pasted.png".into(),
            preview: Preview::None,
            image: Some(ImageContent::new("AAAA", "image/png")),
            inline: None,
            id: None,
        });
        // Still being read when the draft is taken.
        from.attach_paths(vec![path.clone()], cx);
        assert!(from.has_draft(cx));
        from.take_draft(window, cx)
    });
    settle(&from, cx);
    assert!(!cx.read(|cx| from.read(cx).has_draft(cx)));
    assert_eq!(names(&from, cx), [""; 0]);
    assert_eq!(draft.unread, [path]);

    act(&to, cx, |to, window, cx| to.set_draft(draft, window, cx));
    settle(&to, cx);
    assert_eq!(names(&to, cx), ["pasted.png", "notes.txt"]);
    cx.read(|cx| {
        let to = to.read(cx);
        assert_eq!(to.text(cx), "fix this ");
        assert_eq!(to.input.read(cx).cursor(), "fix this ".len());
        assert!(to.attachments[0].image.is_some());
    });
}

#[gpui_kit::test]
fn a_draft_goes_before_what_is_typed_meanwhile(cx: &mut TestAppContext) {
    let ([composer], cx) = composers([code()], cx);
    act(&composer, cx, |composer, window, cx| {
        composer.set_text("later", window, cx);
        composer.set_draft(Draft::for_tests("earlier"), window, cx);
    });
    assert_eq!(cx.read(|cx| composer.read(cx).text(cx)), "earlier\n\nlater");
}

/// What was heard so far is part of the draft.
#[gpui_kit::test]
fn a_draft_includes_the_dictation(cx: &mut TestAppContext) {
    let ([composer], cx) = composers([code()], cx);
    let draft = act(&composer, cx, |composer, window, cx| {
        composer.set_text("Fix", window, cx);
        composer.dictation = Some(Dictation {
            draft: "Fix".into(),
            transcript: "the tests".into(),
        });
        composer.take_draft(window, cx)
    });
    assert_eq!(draft.text(), "Fix the tests");
    assert!(!cx.read(|cx| composer.read(cx).has_draft(cx)));
}

/// Files are referenced or read as the machine the draft moves to needs them.
#[gpui_kit::test]
fn attachments_follow_to_another_machine(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, "text").unwrap();
    let ([local, host], cx) = composers([code(), on_host()], cx);
    let draft = act(&local, cx, |local, window, cx| {
        local.attach(file(&path, None));
        local.take_draft(window, cx)
    });
    act(&host, cx, |host, window, cx| {
        host.set_draft(draft, window, cx);
    });
    settle(&host, cx);
    cx.read(|cx| {
        let attachment = &host.read(cx).attachments[0];
        assert!(
            matches!(&attachment.inline, Some(InlineText::Document(text)) if text.text() == "text")
        );
    });

    // Back, with a file picked on the host, which stays behind.
    let draft = act(&host, cx, |host, window, cx| {
        host.attach(file(&PathBuf::from("/srv/remote.txt"), None));
        host.take_draft(window, cx)
    });
    act(&local, cx, |local, window, cx| {
        local.set_draft(draft, window, cx);
    });
    settle(&local, cx);
    assert_eq!(names(&local, cx), ["notes.txt"]);
    assert!(cx.read(|cx| local.read(cx).attachments[0].inline.is_none()));
    assert_eq!(cx.update(|window, cx| window.notifications(cx).len()), 1);
}

/// A chat whose documents are read by `script` (the app's helper: JSON on stdin and stdout).
#[cfg(unix)]
fn chat<'a>(
    dir: &Path,
    script: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Composer>, &'a mut VisualTestContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let exe = dir.join("app");
    std::fs::write(&exe, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let session = PiSession::idle(std::env::temp_dir(), Mode::Chat);
    let ([composer], cx) = composers([session], cx);
    cx.update(|_, cx| cx.global_mut::<AppConfig>().exe = Some(exe));
    (composer, cx)
}

#[cfg(unix)]
fn remark(composer: &Entity<Composer>, cx: &VisualTestContext) -> Option<&'static str> {
    cx.read(|cx| {
        let composer = composer.read(cx);
        composer.attachments[0].remark(&composer.room(cx)).0
    })
}

/// A card says that a document is read, and Enter waits for it.
#[cfg(unix)]
#[gpui_kit::test]
fn a_document_is_read_before_it_is_sent(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("report.pdf");
    std::fs::write(&pdf, "%PDF-1.4").unwrap();
    let go = dir.path().join("go");
    let reply = r##"{"ok":true,"markdown":"# Hi","parser":"builtin","note":"Docling failed."}"##;
    let script = format!(
        "read line; while ! test -e '{}'; do sleep 0.05; done; echo '{reply}'",
        go.display()
    );
    let (composer, cx) = chat(dir.path(), &script, cx);
    act(&composer, cx, |composer, window, cx| {
        composer.set_text("What is this?", window, cx);
        composer.attach_paths(vec![pdf], cx);
        assert!(composer.is_reading() && composer.has_draft(cx));
    });
    assert!(cx.debug_bounds("reading-attachment").is_some());
    act(&composer, cx, |composer, window, cx| {
        composer.submit(false, window, cx);
    });
    assert_eq!(cx.update(|window, cx| window.notifications(cx).len()), 1);
    assert_eq!(cx.read(|cx| composer.read(cx).text(cx)), "What is this?");

    std::fs::write(go, "").unwrap();
    settle(&composer, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("reading-attachment").is_none());
    assert_eq!(names(&composer, cx), ["report.pdf"]);
    assert_eq!(remark(&composer, cx), Some("Built-in reader"));
    cx.read(|cx| {
        let inline = &composer.read(cx).attachments[0].inline;
        let Some(InlineText::Document(document)) = inline else {
            panic!("not read");
        };
        assert_eq!(document.note(), Some("Docling failed."));
        let room = composer.read(cx).room(cx);
        assert_eq!(document.contents("What is this?", &room), "# Hi");
    });
}

/// Cards stay in the order they were attached in, whatever is read first, and show what is in
/// a file while it is read.
#[cfg(unix)]
#[gpui_kit::test]
fn cards_keep_their_places(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("report.PDF");
    std::fs::write(
        &pdf,
        include_bytes!("../../../../documents/src/check.pdf").as_slice(),
    )
    .unwrap();
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, "two\nlines").unwrap();
    let image = dir.path().join("photo.jpeg");
    std::fs::write(&image, "not really").unwrap();
    let go = dir.path().join("go");
    let reply = r##"{"ok":true,"markdown":"# Hi","parser":"builtin"}"##;
    let script = format!(
        "read line; while ! test -e '{}'; do sleep 0.05; done; echo '{reply}'",
        go.display()
    );
    let (composer, cx) = chat(dir.path(), &script, cx);
    cx.update(|_, cx| {
        cx.global_mut::<AppConfig>().documents_dir = dir.path().join("documents");
    });
    act(&composer, cx, |composer, _, cx| {
        composer.attach_paths(vec![pdf, text, image], cx);
        let reading: Vec<_> = composer.loading.iter().map(|l| l.card().status).collect();
        assert_eq!(reading, ["Reading…"; 3]);
    });
    for _ in 0..500 {
        cx.run_until_parked();
        let shown = cx.read(|cx| {
            let composer = composer.read(cx);
            let page = matches!(
                composer.loading.first().map(|l| &l.preview),
                Some(Preview::Page(_))
            );
            composer.attachments.len() == 2 && (page || !cfg!(target_os = "macos"))
        });
        if shown {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(names(&composer, cx), ["notes.txt", "photo.jpeg"]);
    cx.read(|cx| {
        let reading = &composer.read(cx).loading[0];
        assert_eq!(reading.card().extension.as_deref(), Some(".pdf"));
        assert_eq!(
            matches!(reading.preview, Preview::Page(_)),
            cfg!(target_os = "macos")
        );
    });

    std::fs::write(go, "").unwrap();
    settle(&composer, cx);
    assert_eq!(
        names(&composer, cx),
        ["report.PDF", "notes.txt", "photo.jpeg"]
    );
    cx.read(|cx| {
        let mut room = composer.read(cx).room(cx);
        let attachments = &composer.read(cx).attachments;
        let cards: Vec<_> = attachments
            .iter()
            .map(|attachment| {
                let card = attachment.card(&mut room);
                (card.extension.unwrap().to_string(), card.status.to_string())
            })
            .collect();
        let cards: Vec<_> = cards
            .iter()
            .map(|(extension, status)| (extension.as_str(), status.as_str()))
            .collect();
        assert_eq!(
            cards,
            [(".pdf", "PDF"), (".txt", "Text"), (".jpg", "Image")]
        );
        let shown: Vec<_> = attachments
            .iter()
            .map(|a| a.card(&mut room).can_show)
            .collect();
        assert_eq!(shown, [true, true, true]);
        assert!(matches!(&attachments[1].preview, Preview::Text(text) if text == "two\nlines"));
    });
    // Clicking the picture of the text or the PDF, with nothing else after it, shows it.
    for left in [2, 1] {
        act(&composer, cx, |composer, window, cx| {
            window.close_all_dialogs(cx);
            composer.attachments.truncate(left);
            cx.notify();
        });
        assert!(!cx.update(|window, cx| window.has_active_dialog(cx)));
        let picture = cx.debug_bounds("attachment-picture").unwrap();
        cx.simulate_click(picture.center(), gpui_kit::Modifiers::none());
        assert!(cx.update(|window, cx| window.has_active_dialog(cx)));
    }
}

/// The text of attached files goes along with a message, and comes back as files with it.
#[gpui_kit::test]
fn attached_files_come_and_go_with_their_message(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, "two\nlines").unwrap();
    let session = PiSession::idle(std::env::temp_dir(), Mode::Chat);
    let ([composer], cx) = composers([session], cx);
    cx.update(|_, cx| {
        cx.global_mut::<AppConfig>().documents_dir = dir.path().join("documents");
    });
    act(&composer, cx, |composer, _, cx| {
        composer.attach_paths(vec![path.clone()], cx);
    });
    settle(&composer, cx);
    let send = |cx: &mut VisualTestContext| {
        act(&composer, cx, |composer, window, cx| {
            composer.submit(false, window, cx);
            let session = composer.session.read(cx);
            let (text, _, _) = session.pending_prompts().last().unwrap();
            text.to_owned()
        })
    };
    act(&composer, cx, |composer, window, cx| {
        composer.set_text("What is this?", window, cx);
    });
    let sent = send(cx);
    assert_eq!(names(&composer, cx), [""; 0]);
    let prompt = prompt::split(&sent);
    assert_eq!(prompt.text, "What is this?");
    let (file, block) = &prompt.files[0];
    assert_eq!(file.name, "notes.txt");
    assert!(block.contains("\ntwo\nlines\n"), "{block}");
    assert!(!sent.contains("reader") && !sent.contains(&*path.to_string_lossy()));
    let id = file.id.as_deref().unwrap();
    let documents = dir.path().join("documents");
    assert_eq!(documents::attached::original(&documents, id), Some(path));
    assert_eq!(waiting_line(&sent, 0), "What is this? [+1 file(s)]");
    assert_eq!(waiting_line(block, 2), "[1 file(s), 2 image(s)]");
    assert_eq!(waiting_line("hi", 0), "hi");

    // Given back, with what pi adds about a picture, and sent again.
    act(&composer, cx, |composer, window, cx| {
        let noted = format!("{sent}\n\n[Image: original 9x9, displayed at 3x3. Multiply…]");
        composer.restore(&noted, Vec::new(), true, window, cx);
    });
    assert_eq!(cx.read(|cx| composer.read(cx).text(cx)), "What is this?");
    assert_eq!(names(&composer, cx), ["notes.txt"]);
    cx.read(|cx| {
        let preview = &composer.read(cx).attachments[0].preview;
        assert!(matches!(preview, Preview::Text(text) if text == "two\nlines"));
    });
    let draft = act(&composer, cx, |composer, window, cx| {
        composer.take_draft(window, cx)
    });
    act(&composer, cx, |composer, window, cx| {
        composer.set_draft(draft, window, cx);
    });
    assert_eq!(send(cx), sent);
}

/// A text that is too long says that it is shortened, and is, unless the settings allow more.
#[gpui_kit::test]
fn long_text_is_shortened(cx: &mut TestAppContext) {
    use std::fmt::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("server.log");
    let mut log = String::new();
    for n in 0..20_000 {
        let _ = writeln!(log, "{n} something happened");
    }
    std::fs::write(&path, &log).unwrap();
    let session = PiSession::idle(std::env::temp_dir(), Mode::Chat);
    let ([composer], cx) = composers([session], cx);
    cx.update(|_, cx| {
        cx.global_mut::<AppConfig>().documents_dir = dir.path().join("documents");
    });
    for (limit, short) in [(Some(256 * 1024), true), (Some(1024 * 1024), false)] {
        act(&composer, cx, |composer, window, cx| {
            composer.set_text("What about 12345?", window, cx);
            composer.attach_paths(vec![path.clone()], cx);
            let parsers = crate::pi::document_parsers::document_parsers(cx);
            parsers.update(cx, |parsers, cx| parsers.set_whole_text(limit, cx));
        });
        settle(&composer, cx);
        let status = cx.read(|cx| {
            let composer = composer.read(cx);
            composer.attachments[0].card(&mut composer.room(cx)).status
        });
        assert_eq!(status, if short { "Shortened" } else { "Text" });
        let sent = act(&composer, cx, |composer, window, cx| {
            composer.submit(false, window, cx);
            let session = composer.session.read(cx);
            session.pending_prompts().last().unwrap().0.to_owned()
        });
        assert!(sent.contains("\n12345 something happened\n"));
        assert_eq!(sent.len() > log.len(), !short, "{}", sent.len());
    }
}

/// Pictures that models do not take are converted; the source of a drawing is for Code.
#[gpui_kit::test]
fn other_pictures_are_converted(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let svg = dir.path().join("a.svg");
    let drawing = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\"/>";
    std::fs::write(&svg, drawing).unwrap();
    let bmp = dir.path().join("b.bmp");
    image::RgbaImage::new(2, 2).save(&bmp).unwrap();
    let broken = dir.path().join("c.svg");
    std::fs::write(&broken, "<svg>not closed").unwrap();
    let chat = PiSession::idle(std::env::temp_dir(), Mode::Chat);
    let ([chat, code], cx) = composers([chat, code()], cx);
    let mime = |composer: &Entity<Composer>, cx: &mut VisualTestContext| {
        act(composer, cx, |composer, _, cx| {
            composer.attach_paths(vec![svg.clone(), bmp.clone(), broken.clone()], cx);
        });
        settle(composer, cx);
        cx.read(|cx| {
            let attachments = &composer.read(cx).attachments;
            let image = |a: &Attachment| a.image.as_ref().map(|i| i.mime_type.clone());
            attachments.iter().map(image).collect::<Vec<_>>()
        })
    };
    let png = || Some("image/png".to_owned());
    assert_eq!(mime(&chat, cx), [png(), png(), None]);
    assert_eq!(mime(&code, cx), [None, png(), None]);
    cx.read(|cx| {
        // What cannot be drawn is still text.
        let attachment = &chat.read(cx).attachments[2];
        assert!(matches!(&attachment.inline, Some(InlineText::Document(_))));
        assert!(code.read(cx).attachments[0].inline.is_none());
    });
}

/// Removing a document, or leaving the chat, stops reading it.
#[cfg(unix)]
#[gpui_kit::test]
fn reading_a_document_stops_with_its_card(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("report.pdf");
    std::fs::write(&pdf, "%PDF-1.4").unwrap();
    let stopped = dir.path().join("stopped");
    // Ends with its input, like the real one.
    let script = format!("cat > /dev/null; echo >> '{}'", stopped.display());
    let (composer, cx) = chat(dir.path(), &script, cx);
    for leave in [false, true] {
        act(&composer, cx, |composer, _, cx| {
            composer.attach_paths(vec![pdf.clone()], cx);
        });
        // Until the helper runs.
        std::thread::sleep(std::time::Duration::from_millis(300));
        act(&composer, cx, |composer, window, cx| {
            if leave {
                assert_eq!(
                    composer.take_draft(window, cx).unread,
                    std::slice::from_ref(&pdf)
                );
            } else {
                composer.loading.clear();
            }
        });
        assert!(!cx.read(|cx| composer.read(cx).has_draft(cx)));
        for _ in 0..500 {
            let lines = std::fs::read_to_string(&stopped).unwrap_or_default();
            if lines.lines().count() > usize::from(leave) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let lines = std::fs::read_to_string(&stopped).unwrap();
        assert_eq!(lines.lines().count(), 1 + usize::from(leave));
        cx.run_until_parked();
        assert_eq!(names(&composer, cx), [""; 0]);
    }
}

/// A document that cannot be read says why, and one in a Code session is only named.
#[cfg(unix)]
#[gpui_kit::test]
fn documents_that_are_not_read(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let docx = dir.path().join("letter.docx");
    std::fs::write(&docx, "PK").unwrap();
    let script = r#"echo '{"ok":false,"error":"the file is odd"}'"#;
    let (composer, cx) = chat(dir.path(), script, cx);
    act(&composer, cx, |composer, _, cx| {
        composer.attach_paths(vec![docx], cx);
    });
    settle(&composer, cx);
    assert_eq!(remark(&composer, cx), Some("Not included"));
    cx.read(|cx| {
        let composer = composer.read(cx);
        let (_, why) = composer.attachments[0].remark(&composer.room(cx));
        assert_eq!(why.unwrap(), "It is not included: the file is odd.");
    });
}

#[gpui_kit::test]
fn a_document_in_code_is_a_path(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("report.pdf");
    std::fs::write(&pdf, "%PDF-1.4").unwrap();
    let ([composer], cx) = composers([code()], cx);
    act(&composer, cx, |composer, _, cx| {
        composer.attach_paths(vec![pdf], cx);
        assert!(composer.loading[0]._document.is_none());
    });
    settle(&composer, cx);
    assert!(cx.read(|cx| composer.read(cx).attachments[0].inline.is_none()));
}
