# Shared projects on Google Drive (design)

Status: in progress, 2026-12-09. Local projects shipped first (0.7.2); this is how they become
shared. Built so far: finding Drive for desktop's folders on disk (`projects::drive`) and a
shared project's layout, members and conversation folders (`projects::shared`).

## Goal

A project can be **shared**: its artifacts and its members' conversations live in the owner's
Google Drive, the owner invites people by email, and an invited person clicks **Join** in the
email and lands in the project in Pistachio. Members see each other, each other's artifacts and
conversations, and can continue someone else's conversation with any model.

Constraints: free for users and for us (no server of ours, no paid Google review), and usable by
people who aren't technical. Members are people the owner trusts: no extra warnings about
their files or conversations, and conversations are shared by default.

## Why this design

The obvious route, Pistachio reading and writing everyone's files through the Drive API, runs
into Google's scopes:

- Full Drive access (`drive`) is a *restricted* scope: an app needs Google's verification and a
  yearly paid security assessment (CASA), and until then 100 users at most, who see an
  "unverified app" warning.
- The *non-sensitive* `drive.file` scope needs no review, but it only covers files the app
  created for that user or that the user picked with Google's file picker. A file a collaborator
  adds to a shared folder is not covered for anyone else, and picking a folder is reported not
  to cover the files in it.

Firebase avoids the scopes but isn't free here: its free tier (1 GiB of data, 50,000 reads a
day) is shared by every Pistachio user, and file storage needs the paid plan.

So: **let Google Drive for desktop sync the files**, and use the API only for what `drive.file`
does cover: making the project's folder and sharing it.

## How it works

### Storage: a folder in Google Drive

A shared project is an ordinary project folder (see `crates/projects`) inside the user's Google
Drive, synced to the computer by Google Drive for desktop (free, made by Google, installs like
any app). Pistachio keeps working with local files; Drive does the syncing, offline use and
conflicts.

```
My Drive/Pistachio/Lisbon trip/
  project.json              name, owner, Drive folder id, settings
  members/<email>.json      each member's name and colour, written by that member
  artifacts/                shared files
  conversations/<email>/    each member's pi session files
```

- Each member writes only their own `members/<email>.json` and `conversations/<email>/`, so two
  people never change the same session file. Artifacts are shared; when two people change the
  same file at once, Drive keeps both copies.
- pi keeps a shared project's sessions there itself: Pistachio starts it with
  `--session-dir <project>/conversations/<my email>`.
- Pistachio finds shared projects by looking in the Drive folder (on macOS
  `~/Library/CloudStorage/GoogleDrive-<email>/`). That folder's name also gives the user's
  Google account, so nothing more is needed to know who "me" is.

### Signing in: Google, with only `drive.file`

"Share…" on a project asks the user to sign in with Google once: the system browser, OAuth for
desktop apps with PKCE and a loopback redirect, scopes `openid email profile drive.file`. All
are non-sensitive, so there's no review, no user cap and no warning screen. Only Google's free
brand check (app name, logo, privacy page on the docs site) is needed to publish the app. The
refresh token goes in the system keychain.

### Making a project shared

1. Pistachio creates the folder `My Drive/Pistachio/<name>` through the API. Because the app
   made it, `drive.file` covers it.
2. It moves the local project's files into the folder as Drive for desktop syncs it (or writes
   them through the API if the Drive app isn't installed yet, and asks the user to install it).

### Inviting

"Invite…" takes email addresses. Pistachio calls `permissions.create` on the project's folder
(role `writer`, `sendNotificationEmail: true`). **Google sends the email**, so no mail server is
needed. Its message (`emailMessage`) says what Pistachio is and carries the join link:

```
https://seba2390.github.io/pistachio/join?folder=<Drive folder id>&name=Lisbon%20trip
```

That page on the docs site (GitHub Pages: free) explains what is happening, offers the download
when Pistachio isn't installed, and opens `pistachio://join?folder=…`. Email clients don't make
custom schemes clickable, so the link goes through the page.

### Joining

1. Pistachio registers the `pistachio://` URL scheme (macOS `CFBundleURLTypes`; Linux a
   `.desktop` file with `x-scheme-handler/pistachio`; Windows the registry, with the installer).
