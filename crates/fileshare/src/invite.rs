//! Invitation links. The link goes to Pistachio's join page, with the server's key and the
//! invitation's secret after the `#`: browsers don't send that part to the page's server. The
//! page opens `pistachio://join?host=…&invite=…`, which Pistachio handles.

use crate::store::is_key;

/// The web page an invitation links to; it opens Pistachio.
pub const JOIN_PAGE: &str = "https://seba2390.github.io/pistachio/join.html";

/// The address the join page opens.
pub const JOIN_URL: &str = "pistachio://join";

/// What an invitation link says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The server's key (hex).
    pub host: String,
    /// The invitation's secret (hex).
    pub secret: String,
}

impl Link {
    /// The link to send.
    pub fn url(&self) -> String {
        format!("{JOIN_PAGE}#host={}&invite={}", self.host, self.secret)
    }
}

/// The invitation in `text`: the link sent, the address the join page opens, or either pasted
/// with spaces around.
pub fn parse(text: &str) -> Option<Link> {
    let text = text.trim();
    let (base, params) = text.split_once('#').or_else(|| text.split_once('?'))?;
    let base = base.trim_end_matches('/');
    if base != JOIN_PAGE && !base.eq_ignore_ascii_case(JOIN_URL) {
        return None;
    }
    let value = |key: &str| {
        params
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.to_ascii_lowercase())
    };
    let link = Link {
        host: value("host")?,
        secret: value("invite")?,
    };
    let secret_ok = link.secret.len() == 32 && link.secret.bytes().all(|b| b.is_ascii_hexdigit());
    (is_key(&link.host) && secret_ok).then_some(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "aa00000000000000000000000000000000000000000000000000000000000001";
    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn links_go_both_ways() {
        let link = Link {
            host: HOST.into(),
            secret: SECRET.into(),
        };
        let url = link.url();
        assert_eq!(
            url,
            format!("https://seba2390.github.io/pistachio/join.html#host={HOST}&invite={SECRET}")
        );
        assert_eq!(parse(&url), Some(link.clone()));
        assert_eq!(parse(&format!("  {url}\n")), Some(link.clone()));
        assert_eq!(
            parse(&format!("pistachio://join?host={HOST}&invite={SECRET}")),
            Some(link.clone())
        );
        assert_eq!(
            parse(&format!("pistachio://join/?invite={SECRET}&host={HOST}")),
            Some(link)
        );
    }

    #[test]
    fn refuses_other_links() {
        for bad in [
            format!("https://evil.example/join.html#host={HOST}&invite={SECRET}"),
            format!("pistachio://join?host={HOST}"),
            format!("pistachio://join?host=xyz&invite={SECRET}"),
            format!("pistachio://join?host={HOST}&invite=../../etc"),
            format!("{JOIN_PAGE}?project=1AbC"),
            "hello".to_owned(),
        ] {
            assert_eq!(parse(&bad), None, "{bad}");
        }
    }
}
