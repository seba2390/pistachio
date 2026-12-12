# Shared projects

How a project is shared with other people: free, with invitations from inside Pistachio, no server
or domain of Pistachio's own and no extra app to install. Its files are kept in the owner's Google
Drive, or on a device of the owner's own. Both use the same sync rounds (`projects::sync` plans,
`projects::remote` runs them against a stand-in for either place).

## In Google Drive

Each member signs in with their own Google account, and the project lives in its owner's
Google Drive. Pistachio talks to Drive's API directly, as the "Desktop app" OAuth client of the
Pistachio project in Google Cloud. There is no server in between, and nobody needs Drive for
desktop.

```text
My Drive/Pistachio/<project name>/   shared with the members as writers or readers
  artifacts/                         the files the members' conversations share
  members/<email>.json               written by each member when they join
  conversations/<email>/             a member's conversations, with the sharing mode Everything
```

- **Signing in** (`crates/google/src/oauth.rs`): Google's sign-in page opens in the browser, and
  Google sends the browser back to a port Pistachio listens on for the moment, with a code traded
  for tokens. PKCE keeps a stolen code useless. The refresh token is saved in
  `<app dir>/google/account.json`, readable only by the user. Signing in asks only for
  `https://www.googleapis.com/auth/drive` (with more, Google's consent page gives Drive a
  checkbox that people leave unticked); `gmail.send` is asked for at the first invitation; the name and email come from Drive's `about.user`. A
  redirect without the Drive scope gets a page that asks for it again.
- **Making** a shared project creates the folders above. Its `project.json` keeps their ids and
  the members last seen (`projects::shared::Shared`).
- **Inviting** shares the project's folder with an address (`permissions.create`, role
  `writer` for Can edit, `reader` for Can view) and sends Pistachio's own email from the inviter's
  Gmail (`projects::invitation`). When the inviter didn't allow that, or the address has no Google
  account, Drive's sharing email carries the link instead. The link goes to
  `https://seba2390.github.io/pistachio/join.html?project=<folder id>`. That page opens
  `pistachio://join?project=<folder id>`. The scheme is registered by the macOS bundle, the
  Windows installer and the Linux desktop file.
- **Joining** asks first, with the folder's name and owner from Drive, then reads the folder (allowed now that it is shared with the account), writes the
  member's file, and makes a project here with the same folders.
- **Syncing** (`projects::sync` plans, `projects::remote` runs a round): every 30 seconds, each
  member's `artifacts/` is compared with Drive's and with the state saved after the last round
  (`sync.json`), by MD5. A change on one side is copied over; a deletion on one side is done
  on the other (Drive keeps a trashed file for 30 days). A change on both sides keeps both: the
  local copy is renamed `name (conflict, who).ext` and uploaded. Uploads are streamed with
  Drive's resumable upload, so any size works.
- **Members** come from the folder's permissions. A member is "joined" once their file is in
  `members/`, and invited until then. A reader's rounds only download (`Direction::Down`), so
  nothing they change here reaches Drive. The owner changes access with `permissions.update`
  and removes a member with `permissions.delete`.
- **What joins** (`crates/app/src/projects/files.rs`, `projects::tracked`): files come into
  `artifacts/` only through Pistachio, never from the agent, which is told just the project's
  name. A file added from elsewhere is recorded in `tracked.json` (its source, MD5, size,
  time) and checked every few seconds: copied again when it changes, renamed when a file with
  the same content and size appears in its folder while it is gone, and kept when deleted
  there. The sharing mode (`project.json`'s `sharing`: `everything`, `files`, `manual`) decides
  whether the files a run made join when it ends: its `write` and `edit` targets, and documents
  in the folder changed since it started.
- **Conversations** (`projects::conversations`): with `everything`, a member's session files
  are copied into `conversations/<their email>/` in the project's folder here and synced with
  the same folder in Drive; the other members' folders only come down. A teammate's
  conversation is shown read only (no pi process); Copy to continue writes a copy with a new id
  and time, in the user's chat folder, and adds it to the project.

## On a device of one's own

The `fileshare` crate's server (`pistachio-fileshare`; on this computer the app itself) keeps the
projects in one folder on the device and answers over [iroh](https://iroh.computer), end to end
encrypted, with no open port. Nobody needs an account: each Pistachio has a key of its own, and a
member is a key.

- **Setting it up** (`crates/app/src/projects/hosted/`, `crates/remote` over SSH) installs the
  server into `~/.pistachio/fileshare` without root and starts it, also with the device if chosen.
- **Inviting** makes a link with a one-time secret
  (`join.html#host=<key>&invite=<secret>`): one use, one device, 7 days. The server keeps only the
  secret's SHA-256, and the part after `#` never leaves the browser.
- **Access** is checked by the server on every request, against the caller's key. Files are opened
  only through a handle to the project's folder, and the server confines itself to its folder with
  the app's sandbox.
- **Leaving** takes a member out on the server; the owner's **Stop sharing** deletes the project
  there, and it stays on their computer as a local project.

## Why the full Drive scope

`drive.file` only covers the files the app itself made or the user picked, per user. A member
could never see the files other members uploaded, nor the children of a folder they were sent.
The full `drive` scope is restricted, and Google requires a paid security assessment only when
restricted data is stored on or passes through a server. Pistachio has none, so only Google's
free verification applies:

- a home page and a privacy policy on a verified domain,
- a short demo video,
- re-verification every year.

Until the app is verified, at most 100 Google accounts may sign in, and they see a "not
verified" warning. While the app is in testing mode, only its test users may sign in, and Google
signs them out after 7 days.

## The OAuth client

Release builds get the client id and secret from the repository's secrets
`PISTACHIO_GOOGLE_CLIENT_ID` and `PISTACHIO_GOOGLE_CLIENT_SECRET` (see `release.yml`). A local
build reads the same names from the environment when it runs. A desktop app's secret isn't
confidential: Google expects it to be in the app.

## Not yet

- Leaving a project in Google Drive is Drive's for now (the folder's sharing settings).
- A member's sharing mode is their own: Everything shares their conversations, not the
  others'.
