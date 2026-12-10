# Shared projects

How a project is shared with other people. The requirements were: free, invitations by email
from inside Pistachio, everyone can read and write, no server or domain of Pistachio's own, no
extra app to install, and files arrive even when the other members are offline.

## How it works

Each member signs in with their own Google account, and the project lives in its owner's
Google Drive. Pistachio talks to Drive's API directly, as the "Desktop app" OAuth client of the
Pistachio project in Google Cloud. There is no server in between, and nobody needs Drive for
desktop.

```text
My Drive/Pistachio/<project name>/   shared with the members as writers
  artifacts/                         the files the members' conversations share
  members/<email>.json               written by each member when they join
```

- **Signing in** (`crates/google/src/oauth.rs`): Google's sign-in page opens in the browser, and
  Google sends the browser back to a port Pistachio listens on for the moment, with a code traded
  for tokens. PKCE keeps a stolen code useless. The refresh token is saved in
  `<app dir>/google/account.json`, readable only by the user. The only scope is
  `https://www.googleapis.com/auth/drive` (with more, Google's consent page gives Drive a
  checkbox that people leave unticked); the name and email come from Drive's `about.user`. A
  redirect without the Drive scope gets a page that asks for it again.
- **Making** a shared project creates the folders above. Its `project.json` keeps their ids and
  the members last seen (`projects::shared::Shared`).
- **Inviting** shares the project's folder with an address (`permissions.create`, role
  `writer`). Google sends the email, and its message carries a link to
  `https://seba2390.github.io/pistachio/join.html?project=<folder id>`. That page opens
  `pistachio://join?project=<folder id>`. The scheme is registered by the macOS bundle, the
  Windows installer and the Linux desktop file.
- **Joining** reads the folder (allowed now that it is shared with the account), writes the
  member's file, and makes a project here with the same folders.
- **Syncing** (`projects::sync` plans, `projects::remote` runs a round): every 30 seconds, each
  member's `artifacts/` is compared with Drive's and with the state saved after the last round
  (`sync.json`), by MD5. A change on one side is copied over; a deletion on one side is done
  on the other (Drive keeps a trashed file for 30 days). A change on both sides keeps both: the
  local copy is renamed `name (conflict, who).ext` and uploaded. Uploads are streamed with
  Drive's resumable upload, so any size works.
- **Members** come from the folder's permissions. A member is "joined" once their file is in
  `members/`, and invited until then.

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

- Conversations stay on each member's computer; only the artifacts are shared.
- Removing a member, and leaving a project, are Drive's for now (the folder's sharing
  settings).
