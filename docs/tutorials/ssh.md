# Running pi on another machine over SSH

Work in a folder that lives on another machine (a server, a workstation with a big graphics
card, a cloud VM) as if it were here. pi runs **on the host**: its tools, `AGENTS.md`, skills and
sessions are all there. Pistachio connects with your system `ssh`, so your `~/.ssh/config`, keys,
ssh-agent and `known_hosts` apply.

See it in a minute and a half:

<a class="video-card video-card-single" href="https://www.youtube.com/watch?v=GuoYgss3jp0"><img src="https://i.ytimg.com/vi/GuoYgss3jp0/maxresdefault.jpg" alt="Video: Your own AI on your own server, over SSH" loading="lazy"><span>Your own AI on your own server, over SSH (YouTube)</span></a>

## Add a host

1. Press ⌘2 for **Code**, then ⌘N.
2. Click the device button next to the folder in the message box ("This computer").
3. Choose **Add SSH connection…**. It lists the hosts in your `~/.ssh/config`. Pick one, or enter
   a host, user, port, key and jump host.

```{image} /_static/screenshots/ssh-add-light.webp
:class: shot only-light
:alt: The Add SSH connection dialog listing hosts from ~/.ssh/config
```

```{image} /_static/screenshots/ssh-add-dark.webp
:class: shot only-dark
:alt: The Add SSH connection dialog listing hosts from ~/.ssh/config
```

Passwords, key passphrases and one-time codes are asked for in the app and never stored. The
first time, the host's key is shown for you to confirm.

On macOS, the first connection to your local network asks whether Pistachio may reach devices
there. Allow it, and the connection goes through.

## pi is installed for you

If the host has no pi, Pistachio installs it into `~/.pistachio/server` on the host, without root,
using the host's Node.js or a standalone one it downloads and checks. Deleting that folder undoes
it.

## Pick a folder and work

Choose a folder on the host. The folder browser takes a typed or pasted path, can create folders
and can show hidden ones. Then work as in any [Code session](first-code-session.md):

- The **Diff** and **Files** panels show the host's folder.
- The **terminal** (Ctrl+`) is your shell on the host, in that folder.
- `@` mentions list the host's files.

Remote sessions are listed in the sidebar under the host, then the folder. If the connection
drops, the session offers to reconnect and carries on.

## Your models come along, your keys stay here

The models you have on this computer work on every host, with nothing to set up. Model requests
travel back over the SSH connection and go out from this computer, so:

- **Keys and logins never leave this computer.** The host never sees them.
- **A model on this computer or your network works from the host.** A model Pistachio runs here,
  or one on your LAN or VPN, answers a session on a cloud VM.

Subscriptions that sign in (ChatGPT/Codex, GitHub Copilot, Vertex, Bedrock) work too, with pi 1.5
or newer on the host. If the host doesn't allow port forwarding, pi there uses its own models,
and the model menu says why.

## Good to know

- The [sandbox](sandbox.md) is for this computer only. On a host, the agent can do what your user
  there can do.
- Under [Settings → SSH connections](../settings/ssh-connections.md), **Connect saved connections
  at start** connects your hosts in the background when Pistachio opens.
- csh and tcsh login shells aren't supported. Windows clients are tested less than macOS and Linux.

**Next:** [Talking instead of typing](dictation.md).
