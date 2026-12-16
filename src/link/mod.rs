//! The tablet link: an opt-in SSH link from this server to a reMarkable, so the web ui can run fixed actions on it.
//!
//! The server holds one ed25519 key of its own for each linked tablet, in `<data>/tablets/<device>/`. Linking puts
//! the key's public half in the tablet's `authorized_keys` with a forced command, `tablet/link.sh` (the dispatcher),
//! so the key runs nothing but the dispatcher's named actions. The tablet's host key is pinned at first contact and
//! a changed key is refused. The root password the owner types to link is used once and is never written or logged.
//!
//! Every action writes only where [`check_write`] allows: under the allowed roots, never under the denied paths
//! (the bootloader, the partitions, the A/B slots, the update mechanism, the firmware).

pub mod api;
#[cfg(test)]
mod tests;

use russh::client;
use russh::keys::{HashAlg, PrivateKey, PublicKey, PublicKeyOrCertificate};
use russh::ChannelMsg;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zeroize::Zeroizing;

/// The dispatcher, as it is put on the tablet.
pub const DISPATCHER: &str = include_str!("../../tablet/link.sh");
pub const DISPATCHER_PATH: &str = "/home/root/.homecloud/link.sh";
pub const KEYS_PATH: &str = "/home/root/.ssh/authorized_keys";
/// The tablet software versions the link's actions were checked on (`IMG_VERSION` of `/etc/os-release`).
pub const SUPPORTED: &[&str] = &["3.29."];
/// The SSH server the link is made for. Another one (Tailscale SSH answers on a tablet's Tailscale address) does not
/// read `authorized_keys`, so the forced command would not hold.
const SSH_SERVER: &str = "SSH-2.0-dropbear";

const CONNECT: Duration = Duration::from_secs(5);
const ACTION: Duration = Duration::from_secs(60);

/// Where an action may write on the tablet: under these folders, or these exact files.
pub const ALLOW_ROOTS: &[&str] = &["/home/root/"];
pub const ALLOW_FILES: &[&str] = &[];
/// Where nothing is ever written, whatever the allowed places say: the bootloader, the partitions, the A/B slots,
/// the update mechanism and the firmware.
pub const DENY: &[&str] = &[
    "/boot",
    "/dev",
    "/proc",
    "/sys",
    "/lib/firmware",
    "/etc/fw_env.config",
    "/etc/swupdate",
    "/etc/swupdate.cfg",
    "/usr/bin/swupdate",
    "/usr/sbin/swupdate",
    "/usr/share/swupdate",
    "/usr/bin/fw_setenv",
    "/usr/sbin/fw_setenv",
    "/usr/bin/update_engine",
    "/usr/sbin/update_engine",
    "/usr/share/remarkable/update",
    "/var/lib/swupdate",
    "/var/lib/update_engine",
];

/// Whether an action may write `path` on the tablet: a plain absolute path, under an allowed root or one of the
/// allowed files, and under none of the denied paths.
pub fn check_write(path: &str) -> Result<(), String> {
    let plain = path.starts_with('/')
        && !path.chars().any(|c| c.is_control())
        && !path[1..].split('/').any(|part| part.is_empty() || part == "." || part == "..");
    if !plain {
        return Err(format!("{path:?} is not a plain absolute path"));
    }
    let under = |base: &str| path == base.trim_end_matches('/') || path.starts_with(&format!("{}/", base.trim_end_matches('/')));
    if let Some(d) = DENY.iter().find(|d| under(d)) {
        return Err(format!("{path} is under {d}, which the link never writes"));
    }
    let allowed = ALLOW_ROOTS.iter().any(|r| path.starts_with(r) && path.len() > r.len()) || ALLOW_FILES.contains(&path);
    if !allowed {
        return Err(format!("{path} is outside the places the link may write"));
    }
    Ok(())
}

/// What an action does on the tablet, shown to the owner before it runs.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Step {
    /// A file written (or changed).
    Write { path: String, what: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub action: &'static str,
    pub steps: Vec<Step>,
}

impl Plan {
    /// Every write of the plan is allowed; one that is not fails the whole plan before anything runs.
    pub fn check(&self) -> Result<(), String> {
        self.steps.iter().try_for_each(|s| match s {
            Step::Write { path, .. } => check_write(path),
        })
    }
}

