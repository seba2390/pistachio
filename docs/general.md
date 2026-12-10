# General

What each part of Pistachio does and how to use it. The settings of a feature are described on
its page under Settings in the menu.

## Chat and Code

The switch at the top of the sidebar picks the mode (⌘1 / ⌘2); its third tab, [Projects](#projects) (⌘3), lists your projects.

Code
: The coding agent in a folder, with pi's tools (read, write, edit, bash). Sessions are
  grouped under their folder in the sidebar, including ones started from pi in the terminal. A
  new session (⌘N) asks for the folder: a recent one, another folder, or one on an
  [SSH host](settings/ssh-connections.md). It never picks one by itself.

Chat
: Plain conversation with **no file or shell tools**: the model can't read, write or run
  anything on your computer. Its only tools are [web search](#web-search) (while it is on),
  [Python](#python-in-chats) and, once you switch it on, [image generation](#image-generation).
  Attached files go along as text, and `!` commands are off.

Both modes list their conversations in the sidebar, where you can search, rename and move them
to the trash. Opening one shows its history at once, read from pi's session file, without
waiting for pi to start. If pi stops (a crash or a failed start), the chat offers
**Restart pi** on the same session, and anything not yet sent goes back into the message box.

pi gets your login shell's environment (API keys, proxies, cloud settings), also when
Pistachio is started from the Dock or a desktop launcher.

## Projects

A project keeps conversations about one thing together, in Chat and Code alike, with the files
that belong to them.

- **Projects** (⌘3), next to Chat and Code at the top of the sidebar, lists your projects and
  opens the New project page (Chat and Code likewise open their start screens).
  **New project**, above the search field, opens a page in the middle of the window: pick
  **Local** or **Shared**, name the project and click **Create project** (or press Enter).
  The project's start screen follows: **New session** (in a recent folder or one you choose)
  and **New chat** side by side, each starting a conversation in the project.
  **Back** leaves the page without making one. A project folds open to show its files and its
  conversations, chats and Code sessions together, each marked with its icon. Conversations
  in a project no longer show under Chat or Code.
- **Files** in a project lists its newest files. Click one to see it in Pistachio: a picture in
  the picture viewer (← and → go through the project's other pictures), a PDF in the PDF viewer,
  text in the text viewer. Office documents open in their own app. **Open in Finder** on the row
  (or **All files**) opens the folder. PDFs and pictures always open in Pistachio's viewer, also
  from a link in an answer.
- To add a file to a project, point at its link in an answer and click the share button that
  appears on its left, or use the share button on a file in the **Files** tab. **Share all
  files**, under the Files tab's list, adds every file of the folder (git's ignored files left
  out), after telling you how many and how big.
- An added file is followed: when you change it, the project's copy changes too; when you rename
  it, the copy is renamed. Deleting it on your computer keeps it in the project, shown as
  "deleted here". Only **Remove from the project** (the trash can on its row, under Files)
  takes it out.
- What joins a project by itself is its sharing mode, in its settings: **Files** adds what the
  agent writes or edits, and documents its commands make in the folder (a PDF from LaTeX, a
  chart), when it finishes; **By hand** (the default) adds only what you add.
- The chat and code buttons on a project start a new chat or Code session in it. A Code session starts in the
  folder of the project's latest Code session; with none, in the open session's folder, else
  Pistachio asks which folder. The conversation joins the project with its first message.
- The box button on a conversation moves it into a project, to another one or out of its
  project. Side chats go with their conversation.
- The agent is told only which project it is in. It works in its folder as usual; Pistachio
  takes care of the project's files. A conversation moved into a project learns of it when it
  is opened again.
- The gear on a project opens its settings: its name, its sharing mode, its members (shared) and
  **Delete project**. The other buttons rename it or move it, with its files, to the trash. Its
  conversations stay.

Projects are kept on this computer, in `~/.pi/agent/pistachio/projects/`.

### Shared projects

A shared project's files are shared with the people you invite, through your Google Drive.
Nobody needs the Google Drive app.

- On the **New project** page, pick **Shared**. The first time, **Sign in with Google** opens
  Google's sign-in page in your browser; allow Pistachio to see and change your Drive files
  (the only thing it asks for). If Drive access was left out, the browser asks for it again
  before you go back to Pistachio.
  The page waits for the browser meanwhile (**Cancel** stops waiting). Signed in, it shows your
  Google account; **Create shared project** makes the project. Pistachio stays signed in.
- The Google account you're signed in with is at the bottom of the sidebar, above Settings,
  with its initial and name (point at it for its address). Point at it and click the log-out
  icon at its right to **Log out**: its shared projects leave the sidebar until you sign in
  with it again (nothing is deleted), and another account sees only its own. Signed out, a
  **Sign in with Google** button is there instead, and the account's shared projects come
  back once you sign in.
- **Settings → General → Shared projects** shows the Google account in use. **Sign out**
  does the same as Log out; **Use another account** signs out and opens Google's
  sign-in page to pick another one (it sees only the projects it was invited to). The New
  project page offers **Use another account** too.
- The project's folder is made in a **Pistachio** folder in your Drive.
- After **Create shared project**, a card asks how it shares by itself: **Everything** (your
  conversations and the files they make), **Files only**, or **Only what I share** (share
  buttons only). The project's settings change it later.
- Under a shared project, a face per member shows who is in it; an outlined face is invited but
  hasn't joined yet. The **+** invites people: type their addresses (a comma or space after one
  makes it a chip) and pick their access beside them: **Read and write**, or **Read** (they get
  the files but share nothing). Pistachio emails them an invitation from your Gmail, with the
  Pistachio logo and an **Open in Pistachio** button that opens Pistachio, which asks before
  joining the project (who shared it, and that its files download to your computer). The first time, your browser asks you to allow Pistachio to send email as you; if
  you don't (or the address has no Google account), Google Drive's own sharing email carries
  the link instead. The people with access are listed below; the project's owner
  can change their access or remove them there, or in the project's settings. Someone removed
  leaves the list at once; Drive follows in the background, and they come back if it fails.
- Each file under **Files** shows where it is: a spinner while it uploads, a green light once
  it is shared, a red one when syncing fails (point at it for why).
- Pistachio keeps the project's files the same as Drive's every 30 seconds while it is open, so
  everyone's changes arrive even when the others are offline. A file deleted by one member is
  deleted for all (Drive keeps it in its trash for 30 days). A file changed by two members at
  once is kept twice: the second copy is named `name (conflict, who).ext`.
- When a shared project can't sync (no network, signed out, its Drive folder gone), a warning
  sign shows next to its name, and under it the reason with **Try again** (or **Sign in**,
  which opens Google's sign-in page in your browser). A notification says so once, when it starts failing.
- Clicking an invitation link (or the button in the invitation email) opens Pistachio in
  Projects, and while Pistachio is open hands it to the open Pistachio, on every system.
- With **Everything**, your conversations in the project are shared too. The others see them
  under the project with your initial, and read them; **Copy to continue** makes a conversation
  of their own from one, in the same project. Turning Everything off takes yours out of Drive.
  Otherwise conversations stay on each member's computer, unless you share one: point at a
  chat or Code session in the sidebar and click the share icon, or click **Share** at the top
  right of the window. A shared one has a green people icon in the sidebar and **Shared** at
  the top right, whose menu has **Stop sharing** (it then leaves Drive).

## The conversation

- Answers stream in as Markdown. Thinking is collapsed ("Thought for 4s"), and each turn ends
  with how long it took.
- Tool calls sit on a thin rail on the left, in a quieter style than the model's text. Shell
  commands are labelled by what they do ("Read Cargo.toml", "Ran cargo test"); click one to see
  the command and its output. A command that isn't fully understood (loops, `$(…)`, flags that
  could change files) is shown as written, so a label never hides a change.
- Runs of calls that only look around (reading, listing, searching) fold into one
  "Explored · N steps" row.
- Edits show as inline diffs with syntax colors.
- LaTeX math is drawn: `$…$` and `\(…\)` inline, `$$…$$` and `\[…\]` as blocks. Prices like
  "$5 and $10" stay text.
- Pictures the agent reads show as thumbnails; click one for the picture viewer. Its bar zooms
  (also ⌘ + / ⌘ − / ⌘ 0, a pinch, or ⌘ and the scroll wheel), shows actual size (1:1), rotates,
  crops (drag over the part to keep), shows black and white and undoes, and **Save to…** saves
  the picture as shown. Drag or use two fingers to move a zoomed picture; a double click
  switches between fitted and actual size. ← / → browse, Esc closes it. Edits never change the
  file the picture came from.
- In Code mode, a file of the folder that an answer names (`main.rs`, `src/main.rs:12`) is a
  link that opens it in the [Files panel](#side-panels-and-terminal), at the line if one is
  given.
- From two prompts on, dots at the left edge mark each prompt. Hover one to preview it, click
  it to jump there.
- **Find in chat** (⌘F) searches prompts, replies, thinking and tool output, collapsed rows
  included. Enter / Shift+Enter (or ⌘G / ⌘⇧G) go to the next / previous match, Esc closes it.
- Esc closes the picture, PDF and text viewers.
- Ctrl+T expands all thinking, Ctrl+O all tool output.
- **Tokens per second.** While a reply streams, a pill slides down under the top bar: a line of
  the model's speed over the last seconds and its speed now ("~31 tok/s"). When the reply ends it
  turns gray with the reply's exact average ("avg. 30 tok/s"), which stays while the model works
  on (between the replies of a deep search, say), and slides away a few seconds after it is done.
  The live figure is an estimate from the streamed text; Pistachio calibrates it for each model
  against the exact token counts of its finished replies, and hovering the pill says how far off
  it has been for that model on average (usually a few percent). A model that thinks without
  streaming its thinking, or streams only a summary, gets no live figure, since the tokens it
  writes can't be seen; a new model shows only the exact average until one of its replies has
  been checked. Replies that call a tool (a web search, say) aren't used for that check, since a
  tool call costs tokens that never stream. A local server that reports no token counts at all
  gets estimates throughout, also for the average ("avg. ~30 tok/s").

## The message box

The message box works like pi's terminal.

- **Enter** sends; while the agent works it steers the current turn. **Alt+Enter** queues a
  follow-up instead. **Esc** interrupts (queued messages come back to the box). Shift+Enter
  is a new line.
- `/` completes commands, `@` mentions a file (paths with spaces are quoted), `!command` runs a
  shell command with live output (Esc stops it). ↑ / ↓ in an empty box go through earlier
  prompts.
- The paperclip attaches files. Each shows as a card with a small picture of it. When the model
  can't see pictures, the box says it gets only the text.
  [Documents](settings/document-parsing.md) (PDF, Word, Excel, …) are read as Markdown in
  chats.
- Below the text: the working folder and machine (Code), the model and thinking level
  (Shift+Tab cycles thinking), and a wheel that shows how much of the context window is used.
  In chats, the globe sets [web search](#web-search). In Code sessions on this computer, a
  shield shows the [sandbox](#sandbox-and-the-git-gate).
- Messages typed while pi is starting or busy are listed above the box as "Waiting to send"
  ("Starting <model> on this computer" while a local model loads), each with a cancel button. A draft you haven't sent stays with its session.
- The microphone button [dictates](settings/speech-to-text.md).

pi's own commands work: `/new`, `/compact`, `/name`, `/model`, `/thinking`, `/session`,
`/copy`, `/settings`, `/reload` (restarts pi on the conversation), `/login` and `/logout`
(pi's sign-in, in a terminal), `/quit`. Extension commands, prompt templates and
`/skill:…` go to pi unchanged.

## Branches and side chats

- Hover a prompt for **Copy** and **Edit**. Hover the end of a turn for **Copy reply**,
  **Retry** (newest turn) and **Branch from here**. Edit, Retry and branching continue in a new
  session, like pi's `/fork`; the original stays in the sidebar.
- `/fork` picks a message to branch from, `/clone` copies the session, `/resume` opens an
  earlier one, `/export [path]` writes HTML and opens it (a chat's goes to Downloads, named after
  the chat), and `/share` makes a secret GitHub gist (with `gh`).
- **Side chat** (⌘⇧N, `/side`, or the tab on the chat column's right edge) opens a second
  conversation in a column to the right, with everything the conversation has so far, also
  while its agent is working. The original keeps going. The side chat is a session of its own,
  with the same model, folder and machine, listed under its conversation in the sidebar. Its
  top bar moves it to the main column or closes it.

## Background sessions

Switching away from a conversation that is working keeps it running. Its sidebar row shows a
spinner, then a green dot when it finishes, and a notification says so. One whose agent
[watches a command](settings/tools.md#watching-commands-in-the-background) keeps running too,
until its watchers have ended. Questions from
extensions in a background conversation wait until you open it (amber dot), so they are never
answered in the wrong one. Notifications and the Dock bounce can be turned off under
[Settings → General](#settings-general).

## Side panels and terminal

Right panel (⌘⌥B)
: **Diff** (⌘⇧D) shows the working folder's git changes with syntax colors. **Files** (⌘⇧E)
  is a file tree. Click a file to read it in the panel, with line numbers (← goes back).
  **Mention**, the **+** on a row, or ⌥-click puts an `@path` mention in the message box.
  **Watchers** shows while the agent watches commands in the background (the
  [`monitor` tool](settings/tools.md#watching-commands-in-the-background)); it opens by itself
  for a session's first watcher, and **N watching** in the header opens it again.

Terminal (Ctrl+`)
: An integrated terminal at the bottom, in the session's folder. Drag its top edge to resize
  it. Each folder keeps its own shell, so a dev server keeps running when you switch sessions.

For sessions on an SSH host, both panels and the terminal work on the host.

## SSH remotes

In Code mode, the device button next to the folder ("This computer") runs pi on another
machine. **Add SSH connection…** lists the hosts in your `~/.ssh/config` or takes a custom one.
pi runs on the host, through your system `ssh` (your config, keys and agent apply), and is
installed there automatically if it is missing. The models you have on this computer work on
every host, and your keys never leave this computer. See
[SSH connections](settings/ssh-connections.md).

## Web search

In chats, the globe next to the paperclip chooses how the model uses the web, per chat
(`/websearch off|search|deep` works too):

- **Search**: a few searches and pages, then a concise answer with links.
- **Deep search**: a researched, sourced report. The model splits the question, searches from
  several angles, reads many pages, and its report is checked against the sources before it is
  shown. A slider sets the effort, from Light to Max.

The search service and limits are on [Web search](settings/web-search.md).

## Python in chats

Chats work numbers out in Python instead of estimating them (sums, logarithms, series,
statistics), and use it for small jobs a program does more reliably than reasoning: counting
words, sorting or reformatting text, regular expressions, JSON, dates. The code runs in
[Monty](https://github.com/pydantic/monty), a Python interpreter with no files, network,
environment or programs, stopped after 5 seconds or 256 MB. The chat shows the call as
"Computed" with its result; expand it for the code, which shows as the model writes it.

Turn it off under [Settings → General](#settings-general) → Chat mode or on
[Tools](settings/tools.md).

## Image generation

With the `generate_image` tool the model makes pictures on this computer, in chats, Code
sessions or both. It is off until you switch it on in [Settings → Tools](settings/tools.md) and
needs a model from [Settings → Image generation](settings/image-generation.md); switching it on
without one offers one. In the conversation the picture forms in a card in the middle: each
step's preview sharpens out of large pixels, with a progress bar and **Stop**. Click the finished
picture to open it in the picture viewer, or the card's line to see the prompt the model sent.
In a conversation in a project, a share button beside the picture's corner button adds it to
the project (shares it, in a shared one).

## Sandbox and the git gate

In Code sessions on this computer (macOS and Linux), the agent's commands run in a sandbox
(Seatbelt on macOS, bubblewrap or Landlock on Linux), and pi's file tools keep to the same
rules. Commands see the session's folder and the folders you allow, never your keys, and reach only the
websites you allow.

When the agent needs your logins (`git push` and `pull`, `gh`, signing a commit), a card above
the message box says exactly what will happen and asks: **Allow**, **Always** (for this
folder) or **Don't allow**. Allowed commands run outside the sandbox, and the agent gets only
their output.

The shield next to the folder shows the session's sandbox; its menu runs the folder without
one (or with one again). Everything is set on
[Sandboxing & Security](settings/sandboxing-and-security.md).

## Skills

The **Skills** button under the Chat | Code switch lists every skill: the ones that come with
Pistachio, your own (`~/.pi/agent/skills`, `~/.agents/skills`) and your folders'
(`.pi/skills`, `.agents/skills`), on this computer or the SSH host.

- **+** writes a new `SKILL.md` into your skills or a folder's `.pi/skills`. Optionally it is
  used only when you call it.
- Click a skill to edit it, turn it off or move it to the trash.
- pi loads a folder's skills only if the folder is trusted. The page shows whether it is and
  can trust it (saved in pi's `trust.json`, like `/trust`).

pi reads skills when it starts, so a change restarts it on the same session.

## Models

**Add or change models…** in the model menu (or [pi & models](settings/pi-and-models.md))
connects a locally hosted model (Ollama, LM Studio, llama.cpp, vLLM and others, on this device
or another) or an API provider. It can also deploy a new model, on this device or on another one
saved as an SSH connection: it scans that device's hardware, suggests models that run well on
it, and downloads and runs one there on request. The startup model and thinking level are set there too.

In the model menu, a model you host yourself (on this computer or another device of yours) has
a light before its name: yellow while Pistachio checks whether its server answers, then green
when it does or red when it doesn't. The picked model shows its light beside its name under the
message box too. Opening the menu checks again, as does picking another model. For a session on
an SSH host, the check runs from that host.

## Settings → General

```{image} /_static/screenshots/general-appearance-light.webp
:class: shot only-light
:alt: Settings → General: Appearance
```

```{image} /_static/screenshots/general-appearance-dark.webp
:class: shot only-dark
:alt: Settings → General: Appearance
```

Settings opens with ⌘, or the button at the bottom of the sidebar. Every change is saved at
once.

Appearance
: **Theme** (follow the system, light or dark), **Code colors** (the syntax palette, with a
  preview), **Working indicator** (how a working agent is shown) and **Text size** (scales
  the whole interface).

Start
: Pistachio starts in Chat, on its start screen. **Reopen the last session** opens the last
  session instead, also for sessions on SSH hosts.

Shared projects
: **Google account**: the account [shared projects](#shared-projects) sync through, with
  **Sign out** and **Use another account**; **Sign in with Google** when signed out.

Chat mode
: **Compute with Python** turns [Python in chats](#python-in-chats) on or off. Applies from the
  next message, also in open chats.

Background chats
: **Notifications** when a chat working in the background finishes or asks something.
  **Bounce the Dock icon** (macOS) or **Flash the window** when that happens while Pistachio is
  not in front.

Updates
: **Check for updates when Pistachio opens**, and **Check now**.

Log file
: **Keep a log file** (on by default) and **Show in Finder** (**Show in Folder** on Linux and
  Windows); see [Log file](#log-file).

## Finding pi

When Pistachio opens, it checks that it can start pi: the program set in
[Settings → pi & models](settings/pi-and-models.md), or `pi` on your `PATH` (the login shell's
too). If pi is elsewhere, in Pistachio's own install or where npm, nvm, fnm, Volta, asdf, mise,
n, nvm-windows, Scoop, pnpm, Bun, Yarn or Homebrew put it, Pistachio uses that one and sets it as
the pi program. If pi is nowhere, a card says so:

- **Install pi** installs it from npm into `~/.pistachio/server` (`%USERPROFILE%\.pistachio\server`
  on Windows), with Node.js 22 from nodejs.org (checked against its checksum) when the computer
  has no recent one. No administrator rights are needed, nothing outside that folder changes, and
  deleting the folder undoes it. It shows each step; if it fails, it says why.
- **Find pi…** asks for the `pi` program (or the folder it is in), checks that it runs and uses it.
- **Not now** closes the card; sessions can't start until pi is found.

## Updates

When Pistachio opens, it asks GitHub for the latest release (no personal data is sent). If
there is a newer one, a prompt shows what's new:

- **Update** installs it the way Pistachio was installed (Homebrew, the app bundle, the
  `.deb` or `.rpm`, the tarball's binary, or `pistachio.exe` on Windows), checked against GitHub's checksum, and opens the
  new version. If anything fails, the old version stays.
- **Download instead** opens the download in your browser. A version can also be skipped.

Nothing is downloaded without a yes. After an update, Pistachio shows what changed.

Every download in Pistachio (updates, local models, document parsers, speech, naming and image
models, SearXNG) first checks that the internet can be reached. When it can't, its button shows a
crossed-out Wi-Fi icon and says **No internet**; clicking it checks again.

While a download runs, it shows what it is doing and the percent, a bar, how much of how much has
arrived, the speed and the time left. The × beside the bar cancels it (an app update has none).

## Crash reports

If Pistachio crashes, it keeps a report in `~/.pi/agent/pistachio/crashes/`, and the next time it
opens a card says so:

- **Report…** opens a new issue on GitHub in your browser, with the report filled in. You see
  it first and decide whether to post it.
- **Show report** shows the whole report, and **Copy** copies it.
- **Dismiss** closes the card. Either way, a report is offered only once.

Nothing is sent by the app. The report holds the version, the system, where the crash happened,
its message and the steps that led there, with your home folder written as `~`; nothing from your
conversations is in it. Crashes in native code (a graphics driver, say) can't be caught this way.

## Log file

Pistachio keeps a log of events and errors in `~/.pi/agent/pistachio/logs/pistachio.log`, so a
problem can be looked into after it happened: pi starting and stopping (when pi stops on its own,
how it exited and the last of what it wrote), SSH connections connecting, failing or dropping,
downloads and settings that failed, and crashes. If something goes wrong, **Help → Show Log File**
(or **Show in Finder** under Settings → General → Log file) shows the file, to attach to an issue
or send to whoever helps you.

It never holds your messages, prompts, answers or the contents of files. Home folders are written
as `~` (also an SSH host's), and anything that looks like a key, token or password is hidden. It
stays on your computer: Pistachio sends it nowhere.

Logging never makes the app wait: lines are written in the background. The file is at most about
2 MB; past that it becomes `pistachio.1.log` and a new one starts, so the two together stay under
about 4 MB. Turning **Keep a log file** off stops it and deletes both files.

## Keyboard shortcuts

| Key | Action |
|---|---|
| Enter / Shift+Enter | Send (steers while the agent works) / new line |
| Alt+Enter | Queue a follow-up |
| Esc | Interrupt (wherever the focus is in the window), or stop a `!command` or `/compact` |
| Alt+↑ | Put queued messages back in the message box |
| Shift+Tab | Cycle thinking level |
| Tab / Enter | Complete the highlighted `/` command or `@file` |
| ↑ / ↓ | Earlier / later prompts (in an empty message box) |
| ⌘⇧Space | Dictate: hold to talk, or tap to start and stop |
| Ctrl+T / Ctrl+O | Expand all thinking / tool output |
| ⌘N | New chat or session |
| ⌘⇧N | Side chat |
| ⌘1 / ⌘2 / ⌘3 | Chat / Code / Projects |
| ⌘B / ⌘⌥B | Sidebar / right panel |
| ⌘⇧D / ⌘⇧E | Diff / Files panel |
| Ctrl+` | Terminal |
| ⌘F | Find in the conversation |
| ⌘W / ⌘M | Close the window (the app keeps running) / minimize |
| ⌘, | Settings |

Use Ctrl instead of ⌘ on Linux and Windows.

## Files and environment

Pistachio keeps its own files in `~/.pi/agent/pistachio/`:

| Path | What |
|---|---|
| `settings.json` | The app's settings |
| `hosts.json` | Saved SSH connections |
| `chat/` | The empty folder chats run pi in |
| `projects/` | [Projects](#projects): each one's `project.json` and `artifacts/` folder |
| `deepsearch/` | Web search settings and prompts |
| `sandbox/settings.json` | Sandbox settings |
| `documents/` | Downloaded document parsers |
| `speech/`, `naming/` | Downloaded speech and naming models |
| `images/` | Downloaded image models and their engine; `output/` holds the pictures of chats |
| `tools/texts.json` | Your edits to Pistachio's tool texts |
| `crashes/` | [Crash reports](#crash-reports), the last 10 |
| `logs/` | The [log file](#log-file), and the one before it |

`PISTACHIO_PI_BIN=/path/to/pi` chooses the pi to run, ahead of the setting.