2. On `pistachio://join`, Pistachio asks the invited person to sign in (same scopes) and to
   install Google Drive for desktop if needed.
3. The shared folder must sync to their computer. Drive for desktop syncs only "My Drive", so
   the folder needs a shortcut there. `drive.file` gives the app no access to a folder someone
   else shared until the user picks it, so the sign-in of step 2 is Google's **Picker for
   desktop apps**: the same OAuth URL in the browser with `trigger_onepick=true`,
   `allow_folder_selection=true` and `file_ids=<folder id>`, so the picker shows only that
   folder. One click picks it; the redirect returns `picked_file_ids` with the code. Now the
   app may use the folder and creates the shortcut in `My Drive/Pistachio/`. If that ever
   fails, the fallback is the web's "Add shortcut to Drive" step.
4. Once the folder shows up on disk, Pistachio writes `members/<email>.json` and opens the
   project.

### Members, artifacts and conversations

- The sidebar shows a shared project with its members (from `members/`), and conversations
  grouped by member. Artifacts show who changed them last (the Drive app keeps the file's
  history).
- Opening a colleague's conversation shows it read-only. **Continue** forks it into the user's
  own folder (`pi --fork <their file> --session-dir <my folder>`, the same idea as side chats),
  and the fork can use any model.
- A member can mark a conversation private. It stays in their own session folder outside the
  project.

## What was checked (2026-12-09)

- `drive.file` does not see inside a folder, even one the user picked: a test by another
  project listed no children of a picked folder ([calibre-cloud#156][c156]). So Pistachio never
  reads members' files through the API; Drive for desktop syncs them. This confirms the design.
- Shared folders sync only through a shortcut in My Drive (Google's help and IT guides).
- The Picker for desktop apps ([Google's guide][picker]) needs only `drive.file` (it may not be
  combined with other scopes), can pick folders, and can be filtered to given file ids. It
  needs a Google Cloud project with the Picker API on and a desktop OAuth client.
- On macOS, Drive for desktop puts each item's Drive id in the extended attribute
  `com.google.drivefs.item-id#S` (reported for files; folders unconfirmed). That could find a
  project's folder on disk by its id; for now Pistachio finds it by name under
  `My Drive/Pistachio/` and checks the id in `project.json`.

[c156]: https://github.com/shitikanth/calibre-cloud/issues/156
[picker]: https://developers.google.com/workspace/drive/picker/guides/overview-desktop

## Open questions, to check with a small prototype first

1. Picking the folder in the Picker grants the app access to it (the guide implies it but
   doesn't say so); then creating the shortcut works.
2. Can the app share a folder it created with `drive.file` (`permissions.create`) and set
   `emailMessage`? The reference lists `drive.file` for this method, but it needs a test.
3. How Drive for desktop behaves when two members' agents write the same artifact within
   seconds (which copy wins, what the other copy is called), and how Pistachio shows that.
4. Is "My Drive" named differently when Drive for desktop runs in another language (the user
   here is Danish)? `projects::drive` looks for `My Drive` only.
5. Linux: Google has no Drive app for Linux. There, Pistachio would have to sync through the API,
   which `drive.file` can't do for others' files. Options: rclone, or local-only projects on
   Linux at first.

## What the owner of the app has to set up (once, free)

A Google Cloud project for Pistachio: the Drive API and the Picker API turned on; the OAuth
consent screen as "External" with the scopes `openid email profile drive.file`, app name, logo
and a privacy page on the docs site; one OAuth client of type "Desktop app" per platform. A
desktop client's id and "secret" are not secret (Google says so) and ship in the app. Publishing
the app needs only Google's brand check, since every scope is non-sensitive.

## Order of work

1. Prototype the questions above with a test Google Cloud project (an afternoon).
2. Sign in with Google, token in the keychain. The Drive folder found on disk: done
   (`projects::drive`).
3. Shared project folder layout (done: `projects::shared`), `--session-dir`, conversations
   grouped by member in the sidebar.
4. Invite (`permissions.create`), the join page on the docs site, the `pistachio://` scheme.
5. Continue someone else's conversation (fork), private conversations.