/// What linking writes on the tablet.
pub fn link_plan() -> Plan {
    Plan {
        action: "link",
        steps: vec![
            Step::Write { path: DISPATCHER_PATH.into(), what: "the link's dispatcher, which runs only the link's actions".into() },
            Step::Write { path: KEYS_PATH.into(), what: "one line added: this server's key, limited to the dispatcher".into() },
        ],
    }
}

/// Why the link could not do something, in words for the owner. Never holds a password.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkError {
    BadAddress(String),
    NotPrivate,
    Unreachable,
    NotDropbear(String),
    HostKeyChanged,
    PasswordRefused,
    KeyRefused,
    NotForced,
    Unsupported(String),
    NotLinked,
    Refused(String),
    Failed(String),
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadAddress(a) => write!(f, "{a:?} is not an address: type the tablet's address, as 192.0.2.10 or 192.0.2.10:22"),
            Self::NotPrivate => write!(f, "the address is not on a private network: the link reaches tablets on the LAN, over USB or a VPN only"),
            Self::Unreachable => write!(f, "the tablet is not reachable (asleep or off the network): wake it, or use the command below"),
            Self::NotDropbear(s) => write!(f, "the address answers with {s}, not the tablet's own SSH server (Tailscale SSH answers on a Tailscale address): use the tablet's Wi-Fi or USB address"),
            Self::HostKeyChanged => write!(f, "the tablet's host key changed: unlink and link again"),
            Self::PasswordRefused => write!(f, "the tablet did not accept the password: check it in the tablet's settings, or install the key with the command below"),
            Self::KeyRefused => write!(f, "the tablet did not accept this server's key: link it again"),
            Self::NotForced => write!(f, "the tablet runs any command with this server's key, not only the link's actions: unlink"),
            Self::Unsupported(v) => write!(f, "the tablet runs software {v}, which the link was not checked on"),
            Self::NotLinked => write!(f, "this tablet is not linked"),
            Self::Refused(why) => write!(f, "refused: {why}"),
            Self::Failed(why) => write!(f, "{why}"),
        }
    }
}

/// A password, kept out of logs and wiped after use.
#[derive(Default)]
pub struct Secret(Zeroizing<String>);

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Secret, D::Error> {
        String::deserialize(d).map(|s| Secret(Zeroizing::new(s)))
    }
}

impl Secret {
    #[cfg(test)]
    pub fn new(s: &str) -> Secret {
        Secret(Zeroizing::new(s.to_string()))
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

// ---------------------------------------------------------------- addresses

/// An address on a private network: the LAN, a link-local or USB address, a VPN such as Tailscale (100.64.0.0/10),
/// or this machine.
pub fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_private() || v4.is_loopback() || v4.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return private(IpAddr::V4(v4));
            }
            let s = v6.segments()[0];
            v6.is_loopback() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80
        }
    }
}

/// The tablet's address as typed: a name or an address, with an optional port (22 when none).
pub fn parse_address(typed: &str) -> Result<(String, u16), LinkError> {
    let t = typed.trim();
    let bad = || LinkError::BadAddress(t.to_string());
    if t.is_empty() || t.len() > 253 || t.chars().any(|c| c.is_whitespace() || c.is_control() || c == '/' || c == '@') {
        return Err(bad());
    }
    if let Ok(ip) = t.parse::<IpAddr>() {
        return Ok((ip.to_string(), 22));
    }
    if let Ok(sa) = t.parse::<SocketAddr>() {
        return Ok((sa.ip().to_string(), sa.port()));
    }
    let (host, port) = match t.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| bad())?),
        None => (t, 22),
    };
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') {
        return Err(bad());
    }
    Ok((host.to_string(), port))
}

/// The address to connect to: every address the name stands for is private.
async fn resolve(address: &str) -> Result<SocketAddr, LinkError> {
    let (host, port) = parse_address(address)?;
    let found: Vec<SocketAddr> = tokio::time::timeout(CONNECT, tokio::net::lookup_host((host.as_str(), port)))
        .await
        .map_err(|_| LinkError::Unreachable)?
        .map_err(|_| LinkError::Unreachable)?
        .collect();
    if found.is_empty() {
        return Err(LinkError::Unreachable);
    }
    if !found.iter().all(|a| private(a.ip())) {
        return Err(LinkError::NotPrivate);
    }
    Ok(found[0])
}

