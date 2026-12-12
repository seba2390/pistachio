# Architecture

[MAP.md](MAP.md) lists every crate and every folder of the app crate, with what each is for. This
page is about how they work together.

Only `app` and `widgets` depend on the UI toolkit; everything else is plain Rust with its own tests. The app
keeps a pi process alive only for the visible chat, for chats whose agent is still working and for
chats whose agent watches a command (`monitor`). The image engine's server runs only while
`generate_image` is switched on and a model is downloaded; it drops the model's weights after five
minutes without a picture.

## App crate layout

`crates/app/src` holds `main.rs` and one folder per module, named for what it is about
([MAP.md](MAP.md) lists them).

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
- A module with submodules is `<name>/mod.rs` (clippy checks), with its `mod` lines in one sorted
  block at the top. Tests longer than a screen or so go in its `tests.rs`.
- Give an item the narrowest reach that works: private, then `pub(super)`, then
  `pub(in crate::…)`.
- A new top-level folder is a new feature: add it to the table, and start its `mod.rs` with one line
  that says what it is for, which goes into the map.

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
  settings and what is left of the model's context (`Room` in
  `crates/app/src/chat/composer/document.rs`).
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
- The log file (`crates/app/src/app/logfile.rs`) never makes a caller wait: a line is formatted where it is
  logged and handed to a writer thread through a bounded queue (a full queue drops lines and
  counts them); the writer flushes once per burst. Debug lines are never formatted for it.
- The terminal repaints only on the emulator's coalesced wakeups and copies just the visible
  viewport into a reused buffer; a hidden terminal costs nothing.
