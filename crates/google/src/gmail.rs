//! Sending one email as the signed-in account (Gmail's `users.messages.send`): Pistachio's own
//! invitation, from the inviter's address.

use std::sync::Arc;

use anyhow::Context as _;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use serde_json::json;

use crate::oauth::{bearer, random_string};
use crate::{TokenSource, http};

pub const API: &str = "https://gmail.googleapis.com/gmail/v1";

/// A picture in the email, shown where the HTML says `cid:<id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inline {
    pub id: String,
    pub mime: String,
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// An email: the same words as plain text and as HTML, with pictures in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub inline: Vec<Inline>,
}

impl Email {
    /// The message as RFC 5322 text, with CRLF line ends. Gmail adds `From` (the account).
    pub fn to_mime(&self) -> String {
        let related = format!("related-{}", random_string(12));
        let alternative = format!("alternative-{}", random_string(12));
        let mut mime = String::new();
        let mut line = |text: &str| {
            mime.push_str(text);
            mime.push_str("\r\n");
        };
        // The address is checked before it gets here; a line break in it would add headers.
        line(&format!("To: {}", self.to.replace(['\r', '\n'], "")));
        line(&format!("Subject: {}", encode_header(&self.subject)));
        line("MIME-Version: 1.0");
        line(&format!(
            "Content-Type: multipart/related; boundary=\"{related}\""
        ));
        line("");
        line(&format!("--{related}"));
        line(&format!(
            "Content-Type: multipart/alternative; boundary=\"{alternative}\""
        ));
        line("");
        for (mime_type, body) in [("text/plain", &self.text), ("text/html", &self.html)] {
            line(&format!("--{alternative}"));
            line(&format!("Content-Type: {mime_type}; charset=UTF-8"));
            line("Content-Transfer-Encoding: base64");
            line("");
            line(&wrapped_base64(body.as_bytes()));
        }
        line(&format!("--{alternative}--"));
        for picture in &self.inline {
            line(&format!("--{related}"));
            line(&format!("Content-Type: {}", picture.mime));
            line("Content-Transfer-Encoding: base64");
            line(&format!("Content-ID: <{}>", picture.id));
            line(&format!(
                "Content-Disposition: inline; filename=\"{}\"",
                picture.file_name
            ));
            line("");
            line(&wrapped_base64(&picture.bytes));
        }
        line(&format!("--{related}--"));
        mime
    }
}

/// A header value in RFC 2047's base64 form when it isn't plain ASCII (a project's name may
/// be anything), so that neither its letters nor a line break in it can spoil the headers.
fn encode_header(text: &str) -> String {
    let plain = text.chars().all(|c| c.is_ascii() && !c.is_ascii_control());
    if plain {
        text.to_owned()
    } else {
        format!("=?UTF-8?B?{}?=", STANDARD.encode(text))
    }
}

/// Base64 in lines of 76 characters, as MIME wants.
fn wrapped_base64(bytes: &[u8]) -> String {
    let encoded = STANDARD.encode(bytes);
    let lines: Vec<&str> = encoded
        .as_bytes()
        .chunks(76)
        .map(|chunk| std::str::from_utf8(chunk).expect("base64 is ASCII"))
        .collect();
    lines.join("\r\n")
}

/// Gmail, as the signed-in account.
#[derive(Clone)]
pub struct Gmail {
    tokens: Arc<dyn TokenSource>,
    agent: ureq::Agent,
    api: String,
}

impl Gmail {
    pub fn new(tokens: Arc<dyn TokenSource>) -> Self {
        Self {
            tokens,
            agent: http::agent(),
            api: API.to_owned(),
        }
    }

    /// Sends `email` from the account's own address.
    pub fn send(&self, email: &Email) -> anyhow::Result<()> {
        let raw = URL_SAFE.encode(email.to_mime());
        let response = self
            .agent
            .post(format!("{}/users/me/messages/send", self.api))
            .header("Authorization", bearer(&self.tokens.access_token()?))
            .header("Content-Type", "application/json; charset=UTF-8")
            .send(json!({ "raw": raw }).to_string());
        http::text(response)
            .map(drop)
            .with_context(|| format!("emailing {}", email.to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn email() -> Email {
        Email {
            to: "ann@example.com".into(),
            subject: "Join \"Træ\" in Pistachio".into(),
            text: "Hello".into(),
            html: "<p>Hello</p>".into(),
            inline: vec![Inline {
                id: "logo@pistachio".into(),
                mime: "image/png".into(),
                file_name: "pistachio.png".into(),
                bytes: vec![0; 200],
            }],
        }
    }

    #[test]
    fn encodes_headers_that_are_not_plain() {
        assert_eq!(encode_header("Join test"), "Join test");
        assert_eq!(encode_header("Træ"), "=?UTF-8?B?VHLDpg==?=");
        assert!(!encode_header("a\r\nBcc: x@y.z").contains('\n'));
    }

    #[test]
    fn builds_a_message_with_text_html_and_a_picture() {
        let mime = email().to_mime();
        assert!(mime.starts_with("To: ann@example.com\r\nSubject: =?UTF-8?B?"));
        assert!(mime.contains("Content-Type: text/plain; charset=UTF-8\r\n"));
        assert!(mime.contains("Content-Type: text/html; charset=UTF-8\r\n"));
        assert!(mime.contains("Content-ID: <logo@pistachio>\r\n"));
        assert!(mime.contains(&STANDARD.encode("<p>Hello</p>")));
        assert!(mime.lines().all(|line| line.len() <= 998));
        assert!(mime.ends_with("--\r\n"));
        assert_eq!(mime.matches("boundary=\"").count(), 2);
    }

    #[test]
    fn keeps_line_breaks_out_of_the_address() {
        let email = Email {
            to: "ann@example.com\r\nBcc: eve@example.com".into(),
            ..email()
        };
        assert!(
            email
                .to_mime()
                .starts_with("To: ann@example.comBcc: eve@example.com\r\n")
        );
    }

    #[test]
    fn wraps_base64() {
        let wrapped = wrapped_base64(&[7; 200]);
        assert!(wrapped.split("\r\n").all(|line| line.len() <= 76));
        assert_eq!(
            STANDARD.decode(wrapped.replace("\r\n", "")).unwrap(),
            vec![7; 200]
        );
    }
}
