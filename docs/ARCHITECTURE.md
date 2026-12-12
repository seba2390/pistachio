# Architecture

```
crates/
  pi-rpc/       typed protocol (serde mirror of pi's rpc-types), strict JSONL framing, client, process
  transcript/   pure reducer: pi events / stored messages → renderable transcript (no UI, no I/O)
                and the tokens-per-second meter, calibrated per model on its finished replies
  pi-sessions/  index of pi's session files for the sidebar; writes the file a side chat starts from
  projects/     Projects: named groups of conversations (their session files) that share a
                files folder; saving and loading them, the files added from elsewhere and followed
                (tracked.json), and syncing files and conversations with Google Drive
  google/       Google from the desktop: sign-in (OAuth with PKCE through a loopback address),
                the account kept in a file only the user can read, and the Drive and Gmail calls
                shared projects make
  pi-config/    editing pi's config: models.json, SKILL.md front matter, the trust store; what a
                model server offers and how it takes thinking levels (the requests, and reading the answers);
                what public lists say of an online service's models (tokenrouter.json)
  workspace/    git status/diff (git CLI) + gitignore-aware file listing + fs watcher
  remote/       SSH: ~/.ssh/config discovery, saved hosts, shared connections, remote probes,
                pi auto-install, askpass prompts, remote sessions, the RemoteShell for workspace
  term/         terminal backend: alacritty_terminal + PTY, UI-agnostic snapshots
  titles/       automatic conversation names: title clean-up, the one-shot `pi --print` call, and
                small local models (quantized GGUF via candle, pure Rust)
  deepsearch/   chat web search (search / deep): search backends, public-only fetching, page text extraction,
                passage ranking, checking reports, settings, and the pi extension that runs them via the app
  documents/    PDF and Office files as Markdown: the built-in reader, the parsers that can be downloaded
                (pinned and checked), running one per document, and the pi extension for `read` in Code
  fileshare/    shared projects on one's own device: the file server (store, iroh protocol,
                confinement, invite links), its commands (`pistachio-fileshare`, or the app with
                `--fileshare`), setting it up on this device, and the client the app syncs with
  sandbox/      the sandbox for the agent's tools in local Code sessions: settings, rules per project,
                Seatbelt (macOS), bubblewrap and Landlock (Linux), low integrity (Windows),
                the helper and its pi extension
                (which also has `monitor`: commands watched in the background that wake the agent)
  searxng/      a private SearXNG for web search: downloading it on request (pinned and checked), running it,
                checking one at an address
  python-env/   what both download with: uv, a private Python and locked packages
  python-tool/  the `python` tool of chats: Monty, a sealed Python interpreter, run in a helper per
                call, and its pi extension
  local-models/ models suggested for this computer: hardware scan, the pinned catalog (from
                local-llm-radar), suggestions (tiny, fast, balanced, most capable), downloading
                engines and models, running them; and the shell scripts that do the same on
                another device over SSH
  image-gen/    pictures made on this computer: the four image models and stable-diffusion.cpp's builds
                (pinned and checked), which fit this computer, the engine's server, and the pi
                extension of `generate_image` that streams each step's preview
  pi-install/   pi on this computer: finding it (PATH, npm and Node.js version managers' folders),
                checking it, installing it into ~/.pistachio/server (with Node.js if needed)
  platform/     the OS: child processes without console windows on Windows (`no_window()`, for
                every program the app starts there) and Windows' own hardware APIs
  shell-env/    the user's login-shell environment (PATH, API keys) for the processes the app starts
  relay/        the model relay: pi on an SSH host uses this computer's models over the connection,
                its credentials never leaving this computer
  updates/      the app's own updates: the latest release on GitHub, installing it in place, and
                what changed since the version that ran before (from CHANGELOG.md)
  widgets/      the shared UI on gpui-kit: theme and palette, Code colors, buttons, dialogs, lists,
                menus, spinners and the other widgets the views share, and the demo marks; nothing
                in it knows the app's state
  app/          the GPUI application (binary `pistachio`)
```

Only `app` and `widgets` depend on the UI toolkit; everything else is plain Rust with its own tests. The app
keeps a pi process alive only for the visible chat, for chats whose agent is still working and for
chats whose agent watches a command (`monitor`). The image engine's server runs only while
`generate_image` is switched on and a model is downloaded; it drops the model's weights after five
minutes without a picture.

## App crate layout

`crates/app/src` holds `main.rs` and one folder per module, named for what it is about:

