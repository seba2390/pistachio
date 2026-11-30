# Your first Code session

Open a project, have the agent change it, check the change and commit it. Shortcuts use ⌘; use
Ctrl on Linux and Windows.

## Open a project

1. Press ⌘2 for **Code**.
2. Press ⌘N. Pistachio asks which folder to work in: a recent one, another folder, or one on an
   [SSH host](ssh.md). It never picks one by itself.
3. The session opens with the folder and the machine ("This computer") in the message box.

The sidebar groups sessions under their folder, including the ones you started from pi in the
terminal, so you can pick up a terminal session here and the other way round.

:::{tip}
Try it on a small project you know well, or a fresh copy of one, so you can judge the result
easily.
:::

## Ask for a change

Describe what you want, as you would to a colleague: "The `--verbose` flag is ignored by the
`export` command. Find out why, fix it and add a test." Press Enter.

While the agent works:

- **Tool calls** sit on a thin rail on the left. Shell commands are labelled by what they do
  ("Read Cargo.toml", "Ran cargo test"); click one to see the command and its output. Calls that
  only look around fold into one **Explored · N steps** row.
- **Edits** show as diffs, with syntax colors.
- **Enter** sends a message that steers the turn under way ("use the existing helper instead").
  **Alt+Enter** queues it for after the turn. **Esc** stops the agent.

When the turn ends, it says how long it worked. Thinking is folded ("Thought for 4s"); click it to
read it.

## Point the agent at things

- `@` mentions a file: type `@` and part of its name.
- `!` runs a command yourself, with its output in the chat: `!git status`. Esc stops it.
- `/` lists commands: `/compact` shrinks a long conversation, `/model` switches the model,
  `/fork` branches from an earlier message.

The wheel in the message box shows how much of the model's context is used. When it fills up,
`/compact` summarises the conversation so far.

## Check the change

Open the right panel with ⌘⌥B.

**Diff** (⌘⇧D)
: The project's git changes, with syntax colors: everything the agent changed, in one place.

**Files** (⌘⇧E)
: A file tree. Click a file to read it with line numbers. **Mention**, the **+** on a row, or
  ⌥-click puts the file in the message box as an `@` mention.

A file the agent names in its answer (`src/export.rs:42`) is a link that opens it in the Files
panel, at that line.

**Terminal** (Ctrl+`)
: A terminal at the bottom, in the project folder: run the tests yourself, or start the app.
  Each folder keeps its own shell, so a dev server keeps running when you switch sessions.

If you don't like a change, say so and the agent fixes it. To try a different approach without
losing this one, hover the end of a turn and choose **Branch from here**; to rewrite your own
request, hover it and choose **Edit**. Both continue in a new session, and the original stays in
the sidebar.

## Commit

Ask the agent: "Commit this with a short message." Local git (commit, branches, merge, rebase)
works in the sandbox as usual. Or commit yourself in the terminal.

In a sandboxed session, pushing needs your git login, which the agent never gets. When it tries
to push, a card above the
message box shows exactly what will be pushed and where, and asks you first. That is the
[git gate](sandbox.md#the-git-gate).

## Your pi setup comes along

Pistachio runs your own pi, so your models, settings, `AGENTS.md`, skills and extensions work as
they do in the terminal. The **Skills** button under the Chat | Code switch lists every skill
and can write new ones. See [Skills](../general.md#skills).

**Next:** [Working safely with the sandbox](sandbox.md) explains what the agent can and can't
reach on your computer.
