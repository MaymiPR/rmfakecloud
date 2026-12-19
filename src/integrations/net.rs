//! Connections to addresses a user typed (a WebDAV or FTP server, a NAS, a webhook, a calendar feed): only an
//! administrator's integrations, or a host `RM_OUTBOUND_ALLOW` names, may reach this server's own network (its
//! loopback, a private or link-local range, the tailnet's shared range). Every other address a name resolves to is
//! checked before the connection, and again on each redirect.

use anyhow::{bail, Result};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

/// How long a name may take to resolve.
const RESOLVE_TIME: Duration = Duration::from_secs(10);
/// Most redirects followed.
const MAX_REDIRECTS: usize = 5;

/// Whether an integration may reach this server's own network.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub internal: bool,
}

impl Reach {
    /// What the integrations of `user` may reach: an administrator's reach the server's own network.
    pub fn of(user: &crate::user::User) -> Reach {
        Reach { internal: user.is_admin }
    }

    /// Only public addresses.
    pub const PUBLIC: Reach = Reach { internal: false };
    /// Anything, as an administrator's integration.
    #[cfg(test)]
    pub const ANY: Reach = Reach { internal: true };
}

/// An address in this server's own network.
pub fn is_internal(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_loopback()
                || a.is_private()
                || a.is_link_local()
                || a.is_unspecified()
                || a.is_broadcast()
                || a.is_multicast()
                || o[0] == 0
                // the shared range a tailnet and carrier NAT use
                || (o[0] == 100 && (o[1] & 0xc0) == 64)
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            a.is_loopback()
                || a.is_unspecified()
                || a.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                // the local-use NAT64 prefix translates into a network of its operator's choosing
                || (s[0], s[1], s[2]) == (0x64, 0xff9b, 1)
                || embedded_v4(&s).is_some_and(|v4| is_internal(IpAddr::V4(v4)))
        }
    }
}

/// The IPv4 address an IPv6 address carries and reaches: IPv4-mapped (`::ffff:0:0/96`), IPv4-compatible (`::/96`),
/// NAT64 (`64:ff9b::/96`) and 6to4 (`2002::/16`).
fn embedded_v4(s: &[u16; 8]) -> Option<std::net::Ipv4Addr> {
    let v4 = |hi: u16, lo: u16| Some(std::net::Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo)));
    match s {
        [0, 0, 0, 0, 0, 0xffff | 0, hi, lo] => v4(*hi, *lo),
        [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => v4(*hi, *lo),
        [0x2002, hi, lo, ..] => v4(*hi, *lo),
        _ => None,
    }
}

/// A host the administrator allows every account to reach: `RM_OUTBOUND_ALLOW`, names or addresses, comma separated.
fn allowed(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    std::env::var("RM_OUTBOUND_ALLOW").is_ok_and(|v| v.split(',').map(str::trim).any(|a| !a.is_empty() && a.eq_ignore_ascii_case(host)))
}

/// The refusal: the same words whatever the address was, so a refusal tells nothing about the network.
#[derive(Debug)]
pub struct Internal(pub String);

impl std::fmt::Display for Internal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is in this server's own network: only an administrator's integrations may reach it", self.0)
    }
}
impl std::error::Error for Internal {}

/// Whether `host` (a name or an address) at `ip` may be reached.
fn may_reach(host: &str, ip: IpAddr, reach: Reach) -> bool {
    reach.internal || !is_internal(ip) || allowed(host)
}

/// Resolves `host` within [`RESOLVE_TIME`] and refuses it when any of its addresses may not be reached.
pub async fn resolve(host: &str, port: u16, reach: Reach) -> Result<Vec<SocketAddr>> {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let found: Vec<SocketAddr> = match tokio::time::timeout(RESOLVE_TIME, tokio::net::lookup_host((bare, port))).await {
        Ok(Ok(a)) => a.collect(),
        Ok(Err(e)) => bail!("{host} can not be found: {e}"),
        Err(_) => bail!("{host} can not be found: no answer in time"),
    };
    if found.is_empty() {
        bail!("{host} can not be found");
    }
    if found.iter().any(|a| !may_reach(host, a.ip(), reach)) {
        return Err(Internal(host.to_string()).into());
    }
    Ok(found)
}

/// Refuses a url whose host is an address that may not be reached (a name is checked when it is resolved).
pub fn check_url(url: &str, reach: Reach) -> Result<()> {
    let u = reqwest::Url::parse(url)?;
    if !matches!(u.scheme(), "http" | "https") {
        bail!("{url} is not an http or https address");
    }
    check_host(&u, reach)
}

