# SSH connections

Run pi on other machines. pi runs **on the host**: its tools, `AGENTS.md`, skills and sessions
all live there. Pistachio reaches it through your system `ssh`, so your `~/.ssh/config`, keys,
ssh-agent and `known_hosts` apply.

## Settings

```{image} /_static/screenshots/ssh-settings-light.webp
:class: shot only-light
:alt: Settings → SSH connections with two saved connections
```

```{image} /_static/screenshots/ssh-settings-dark.webp
:class: shot only-dark
:alt: Settings → SSH connections with two saved connections
```

Connect saved connections at start
: Off by default. When on, saved hosts connect quietly in the background when Pistachio opens
  (no password prompts), so their status and sessions are ready. Takes effect the next time
  Pistachio opens.

Saved connections
: Each host as a card with a status light: green (ready), amber (working or needs you), red
  (failed) or grey (not connected), and **File sharing** when it keeps the files of
  [shared projects](../general.md#shared-projects-on-a-device-of-your-own). Its switch connects
  it or turns it off. Its **⋮** menu renames it, changes the host, user, port, key file and jump
  host (kept in Pistachio; `~/.ssh/config` is not written), or removes it.

  Click a card to open the host's settings. Opening it connects (without prompts), and its
  light shows how that goes. Its name, host, user, port and key are rows: point at one and a
  pencil shows; click it, type, and press Enter to save that value alone (a connection from
  `~/.ssh/config` keeps using its entry there, and the file is left as it is). **pi version** is
  the version of pi on the host. **Remove connection…** removes it (asking first), and **Open in
  Terminal** opens a terminal there while it is connected. File sharing on the host is in
  [Projects & file sharing](file-sharing.md).

Connections are saved in `~/.pi/agent/pistachio/hosts.json`.

## Adding a host

```{image} /_static/screenshots/ssh-add-light.webp
:class: shot only-light
:alt: The Add SSH connection dialog listing hosts from ~/.ssh/config
```

```{image} /_static/screenshots/ssh-add-dark.webp
:class: shot only-dark
:alt: The Add SSH connection dialog listing hosts from ~/.ssh/config
```

In Code mode, click the device button next to the folder in the message box ("This
computer"):

- **Add SSH connection…** lists the hosts in your `~/.ssh/config` (following `Include`), or
  takes a custom host, user, port, key and jump host.
- **Manage SSH connections…** renames them, changes the command that starts pi, and removes
  them.

Then pick a folder on the host. The folder browser takes a typed or pasted path, creates folders
and can show hidden ones.

Passwords, key passphrases and one-time codes are asked for in the app; nothing is stored. An
unknown host key is shown for you to confirm. A changed host key is explained, and you can
remove the old key and confirm the new one.

On macOS, the first connection to your local network asks whether Pistachio may reach devices
there. The connection is retried for about 15 seconds, so it goes through once you allow it.

When connecting fails, a box under the connection says why and what to do, with **Connect
again**. When the host can't be reached, it says why in plain words (the name can't be found,
nothing answered, SSH isn't on), with ssh's own message under **Details**. If macOS may be blocking the local network, it shows the way there (System Settings →
Privacy & Security → Local Network, Pistachio on) and **Open Local Network settings**.

## pi on the host

If the host has no pi, Pistachio installs it, with no root access, into `~/.pistachio/server`
on the host. It uses the host's Node.js 22.19+ or a downloaded, checksum-verified standalone
Node.js. Remove that folder to undo it.

## Models on SSH hosts

The models on this computer work on every host, with nothing to set up: the model list, default
model and thinking level are the ones you have here. Model requests come back over the SSH
connection and go out from this computer, so models on `localhost`, your LAN or a VPN work from
any host, and keys and logins never leave this computer. Each request needs a token that only
works for that connection.

Logins that take more than a key (ChatGPT/Codex, GitHub Copilot, Vertex, Bedrock) work too, with
pi 1.5 or newer on the host. Custom thinking budgets and sampling parameters are not passed on
for these.

pi on the host reads a settings folder Pistachio writes there, `~/.pistachio/agent`. The host's
own `~/.pi` is not changed, and its extensions, skills, prompts and themes are linked in. If the
host doesn't allow port forwarding, pi there uses its own models, and the model menu says why.

A saved host can also keep the files of shared projects: on **New project** → **Shared**, click
**Host file sharing locally** → **Another device**. Pistachio installs a small file server into
`~/.pistachio/fileshare` there, with no root access. See
[shared projects](../general.md#shared-projects-on-a-device-of-your-own).

A saved host can also run a model for you: in the Models dialog, **Locally hosted model** →
**Another device** lists it under **Your devices**, and **Deploy new model** there suggests models
for its hardware and runs one on it. See [pi & models](pi-and-models.md).

## Remote sessions

Remote sessions behave like local ones. They are listed in the sidebar under the host (then
folder), and can be opened, renamed and moved to the host's trash. The Diff and Files panels
read the host's folder (refreshed every 10 seconds while shown and after each turn), the
terminal is your shell on the host, and `@` mentions list the host's files. When the connection
drops, the session offers to reconnect. Why it dropped, or why pi on the host stopped (its exit
status and last error lines, and ssh's own), is in the [log file](../general.md#log-file).

One shared connection per host (ssh's ControlMaster) makes later commands fast.

## Limits

- csh and tcsh login shells are not supported (bash, zsh, dash, ksh and fish are).
- Windows clients are tested on every change (a tunnel through Windows' own OpenSSH), not yet
  day to day. Windows' OpenSSH can't share connections, so every command opens
  its own; use keys or an agent, since a password would be asked for each time.
- The [sandbox](sandboxing-and-security.md) applies only on this computer.
