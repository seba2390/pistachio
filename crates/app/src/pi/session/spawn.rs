//! pi's options for a conversation: its tools, extensions and environment.

use super::*;

/// pi's options for a conversation in `mode` on this computer that keeps no session file:
/// the same tools and extensions as a real one, to ask pi about them (Settings → Tools). A
/// Code one runs in pi's agent folder, so no project adds its own.
pub(crate) fn probe_options(config: &AppConfig, mode: Mode) -> SpawnOptions {
    let cwd = match mode {
        Mode::Chat => {
            if let Err(error) = std::fs::create_dir_all(&config.chat_dir) {
                log::warn!(
                    "could not create the chat folder {}: {error}",
                    config.chat_dir.display()
                );
            }
            config.chat_dir.clone()
        }
        Mode::Code => pi_sessions::agent_dir()
            .filter(|dir| dir.is_dir())
            .or_else(|| config.home.clone())
            .unwrap_or_else(std::env::temp_dir),
    };
    let (mut options, _) = spawn_options(config, &cwd, None, None, &[]);
    options.extra_args.push("--no-session".into());
    options
}

/// How to launch pi for a session in `cwd`. Chat sessions get only the web tools
/// (`--tools web_search,web_fetch`, which the extension keeps off until the chat turns web
/// search on), `python` (Monty: no files or network) and the tools of the MCP servers turned on in
/// it (online ones only, see [`mcp_args`]), and no built-in tools: a chat can never read or change
/// files. An explicit `--tools` list wins over the tool set pi recorded
/// in the session, also for chats started with `--no-tools` before web search existed. If the
/// extension cannot be written, chats fall back to `--no-tools`.
///
/// On a remote `host`, pi runs there through the host's shared ssh connection, in `cwd` on the
/// remote, via the login shell (see [`remote::Ssh::command`]); remote sessions are always Code.
pub(super) fn spawn_options(
    config: &AppConfig,
    cwd: &Path,
    session_file: Option<&Path>,
    host: Option<&remote::SavedHost>,
    remote_env: &[(String, String)],
) -> (SpawnOptions, Mode) {
    let mut options = SpawnOptions::new(cwd);
    options.program.clone_from(&config.pi_program);
    config
        .child_env
        .ready()
        .unwrap_or_default()
        .clone_into(&mut options.env);
    options.session = session_file.map(Path::to_path_buf);
    let Some(host) = host else {
        let mode = config.mode_of(cwd);
        // Pistachio's own tools read the text written for the model in Settings → Tools.
        options.env.push((
            pi_config::tools::TEXTS_ENV.into(),
            config.tools_dir.join(pi_config::tools::TEXTS_FILE).into(),
        ));
        // What the sandbox's gate asks is for the user.
        options.env.push((
            sandbox::cli::LANGUAGE_ENV.into(),
            i18n::current().id().into(),
        ));
        if mode == Mode::Chat {
            chat_args(config, &mut options);
        } else {
            builtin_skill_args(config, &mut options);
            document_args(config, &mut options);
            sandbox_args(config, &mut options);
        }
        image_args(config, mode, &mut options);
        mcp_args(config, mode, cwd, &mut options);
        return (options, mode);
    };
    let argv: Vec<String> = std::iter::once(host.pi_command().to_owned())
        .chain(
            options
                .args()
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned()),
        )
        .collect();
    let ssh = remote::Ssh::new(host.target.clone());
    let (program, args) = ssh.command_with_env(Some(&cwd.to_string_lossy()), remote_env, &argv);
    options.launcher = Some(pi_rpc::Launcher { program, args });
    // The local ssh client just needs some existing folder to run in.
    options.cwd = config.home.clone().unwrap_or_else(std::env::temp_dir);
    (options, Mode::Code)
}

/// What Settings → Tools switches on for pi on this computer. Sessions and the Tools page's
/// own probe both apply it with [`ToolSwitches::apply`], so the page shows what sessions get.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolSwitches {
    /// The optional Code tools that are on.
    pub code_tools: Vec<String>,
    /// Whether `request_user_help` is on.
    pub help_tool: bool,
}

impl ToolSwitches {
    pub(crate) fn current(cx: &gpui_kit::App) -> Self {
        Self {
            code_tools: code_tools(cx),
            help_tool: help_tool(cx),
        }
    }

    /// Adds them to the options of pi in `mode` on this computer. Code sessions get the optional
    /// tools with `--tools`; chats read the image switch in their extension, before each
    /// message, and have no other optional tools.
    pub(crate) fn apply(&self, mode: Mode, options: &mut SpawnOptions) {
        if mode == Mode::Code {
            optional_tool_args(&self.code_tools, options);
            help_tool_env(self.help_tool, options);
        }
    }
}

