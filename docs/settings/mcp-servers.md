# MCP servers

Services and programs the model can use as tools: look things up in your notes, read a library's
documentation, model a part in a CAD app. They speak the
[Model Context Protocol](https://modelcontextprotocol.io), so any MCP server works.

The page lists them in two groups: **Online** (services on the internet) and **On this computer**
(programs Pistachio starts here). Each row says where the server is used and whether it is
connected.

## Included servers

Four are there from the start, all off. Nothing connects or starts until you turn one on.

| Server | What it is for | What it needs |
|---|---|---|
| [Hugging Face](https://huggingface.co/mcp) | Finds models, datasets, papers and Spaces | Nothing; sign in for your own account's |
| [Context7](https://context7.com) | Up-to-date documentation of programming libraries | Nothing; sign in for higher limits |
| [Sculta](https://github.com/wrong-nebula/sculta) | Makes 3D models | Sculta, or Node.js to fetch it when it starts |
| [SolidCraft](https://solidcraft.io/download) | Parametric CAD | The SolidCraft app |

While Sculta or SolidCraft isn't on this computer, its window has a button that opens the page to
get it.

## A server's window

Click a server to choose:

- **Use in Chat**: you can turn it on in a chat. Only for servers online: chats can't start
  programs on your computer.
- **Use in Code**: it is on in Code sessions on this computer.
- **Ask me before it changes something**: tools that don't say they only read ask you first (on
  unless you switch it off).

Below are its tools, and which of them ask first. **Edit…** changes its name, address or command,
and **Sign in** opens your browser for a server that needs an account.

## In chats and Code sessions

The plug button in the message box shows the servers that are on, and its menu turns them on and
off:

- **In a chat** every server is off until you turn it on there.
- **In a Code session** the servers used in Code are on; one you turn off stays off in that
  folder.

Before a tool changes something, a question says what it is about to do: **Allow** once,
**Always** for that tool, or **Don't allow**. The server's window lists the tools you always
allow.

Type `/mcp` to open this page.

## Adding a server

**Add server…** takes what the server's own page gives you: an address (`https://…`), a command
(`npx -y some-server`), or a piece of `mcp.json`.

Servers are kept in pi's `~/.pi/agent/mcp.json`, so the terminal `pi` has the ones used in Code
too; **Edit mcp.json…** opens it. A folder's own `.pi/mcp.json` is used once you
[trust the folder](sandboxing-and-security.md#a-folder-s-own-pi-files).

## What to know

- A program on this computer runs with your own rights, outside the
  [sandbox](sandboxing-and-security.md). Add only ones you trust.
- What the model sends to an online server goes to the company that runs it.
- Sessions over [SSH](ssh-connections.md) use the servers of the pi there; add them with
  `pi mcp` on that machine.
