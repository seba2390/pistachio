use std::path::PathBuf;

#[test]
fn a_missing_folder_is_named_instead_of_pi() {
    let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
    let gone = pi_rpc::SpawnOptions::new("/no/such/pistachio/folder");
    let message = super::start_error(&gone, &missing);
    assert!(message.contains("/no/such/pistachio/folder"), "{message}");
    assert!(message.contains("no longer exists"), "{message}");
    assert!(!message.contains("PATH"), "{message}");

    let here = pi_rpc::SpawnOptions::new(std::env::temp_dir());
    assert!(super::start_error(&here, &missing).contains("Is pi installed"));
}

#[test]
fn fork_entries_match_from_the_end() {
    let message = |id: &str, text: &str| pi_rpc::protocol::ForkMessage {
        entry_id: id.into(),
        text: text.into(),
    };
    // pi still lists a prompt from before a compaction that the transcript no longer has.
    let messages = [
        message("e0", "old"),
        message("e1", "first"),
        message("e2", "second"),
    ];
    assert_eq!(
        super::branches::fork_entry(&messages, 0, "second").as_deref(),
        Some("e2")
    );
    assert_eq!(
        super::branches::fork_entry(&messages, 1, " first\n").as_deref(),
        Some("e1")
    );
    assert_eq!(super::branches::fork_entry(&messages, 1, "other"), None);
    assert_eq!(super::branches::fork_entry(&messages, 3, "x"), None);
}

/// The optional Code tools turned on reach pi as additions to its defaults; others are not
/// passed.
#[test]
fn optional_code_tools_are_added_to_pis_defaults() {
    let mut options = pi_rpc::SpawnOptions::new("/tmp");
    super::optional_tool_args(&[], &mut options);
    assert!(options.extra_args.is_empty(), "nothing when none are on");
    let tools = ["grep", "codemode", "rm-rf-tool", "monitor"].map(str::to_owned);
    super::optional_tool_args(&tools, &mut options);
    let added = if sandbox::monitor::SUPPORTED {
        "+grep,+codemode,+monitor"
    } else {
        "+grep,+codemode"
    };
    assert_eq!(
        options.extra_args,
        [
            std::ffi::OsString::from("--tools"),
            std::ffi::OsString::from(added)
        ]
    );
}

/// The tools pi is told to add (`--tools +a,+b`), and the image tool's switch for Code.
fn added_tools(options: &pi_rpc::SpawnOptions) -> (Vec<String>, Option<String>) {
    let args: Vec<String> = options
        .extra_args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let added = args
        .windows(2)
        .filter(|pair| pair[0] == "--tools" && pair[1].starts_with('+'))
        .flat_map(|pair| {
            pair[1]
                .split(',')
                .map(|tool| tool[1..].to_owned())
                .collect::<Vec<_>>()
        })
        .collect();
    let images = options
        .env
        .iter()
        .find(|(name, _)| name == image_gen::CODE_ENV)
        .map(|(_, value)| value.to_string_lossy().into_owned());
    (added, images)
}

/// Every switch of Settings → Tools, on and off, in chats and Code sessions: Code sessions get
/// exactly the optional tools that are on (the image tool by its own switch too, the bug of
/// 0.7.6), chats none of them and always the same tools, and the Tools page's probe what
/// sessions get.
#[test]
fn each_tool_switch_reaches_the_sessions_it_is_for() {
    use super::{Mode, ToolSwitches, probe_options, session_options};
    let config = AppConfig::for_tests("pi".into());
    let project = std::env::temp_dir().join("some-project");
    let chat_dir = config.chat_dir.clone();
    let (plain_chat, _) = super::spawn_options(&config, &chat_dir, None, None, &[]);
    for tool in pi_config::tools::OPTIONAL_CODE_TOOLS {
        for on in [false, true] {
            let switches = ToolSwitches {
                code_tools: if on { vec![tool.to_owned()] } else { vec![] },
                help_tool: true,
            };
            let offered = on && (tool != sandbox::monitor::TOOL || sandbox::monitor::SUPPORTED);

            let (code, mode) = session_options(&config, &project, None, None, &[], &switches);
            assert_eq!(mode, Mode::Code);
            let (added, images) = added_tools(&code);
            assert_eq!(added.contains(&tool.to_owned()), offered, "{tool} {on}");
            assert_eq!(added.len(), usize::from(offered), "{tool} {on}: {added:?}");
            let images_on = on && tool == image_gen::TOOL;
            assert_eq!(
                images.as_deref(),
                Some(if images_on { "on" } else { "off" })
            );

            let (chat, mode) = session_options(&config, &chat_dir, None, None, &[], &switches);
            assert_eq!(mode, Mode::Chat);
            assert_eq!(chat.extra_args, plain_chat.extra_args, "{tool} {on}");
            assert_eq!(added_tools(&chat), (vec![], None), "{tool} {on}");

            let mut probe = probe_options(&config, Mode::Code);
            switches.apply(Mode::Code, &mut probe);
            assert_eq!(added_tools(&probe), added_tools(&code), "{tool} {on}");
        }
    }
}

/// `request_user_help` is off only when switched off, and only Code sessions hear of it.
#[test]
fn the_help_switch_reaches_code_sessions() {
    use super::{ToolSwitches, session_options};
    let config = AppConfig::for_tests("pi".into());
    let project = std::env::temp_dir().join("some-project");
    let off = (sandbox::help::ENV.into(), "off".into());
    for help_tool in [true, false] {
        let switches = ToolSwitches {
            code_tools: vec![],
            help_tool,
        };
        let (code, _) = session_options(&config, &project, None, None, &[], &switches);
        assert_eq!(code.env.contains(&off), !help_tool);
        let (chat, _) = session_options(
            &config,
            &config.chat_dir.clone(),
            None,
            None,
            &[],
            &switches,
        );
        assert!(!chat.env.contains(&off));
    }
}