/// pi's options for a session: [`spawn_options`], and on this computer what Settings → Tools
/// switches on.
pub(super) fn session_options(
    config: &AppConfig,
    cwd: &Path,
    session_file: Option<&Path>,
    host: Option<&remote::SavedHost>,
    remote_env: &[(String, String)],
    switches: &ToolSwitches,
) -> (SpawnOptions, Mode) {
    let (mut options, mode) = spawn_options(config, cwd, session_file, host, remote_env);
    if host.is_none() {
        switches.apply(mode, &mut options);
    }
    (options, mode)
}

/// The optional Code tools turned on in Settings → Tools (see
/// [`pi_config::tools::OPTIONAL_CODE_TOOLS`]).
pub(crate) fn code_tools(cx: &gpui_kit::App) -> Vec<String> {
    cx.try_global::<crate::app::settings::AppSettings>()
        .map_or_else(Vec::new, |settings| settings.code_tools.clone())
}

/// `--tools +grep,+find` for `tools` (pi adds them to its default tools); only the optional
/// ones are passed. Code sessions on this computer only: there the sandbox checks them, like
/// `read`.
pub(crate) fn optional_tool_args(tools: &[String], options: &mut SpawnOptions) {
    // The image tool's extension offers it only when switched on.
    let images = tools.iter().any(|tool| tool == image_gen::TOOL);
    options.env.push((
        image_gen::CODE_ENV.into(),
        if images { "on" } else { "off" }.into(),
    ));
    let added = tools
        .iter()
        .filter(|tool| pi_config::tools::OPTIONAL_CODE_TOOLS.contains(&tool.as_str()))
        // `monitor` comes with the sandbox's extension, which offers it on macOS and Linux.
        .filter(|tool| sandbox::monitor::SUPPORTED || tool.as_str() != sandbox::monitor::TOOL)
        .map(|tool| format!("+{tool}"))
        .collect::<Vec<_>>();
    if !added.is_empty() {
        options
            .extra_args
            .extend(["--tools".into(), added.join(",").into()]);
    }
}

/// Whether `request_user_help` is switched on in Settings → Tools (see [`sandbox::help`]).
pub(crate) fn help_tool(cx: &gpui_kit::App) -> bool {
    cx.try_global::<crate::app::settings::AppSettings>()
        .is_none_or(|settings| settings.help_tool)
}

/// Tells the sandbox's extension that `request_user_help` is switched off; it is offered
/// otherwise, while the sandbox is on for the session's folder.
pub(crate) fn help_tool_env(on: bool, options: &mut SpawnOptions) {
    if !on {
        options.env.push((sandbox::help::ENV.into(), "off".into()));
    }
}

/// `--skill` for each skill that comes with the app (see [`crate::skills::builtin`]). Chats
/// leave them out: they have no tools to act on them.
pub(super) fn builtin_skill_args(config: &AppConfig, options: &mut SpawnOptions) {
    match crate::skills::builtin::install(&config.builtin_skills_dir) {
        Ok(folders) => {
            for folder in folders {
                options.extra_args.extend(["--skill".into(), folder.into()]);
            }
        }
        Err(error) => log::warn!(
            "the built-in skills are unavailable: could not write them to {}: {error}",
            config.builtin_skills_dir.display()
        ),
    }
}

/// The extension that has `read` return PDF files as Markdown ([`documents::EXTENSION_SOURCE`]).
/// Chats have no `read`, and pi on an SSH host no parser.
pub(super) fn document_args(config: &AppConfig, options: &mut SpawnOptions) {
    let Some(exe) = &config.exe else {
        return;
    };
    match documents::install_extension(&config.documents_dir) {
        Ok(extension) => {
            options
                .extra_args
                .extend(["--extension".into(), extension.into()]);
            options
                .env
                .push((documents::BIN_ENV.into(), exe.clone().into()));
            document_dir_env(config, options);
        }
        Err(error) => log::warn!(
            "PDF files are not read as Markdown: could not write the extension to {}: {error}",
            config.documents_dir.display()
        ),
    }
}

/// The extension that runs the agent's tools in the sandbox (see [`sandbox`]). Only local Code
/// sessions have tools on this computer; it is loaded also while the sandbox is off, so turning
/// it on applies to running sessions.
pub(super) fn sandbox_args(config: &AppConfig, options: &mut SpawnOptions) {
    if !sandbox::SUPPORTED {
        return;
    }
    let Some(exe) = &config.exe else {
        return;
    };
    match sandbox::install_extension(&config.sandbox_dir) {
        Ok(extension) => {
            options
                .extra_args
                .extend(["--extension".into(), extension.into()]);
            options
                .env
                .push((sandbox::BIN_ENV.into(), exe.clone().into()));
            options
                .env
                .push((sandbox::DIR_ENV.into(), config.sandbox_dir.clone().into()));
        }
        Err(error) => log::warn!(
            "commands are not sandboxed: could not write the extension to {}: {error}",
            config.sandbox_dir.display()
        ),
    }
}

