//! "Send by email" from the tablet: builds a MIME message and hands it to the configured SMTP server.

use crate::config::SmtpConfig;
use anyhow::{anyhow, bail, Result};
use base64::Engine;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

const BOUNDARY: &str = "**=myohmy689407924327898338383";
const MAX_LINE: usize = 76;

#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub name: String,
    pub address: String,
}

fn valid_addr(a: &str) -> bool {
    match a.split_once('@') {
        Some((l, d)) => !l.is_empty() && !d.is_empty() && !a.contains(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';')),
        None => false,
    }
}

/// `user@host`, `Name <user@host>` or `"Name" <user@host>`.
pub fn parse_address(s: &str) -> Result<Address> {
    let s = s.trim();
    let (name, address) = match (s.rfind('<'), s.ends_with('>')) {
        (Some(i), true) => (s[..i].trim().trim_matches('"').trim().to_string(), s[i + 1..s.len() - 1].trim().to_string()),
        _ => (String::new(), s.to_string()),
    };
    if !valid_addr(&address) {
        bail!("invalid email address: {s:?}");
    }
    // header injection guard
    if name.contains(['\r', '\n']) {
        bail!("invalid name in address");
    }
    Ok(Address { name, address })
}

pub fn parse_address_list(s: &str) -> Result<Vec<Address>> {
    let s = s.trim_matches(|c| c == ' ' || c == ',');
    let mut out = Vec::new();
    let (mut cur, mut quoted, mut angle) = (String::new(), false, false);
    for c in s.chars() {
        match c {
            '"' => quoted = !quoted,
            '<' if !quoted => angle = true,
            '>' if !quoted => angle = false,
            ',' | ';' if !quoted && !angle => {
                if !cur.trim().is_empty() {
                    out.push(parse_address(&cur)?);
                }
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(parse_address(&cur)?);
    }
    if out.is_empty() {
        bail!("no recipients");
    }
    Ok(out)
}

/// RFC 2047 encoded-word when the text is not plain ascii.
fn encode_word(s: &str) -> String {
    if s.is_ascii() && !s.contains(['\r', '\n']) {
        return s.to_string();
    }
    format!("=?utf-8?b?{}?=", base64::engine::general_purpose::STANDARD.encode(s.replace(['\r', '\n'], " ")))
}

impl Address {
    fn header(&self) -> String {
        if self.name.is_empty() {
            format!("<{}>", self.address)
        } else if self.name.is_ascii() {
            format!("\"{}\" <{}>", self.name.replace('\\', "\\\\").replace('"', "\\\""), self.address)
        } else {
            format!("{} <{}>", encode_word(&self.name), self.address)
        }
    }
}

fn quoted_printable(s: &str) -> String {
    let mut out = String::new();
    let mut col = 0;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\r' && bytes.get(i + 1) == Some(&b'\n') || b == b'\n' {
            out.push_str("\r\n");
            col = 0;
            i += if b == b'\r' { 2 } else { 1 };
            continue;
        }
        let next_is_eol = matches!(bytes.get(i + 1), None | Some(b'\r') | Some(b'\n'));
        let piece = if (b == b' ' || b == b'\t') && !next_is_eol || (33..=126).contains(&b) && b != b'=' { (b as char).to_string() } else { format!("={b:02X}") };
        if col + piece.len() > MAX_LINE - 1 {
            out.push_str("=\r\n");
            col = 0;
        }
        col += piece.len();
        out.push_str(&piece);
        i += 1;
    }
    out
}

pub struct Attachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

pub struct Email {
    pub from: Address,
    pub to: Vec<Address>,
    pub reply_to: Option<Address>,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<Attachment>,
}