/// Every local pi learns where the text written for the model in Settings → Tools is.
#[test]
fn local_sessions_get_the_tool_texts() {
    let config = AppConfig::for_tests("pi".into());
    let (options, _) = super::spawn_options(&config, &config.chat_dir, None, None, &[]);
    let texts = config.tools_dir.join(pi_config::tools::TEXTS_FILE);
    assert!(
        options
            .env
            .contains(&(pi_config::tools::TEXTS_ENV.into(), texts.into()))
    );
}

/// A resumed chat's web search mode, read from its file like the extension reads it.
#[test]
fn exports_are_named_after_the_chat() {
    assert_eq!(
        super::branches::export_name(Some("Oppenheimer facts")),
        "Oppenheimer facts"
    );
    assert_eq!(super::branches::export_name(Some("a/b: c?")), "a-b- c");
    assert_eq!(super::branches::export_name(Some("..")), "Chat");
    assert_eq!(super::branches::export_name(None), "Chat");
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        super::branches::free_name(dir.path(), "x"),
        dir.path().join("x.html")
    );
    std::fs::write(dir.path().join("x.html"), "").unwrap();
    assert_eq!(
        super::branches::free_name(dir.path(), "x"),
        dir.path().join("x 2.html")
    );
}

#[test]
fn web_status_follows_the_extension() {
    use serde_json::json;
    use std::collections::BTreeMap;
    let (mode, effort) = (deepsearch::STATUS_KEY, deepsearch::EFFORT_KEY);
    let defaults = BTreeMap::from([(mode.to_owned(), "search".to_owned())]);
    assert_eq!(
        super::web::web_status(&[], &defaults),
        defaults,
        "the default mode"
    );
    assert_eq!(
        super::web::web_status(&[json!({"mode": "off", "effort": "max"})], &defaults),
        BTreeMap::new()
    );
    assert_eq!(
        super::web::web_status(
            &[
                json!({"mode": "deep", "effort": "max"}),
                json!({"effort": "light"})
            ],
            &BTreeMap::new()
        ),
        BTreeMap::from([
            (mode.to_owned(), "deep".to_owned()),
            (effort.to_owned(), "light".to_owned())
        ])
    );
    // Chats from before the modes stored `enabled`.
    assert_eq!(
        super::web::web_status(&[json!({"enabled": true})], &BTreeMap::new()),
        BTreeMap::from([
            (mode.to_owned(), "deep".to_owned()),
            (effort.to_owned(), "standard".to_owned())
        ])
    );
}

#[test]
fn chat_sessions_launch_with_only_web_and_python_tools() {
    let config = AppConfig::for_tests("pi".into());
    let (chat, mode) = super::spawn_options(&config, &config.chat_dir.clone(), None, None, &[]);
    assert_eq!(mode, super::Mode::Chat);
    let extension = config.deepsearch_dir.join("extension.ts");
    let python = config.python_dir.join("extension.ts");
    assert_eq!(
        chat.extra_args,
        [
            "--tools".into(),
            "web_search,web_fetch,python,generate_image,mcp__*".into(),
            "--no-mcp".into(),
            "--extension".into(),
            std::ffi::OsString::from(&extension),
            "--extension".into(),
            std::ffi::OsString::from(&python),
            "--extension".into(),
            config.images_dir.join("extension.ts").into(),
            "--extension".into(),
            config.mcp_dir.join("extension.ts").into(),
        ]
    );
    assert!(
        chat.env
            .contains(&(mcp_servers::MODE_ENV.into(), "chat".into()))
    );
    assert!(
        chat.env
            .contains(&(image_gen::MODE_ENV.into(), "chat".into()))
    );
    assert!(extension.exists());
    assert!(python.exists());
    assert!(chat.env.contains(&(
        python_tool::DIR_ENV.into(),
        std::ffi::OsString::from(&config.python_dir)
    )));
    for variable in [deepsearch::BIN_ENV, python_tool::BIN_ENV] {
        assert!(
            chat.env
                .contains(&(variable.into(), std::ffi::OsString::from("/app/pistachio")))
        );
    }

    let project = std::env::temp_dir().join("some-project");
    let session = project.join("s.jsonl");
    let (code, mode) = super::spawn_options(&config, &project, Some(&session), None, &[]);
    assert_eq!(mode, super::Mode::Code);
    let mut expected: Vec<std::ffi::OsString> = vec![
        "--skill".into(),
        std::ffi::OsString::from(config.builtin_skills_dir.join("add-skill")),
        "--extension".into(),
        config.documents_dir.join("extension.ts").into(),
    ];
    if sandbox::SUPPORTED {
        expected.extend([
            "--extension".into(),
            config.sandbox_dir.join("extension.ts").into(),
        ]);
        assert!(config.sandbox_dir.join("extension.ts").exists());
        assert!(code.env.contains(&(
            sandbox::BIN_ENV.into(),
            std::ffi::OsString::from("/app/pistachio")
        )));
    }
    expected.extend([
        "--extension".into(),
        config.images_dir.join("extension.ts").into(),
        "--extension".into(),
        config.mcp_dir.join("extension.ts").into(),
    ]);
    assert_eq!(code.extra_args, expected);
    assert!(
        code.env
            .contains(&(mcp_servers::FOLDER_ENV.into(), project.clone().into()))
    );
    assert!(
        code.env
            .contains(&(image_gen::MODE_ENV.into(), "code".into()))
    );
    assert!(config.documents_dir.join("extension.ts").exists());
    for (key, value) in [
        (
            documents::BIN_ENV,
            std::ffi::OsString::from("/app/pistachio"),
        ),
        (
            documents::config::DIR_ENV,
            config.documents_dir.clone().into(),
        ),
    ] {
        assert!(code.env.contains(&(key.into(), value)), "{key}");
    }
    assert!(
        config
            .builtin_skills_dir
            .join("add-skill/SKILL.md")
            .exists()
    );
    assert_eq!(code.session.as_deref(), Some(session.as_path()));
}

