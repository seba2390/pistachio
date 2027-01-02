# Tools

Every tool the model can use, once, with how **Chat** and **Code** get it side by side.

```{image} /_static/screenshots/tools-list-light.webp
:class: shot only-light
:alt: The tools, with a Chat and a Code column
```

```{image} /_static/screenshots/tools-list-dark.webp
:class: shot only-dark
:alt: The tools, with a Chat and a Code column
```

A column says how that mode gets the tool:

- **A switch** turns it on or off. Changes apply to conversations started afterwards; those of
  [MCP servers](#mcp-servers-in-the-list) also to open ones, from the next message on.
- **Always**: it goes along with every message.
- **With web search**: while web search is on in the chat.
- **–**: that mode doesn't have it. Chats have no file or shell tools, so they can't touch your
  computer; the exception is MCP servers you let them use.

The page asks pi itself which tools a conversation of each mode gets, so your own pi extensions'
tools are listed too, under **Your extensions**.

## Files and commands

pi's tools for the folder, in Code sessions on this computer.

| Tool | What it does |
|---|---|
| `read` | Reads a file, or looks at an image, in the folder |
| `bash` | Runs a shell command in the folder |
| `edit` | Changes part of a file by replacing exact text |
| `write` | Creates a file, or replaces all of its content |
| `grep` | Searches the contents of files (optional) |
| `find` | Finds files by name pattern (optional) |
| `ls` | Lists a folder's contents (optional) |

The optional tools are off until you turn them on with their switch. They are passed to pi as
`--tools +grep,…`, so the terminal pi isn't affected. The
[sandbox](sandboxing-and-security.md) checks `grep`, `find` and `ls` like `read`.

## Web, Python and images

| Tool | What it does | Offered |
|---|---|---|
| `web_search` | Searches the web: titles, links and short snippets | While web search is on in the chat |
| `web_fetch` | Reads a web page or PDF as text | While web search is on in the chat |
| `python` | Runs short Python programs in a sealed sandbox: maths, text, dates, checks | In chats, when its switch is on (the default) |
| `generate_image` | Makes a picture on this computer ([Image generation](image-generation.md)), in Code optionally saved into the folder | In chats and Code, each with its switch (off by default) |

The Python switch applies from the next message, also in open chats. Switching `generate_image` on without an image
model offers one, with the one suggested for this computer chosen.

## Helpers

| Tool | What it does |
|---|---|
| `request_user_help` | Asks you to do a step the sandbox blocks, and tells the model your answer (while the sandbox is on) |
| `monitor` | Watches a command in the background and wakes the model when its output needs it (optional; macOS and Linux) |
| `codemode` | Writes a short script that calls several tools at once and keeps only what matters (optional) |

`request_user_help` comes with Pistachio and is on until you switch it off. It is offered only
while the [sandbox](sandboxing-and-security.md#asking-you-for-help) is on for the session's
folder. The model is told to use it only when the sandbox blocks something the task needs and there
is no reasonable way to do it inside the sandbox: not for ordinary failures, git or GitHub, websites
(Pistachio asks about those itself) or to try again what you declined.

`codemode`'s scripts reach files and commands only through the session's tools, which the same
sandbox checks cover.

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

(mcp-servers-in-the-list)=
## MCP servers

Each [MCP server](mcp-servers.md) that can be used on this computer has a row. Its switches are
**Use in Chat** and **Use in Code** of [Settings → MCP servers](mcp-servers.md#a-server-s-window):
change them on either page and both show it. For a program on this computer, chats ask first.

- **Chat** lets you turn the server on in a chat, with the plug in the message box. Until you do,
  the chat doesn't have its tools.
- **Code** gives its tools to Code sessions. The plug can turn it off for a folder.

Click a server for its tools and how much they take; **Permissions…** opens its window, where you
choose what each tool may do. Tools that are off there are left out here.

## The context meter

At the top, a card for **Chat** and one for **Code** say about how many tokens the mode's tools take
with every message. The bar shows what of it is tools and what is MCP servers, and, for Chat, what
web search adds while it is on. Both bars have one scale: the longer one is full when everything that
mode can have is on. Flip a switch, and the card shows the difference for a moment. When you scroll
down, a slim row with both numbers and bars stays at the top.

It is counted from the text pi sends for each tool (description, parameters and guidelines in the system
prompt), at about 4 characters a token. Chat's number leaves out web search, and counts
every MCP server you let chats use: a chat sends a server's tools only once its plug has the server
on. Code's leaves out servers with more than 20 tools, which are searched for when needed; chats
can't search, so there all of them count.

## What the model sees

Click a tool to see where it comes from (pi, Pistachio or an extension), its size and, word for
word, what pi tells the model: the description, the guidelines in the system prompt and the
parameters.

The text of Pistachio's own tools (`python`, `web_search`, `web_fetch`, the sandboxed `bash`,
`request_user_help`, `monitor` and `generate_image`) can be changed:

- **Edit text** turns the description and guidelines into fields. They are saved as you type to
  `~/.pi/agent/pistachio/tools/texts.json` and used by conversations started afterwards.
- **Use the original text** undoes your changes.