```
app/       the app itself: how it was started (config), its settings and remembered UI state, the
           theme, actions and keys, crash reports, the log file, response-time measurements
ui/        UI pieces that need the app's state: download buttons, device cards, hardware facts,
           syntax colors (those that don't are in the widgets crate)
pi/        a conversation's pi process and its live state (session/), where pi runs, and what its
           tools use on this computer: the sandbox's settings, SearXNG, the document parsers
hosts/     SSH hosts: connections, pi and sessions there, the dialogs to add and edit them (ui/)
models/    the Models dialog (dialog/), local models here and on other devices, and the store of
           small models the app downloads
projects/  Projects: their files, sharing through Google Drive (shared/) or a device of one's own
           (hosted/), and their dialogs (ui/)
skills/    the Skills page and the skills that come with the app
stt/       speech to text
naming/    automatic conversation names
imaging/   image generation
chat/      the chat column: conversation/, composer/, viewers/ (pictures, PDFs, text) and
           extension_ui/ (what extensions ask)
panels/    the right panel (changes, files) and the terminal
sidebar/   the left sidebar
settings/  the Settings page
demo/      demo mode's storyboard and cursor
window/    the main window, which puts all of it together, and what drives the whole window: the
           demo's runner and the navigation benchmark
```

**Who may use whom.** `app/` is the bottom and uses no other module. `window/` is the top and only
`main.rs` uses it. The modules between use each other only as the table in
`crates/app/tests/layers.rs` lists, and `cargo test` fails on a `crate::` path that isn't in it.
The exceptions are named there by file: the saved settings hold two features' choices (speech to
text, names), and the start's configuration holds the demo's storyboard. If a module further down
needs something from one further up, move the code down, send an event, or pass it in; add an
entry to the table only when the dependency is really meant.

**Where a new file goes.**

- Logic without UI goes in a crate of its own or an existing one, not here (see above).
- Otherwise it goes in the folder of the feature it serves, not in `src/` itself (the same test
  checks that). Something several features need goes in `ui/` if it is drawn, in `app/` if it is
  about the app itself, and in the `widgets` crate if it needs none of the app's state.
- A module with submodules is `name/mod.rs` (clippy checks), with its `mod` lines in one sorted
  block at the top. Tests longer than a screen or so go in its `tests.rs`.
- Give an item the narrowest reach that works: private, then `pub(super)`, then
  `pub(in crate::…)`.
- A new top-level folder is a new feature: add it to the table and to the list above.

**File size.** The test also fails when a file (tests aside) passes 1,500 lines. That is a
tripwire, not a target: a file that long usually does several jobs, and is then split by job. One
that does a single job stays whole and goes on the test's allowlist, with the reason. Never split a
file only to get under the number.

## Documents

A document is always read by a helper process, the app's own executable run as `--documents-tool`
(or, for a PDF a chat finds on the web, the `--deepsearch-tool` helper that fetched it): it cannot
take the app down, and ends when nobody waits for it. A downloaded parser is one more process per
document, with its own Python, packages and models, no network, a time limit, and its own process
group. It watches its standard input, so it also ends when the helper is killed. Parsers that load
models take turns, across processes, because several would fill the memory.

- The PDF viewer (`documents::viewer`) keeps one helper for as long as it shows a file: it asks for
  one page at a time and gets its pixels and links. A page that breaks the helper, or takes too
  long, is marked, and another helper draws the next one. Pages are laid out without drawing them
  (`viewer::layout`), so only what is looked at is drawn and kept.
- `web_fetch` turns the Markdown into blocks (`deepsearch::markdown`) and ranks passages as for any
  page.
- Office, OpenDocument and EPUB files are read by `documents::office` in the same helper: XML in zip
  archives, with limits on what is unpacked and no entities, and spreadsheets by calamine.
- Attachments in chats keep the text until the message is sent; one that is too long is cut to its
  outline and what matches the message (`deepsearch::excerpt`). How long is decided then, from the
  settings and what is left of the model's context (`Room` in `chat/composer/document.rs`).
- In local Code sessions an extension handles pi's `tool_result` event for `read` of a PDF: pi has
  decided about and done the read by then, and the result is replaced by the same read (pi's own
  `createReadTool`) of the Markdown. Nothing runs for other files. pi on an SSH host has no parser
  and keeps its own behaviour.

## Performance

- Each column (sidebar, chat, right panel, terminal) is a cached GPUI view: it re-renders only
  when its own state changes, so a streaming answer does not re-render the sidebar or terminal.
- Streaming text is appended to retained markdown state (no full re-parse or copy per delta);
  pi events are drained in batches of up to 512 per UI update.
- Transcript, diff and file lists are virtualized; git, directory listing and session scans run
  on background threads, and session rescans re-read only files whose mtime changed.
- Measured on macOS (release build, ~2700×1750 Retina window): 89 MB physical footprint idle,
  96 MB with the terminal and Diff panel open; the app's own heap is ~9 MB, the rest is GPU
  drawable surfaces. Each live pi process adds ~110 MB (Node), so only the visible chat and
  still-working chats keep one.
- The log file (`app/src/app/logfile.rs`) never makes a caller wait: a line is formatted where it is
  logged and handed to a writer thread through a bounded queue (a full queue drops lines and
  counts them); the writer flushes once per burst. Debug lines are never formatted for it.
- The terminal repaints only on the emulator's coalesced wakeups and copies just the visible
  viewport into a reused buffer; a hidden terminal costs nothing.