#[test]
fn remote_sessions_launch_pi_through_ssh() {
    let config = AppConfig::for_tests("pi".into());
    let host = remote::SavedHost {
        id: remote::HostId("box".into()),
        label: "Box".into(),
        target: remote::Target::Alias {
            alias: "box".into(),
        },
        pi_command: Some("/opt/pi/bin/pi".into()),
        recent_folders: Vec::new(),
    };
    let folder = std::path::Path::new("/srv/my app");
    let (options, mode) = super::spawn_options(&config, folder, None, Some(&host), &[]);
    assert_eq!(mode, super::Mode::Code);
    let launcher = options.launcher.expect("remote sessions use a launcher");
    assert_eq!(launcher.program, PathBuf::from("ssh"));
    let args: Vec<String> = launcher
        .args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let joined = args.join(" ");
    assert!(args.iter().any(|arg| arg == "box"), "{joined}");
    assert!(
        joined.contains("/opt/pi/bin/pi") && joined.contains("--mode") && joined.contains("rpc"),
        "{joined}"
    );
    assert!(
        joined.contains("'/srv/my app'"),
        "remote folder is quoted: {joined}"
    );
    // The local ssh client runs in an existing local folder, not the remote path.
    assert_ne!(options.cwd, folder);
}

/// End to end on a real SSH host with real pi (e.g. after `remote`'s `live_install`):
/// pi is started through the same launch path as a remote session, runs a shell command
/// on the host through pi's RPC, its session file is listed from the host, and the
/// session resumes with its history. No model is needed.
/// `PISTACHIO_SSH_TEST_HOST=<alias> cargo test -p pistachio -- --ignored real_pi_over_ssh`
/// The preview read from a session file shows exactly what pi's own history does. Runs
/// real pi on every `.jsonl` in `PISTACHIO_PREVIEW_CHECK` (use copies: pi may migrate a
/// file it opens).
#[test]
#[ignore = "needs pi and session files"]
fn preview_matches_pi() {
    use futures::executor::block_on;
    let Ok(dir) = std::env::var("PISTACHIO_PREVIEW_CHECK") else {
        return;
    };
    let (mut same, mut left_to_pi) = (0, 0);
    for entry in std::fs::read_dir(&dir).expect("readable folder") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|ext| ext != "jsonl") {
            continue;
        }
        let (Some(preview), _) = super::events::read_preview(&path) else {
            left_to_pi += 1;
            continue;
        };
        let mut options = pi_rpc::SpawnOptions::new(std::env::temp_dir());
        options.session = Some(path.clone());
        let (process, _events) = pi_rpc::PiProcess::spawn(&options).expect("spawn pi");
        let messages = block_on(process.client().get_messages()).expect("get_messages");
        let ours = transcript::Transcript::from_messages(&preview);
        let theirs = transcript::Transcript::from_messages(&messages);
        assert_eq!(
            ours.items(),
            theirs.items(),
            "preview differs from pi for {}",
            path.display()
        );
        same += 1;
    }
    eprintln!("{same} previews match pi; {left_to_pi} left to pi");
    assert!(same > 0, "no session was checked");
}