fn check_host(u: &reqwest::Url, reach: Reach) -> Result<()> {
    let Some(host) = u.host_str() else { bail!("{u} has no host") };
    let Ok(ip) = host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() else { return Ok(()) };
    if may_reach(host, ip, reach) { Ok(()) } else { Err(Internal(host.to_string()).into()) }
}

struct Guard(Reach);

impl reqwest::dns::Resolve for Guard {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let (host, reach) = (name.as_str().to_string(), self.0);
        Box::pin(async move {
            let found = resolve(&host, 0, reach).await.map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { e.to_string().into() })?;
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// An http client for addresses a user typed: names resolve through the check, each redirect is checked (at most
/// [`MAX_REDIRECTS`]), and a request takes at most `total`.
pub fn client(insecure: bool, reach: Reach, total: Duration) -> Result<reqwest::Client> {
    let redirects = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            return attempt.error("too many redirects");
        }
        match check_host(attempt.url(), reach) {
            Ok(()) => attempt.follow(),
            Err(e) => attempt.error(e.to_string()),
        }
    });
    Ok(reqwest::Client::builder()
        .danger_accept_invalid_certs(insecure)
        .connect_timeout(Duration::from_secs(15))
        .timeout(total)
        .dns_resolver(Arc::new(Guard(reach)))
        .redirect(redirects)
        .build()?)
}

/// Most bytes of a reply held as text or JSON (a listing, an error, a webhook's answer).
pub const SMALL_REPLY: u64 = 16 << 20;
/// Most bytes of a file fetched from a storage integration into memory.
pub const FILE_REPLY: u64 = 1 << 30;

/// A reply larger than its cap.
#[derive(Debug)]
pub struct TooLarge(pub u64);

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the reply is larger than {} MB", self.0 >> 20)
    }
}
impl std::error::Error for TooLarge {}

