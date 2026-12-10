//! Pistachio's own invitation email to a shared project: the project's name, who invites, and
//! a button that opens it in Pistachio (through the join page). The app sends it from the
//! inviter's Gmail; when it can't, Google Drive's sharing email carries
//! [`crate::shared::invite_message`] instead.

use crate::shared::{Access, join_link};

/// Pistachio's website, for people who don't have it yet.
pub const SITE: &str = "https://seba2390.github.io/pistachio/";

/// The logo at the top of the email (PNG, 96 px), sent inside it.
pub const LOGO_PNG: &[u8] = include_bytes!("../assets/invite-logo.png");
/// How the HTML points at the logo (`cid:` plus this).
pub const LOGO_ID: &str = "logo@pistachio";

const GREEN: &str = "#00664a";
const INK: &str = "#14231d";
const MUTED: &str = "#5d6b64";

/// The email's words, as plain text and as HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub subject: String,
    pub text: String,
    pub html: String,
}

/// The invitation from `inviter` (their name, else their email) at `inviter_email`, to the
/// project `project` whose Drive folder is `folder_id`.
pub fn invitation(
    project: &str,
    folder_id: &str,
    inviter: &str,
    inviter_email: &str,
    access: Access,
) -> Invitation {
    let link = join_link(folder_id);
    let what = match access {
        Access::Write => "to share its files and work on them together",
        Access::Read => "to get its files and see who is in it",
    };
    let can = match access {
        Access::Write => "You can read and change its files.",
        Access::Read => "You can read its files.",
    };
    let subject = format!("{inviter} invited you to \u{201c}{project}\u{201d} in Pistachio");
    let text = format!(
        "{inviter} ({inviter_email}) invited you to join \u{201c}{project}\u{201d} in Pistachio, \
         {what}. {can}\n\n\
         Open it in Pistachio:\n{link}\n\n\
         No Pistachio yet? Get it free at {SITE}, then open this link again.\n"
    );
    let html = html(&Html {
        project: &escape(project),
        inviter: &escape(inviter),
        inviter_email: &escape(inviter_email),
        what,
        can,
        link: &escape(&link),
    });
    Invitation {
        subject,
        text,
        html,
    }
}

struct Html<'a> {
    project: &'a str,
    inviter: &'a str,
    inviter_email: &'a str,
    what: &'a str,
    can: &'a str,
    link: &'a str,
}

/// Tables and inline styles: what email programs show the same way.
fn html(v: &Html<'_>) -> String {
    let font = "-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif";
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light">
<title>Join {project} in Pistachio</title>
</head>
<body style="margin:0;padding:0;background:#f3f5f2;">
<div style="display:none;max-height:0;overflow:hidden;">{inviter} invited you to join {project} in Pistachio.</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="background:#f3f5f2;">
<tr><td align="center" style="padding:32px 16px;">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="max-width:520px;background:#ffffff;border:1px solid #e1e6e2;border-radius:14px;font-family:{font};color:{INK};">
<tr><td style="padding:28px 32px 0 32px;">
<table role="presentation" cellpadding="0" cellspacing="0" border="0"><tr>
<td style="vertical-align:middle;"><img src="cid:{LOGO_ID}" width="40" height="40" alt="" style="display:block;border:0;width:40px;height:40px;"></td>
<td style="vertical-align:middle;padding-left:10px;font-size:18px;font-weight:600;color:{INK};">Pistachio</td>
</tr></table>
</td></tr>
<tr><td style="padding:28px 32px 0 32px;">
<h1 style="margin:0;font-size:22px;line-height:1.3;font-weight:600;color:{INK};">{inviter} invited you to &ldquo;{project}&rdquo;</h1>
<p style="margin:14px 0 0 0;font-size:15px;line-height:1.6;color:{INK};">Join the project in Pistachio {what}. {can}</p>
</td></tr>
<tr><td style="padding:26px 32px 0 32px;">
<table role="presentation" cellpadding="0" cellspacing="0" border="0"><tr>
<td style="border-radius:8px;background:{GREEN};"><a href="{link}" style="display:inline-block;padding:12px 24px;font-size:15px;font-weight:600;color:#ffffff;text-decoration:none;border-radius:8px;">Open in Pistachio</a></td>
</tr></table>
</td></tr>
<tr><td style="padding:22px 32px 0 32px;font-size:13px;line-height:1.6;color:{MUTED};">
No Pistachio yet? <a href="{SITE}" style="color:{GREEN};">Get it free</a>, then open this invitation again.
</td></tr>
<tr><td style="padding:24px 32px 28px 32px;">
<div style="border-top:1px solid #e1e6e2;padding-top:16px;font-size:12px;line-height:1.6;color:{MUTED};">
Sent by {inviter} ({inviter_email}) from Pistachio. The project&rsquo;s files are in a Google Drive folder shared with you.
</div>
</td></tr>
</table>
</td></tr>
</table>
</body>
</html>
"#,
        project = v.project,
        inviter = v.inviter,
        inviter_email = v.inviter_email,
        what = v.what,
        can = v.can,
        link = v.link,
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invites_with_a_button_that_opens_pistachio() {
        let invite = invitation("test", "1AbC", "Ann", "ann@x.org", Access::Write);
        assert_eq!(
            invite.subject,
            "Ann invited you to \u{201c}test\u{201d} in Pistachio"
        );
        let link = "https://seba2390.github.io/pistachio/join.html?project=1AbC";
        assert!(invite.html.contains(&format!("<a href=\"{link}\"")));
        assert!(invite.html.contains("Open in Pistachio"));
        assert!(invite.html.contains(&format!("src=\"cid:{LOGO_ID}\"")));
        assert!(invite.html.contains("work on them together"));
        assert!(invite.text.contains(link));
        assert!(invite.text.contains(SITE));
    }

    #[test]
    fn says_what_readers_can_do() {
        let invite = invitation("p", "1", "Ann", "ann@x.org", Access::Read);
        assert!(invite.text.contains("You can read its files."));
        assert!(!invite.html.contains("change its files"));
    }

    #[test]
    fn escapes_names() {
        let invite = invitation("<b>&", "1", "A \"B\"", "a@x.org", Access::Write);
        assert!(invite.html.contains("&lt;b&gt;&amp;"));
        assert!(invite.html.contains("A &quot;B&quot;"));
        assert!(!invite.html.contains("<b>&"));
    }

    #[test]
    fn the_logo_is_a_png() {
        assert!(LOGO_PNG.starts_with(b"\x89PNG"));
    }
}