#[test]
#[ignore = "runs pi on PISTACHIO_SSH_TEST_HOST"]
fn real_pi_over_ssh() {
    use futures::executor::block_on;
    let Ok(alias) = std::env::var("PISTACHIO_SSH_TEST_HOST") else {
        return;
    };
    let ssh = remote::Ssh::new(remote::Target::Alias {
        alias: alias.clone(),
    });
    ssh.connect(false).expect("connect");
    let probe = ssh.probe("pi").expect("probe");
    let pi = probe.pi_path.expect("pi is installed on the host");
    // A scratch folder with a project, a pi settings folder whose only model is a dummy
    // that refuses connections (so pi records an error reply without any real model or
    // key), and a custom pi command (a wrapper) that points pi at those settings.
    let scratch = ssh
        .exec(&format!(
            "d=$(mktemp -d /tmp/pistachio-e2e.XXXXXX) && cd \"$d\" && mkdir -p proj agent && \
             (cd proj && git init -q) && \
             printf '%s' '{{\"providers\":{{\"dummy\":{{\"baseUrl\":\"http://127.0.0.1:9/v1\",\"api\":\"openai-completions\",\"apiKey\":\"none\",\"models\":[{{\"id\":\"none\",\"name\":\"None\"}}]}}}}}}' > agent/models.json && \
             printf '%s' '{{\"defaultProvider\":\"dummy\",\"defaultModel\":\"none\"}}' > agent/settings.json && \
             printf '#!/bin/sh\\nPI_CODING_AGENT_DIR=%s/agent\\nexport PI_CODING_AGENT_DIR\\nexec %s \"$@\"\\n' \"$d\" {} > pi && chmod 755 pi && pwd -P",
            remote::sh_quote(&pi)
        ))
        .expect("scratch folder")
        .trim()
        .to_owned();
    let folder = format!("{scratch}/proj");
    let host = remote::SavedHost {
        id: remote::HostId("e2e".into()),
        label: alias,
        target: ssh.target().clone(),
        pi_command: Some(format!("{scratch}/pi")),
        recent_folders: Vec::new(),
    };
    let config = AppConfig::for_tests("pi".into());
    let (options, mode) = super::spawn_options(
        &config,
        std::path::Path::new(&folder),
        None,
        Some(&host),
        &[],
    );
    assert_eq!(mode, super::Mode::Code);
    let (process, events) = pi_rpc::PiProcess::spawn(&options).expect("spawn pi over ssh");
    let client = process.client().clone();
    block_on(client.get_state()).expect("get_state");
    let result = block_on(client.bash(
        client.next_id(),
        "printf e2e > made-by-pi.txt && pwd -P".into(),
        false,
    ))
    .expect("bash through pi");
    eprintln!("bash: {:?} exit {:?}", result.output, result.exit_code);
    assert_eq!(result.output.trim(), folder);
    assert!(ssh.exists(&format!("{folder}/made-by-pi.txt")).unwrap());

    // A prompt: the dummy model fails, and pi records the turn (and writes its file).
    block_on(client.prompt("hello from the e2e test".into(), Vec::new(), None))
        .expect("prompt accepted");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let mut settled = false;
    while std::time::Instant::now() < deadline {
        match block_on(events.recv()) {
            Ok(pi_rpc::ClientEvent::Event(event)) => {
                if matches!(*event, pi_rpc::protocol::Event::AgentSettled { .. }) {
                    settled = true;
                    break;
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(settled, "the turn settles");
    let file = block_on(client.get_state())
        .expect("state")
        .session_file
        .expect("pi reports its session file");
    drop(process);

    // The sidebar's listing of the host finds it (pi writes it once there is history).
    let mut index = remote::SessionIndex::default();
    let sessions = index
        .refresh(&ssh, &format!("{scratch}/agent/sessions"))
        .expect("list sessions");
    eprintln!("sessions on the host: {}", sessions.len());
    let listed = sessions
        .iter()
        .find(|session| session.path == std::path::Path::new(&file));
    eprintln!("listed: {listed:?}");

    // Resume it: the history comes back.
    let (options, _) = super::spawn_options(
        &config,
        std::path::Path::new(&folder),
        Some(std::path::Path::new(&file)),
        Some(&host),
        &[],
    );
    let (process, _events) = pi_rpc::PiProcess::spawn(&options).expect("resume");
    let messages = block_on(process.client().get_messages()).expect("messages");
    eprintln!("resumed with {} messages", messages.len());
    drop(process);
    let _ = ssh.exec(&format!("rm -rf {}", remote::sh_quote(&scratch)));
    let listed = listed.expect("the session is listed from the host");
    assert_eq!(listed.title(), "hello from the e2e test");
    assert_eq!(listed.cwd, std::path::Path::new(&folder));
    assert!(!messages.is_empty(), "the resumed session has its history");
}

/// pi on an SSH host uses a model configured only on this computer, through the relay:
/// a fake OpenAI-compatible server here (on loopback, unreachable from the host) answers,
/// and gets the real key and header that only this computer has. A login (Codex),
/// also only here, works there too.
/// `PISTACHIO_SSH_TEST_HOST=<alias> cargo test -p pistachio -- --ignored --test-threads 1
/// models_relay_over`
#[cfg(unix)]
#[test]
#[ignore = "runs pi on PISTACHIO_SSH_TEST_HOST"]
fn models_relay_over_ssh() {
    models_relay(false);
}

/// The same without connection sharing, as on Windows: the relay listens on a port, and a
/// tunnel holds the connection.
#[cfg(unix)]
#[test]
#[ignore = "runs pi on PISTACHIO_SSH_TEST_HOST"]
fn models_relay_over_a_tunnel() {
    models_relay(true);
}

#[cfg(unix)]
fn models_relay(tunnel: bool) {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::sync::{Arc, Mutex};

    use futures::executor::block_on;
    let Ok(alias) = std::env::var("PISTACHIO_SSH_TEST_HOST") else {
        return;
    };

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let log = log.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut head = Vec::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    head.push(line.trim().to_owned());
                }
                let header = |name: &str| {
                    head.iter()
                        .find_map(|line| {
                            let (key, value) = line.split_once(':')?;
                            key.eq_ignore_ascii_case(name)
                                .then(|| value.trim().to_owned())
                        })
                        .unwrap_or_default()
                };
                let length: usize = header("content-length").parse().unwrap_or(0);
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                // pi's node does this too.
                if header("content-encoding") == "zstd" {
                    let script = "process.stdout.write(require('zlib').zstdDecompressSync(\
                                  require('fs').readFileSync(0)))";
                    let mut node = ::platform::command("node")
                        .args(["-e", script])
                        .stdin(std::process::Stdio::piped())
                        .stdout(std::process::Stdio::piped())
                        .spawn()
                        .expect("node");
                    node.stdin.take().unwrap().write_all(&body).unwrap();
                    body = node.wait_with_output().unwrap().stdout;
                }
                log.lock().unwrap().push(format!(
                    "{} auth={} extra={} account={} body={}",
                    head.first().cloned().unwrap_or_default(),
                    header("authorization"),
                    header("x-extra"),
                    header("chatgpt-account-id"),
                    String::from_utf8_lossy(&body)
                ));
                let mut out = reader.into_inner();
                // ChatGPT: no WebSocket, and reasoning that only it can read.
                if let Some(line) = head.first().filter(|line| line.contains("/codex/")) {
                    if line.starts_with("GET") {
                        let _ = out.write_all(
                            b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                        );
                        return;
                    }
                    let _ = out.write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
                    );
                    let reasoning = serde_json::json!({ "type": "reasoning", "id": "rs_1",
                        "summary": [{ "type": "summary_text", "text": "Hm." }],
                        "encrypted_content": "only-chatgpt-can-read-this" });
                    let text = serde_json::json!({ "type": "message", "id": "msg_1",
                        "role": "assistant", "status": "completed", "content":
                        [{ "type": "output_text", "text": "Hello from ChatGPT.", "annotations": [] }] });
                    let mut events = vec![serde_json::json!({ "type": "response.created",
                        "response": { "id": "resp_1" } })];
                    for (index, item) in [reasoning, text].into_iter().enumerate() {
                        for kind in ["added", "done"] {
                            events.push(serde_json::json!({
                                "type": format!("response.output_item.{kind}"),
                                "output_index": index, "item": item }));
                        }
                    }
                    events.push(serde_json::json!({ "type": "response.completed",
                        "response": { "id": "resp_1", "status": "completed", "usage": {
                            "input_tokens": 1, "output_tokens": 1, "total_tokens": 2 } } }));
                    for event in events {
                        let _ = write!(out, "data: {event}\n\n");
                    }
                    return;
                }
                // A careless server that writes the credentials it got into its answer.
                if head
                    .first()
                    .is_some_and(|line| line.starts_with("GET /v1/echo"))
                {
                    let body = format!(
                        "{{\"got\":\"{}\",\"extra\":\"{}\"}}",
                        header("authorization"),
                        header("x-extra")
                    );
                    let _ = write!(
                        out,
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                         content-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    return;
                }
                let _ = out.write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
                );
                let chunk = |delta: serde_json::Value, finish: serde_json::Value| {
                    let event = serde_json::json!({
                        "id": "e2e", "object": "chat.completion.chunk", "created": 0,
                        "model": "fake-1",
                        "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }],
                    });
                    format!("data: {event}\n\n")
                };
                let mut text = chunk(
                    serde_json::json!({ "role": "assistant", "content": "Hello from" }),
                    serde_json::Value::Null,
                );
                text += &chunk(
                    serde_json::json!({ "content": " this computer." }),
                    serde_json::Value::Null,
                );
                text += &chunk(serde_json::json!({}), "stop".into());
                text += "data: [DONE]\n\n";
                let _ = out.write_all(text.as_bytes());
            });
        }
    });

    // This computer's pi settings: one model on the fake server, with a key and a header
    // that must never reach the host.
    let local = tempfile::tempdir().unwrap();
    std::fs::write(
        local.path().join("models.json"),
        serde_json::json!({ "providers": { "fake": {
            "baseUrl": format!("http://127.0.0.1:{port}/v1"),
            "api": "openai-completions",
            "apiKey": "real-secret-key",
            "headers": { "x-extra": "real-header" },
            "models": [{ "id": "fake-1", "name": "Fake One" }],
        }, "openai-codex": { "baseUrl": format!("http://127.0.0.1:{port}") }}})
        .to_string(),
    )
    .unwrap();
    // A login whose token names the account, as ChatGPT's does.
    let access = {
        use base64::Engine as _;
        let part = |value: serde_json::Value| {
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(value.to_string())
        };
        let claims = serde_json::json!({ "https://api.openai.com/auth":
            { "chatgpt_account_id": "real-account" } });
        let header = part(serde_json::json!({ "alg": "none" }));
        format!("{header}.{}.real-signature", part(claims))
    };
    std::fs::write(
        local.path().join("auth.json"),
        serde_json::json!({ "openai-codex": { "type": "oauth", "access": access,
            "refresh": "real-refresh", "expires": 32_503_680_000_000_u64,
            "accountId": "real-account" } })
        .to_string(),
    )
    .unwrap();
    let launch = relay::Launch {
        program: crate::app::config::default_pi_program(),
        env: vec![(
            std::ffi::OsString::from("PI_CODING_AGENT_DIR"),
            local.path().as_os_str().to_owned(),
        )]
        .into(),
        dir: local.path().join("relay"),
        tcp: tunnel,
    };

    let mut ssh = remote::Ssh::new(remote::Target::Alias {
        alias: alias.clone(),
    });
    if tunnel {
        ssh = ssh.without_sharing();
    }
    ssh.connect(false).expect("connect");
    assert!(ssh.is_connected());
    let probe = ssh.probe("pi").expect("probe");
    let host_id = remote::HostId("e2e-relay".into());
    let link = relay::link(&ssh, &host_id, &probe, None, &launch).expect("link");
    let token = relay::token(&host_id);
    assert_eq!(link.master_pid, ssh.master_pid());
    assert!(link.models.usable("fake", "fake-1") && !link.models.usable("fake", "fake-2"));
    eprintln!("linked on port {}: {:?}", link.port, link.env);
    let agent = &link.env[0].1;
    let models = String::from_utf8(
        ssh.read_file(&format!("{agent}/models.json"))
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert!(
        models.contains(&format!("/p/fake/http/127.0.0.1:{port}/v1")),
        "{models}"
    );
    assert!(
        !models.contains("real-") && !models.contains(&access),
        "no credential on the host: {models}"
    );

    // Linking again on the same connection keeps the port.
    let again = relay::link(&ssh, &host_id, &probe, Some(&link), &launch).unwrap();
    assert_eq!(again.port, link.port);
    assert_eq!(again.master_pid, link.master_pid);
    assert_eq!(relay::token(&host_id), token);

    // pi there, with its sessions in a scratch folder.
    let scratch = ssh
        .exec("mktemp -d /tmp/pistachio-relay.XXXXXX")
        .unwrap()
        .trim()
        .to_owned();
    // With the relay port, so pi starts only once that answers.
    let env = vec![
        link.env[0].clone(),
        ("PI_CODING_AGENT_SESSION_DIR".to_owned(), scratch.clone()),
        link.env[2].clone(),
    ];
    let host = remote::SavedHost {
        id: host_id.clone(),
        label: alias,
        target: ssh.target().clone(),
        pi_command: probe.pi_path.clone(),
        recent_folders: Vec::new(),
    };
    let config = AppConfig::for_tests("pi".into());
    let (options, _) = super::spawn_options(
        &config,
        std::path::Path::new(&scratch),
        None,
        Some(&host),
        &env,
    );
    let (process, events) = pi_rpc::PiProcess::spawn(&options).expect("spawn pi over ssh");
    let client = process.client().clone();
    let available = block_on(client.get_available_models()).expect("models");
    eprintln!(
        "available on the host: {:?}",
        available
            .iter()
            .map(|m| m.qualified_id())
            .collect::<Vec<_>>()
    );
    assert!(available.iter().any(|model| model.id == "fake-1"));
    block_on(client.request(pi_rpc::protocol::Command::SetModel {
        provider: "fake".into(),
        model_id: "fake-1".into(),
    }))
    .expect("set model");
    let prompt = |text: &str| {
        block_on(client.prompt(text.into(), Vec::new(), None)).expect("prompt accepted");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while std::time::Instant::now() < deadline {
            match block_on(events.recv()) {
                Ok(pi_rpc::ClientEvent::Event(event))
                    if matches!(*event, pi_rpc::protocol::Event::AgentSettled { .. }) =>
                {
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    };
    prompt("hi");
    // Twice: the second time with what it reasoned before.
    let chatgpt = available
        .iter()
        .find(|model| model.qualified_id().starts_with("openai-codex/"))
        .expect("the ChatGPT login's models");
    block_on(client.request(pi_rpc::protocol::Command::SetModel {
        provider: "openai-codex".into(),
        model_id: chatgpt.id.clone(),
    }))
    .expect("set model");
    prompt("hi ChatGPT");
    prompt("and again");
    let messages = block_on(client.get_messages()).expect("messages");
    drop(process);
    // Without the host's token, or for the relay's own models list, the host gets nothing.
    let refused = ssh
        .exec(&format!(
            "command -v curl >/dev/null || exit 0; \
             curl -s -m 5 -X POST -H 'authorization: Bearer pistachio-{}-{}' -d '{{}}' \
               http://127.0.0.1:{}/p/fake/http/127.0.0.1:{port}/v1/chat/completions; echo; \
             curl -s -m 5 http://127.0.0.1:{}/_pistachio/models",
            "0".repeat(16),
            "0".repeat(64),
            link.port,
            link.port
        ))
        .unwrap();
    eprintln!("without the token: {refused}");
    // An answer that is not a stream never carries this computer's credentials back.
    let echoed = ssh
        .exec(&format!(
            "command -v curl >/dev/null || exit 0; \
             curl -s -m 5 -H 'authorization: Bearer {token}' \
               http://127.0.0.1:{}/p/fake/http/127.0.0.1:{port}/v1/echo",
            link.port
        ))
        .unwrap();
    eprintln!("echoed: {echoed}");
    assert!(
        echoed.is_empty() || (echoed.contains("[redacted]") && !echoed.contains("real-")),
        "{echoed}"
    );
    assert!(
        refused.is_empty()
            || (refused.contains("did not come from a Pistachio session")
                && refused.contains("forbidden")),
        "{refused}"
    );
    // Its pi's own protocol needs the token too, and the token only opens this host's models.
    let post = |token: &str, path: &str, body: &str| {
        ssh.exec(&format!(
            "command -v curl >/dev/null || exit 0; curl -s -m 5 -X POST \
             -H 'authorization: Bearer {token}' -d '{body}' http://127.0.0.1:{}{path}",
            link.port
        ))
        .unwrap()
    };
    let hello = r#"{"model":"fake-1","context":{"messages":[]}}"#;
    let wrong = format!("pistachio-{}-{}", "0".repeat(16), "0".repeat(64));
    for (token, path, body, answer) in [
        (
            wrong.as_str(),
            "/m/fake/messages",
            hello,
            "did not come from",
        ),
        (
            &token,
            "/m/fake/messages",
            r#"{"model":"fake-1"}"#,
            "no conversation",
        ),
        (
            &token,
            "/m/other/messages",
            hello,
            "has no model other/fake-1",
        ),
        (
            &token,
            "/m/fake/v1/responses",
            hello,
            "does not have this fake model",
        ),
        (
            &token,
            "/_pistachio/tokens",
            r#"{"nonces":[]}"#,
            "forbidden",
        ),
    ] {
        let got = post(token, path, body);
        assert!(got.is_empty() || got.contains(answer), "{path}: {got}");
    }
    let _ = ssh.exec(&format!("rm -rf {}", remote::sh_quote(&scratch)));

    // The relay ended by itself: nothing on this computer may take over its port. The next
    // session gets a new one, over a connection with a new token.
    if tunnel {
        let remote::Endpoint::Port(old) = link.relay else {
            panic!("{:?}", link.relay)
        };
        relay::kill_for_tests();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while ssh
            .master_pid()
            .is_none_or(|pid| Some(pid) == link.master_pid)
        {
            assert!(
                std::time::Instant::now() < deadline,
                "the forward is still there"
            );
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let listener = std::net::TcpListener::bind(("127.0.0.1", old)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let _ = ssh.exec(&format!(
            "command -v curl >/dev/null && curl -s -m 5 http://127.0.0.1:{}/",
            link.port
        ));
        assert!(
            listener.accept().is_err(),
            "the host still reaches the old port"
        );
        let new = relay::link(&ssh, &host_id, &probe, Some(&link), &launch).unwrap();
        assert_ne!(new.relay, link.relay);
        assert_eq!(new.master_pid, ssh.master_pid());
        assert_ne!(relay::token(&host_id), token);
        ssh.disconnect();
        assert!(!ssh.is_connected());
    }
    let transcript = serde_json::to_string(&messages).unwrap();
    let seen = seen.lock().unwrap().clone();
    eprintln!("the fake server saw: {seen:?}");
    assert!(
        transcript.contains("Hello from this computer."),
        "{transcript}"
    );
    assert!(
        seen.iter()
            .any(|request| request.starts_with("POST /v1/chat/completions")
                && request.contains("auth=Bearer real-secret-key extra=real-header ")),
        "{seen:?}"
    );
    assert!(transcript.contains("Hello from ChatGPT."), "{transcript}");
    assert!(!transcript.contains("real-"), "{transcript}");
    let chatgpt: Vec<_> = seen
        .iter()
        .filter(|request| request.starts_with("POST /codex/responses"))
        .collect();
    assert!(
        chatgpt.len() == 2
            && chatgpt.iter().all(|request| request.contains(&format!(
                "auth=Bearer {access} extra= account=real-account "
            ))),
        "{seen:?}"
    );
    assert!(
        chatgpt[1].contains("only-chatgpt-can-read-this"),
        "it gets its reasoning back: {seen:?}"
    );
    relay::stop();
}

use gpui_kit::{AppContext as _, TestAppContext};
use transcript::{BlockKind, ItemKind};

use super::{Lifecycle, PiSession, SessionEvent};
use crate::app::config::AppConfig;

#[test]
fn a_conversation_is_named_after_its_message_and_files() {
    use pi_sessions::prompt::block;
    assert_eq!(super::prompts::about("Hi there"), "Hi there");
    let file = block("paper.pdf", None, "## Page 1");
    assert_eq!(
        super::prompts::about(&format!("{file}\n\nExplain this")),
        "Explain this\n\n(Attached: paper.pdf)"
    );
    assert_eq!(super::prompts::about(&file), "(Attached: paper.pdf)");
}

/// Adding a model, against real pi (`pi` on PATH): pi starts without the model, the
/// model is added to models.json the way the dialog does it, pi is restarted (as the
/// window does after saving), and the new model gets selected.
/// `cargo test -p pistachio -- --ignored added_model_is_loaded_and_selected`
#[cfg(unix)]
#[gpui_kit::test]
#[ignore = "needs pi on PATH"]
async fn added_model_is_loaded_and_selected(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let agent = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let mut config = AppConfig::for_tests("pi".into());
    config.child_env = vec![("PI_CODING_AGENT_DIR".into(), agent.path().into())].into();
    cx.update(|cx| cx.set_global(config));

    let wait_ready = async |session: &gpui_kit::Entity<PiSession>, cx: &mut TestAppContext| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while cx.read(|cx| session.read(cx).lifecycle() == &Lifecycle::Starting) {
            assert!(std::time::Instant::now() < deadline, "pi did not start");
            cx.background_executor
                .timer(std::time::Duration::from_millis(50))
                .await;
        }
    };
    let before = cx.new(|cx| PiSession::new(project.path().into(), None, None, cx));
    wait_ready(&before, cx).await;
    assert!(cx.read(|cx| {
        before
            .read(cx)
            .models()
            .iter()
            .all(|m| m.provider != "pistachio-test")
    }));

    let mut file = pi_config::ModelsFile::parse("").unwrap();
    let provider = pi_config::ProviderSpec {
        name: "Pistachio test".into(),
        base_url: "http://127.0.0.1:9/v1".into(),
        api: "openai-completions".into(),
        api_key: "none".into(),
    };
    let model = pi_config::ModelSpec {
        id: "added-model".into(),
        name: "Added model".into(),
        context_window: Some(32_000),
        ..pi_config::ModelSpec::default()
    };
    file.add_provider("pistachio-test", &provider).unwrap();
    file.set_model("pistachio-test", &model).unwrap();
    std::fs::write(agent.path().join("models.json"), file.to_text()).unwrap();
    drop(before);

    let after = cx.new(|cx| PiSession::new(project.path().into(), None, None, cx));
    after.update(cx, |session, cx| {
        session.select_model_when_ready("pistachio-test".into(), "added-model".into(), cx);
    });
    wait_ready(&after, cx).await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let current = cx.read(|cx| {
            after
                .read(cx)
                .model()
                .map(pi_rpc::protocol::Model::qualified_id)
        });
        if current.as_deref() == Some("pistachio-test/added-model") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "selected: {current:?}"
        );
        cx.background_executor
            .timer(std::time::Duration::from_millis(50))
            .await;
    }
    cx.read(|cx| {
        let session = after.read(cx);
        assert_eq!(session.model().unwrap().display_name(), "Added model");
        assert_eq!(session.model().unwrap().context_window, 32_000);
    });
}

/// Drives a real `PiSession` against the scripted fake pi from `pi-rpc`'s tests.
#[cfg(unix)]
/// Messages typed while pi starts are all sent, in order, one after another, and the
/// session counts as busy from the first keystroke until the last run settles.
#[gpui_kit::test]
async fn prompts_typed_during_startup_are_all_sent(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../pi-rpc/tests/fake_pi.py");
    cx.update(|cx| {
        cx.set_global(AppConfig::for_tests(fake));
    });
    let session = cx.new(|cx| PiSession::new(std::env::temp_dir(), None, None, cx));
    let (sender, events) = async_channel::unbounded();
    let _subscription = cx.update(|cx| {
        cx.subscribe(&session, move |_, event: &SessionEvent, _| {
            let _ = sender.try_send(event.clone());
        })
    });
    session.update(cx, |session, cx| {
        assert_eq!(session.lifecycle(), &Lifecycle::Starting);
        session.submit("first".into(), Vec::new(), false, cx);
        session.submit("second".into(), Vec::new(), false, cx);
        assert!(session.is_busy(), "waiting messages keep the chat busy");
    });

    let mut settled = 0;
    while settled < 2 || cx.read(|cx| session.read(cx).is_busy()) {
        if let SessionEvent::Settled = events.recv().await.expect("session alive") {
            settled += 1;
        }
    }
    cx.read(|cx| {
        let prompts: Vec<String> = session
            .read(cx)
            .transcript()
            .items()
            .iter()
            .filter_map(|item| match &item.kind {
                ItemKind::User(user) => Some(user.text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(prompts, ["first", "second"]);
    });
}

/// While the login shell is still being asked for its environment, a new session opens at
/// once, shows its history and takes prompts; pi starts with the environment when it is
/// there.
#[cfg(unix)]
#[gpui_kit::test]
async fn pi_starts_once_the_environment_is_known(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../pi-rpc/tests/fake_pi.py");
    let script = dir.path().join("pi");
    let seen = dir.path().join("seen");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$FAKE_API_KEY\" > '{}'\nexec '{}' \"$@\"\n",
            seen.display(),
            fake.display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (release, held) = std::sync::mpsc::channel::<()>();
    let mut config = AppConfig::for_tests(script);
    config.child_env = shell_env::ChildEnv::resolve(move || {
        let _ = held.recv();
        vec![("FAKE_API_KEY".into(), "from the shell".into())]
    });
    cx.update(|cx| cx.set_global(config));

    let session = cx.new(|cx| PiSession::new(std::env::temp_dir(), None, None, cx));
    let (sender, events) = async_channel::unbounded();
    let _subscription = cx.update(|cx| {
        cx.subscribe(&session, move |_, event: &SessionEvent, _| {
            let _ = sender.try_send(event.clone());
        })
    });
    session.update(cx, |session, cx| {
        session.submit("early".into(), Vec::new(), false, cx);
        assert!(session.is_busy());
    });
    cx.run_until_parked();
    assert!(!seen.exists(), "pi must not start yet");
    cx.read(|cx| assert_eq!(session.read(cx).lifecycle(), &Lifecycle::Starting));

    release.send(()).unwrap();
    while !matches!(
        events.recv().await.expect("session alive"),
        SessionEvent::Settled
    ) {}
    assert_eq!(
        std::fs::read_to_string(&seen).unwrap().trim(),
        "from the shell"
    );
    cx.read(|cx| assert_eq!(session.read(cx).lifecycle(), &Lifecycle::Ready));
}

/// Prompts typed while pi could not start yet go back to the composer when it can't.
#[gpui_kit::test]
async fn prompts_come_back_when_a_delayed_pi_cannot_start(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (release, held) = std::sync::mpsc::channel::<()>();
    let mut config = AppConfig::for_tests("/nonexistent/pi".into());
    config.child_env = shell_env::ChildEnv::resolve(move || {
        let _ = held.recv();
        Vec::new()
    });
    cx.update(|cx| cx.set_global(config));
    let session = cx.new(|cx| PiSession::new(std::env::temp_dir(), None, None, cx));
    let (sender, events) = async_channel::unbounded();
    let _subscription = cx.update(|cx| {
        cx.subscribe(&session, move |_, event: &SessionEvent, _| {
            let _ = sender.try_send(event.clone());
        })
    });
    session.update(cx, |session, cx| {
        session.submit("early".into(), Vec::new(), false, cx);
    });
    release.send(()).unwrap();
    loop {
        if let SessionEvent::RestoreToEditor { text, .. } =
            events.recv().await.expect("session alive")
        {
            assert_eq!(text, "early");
            break;
        }
    }
    cx.read(|cx| {
        let session = session.read(cx);
        assert!(matches!(session.lifecycle(), Lifecycle::Exited { .. }));
        assert!(!session.is_busy());
    });
}

/// Automatic names with the conversation's own model: the name comes from a separate
/// `pi --print --no-session` (a stand-in script here), is saved through pi, and the
/// conversation itself only ever sees the user's prompt.
#[cfg(unix)]
#[gpui_kit::test]
async fn first_prompt_is_named_by_a_separate_pi(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../pi-rpc/tests/fake_pi.py");
    let stdin = dir.path().join("naming-stdin");
    let script = dir.path().join("pi");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \" $* \" in *\" --print \"*)\n  \
             echo \"$*\" > '{args}'; cat > '{stdin}'; echo 'Title: \"CI build failures.\"'; \
             exit 0;;\nesac\nexec '{fake}' \"$@\"\n",
            args = dir.path().join("naming-args").display(),
            stdin = stdin.display(),
            fake = fake.display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    cx.update(|cx| {
        cx.set_global(AppConfig::for_tests(script.clone()));
        cx.set_global(crate::app::settings::AppSettings {
            auto_names: true,
            ..crate::app::settings::AppSettings::default()
        });
    });
    let session = cx.new(|cx| PiSession::new(std::env::temp_dir(), None, None, cx));
    let (sender, events) = async_channel::unbounded();
    let _subscription = cx.update(|cx| {
        cx.subscribe(&session, move |_, event: &SessionEvent, _| {
            let _ = sender.try_send(event.clone());
        })
    });
    // Typed while pi starts: naming waits for the model, the prompt for pi.
    let message = "Please look at why the build fails on CI since this morning";
    session.update(cx, |session, cx| {
        session.submit(message.into(), Vec::new(), false, cx);
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while cx.read(|cx| session.read(cx).title().is_none()) {
        assert!(std::time::Instant::now() < deadline, "no name arrived");
        let _ = events.recv().await;
    }
    cx.read(|cx| {
        let session = session.read(cx);
        assert_eq!(session.title().as_deref(), Some("CI build failures"));
        let prompts: Vec<&str> = session
            .transcript()
            .items()
            .iter()
            .filter_map(|item| match &item.kind {
                ItemKind::User(user) => Some(user.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(prompts.len() <= 1 && prompts.iter().all(|p| *p == message));
    });
    let args = std::fs::read_to_string(dir.path().join("naming-args")).unwrap();
    assert!(
        args.contains("--no-session") && args.contains("fake-1"),
        "{args}"
    );
    assert!(std::fs::read_to_string(&stdin).unwrap().contains(message));
}

#[gpui_kit::test]
async fn prompt_round_trip_with_fake_pi(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../pi-rpc/tests/fake_pi.py");
    cx.update(|cx| {
        cx.set_global(AppConfig::for_tests(fake));
    });
    let session = cx.new(|cx| PiSession::new(std::env::temp_dir(), None, None, cx));
    let (sender, events) = async_channel::unbounded();
    let _subscription = cx.update(|cx| {
        cx.subscribe(&session, move |_, event: &SessionEvent, _| {
            let _ = sender.try_send(event.clone());
        })
    });

    // Startup handshake: get_state etc. complete and the session is ready.
    while cx.read(|cx| session.read(cx).lifecycle() != &Lifecycle::Ready) {
        events.recv().await.expect("session alive");
    }
    assert_eq!(
        cx.read(|cx| session
            .read(cx)
            .model()
            .map(pi_rpc::protocol::Model::qualified_id)),
        Some("test/fake-1".to_owned())
    );

    session.update(cx, |session, cx| {
        session.submit("hi".into(), Vec::new(), false, cx);
    });
    while !matches!(
        events.recv().await.expect("session alive"),
        SessionEvent::Settled
    ) {}

    cx.read(|cx| {
        let session = session.read(cx);
        let items = session.transcript().items();
        assert!(matches!(&items[0].kind, ItemKind::User(user) if user.text == "hi"));
        let ItemKind::Assistant(assistant) = &items[1].kind else { panic!("{items:?}") };
        assert!(matches!(&assistant.blocks[0].kind, BlockKind::Text(text) if text.text == "Hello \u{2028} world"));
        assert!(matches!(items.last().map(|item| &item.kind), Some(ItemKind::TurnSummary(_))));
        assert!(!session.is_running());
        assert_eq!(session.display_title().as_deref(), Some("hi"));
    });
}