/// The body of `resp`, read as it arrives and given up as soon as it passes `cap` bytes.
pub async fn read_capped(resp: reqwest::Response, cap: u64) -> Result<Vec<u8>> {
    use futures::StreamExt;
    if resp.content_length().is_some_and(|n| n > cap) {
        return Err(TooLarge(cap).into());
    }
    let mut out = Vec::new();
    let mut body = resp.bytes_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk?;
        if out.len() as u64 + chunk.len() as u64 > cap {
            return Err(TooLarge(cap).into());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// The body of `resp` as text (invalid UTF-8 replaced), at most `cap` bytes.
pub async fn text_capped(resp: reqwest::Response, cap: u64) -> Result<String> {
    Ok(String::from_utf8_lossy(&read_capped(resp, cap).await?).into_owned())
}

/// An http client for one fixed public host the server itself names (not a user): its addresses are checked as public,
/// and no redirect is followed, so it reaches that host only.
pub fn fixed_client(total: Duration) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(total)
        .dns_resolver(Arc::new(Guard(Reach::PUBLIC)))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_s_own_network_is_told_apart() {
        for a in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.10", "169.254.169.254", "100.64.0.1", "100.127.255.254", "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:192.168.1.1",
            // an IPv4 address carried in IPv6: compatible, NAT64, 6to4; and the local-use NAT64 prefix
            "::10.0.0.1", "::127.0.0.1", "64:ff9b::7f00:1", "64:ff9b::192.168.1.1", "64:ff9b::a9fe:a9fe", "2002:a00:1::1",
            "2002:7f00:1::", "2002:c0a8:101:5::9", "64:ff9b:1::c000:20a"] {
            assert!(is_internal(a.parse().unwrap()), "{a}");
        }
        for a in ["192.0.2.10", "198.51.100.7", "100.128.0.1", "2001:db8::1", "::ffff:203.0.113.5", "::203.0.113.5", "64:ff9b::198.51.100.7", "2002:c000:20a::1"] {
            assert!(!is_internal(a.parse().unwrap()), "{a}");
        }
    }

    #[tokio::test]
    async fn only_an_administrator_reaches_it() {
        let e = resolve("localhost", 80, Reach::PUBLIC).await.unwrap_err();
        assert!(e.downcast_ref::<Internal>().is_some(), "{e}");
        assert!(resolve("localhost", 80, Reach::ANY).await.is_ok());
        assert!(check_url("http://127.0.0.1:8080/x", Reach::PUBLIC).is_err());
        assert!(check_url("http://[::1]/x", Reach::PUBLIC).is_err());
        assert!(check_url("http://[64:ff9b::7f00:1]/x", Reach::PUBLIC).is_err());
        assert!(check_url("http://[2002:c0a8:101::1]/x", Reach::PUBLIC).is_err());
        assert!(check_url("http://192.0.2.10/x", Reach::PUBLIC).is_ok());
        assert!(check_url("file:///etc/passwd", Reach::ANY).is_err());
    }

    /// A local listener stands in for a service on the server's own network: an account's client is refused, by
    /// name, by address and by a redirect to it; an administrator's reaches it.
    #[tokio::test]
    async fn a_client_does_not_reach_the_server_s_network() {
        use axum::routing::get;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = axum::Router::new()
            .route("/secret", get(|| async { "inside" }))
            .route("/away", get(move || async move { axum::response::Redirect::temporary(&format!("http://127.0.0.1:{port}/secret")) }));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let user = client(false, Reach::PUBLIC, Duration::from_secs(5)).unwrap();
        assert!(user.get(format!("http://localhost:{port}/secret")).send().await.is_err(), "by name");
        let admin = client(false, Reach::ANY, Duration::from_secs(5)).unwrap();
        assert_eq!(admin.get(format!("http://localhost:{port}/secret")).send().await.unwrap().text().await.unwrap(), "inside");
        // a redirect to it is checked too
        let r = admin.get(format!("http://localhost:{port}/away")).send().await.unwrap();
        assert_eq!(r.text().await.unwrap(), "inside");
        let open = client(false, Reach::PUBLIC, Duration::from_secs(5)).unwrap();
        let e = open.get(format!("http://127.0.0.1:{port}/away")).send().await;
        assert!(e.is_err() || !e.unwrap().status().is_success());
    }

    /// The integrations of an account that is not an administrator do not reach the server's network; an
    /// administrator's do.
    #[tokio::test]
    async fn an_account_s_integrations_stay_outside() {
        use crate::user::{IntegrationConfig, User};
        let mut user = User::new("reader", "CHANGE_ME").unwrap();
        let dav = IntegrationConfig { provider: super::super::WEBDAV.into(), address: "http://127.0.0.1:8080/dav".into(), ..Default::default() };
        assert!(super::super::WebDav::new(&dav, Reach::of(&user)).is_err());
        let hook = IntegrationConfig { provider: super::super::WEBHOOK.into(), endpoint: "http://localhost:9/hook".into(), ..Default::default() };
        let e = super::super::send_webhook(&hook, Reach::of(&user), "{}".into(), Vec::new()).await.unwrap_err();
        assert!(format!("{e:#}").contains("own network"), "{e:#}");
        assert!(super::super::ics::list_events("http://10.0.0.1/cal.ics", false, Reach::of(&user), chrono::Utc::now(), chrono::Utc::now()).await.is_err());
        let nas = crate::smb::Source::new("127.0.0.1:445", "books", "", "u", "CHANGE_ME").unwrap().with_reach(Reach::of(&user));
        assert_eq!(nas.read_dir("/").await.unwrap_err(), crate::smb::Failure::Internal("127.0.0.1".into()));
        user.is_admin = true;
        assert!(super::super::WebDav::new(&dav, Reach::of(&user)).is_ok());
    }

    /// A reply that never ends stops at its cap.
    #[tokio::test]
    async fn an_endless_reply_stops_at_its_cap() {
        use axum::routing::get;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let endless = || async {
            let s = futures::stream::repeat_with(|| Ok::<_, std::io::Error>(bytes::Bytes::from(vec![b'x'; 64 << 10])));
            axum::body::Body::from_stream(s)
        };
        let app = axum::Router::new().route("/endless", get(endless)).route("/big", get(|| async { vec![b'x'; 3 << 20] }));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = client(false, Reach::ANY, Duration::from_secs(20)).unwrap();
        let get = |p: &str| http.get(format!("http://127.0.0.1:{port}{p}")).send();
        let e = read_capped(get("/endless").await.unwrap(), 1 << 20).await.unwrap_err();
        assert!(e.downcast_ref::<TooLarge>().is_some(), "{e}");
        assert!(read_capped(get("/big").await.unwrap(), 1 << 20).await.unwrap_err().downcast_ref::<TooLarge>().is_some());
        assert_eq!(read_capped(get("/big").await.unwrap(), 4 << 20).await.unwrap().len(), 3 << 20);
    }
}
