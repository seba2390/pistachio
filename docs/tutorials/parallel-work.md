# Running several things at once

Keep the agent busy while you do something else: run several sessions side by side, ask a
question without interrupting a session that's working, try two approaches, and let the agent
wait for CI by itself.

## Background sessions

Start a long task in one session, then open another, or start a new one with ⌘N. The first keeps
working.

- Its row in the sidebar shows a spinner while it works.
- When it finishes it gets a **green dot** until you open it, and a notification says so.
- If it needs an answer from you (a question from an extension), it gets an **amber dot** and
  waits until you open it, so nothing is answered in the wrong session.

Notifications, and the Dock bounce on macOS, can be turned off under
[Settings → General](../general.md#settings-general).

:::{tip}
Two sessions can work in the same folder, but they then edit the same files. For independent
changes, give each its own folder or git worktree.
:::

## Side chats: ask without interrupting

The agent is halfway through a refactor and you want to ask "why did you pick that approach?"
without disturbing it. Open a **side chat** with ⌘⇧N, `/side` or the tab on the chat column's
right edge.

The side chat opens in a column to the right with everything the conversation has so far, even
the reply being written. The original keeps going. The side chat is a session of its own, with
the same model, folder and machine, listed under its conversation in the sidebar. Its top bar
moves it to the main column or closes it.

## Branches: try another way

Hover the end of a turn and choose **Branch from here** to continue from that point in a new
session, leaving the original as it was. Hover one of your prompts and choose **Edit** to send it
again differently, or use **Retry** on the newest turn. `/fork` picks a message to branch from.

Each branch is a session in the sidebar, so you can compare them and keep the one you like.

## Let the agent watch CI

Some waits take minutes: a CI run, a long build, a deploy. With the `monitor` tool the agent
starts the command in the background, ends its turn and is woken when something happens, instead
of keeping you waiting.

1. Turn on **monitor** under **Code** in [Settings → Tools](../settings/tools.md#helpers). It's off by
   default, and works on macOS and Linux. New sessions get it.
2. In a Code session, ask: "Push this branch, then watch the CI run and fix it if it fails."
3. The conversation shows **Started watching**, with the command and what wakes the agent (a
   line matching `error|failed`, say, or the command ending). The **Watchers** tab opens in the
   side panel.
4. Do something else. When CI fails, a line across the chat says which watcher woke the agent and
   why, and the agent goes to work on it.

The Watchers tab lists each watcher with its command, how long it has run, its last lines and a
stop button. **N watching** in the header opens it again. `/monitor` lists the watchers and
`/monitor stop all` stops them.

Watched commands run in the [sandbox](sandbox.md) like any other, and `gh` still asks through the
[git gate](sandbox.md#the-git-gate). Every wake-up costs a turn of the model, so a session has at
most 5 watchers and 6 wake-ups an hour. See
[Watching commands in the background](../settings/tools.md#watching-commands-in-the-background).

**Next:** [Running pi on another machine over SSH](ssh.md).
