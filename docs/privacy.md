# Privacy policy

Last updated: 1 January 2027.

Pistachio is a desktop app that runs on your computer. Its makers run no server for it: nothing
you do in Pistachio is sent to them, and they collect no data about you.

## What stays on your computer

Your conversations, projects, settings and files are kept on your computer, in pi's folder
(`~/.pi/agent/`). Pistachio sends your messages only to the AI model providers you choose in
pi, the way pi itself does, under those providers' own terms. Pistachio also connects to:

- GitHub, to check for new versions of Pistachio;
- the search engines and web pages its web tools read, when you turn them on;
- the MCP servers you turn on, which get what the model asks them;
- the sites models and tools are downloaded from (such as Hugging Face), when you download
  them; SearXNG, the default search engine on macOS and Linux, is downloaded with the first chat
  that searches the web.

After a crash, Pistachio offers to report it as a GitHub issue that you read and post
yourself; the app sends nothing.

## Shared projects on a device of your own

A shared project kept on a device of your own (**Host file sharing locally**) uses no account.
Its files go only to that device and to the computers of the people you invite, end to end
encrypted. To find each other, the devices use [iroh](https://iroh.computer): each Pistachio
and each file server has a key, and n0 (iroh's makers) runs public servers where a key's current
network address can be looked up, and relays that pass encrypted traffic along when two devices
can't connect directly. These see which keys connect and when, and network addresses, but not
the files or who you are. An invitation link's secret stays after the `#` in the link, which
browsers don't send to the docs site that opens Pistachio.

## Google accounts and Google Drive

Shared projects use your Google account and your Google Drive. Pistachio uses them only for
your shared projects, and only after you sign in.

**What Pistachio accesses.** When you sign in with Google, Pistachio asks for one thing, your
Google Drive. When you first invite someone, it also asks to send email as you. With these,
Pistachio can:

- see your name and email address as your Drive shows them, to show who is in a shared project
  and to name you in it;
- see, create, change and delete files in your Google Drive (scope
  `https://www.googleapis.com/auth/drive`), so that it can make a shared project's folder,
  keep its files (and the conversations you choose to share in it) the same as the ones on your
  computer, read what other members add, and share the folder with the people you invite;
- send email from your Gmail address (scope `https://www.googleapis.com/auth/gmail.send`), only
  to send the invitations you send from Pistachio. It can't read, search or delete your email.
  If you don't allow it, Google Drive sends the invitations instead.

**What Pistachio does with it.** Pistachio only works in the folders of your shared projects:
it makes a "Pistachio" folder in your Drive and works in the project folders in it, and in
project folders other people shared with you that you joined. It doesn't read or change your
other files. When you invite someone, Pistachio asks Google to share the project's folder with
them and emails them the invitation from your Gmail (or, without Gmail, Google Drive emails it).

**Where it goes.** Your Google data goes only between your computer and Google. Pistachio has
no server, so the makers of Pistachio never receive, store or see it. It isn't sold, used for
advertising, used to train AI models, or given to anyone else.

**How it is kept.** Pistachio keeps the token that lets it reach your Drive on your computer
(`~/.pi/agent/pistachio/google/account.json`), readable only by your user account, and copies
of your shared projects' files in the projects' folders on your computer.

**Removing access.** Remove Pistachio's access at any time on
[your Google account's connections page](https://myaccount.google.com/connections). Logging
out (the log-out icon by your name at the bottom of the sidebar in a project shared through
Google Drive, or **Sign out** in Settings → Projects & file sharing) removes the token from your computer and withdraws it at Google.
Deleting `~/.pi/agent/pistachio/google/` also removes it from your computer. The project folders in
your Drive stay yours to keep or delete.

Pistachio's use and transfer of information received from Google APIs adheres to the
[Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy),
including the Limited Use requirements.

## Changes and contact

Changes to this policy are listed here with a new date. Ask questions or report problems on
[GitHub](https://github.com/seba2390/pistachio/issues).