// ---------------------------------------------------------------- the SSH connection

/// Accepts the tablet's host key when it is the pinned one (or, at first contact, any key), and remembers it.
struct Pin {
    expected: Option<PublicKey>,
    seen: Arc<Mutex<Option<PublicKey>>>,
}

impl client::Handler for Pin {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let key = key.public_key();
        let ok = self.expected.as_ref().is_none_or(|e| e.key_data() == key.key_data());
        *self.seen.lock().unwrap() = Some(key);
        Ok(ok)
    }
}

pub struct Conn {
    handle: client::Handle<Pin>,
    pub host_key: PublicKey,
}

/// What a command printed and how it ended.
pub struct Output {
    pub code: Option<u32>,
    pub stdout: String,
    pub stderr: String,
}

/// The first line the server sends, read without taking it off the stream.
async fn banner(socket: &tokio::net::TcpStream) -> String {
    let mut buf = [0u8; 256];
    for _ in 0..50 {
        if let Ok(n) = socket.peek(&mut buf).await {
            if buf[..n].contains(&b'\n') || n == buf.len() {
                let line = String::from_utf8_lossy(&buf[..n]);
                return line.lines().next().unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(64).collect();
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    String::new()
}

impl Conn {
    /// Connects and checks the host key against `pinned`; with none, any key is taken and returned to be pinned.
    pub async fn open(addr: SocketAddr, pinned: Option<&PublicKey>) -> Result<Conn, LinkError> {
        let socket = tokio::time::timeout(CONNECT, tokio::net::TcpStream::connect(addr))
            .await
            .map_err(|_| LinkError::Unreachable)?
            .map_err(|_| LinkError::Unreachable)?;
        let server = tokio::time::timeout(CONNECT, banner(&socket)).await.unwrap_or_default();
        if !server.starts_with(SSH_SERVER) {
            return Err(LinkError::NotDropbear(if server.is_empty() { "nothing".into() } else { server }));
        }
        let config = Arc::new(client::Config { inactivity_timeout: Some(ACTION), ..Default::default() });
        let seen = Arc::new(Mutex::new(None));
        let pin = Pin { expected: pinned.cloned(), seen: seen.clone() };
        let connected = tokio::time::timeout(CONNECT * 2, client::connect_stream(config, socket, pin)).await;
        let host_key = seen.lock().unwrap().clone();
        let changed = matches!((pinned, &host_key), (Some(p), Some(k)) if p.key_data() != k.key_data());
        if changed {
            return Err(LinkError::HostKeyChanged);
        }
        let handle = connected.map_err(|_| LinkError::Unreachable)?.map_err(|e| LinkError::Failed(format!("SSH: {e}")))?;
        let host_key = host_key.ok_or_else(|| LinkError::Failed("SSH: the tablet sent no host key".into()))?;
        Ok(Conn { handle, host_key })
    }

    pub async fn password(&mut self, password: &Secret) -> Result<(), LinkError> {
        let res = self.handle.authenticate_password("root", password.0.as_str()).await;
        match res {
            Ok(r) if r.success() => Ok(()),
            Ok(_) => Err(LinkError::PasswordRefused),
            Err(e) => Err(LinkError::Failed(format!("SSH: {e}"))),
        }
    }

    pub async fn key(&mut self, key: &PrivateKey) -> Result<(), LinkError> {
        let with_alg = russh::keys::PrivateKeyWithHashAlg::new(Arc::new(key.clone()), None);
        match self.handle.authenticate_publickey("root", with_alg).await {
            Ok(r) if r.success() => Ok(()),
            Ok(_) => Err(LinkError::KeyRefused),
            Err(e) => Err(LinkError::Failed(format!("SSH: {e}"))),
        }
    }

    /// Runs one of the link's fixed commands, with `input` on its standard input.
    pub async fn run(&mut self, command: &str, input: &[u8]) -> Result<Output, LinkError> {
        let failed = |e: russh::Error| LinkError::Failed(format!("SSH: {e}"));
        let work = async {
            let mut ch = self.handle.channel_open_session().await.map_err(failed)?;
            ch.exec(true, command).await.map_err(failed)?;
            if !input.is_empty() {
                ch.data(input).await.map_err(failed)?;
            }
            ch.eof().await.map_err(failed)?;
            let (mut out, mut err, mut code) = (Vec::new(), Vec::new(), None);
            while let Some(msg) = ch.wait().await {
                match msg {
                    ChannelMsg::Data { data } => out.extend_from_slice(&data),
                    ChannelMsg::ExtendedData { data, ext: 1 } => err.extend_from_slice(&data),
                    ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                    _ => {}
                }
            }
            Ok(Output { code, stdout: String::from_utf8_lossy(&out).into_owned(), stderr: String::from_utf8_lossy(&err).into_owned() })
        };
        tokio::time::timeout(ACTION, work).await.map_err(|_| LinkError::Failed("the tablet did not answer in time".into()))?
    }

    pub async fn close(self) {
        let _ = self.handle.disconnect(russh::Disconnect::ByApplication, "", "en").await;
    }
}

/// The software version in `/etc/os-release` (`IMG_VERSION`).
pub fn version_of(os_release: &str) -> Option<String> {
    os_release.lines().find_map(|l| l.strip_prefix("IMG_VERSION=")).map(|v| v.trim().trim_matches('"').to_string()).filter(|v| !v.is_empty())
}

pub fn supported(version: &str) -> bool {
    SUPPORTED.iter().any(|p| version.starts_with(p))
}

// ---------------------------------------------------------------- what is kept on the server

/// A tablet's link, as kept in `link.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    pub address: String,
    /// The pinned host key, as an OpenSSH public key line.
    pub host_key: String,
    /// Linked once the key is on the tablet and the dispatcher answered; before that, pending.
    pub linked: bool,
    #[serde(default)]
    pub linked_at: String,
    #[serde(default)]
    pub version: String,
}

/// The links, in `<data>/tablets/<device>/`: `id_ed25519` (0600), `id_ed25519.pub` and `link.json`, in a folder only
/// the server reads (0700).
pub struct Links {
    dir: PathBuf,
    /// one action at a time
    busy: tokio::sync::Mutex<()>,
}

/// A device id as a folder name: letters, digits and dashes only.
pub fn valid_device(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn tag(device: &str) -> String {
    format!("rmfakecloud-link-{device}")
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}
#[cfg(not(unix))]
fn restrict(_: &Path, _: u32) {}

impl Links {
    pub fn new(data_dir: &Path) -> Links {
        Links { dir: data_dir.join("tablets"), busy: tokio::sync::Mutex::new(()) }
    }

    fn folder(&self, device: &str) -> PathBuf {
        self.dir.join(device)
    }

    pub fn info(&self, device: &str) -> Option<LinkInfo> {
        let data = std::fs::read(self.folder(device).join("link.json")).ok()?;
        serde_json::from_slice(&data).ok()
    }

    fn save(&self, device: &str, info: &LinkInfo) -> Result<(), LinkError> {
        let data = serde_json::to_vec_pretty(info).map_err(|e| LinkError::Failed(e.to_string()))?;
        crate::storage::write_atomic(&self.folder(device).join("link.json"), &data).map_err(|e| LinkError::Failed(format!("cannot keep the link: {e}")))
    }

    /// Every link kept, by device.
    pub fn all(&self) -> Vec<(String, LinkInfo)> {
        let mut out: Vec<_> = std::fs::read_dir(&self.dir)
            .map(|r| r.flatten().filter_map(|e| e.file_name().into_string().ok()).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .filter(|d| valid_device(d))
            .filter_map(|d| self.info(&d).map(|i| (d, i)))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// This server's key for the tablet, made the first time.
    fn key(&self, device: &str) -> Result<PrivateKey, LinkError> {
        let folder = self.folder(device);
        let path = folder.join("id_ed25519");
        if let Ok(pem) = std::fs::read_to_string(&path) {
            return PrivateKey::from_openssh(pem).map_err(|e| LinkError::Failed(format!("this server's key for the tablet is unreadable: {e}")));
        }
        std::fs::create_dir_all(&folder).map_err(|e| LinkError::Failed(e.to_string()))?;
        restrict(&self.dir, 0o700);
        restrict(&folder, 0o700);
        let mut seed = Zeroizing::new([0u8; 32]);
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, seed.as_mut());
        let pair = russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&seed);
        let mut key = PrivateKey::from(pair);
        key.set_comment(tag(device));
        let pem = key.to_openssh(russh::keys::ssh_key::LineEnding::LF).map_err(|e| LinkError::Failed(e.to_string()))?;
        crate::storage::write_atomic(&path, pem.as_bytes()).map_err(|e| LinkError::Failed(e.to_string()))?;
        restrict(&path, 0o600);
        let public = key.public_key().to_openssh().map_err(|e| LinkError::Failed(e.to_string()))?;
        crate::storage::write_atomic(&folder.join("id_ed25519.pub"), format!("{public}\n").as_bytes()).map_err(|e| LinkError::Failed(e.to_string()))?;
        Ok(key)
    }

    /// The line linking puts in the tablet's `authorized_keys`: the key, limited to the dispatcher.
    pub fn key_line(&self, device: &str) -> Result<String, LinkError> {
        let key = self.key(device)?;
        let public = key.public_key().to_openssh().map_err(|e| LinkError::Failed(e.to_string()))?;
        Ok(key_line(device, &public))
    }

    /// First contact: connects without a pin, keeps the tablet's host key to be pinned and makes this server's key.
    /// Nothing is written on the tablet.
    pub async fn probe(&self, device: &str, address: &str) -> Result<LinkInfo, LinkError> {
        let _busy = self.busy.lock().await;
        let addr = resolve(address).await?;
        let conn = Conn::open(addr, None).await?;
        let host_key = conn.host_key.to_openssh().map_err(|e| LinkError::Failed(e.to_string()))?;
        conn.close().await;
        self.key(device)?;
        let info = LinkInfo { address: address.trim().to_string(), host_key, linked: false, linked_at: String::new(), version: String::new() };
        self.save(device, &info)?;
        Ok(info)
    }

    fn pinned(info: &LinkInfo) -> Result<PublicKey, LinkError> {
        PublicKey::from_openssh(&info.host_key).map_err(|e| LinkError::Failed(format!("the pinned host key is unreadable: {e}")))
    }

    /// Links with the root password: puts the dispatcher and the key on the tablet, then checks the link with the
    /// key alone. The password is used for this one connection.
    pub async fn link(&self, device: &str, password: Secret) -> Result<LinkInfo, LinkError> {
        let info = self.info(device).ok_or(LinkError::NotLinked)?;
        let line = self.key_line(device)?;
        {
            let _busy = self.busy.lock().await;
            let plan = link_plan();
            plan.check().map_err(LinkError::Refused)?;
            let addr = resolve(&info.address).await?;
            let mut conn = Conn::open(addr, Some(&Self::pinned(&info)?)).await?;
            let authed = conn.password(&password).await;
            drop(password);
            authed?;
            let os = conn.run("cat /etc/os-release", b"").await?;
            let version = version_of(&os.stdout).unwrap_or_default();
            if !supported(&version) {
                conn.close().await;
                return Err(LinkError::Unsupported(if version.is_empty() { "unknown".into() } else { version }));
            }
            for (command, input) in install_commands(device, &line) {
                let out = conn.run(&command, input.as_bytes()).await?;
                if out.code != Some(0) {
                    conn.close().await;
                    return Err(LinkError::Failed(format!("the tablet could not write the link's files: {}", out.stderr.trim())));
                }
            }
            conn.close().await;
        }
        self.check(device).await
    }

    /// Checks the link with the key alone: the dispatcher answers, and the key runs nothing else.
    pub async fn check(&self, device: &str) -> Result<LinkInfo, LinkError> {
        let _busy = self.busy.lock().await;
        let mut info = self.info(device).ok_or(LinkError::NotLinked)?;
        let key = self.key(device)?;
        let addr = resolve(&info.address).await?;
        let mut conn = Conn::open(addr, Some(&Self::pinned(&info)?)).await?;
        conn.key(&key).await?;
        let status = conn.run("status", b"").await?;
        let version = status.stdout.trim().strip_prefix("homecloud-link ok").map(|v| v.trim().to_string());
        let Some(version) = version else {
            conn.close().await;
            return Err(if status.stdout.is_empty() { LinkError::Failed("the tablet's dispatcher did not answer".into()) } else { LinkError::NotForced });
        };
        let other = conn.run("echo not-an-action", b"").await?;
        conn.close().await;
        if other.code == Some(0) || other.stdout.contains("not-an-action") {
            return Err(LinkError::NotForced);
        }
        if !info.linked {
            info.linked = true;
            info.linked_at = crate::util::now_rfc3339nano();
        }
        info.version = version;
        self.save(device, &info)?;
        Ok(info)
    }

    /// Takes the key off the tablet, then forgets the link. When the tablet cannot be reached the link is forgotten
    /// all the same, and the answer says the key stays on the tablet.
    pub async fn unlink(&self, device: &str) -> Result<bool, LinkError> {
        let _busy = self.busy.lock().await;
        let info = self.info(device).ok_or(LinkError::NotLinked)?;
        let mut removed = false;
        if info.linked {
            if let (Ok(key), Ok(addr), Ok(pin)) = (self.key(device), resolve(&info.address).await, Self::pinned(&info)) {
                if let Ok(mut conn) = Conn::open(addr, Some(&pin)).await {
                    if conn.key(&key).await.is_ok() {
                        removed = conn.run("unlink", b"").await.is_ok_and(|o| o.stdout.contains("homecloud-link unlinked"));
                    }
                    conn.close().await;
                }
            }
        } else {
            removed = true;
        }
        std::fs::remove_dir_all(self.folder(device)).map_err(|e| LinkError::Failed(format!("cannot forget the link: {e}")))?;
        Ok(removed)
    }
}

/// The line in `authorized_keys`: the key may only run the dispatcher, with no forwarding and no terminal. Dropbear
/// reads these options; `restrict` is left out because an option Dropbear does not know voids the whole line.
pub fn key_line(device: &str, public_openssh: &str) -> String {
    let tag = tag(device);
    let key: Vec<&str> = public_openssh.split_whitespace().take(2).collect();
    format!("no-port-forwarding,no-agent-forwarding,no-X11-forwarding,no-pty,command=\"{DISPATCHER_PATH} {tag}\" {} {tag}", key.join(" "))
}

/// The fixed commands linking runs over the password connection, with their input: the dispatcher, then the key
/// line in place of an older line of the same tag.
fn install_commands(device: &str, line: &str) -> Vec<(String, String)> {
    let tag = tag(device);
    vec![
        (
            format!("umask 077; mkdir -p /home/root/.homecloud && cat > {DISPATCHER_PATH}.new && chmod 700 {DISPATCHER_PATH}.new && mv {DISPATCHER_PATH}.new {DISPATCHER_PATH}"),
            DISPATCHER.to_string(),
        ),
        (
            format!("umask 077; mkdir -p /home/root/.ssh && touch {KEYS_PATH} && {{ grep -v ' {tag}$' {KEYS_PATH} || true; cat; }} > {KEYS_PATH}.homecloud && chmod 600 {KEYS_PATH}.homecloud && mv {KEYS_PATH}.homecloud {KEYS_PATH}"),
            format!("{line}\n"),
        ),
    ]
}

/// Without the password: one command to paste in a root shell on the tablet, which writes what linking writes.
pub fn paste_command(device: &str, line: &str) -> String {
    let tag = tag(device);
    format!(
        "umask 077; mkdir -p /home/root/.homecloud /home/root/.ssh && cat > {DISPATCHER_PATH} <<'HOMECLOUD_LINK'\n{}HOMECLOUD_LINK\nchmod 700 {DISPATCHER_PATH} && touch {KEYS_PATH} && {{ grep -v ' {tag}$' {KEYS_PATH} || true; echo '{line}'; }} > {KEYS_PATH}.homecloud && chmod 600 {KEYS_PATH}.homecloud && mv {KEYS_PATH}.homecloud {KEYS_PATH}\n",
        DISPATCHER
    )
}

/// The host key as people compare it: `SHA256:...`.
pub fn fingerprint(host_key: &str) -> String {
    PublicKey::from_openssh(host_key).map(|k| k.fingerprint(HashAlg::Sha256).to_string()).unwrap_or_default()
}