impl Email {
    pub fn build(&self) -> Vec<u8> {
        let mut m = String::new();
        m.push_str(&format!("Date: {}\r\n", chrono::Utc::now().to_rfc2822()));
        m.push_str(&format!("From: {}\r\n", self.from.header()));
        m.push_str(&format!("To: {}\r\n", self.to.iter().map(|a| a.header()).collect::<Vec<_>>().join(", ")));
        if let Some(r) = &self.reply_to {
            m.push_str(&format!("Reply-To: {}\r\n", r.header()));
        }
        m.push_str(&format!("Subject: {}\r\n", encode_word(&self.subject)));
        m.push_str("MIME-Version: 1.0\r\n");
        m.push_str(&format!("Content-Type: multipart/mixed; boundary=\"{BOUNDARY}\"\r\n"));
        m.push_str(&format!("\r\n--{BOUNDARY}\r\n"));
        m.push_str("Content-Type: text/html; charset=\"utf-8\"\r\n");
        m.push_str("Content-Transfer-Encoding: quoted-printable\r\n");
        m.push_str("Content-Disposition: inline\r\n\r\n");
        m.push_str(&quoted_printable(&self.body));
        let mut out = m.into_bytes();
        for a in &self.attachments {
            let name = crate::util::base_name(&a.filename);
            let ct = if a.content_type.is_empty() || a.content_type.contains(['\r', '\n']) { "application/octet-stream" } else { &a.content_type };
            let mut h = format!("\r\n--{BOUNDARY}\r\n");
            h.push_str(&format!("Content-Type: {ct}; charset=\"utf-8\"\r\n"));
            h.push_str("Content-Transfer-Encoding: base64\r\n");
            h.push_str(&format!("Content-Disposition: attachment;filename*=utf-8''{}\r\n\r\n", urlencoding::encode(&name)));
            out.extend_from_slice(h.as_bytes());
            let b64 = base64::engine::general_purpose::STANDARD.encode(&a.data);
            for chunk in b64.as_bytes().chunks(MAX_LINE) {
                out.extend_from_slice(chunk);
                out.extend_from_slice(b"\r\n");
            }
        }
        out.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
        out
    }

    pub async fn send(&self, cfg: &SmtpConfig) -> Result<()> {
        let (host, port) = cfg.server.rsplit_once(':').ok_or_else(|| anyhow!("RM_SMTP_SERVER needs host:port"))?;
        let port: u16 = port.parse()?;
        let tls_params = || TlsParameters::builder(host.to_string()).dangerous_accept_invalid_certs(cfg.insecure_tls).build_rustls();
        let tls = if cfg.start_tls {
            Tls::Required(tls_params()?)
        } else if cfg.no_tls {
            Tls::None
        } else {
            Tls::Wrapper(tls_params()?)
        };
        let mut b = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host).port(port).tls(tls).timeout(Some(std::time::Duration::from_secs(60)));
        if !cfg.helo.is_empty() {
            b = b.hello_name(ClientId::Domain(cfg.helo.clone()));
        }
        if !cfg.username.is_empty() {
            b = b.credentials(Credentials::new(cfg.username.clone(), cfg.password.clone()));
        }
        let envelope = lettre::address::Envelope::new(Some(self.from.address.parse()?), self.to.iter().map(|a| a.address.parse()).collect::<Result<Vec<_>, _>>()?)?;
        b.build().send_raw(&envelope, &self.build()).await?;
        Ok(())
    }
}

/// The tablet appends an advert after `<br>--<br>`.
pub fn strip_ads(msg: &str) -> &str {
    match msg.find("<br>--<br>") {
        Some(i) if i > 0 => &msg[..i],
        _ => msg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(parse_address("a@b.c").unwrap(), Address { name: "".into(), address: "a@b.c".into() });
        assert_eq!(parse_address("\"Doe, Jane\" <j@d.e>").unwrap(), Address { name: "Doe, Jane".into(), address: "j@d.e".into() });
        assert!(parse_address("nope").is_err());
        assert!(parse_address("a@b.c\r\nBcc: x@y.z").is_err());
        let l = parse_address_list(" a@b.c, \"Doe, Jane\" <j@d.e>,").unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[1].name, "Doe, Jane");
        assert!(parse_address_list(" , ").is_err());
    }

    #[test]
    fn message_layout() {
        let e = Email {
            from: parse_address("Sender <s@x.y>").unwrap(),
            to: parse_address_list("a@b.c").unwrap(),
            reply_to: Some(parse_address("r@x.y").unwrap()),
            subject: "Grüße".into(),
            body: "héllo = world".into(),
            attachments: vec![Attachment { filename: "dir/My Doc.pdf".into(), content_type: "application/pdf".into(), data: vec![7u8; 100] }],
        };
        let m = String::from_utf8(e.build()).unwrap();
        assert!(m.contains("From: \"Sender\" <s@x.y>\r\n"));
        assert!(m.contains("Reply-To: <r@x.y>\r\n"));
        assert!(m.contains("Subject: =?utf-8?b?R3LDvMOfZQ==?=\r\n"));
        assert!(m.contains("h=C3=A9llo =3D world"));
        assert!(m.contains("filename*=utf-8''My%20Doc.pdf"));
        assert!(m.ends_with(&format!("\r\n--{BOUNDARY}--\r\n")));
        let b64_lines: Vec<&str> = m.split("\r\n").filter(|l| l.starts_with("BwcH")).collect();
        assert_eq!(b64_lines[0].len(), 76);
    }

    #[test]
    fn ads_are_stripped() {
        assert_eq!(strip_ads("hello<br>--<br>Sent from my reMarkable"), "hello");
        assert_eq!(strip_ads("plain"), "plain");
    }
}
