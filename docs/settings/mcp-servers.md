# MCP servers

Services and programs the model can use as tools: look things up in your notes, read a library's
documentation, model a part in a CAD app. They speak the
[Model Context Protocol](https://modelcontextprotocol.io), so any MCP server works.

The page lists them in two groups: **Online** (services on the internet) and **On this computer**
(programs Pistachio starts here). Each row says where the server is used and whether it is
connected.

## Included servers

Six are there from the start, all off. Nothing connects or starts until you turn one on.

| Server | What it is for | What it needs |
|---|---|---|
| [Hugging Face](https://huggingface.co/mcp) | Finds models, datasets, papers and Spaces | Nothing; sign in for your own account's |
| [Context7](https://context7.com) | Up-to-date documentation of programming libraries | Nothing; sign in for higher limits |
| [Sculta](https://github.com/wrong-nebula/sculta) | Makes 3D models | A download from npm |
| [Zword](https://github.com/sai2fast/zword) | Analyzes and decompiles binaries | A release download on Apple Silicon, Linux and Windows |
| [OwnPlayer](https://seba2390.github.io/OwnPlayer/) | Finds songs, builds playlists and plays your own music | A release download on Apple Silicon and Linux (x86_64), or the OwnPlayer app |
| [SolidCraft](https://solidcraft.io) | Parametric CAD | The SolidCraft app |

The **i** on a server's corner says what it is and links to its page.

A program that isn't installed is greyed out, with a button to get it:

- **Download** looks up Sculta's latest stable npm release, then asks first and shows the exact
  version, download size and license. It checks the package against npm's SHA-512 before putting
  it into Pistachio's own folder. If the computer has no Node.js, which Sculta runs on, that is downloaded with it
  (about 50 to 90 MB). The trash button deletes it again.
- **Download** also looks up Zword's latest stable GitHub release for your platform, shows the
  version and download size, and checks its SHA-256 before putting it into Pistachio's
  own folder. It opens files only within the session's folder; its
  debugger and binary patch output are off. Intel Macs can use an existing `zword-mcp` executable
  on their PATH. Zword keeps its analysis, with copies of the binaries it read, in Pistachio's own
  folder too, shared by all Code sessions; the trash button deletes that as well. Because its tools
  save there, most of them ask first: choose **Always allow** for the ones you use.
- **Download** also gets OwnPlayer's latest stable GitHub release (0.9.0 or later, the first
  with an MCP server) on Apple Silicon Macs and Linux (x86_64), and checks its SHA-256 before
  putting it into Pistachio's own folder. An OwnPlayer 0.9.0 or later installed in Applications (macOS) or
  on the PATH works without it; where there is no build, **Get OwnPlayer** opens its releases. The model
  can edit playlists, control playback and change favorites and song details, which OwnPlayer
  keeps apart from your music files. Those tools ask first; the ones that only look things up don't.
  If the player isn't open, it opens in Agent Mode. Removing it leaves your library and
  playlists in OwnPlayer.
- **Get SolidCraft** opens SolidCraft's download page.

Sculta, Zword and OwnPlayer check for the latest stable version each time you choose Download. If the
release metadata, checksum or compatible package is missing, the download fails with an error;
it does not silently install an older version. The optional Node.js runtime remains pinned.

## Updating a server

- **Sculta, Zword and OwnPlayer**, when Pistachio downloaded them: **Update** in the server's window
  looks for the latest version, and asks before downloading it. Your settings, sign-ins and what the
  program stored stay. Nothing is updated by itself.
- **SolidCraft**, and an OwnPlayer you installed yourself: update the app as usual.
- **Hugging Face, Context7** and other online servers are always the version their company runs.

Open sessions start the new version of a program with their next message. If a program has a window
of its own, such as OwnPlayer, close and open that too. Settings lists the new tools the next time
you open **MCP servers**.

What you chose for a tool stays with its name. A tool that an update adds asks first if it can
change things, and so does one that only read before and now changes things, unless you turned it
off.

## A server's window

Click a server to choose:

- **Use in Chat**: you can turn it on in a chat. Chats normally can't touch your computer, so for
  a program on this computer you are asked first: a chat that uses it can change things there.
- **Use in Code**: it is on in Code sessions on this computer.

The same two switches are in [Settings → Tools](tools.md#mcp-servers-in-the-list).

Below are its tools, in two groups: those that **can change things** and those that **only read**.
The symbols beside each one say what it may do, and those beside a group's title set all of it:

- **Always allow** (check mark): it runs without asking you. Tools that only read start with this.
- **Ask first** (hand): it asks you each time. The others start with this.
- **Off** (crossed circle): the model can't use it.

**Edit…** changes its name, address or command,
and **Sign in** opens your browser for a server that needs an account.

## In chats and Code sessions

The plug button in the message box shows the servers that are on, and its menu turns them on and
off:

- **In a chat** every server is off until you turn it on there.
- **In a Code session** the servers used in Code are on; one you turn off stays off in that
  folder.

Before a tool changes something, a question says what it is about to do: **Allow** once,
**Always** for that tool, or **Don't allow**. The server's window shows the tools you always
allow, and changes them back.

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