/// The extension of `generate_image` ([`image_gen::EXTENSION_SOURCE`]), in chats and Code sessions
/// on this computer (it reaches the engine's server here). Chats offer it while its switch is on
/// (the extension reads it before each message); Code sessions get it with `--tools`, like the
/// other optional tools.
pub(super) fn image_args(config: &AppConfig, mode: Mode, options: &mut SpawnOptions) {
    match image_gen::install_extension(&config.images_dir) {
        Ok(extension) => {
            options
                .extra_args
                .extend(["--extension".into(), extension.into()]);
            options
                .env
                .push((image_gen::DIR_ENV.into(), config.images_dir.clone().into()));
            let mode = if mode == Mode::Chat { "chat" } else { "code" };
            options.env.push((image_gen::MODE_ENV.into(), mode.into()));
        }
        Err(error) => log::warn!(
            "pictures cannot be made: could not write the image extension to {}: {error}",
            config.images_dir.display()
        ),
    }
}

/// The extension that connects MCP servers where they are used and asks before a tool changes
/// something ([`mcp_servers::EXTENSION_SOURCE`]). It takes the place of pi's own MCP support, which
/// connects all of them everywhere and doesn't ask.
pub(super) fn mcp_args(config: &AppConfig, mode: Mode, cwd: &Path, options: &mut SpawnOptions) {
    match mcp_servers::install_extension(&config.mcp_dir) {
        Ok(extension) => {
            options
                .extra_args
                .extend(["--extension".into(), extension.into()]);
            let mode = if mode == Mode::Chat { "chat" } else { "code" };
            options.env.extend([
                (mcp_servers::DIR_ENV.into(), config.mcp_dir.clone().into()),
                (mcp_servers::MODE_ENV.into(), mode.into()),
                (mcp_servers::FOLDER_ENV.into(), cwd.into()),
            ]);
        }
        Err(error) => log::warn!(
            "MCP servers are not connected: could not write their extension to {}: {error}",
            config.mcp_dir.display()
        ),
    }
}

/// Where the helper finds the settings of document parsing.
pub(super) fn document_dir_env(config: &AppConfig, options: &mut SpawnOptions) {
    options.env.push((
        documents::config::DIR_ENV.into(),
        config.documents_dir.clone().into(),
    ));
}

/// pi's arguments and environment for a chat: the web tools and python (see [`spawn_options`]).
pub(super) fn chat_args(config: &AppConfig, options: &mut SpawnOptions) {
    let extension = match (
        &config.exe,
        deepsearch::install_extension(&config.deepsearch_dir),
    ) {
        (Some(exe), Ok(extension)) => Some((exe, extension)),
        (None, _) => {
            log::warn!("web search is unavailable: the app's own executable could not be found");
            None
        }
        (_, Err(error)) => {
            log::warn!(
                "web search is unavailable: could not write its extension to {}: {error}",
                config.deepsearch_dir.display()
            );
            None
        }
    };
    let Some((exe, extension)) = extension else {
        options.extra_args.push("--no-tools".into());
        return;
    };
    // The python tool comes along when its extension can be written.
    let python = match python_tool::install_extension(&config.python_dir) {
        Ok(path) => Some(path),
        Err(error) => {
            log::warn!(
                "chats cannot compute with Python: could not write its extension to {}: {error}",
                config.python_dir.display()
            );
            None
        }
    };
    let tools = deepsearch::TOOL_NAMES
        .into_iter()
        .chain(python.is_some().then_some(python_tool::TOOL_NAME))
        // Offered only while its switch is on (its extension decides).
        .chain([image_gen::TOOL])
        // Those of the servers turned on in the chat (the same goes for them).
        .chain(["mcp__*"])
        .collect::<Vec<_>>()
        .join(",");
    options.extra_args.extend([
        "--tools".into(),
        tools.into(),
        "--no-mcp".into(),
        "--extension".into(),
        extension.into(),
    ]);
    if let Some(python) = python {
        options
            .extra_args
            .extend(["--extension".into(), python.into()]);
        options
            .env
            .push((python_tool::BIN_ENV.into(), exe.clone().into()));
        options.env.push((
            python_tool::DIR_ENV.into(),
            config.python_dir.clone().into(),
        ));
    }
    options
        .env
        .push((deepsearch::BIN_ENV.into(), exe.clone().into()));
    options.env.push((
        deepsearch::config::DIR_ENV.into(),
        config.deepsearch_dir.clone().into(),
    ));
    document_dir_env(config, options);
}
