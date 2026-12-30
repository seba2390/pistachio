# Tools

What the model can use in each mode, and how much of its context that takes: every tool's
description goes along with each message. Changes apply to conversations started afterwards.

The page asks pi itself which tools a conversation of each mode gets, so your extensions' tools
are listed too. Those of [MCP servers](mcp-servers.md) are turned on and off there.

## Chat

```{image} /_static/screenshots/tools-chat-light.webp
:class: shot only-light
:alt: The tools of chats
```

```{image} /_static/screenshots/tools-chat-dark.webp
:class: shot only-dark
:alt: The tools of chats
```

No file or shell tools: chats can't touch your computer. The exception is
[MCP servers](mcp-servers.md) you let them use.

| Tool | What it does | Offered |
|---|---|---|
| `python` | Runs short Python programs in a sealed sandbox: maths, text, dates, checks | When its switch is on (the default) |
| `generate_image` | Makes a picture on this computer ([Image generation](image-generation.md)) | When its switch is on (off by default) |
| `web_search` | Searches the web: titles, links and short snippets | While web search is on in the chat |
| `web_fetch` | Reads a web page or PDF as text | While web search is on in the chat |

The Python switch is the same as **Compute with Python** under
[Settings → General](../general.md#settings-general). Switching `generate_image` on, here or
under Code, without an image model offers one, with the one suggested for this computer chosen.

## Code

```{image} /_static/screenshots/tools-code-light.webp
:class: shot only-light
:alt: The tools of Code sessions
```

```{image} /_static/screenshots/tools-code-dark.webp
:class: shot only-dark
:alt: The tools of Code sessions
```

pi's tools and your extensions', in sessions on this computer.

| Tool | What it does |
|---|---|
| `read` | Reads a file, or looks at an image, in the folder |
| `bash` | Runs a shell command in the folder |
| `edit` | Changes part of a file by replacing exact text |
| `write` | Creates a file, or replaces all of its content |
| `grep` | Searches the contents of files (optional) |
| `find` | Finds files by name pattern (optional) |
| `ls` | Lists a folder's contents (optional) |
| `codemode` | Writes a short script that calls several tools at once and keeps only what matters (optional) |
| `request_user_help` | Asks you to do a step the sandbox blocks, and tells the model your answer (while the sandbox is on) |
| `monitor` | Watches a command in the background and wakes the model when its output needs it (optional; macOS and Linux) |
| `generate_image` | Makes a picture on this computer, optionally saved into the folder (optional; needs a model from [Image generation](image-generation.md)) |

On the page, `request_user_help` and `monitor` come first, switched on or off, then the tools
offered with every message, then the others.

The optional tools are off until you turn them on with their switch. They are passed to pi as
`--tools +grep,…`, so the terminal pi isn't affected. The
[sandbox](sandboxing-and-security.md) checks `grep`, `find` and `ls` like `read`, and
`codemode`'s scripts reach files and commands only through the session's tools, which the same
checks cover.

`request_user_help` comes with Pistachio and is on until you switch it off. It is offered only
while the [sandbox](sandboxing-and-security.md#asking-you-for-help) is on for the session's
folder, and changes to its switch apply to conversations started afterwards. The model is told to
use it only when the sandbox blocks something the task needs and there is no reasonable way to do
it inside the sandbox: not for ordinary failures, git or GitHub, websites (Pistachio asks about
those itself) or to try again what you declined.

### Watching commands in the background

`monitor` comes with Pistachio and is off until you switch it on. With it the model can wait for
something that takes minutes, such as a CI run (`gh run watch 412 --exit-status`), a long build
or test run, a deploy or a dev server's log, without polling or keeping you waiting: it starts the
command in the background, says what it watches and ends its turn. The command runs in the
session's folder like `bash` does, in the [sandbox](sandboxing-and-security.md) when that is on.

The model is woken by a message when a line of the command's output matches the pattern it chose
(such as `error|failed`), when the command exits (with its exit code and last lines) or when the
watcher reaches its time limit (an hour unless the model sets another, at most a day). Wake-ups
that come within a couple of seconds of each other arrive as one message, and while the agent
works they wait until it is done. A session has at most 5 watchers running and 6 wake-ups an
hour: more wait for the next hour. Every wake-up costs a turn of the model, so the model is told
to use `monitor` only for waits of minutes or longer and to stop watchers it no longer needs.

What you see:

- **In the conversation**, a row for each watcher the model starts (**Started watching** with its
  name, the command and what wakes it), and a line across the chat each time a watcher wakes
  the model, saying which one and why, with the output that did.
- **The Watchers tab** of the side panel opens by itself for a session's first watcher. It
  lists each running watcher with its command, what wakes the model, how long it has run, its
  last lines of output and a stop button, then the ones that ended, and how many of the hour's
  wake-ups are used. The minimize button closes the panel; it then stays as you leave it.
- **In the header**, while watchers run, **2 watching** opens the tab again.

A watcher you stop isn't reported as a wake-up: the model learns that you stopped it with your
next message. You can also type `/monitor` to list the watchers and `/monitor stop <id>` (or
`all`) to stop them. Watchers end with the session's pi: a conversation that watches something
keeps its pi when you switch to another, until its watchers have ended. The panel shows the
watchers of the conversation in the main column, or a side chat's while only it has some.

## The context meter

```{image} /_static/screenshots/tools-meter-light.webp
:class: shot only-light
:alt: The context meter
```

```{image} /_static/screenshots/tools-meter-dark.webp
:class: shot only-dark
:alt: The context meter
```

Each mode starts with about how many tokens its tools take with every message, and a bar with
each tool's share. It is counted from the text pi sends for each tool (description, parameters
and guidelines in the system prompt), at about 4 characters a token. In chats it also shows the
total with web search on.

## What the model sees

```{image} /_static/screenshots/tools-model-sees-light.webp
:class: shot only-light
:alt: A tool with its What the model sees link
```

```{image} /_static/screenshots/tools-model-sees-dark.webp
:class: shot only-dark
:alt: A tool with its What the model sees link
```

Each tool has a one-line summary, where it comes from (pi, Pistachio or an extension) and its
size. **What the model sees** opens, word for word, what pi tells the model: the description,
the guidelines in the system prompt and the parameters.

The text of Pistachio's own tools (`python`, `web_search`, `web_fetch`, the sandboxed `bash`,
`request_user_help`, `monitor` and `generate_image`) can be changed:

- **Edit** turns the description and guidelines into fields. They are saved as you type to
  `~/.pi/agent/pistachio/tools/texts.json` and used by conversations started afterwards.
- **Use the original text** undoes your changes.
