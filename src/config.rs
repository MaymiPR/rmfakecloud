//! Configuration from environment variables. Mirrors the Go `internal/config`.

use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};
use sha2::Sha256;
use std::path::PathBuf;

pub const DEFAULT_PORT: &str = "3000";
/// Connections open at once on the HTTP listener unless `RM_MAX_CONNECTIONS` says otherwise.
pub const DEFAULT_MAX_CONNECTIONS: usize = 1024;
/// Connections open at once from one address, and requests at once from one client behind a trusted proxy, unless
/// `RM_MAX_CONNECTIONS_PER_ADDRESS` says otherwise.
pub const DEFAULT_MAX_CONNECTIONS_PER_ADDRESS: usize = 64;
pub const DEFAULT_DATA_DIR: &str = "data";
pub const STORAGE_EXPIRATION_MINUTES: i64 = 5;
pub const DEFAULT_HOST: &str = "local.appspot.com";

pub const ENV_LOG_LEVEL: &str = "LOGLEVEL";
pub const ENV_LOG_FORMAT: &str = "LOGFORMAT";
pub const ENV_LOG_FILE: &str = "RM_LOGFILE";
pub const ENV_STORAGE_URL: &str = "STORAGE_URL";

#[derive(Clone, Debug)]
pub struct SmtpConfig {
    pub server: String,
    pub username: String,
    pub password: String,
    pub from_override: Option<String>,
    pub helo: String,
    pub insecure_tls: bool,
    pub no_tls: bool,
    pub start_tls: bool,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub port: String,
    /// The address the HTTP and MQTT listeners bind: every interface unless `LISTEN_ADDRESS` says otherwise.
    pub listen_address: std::net::IpAddr,
    pub storage_url: String,
    pub cloud_host: String,
    pub data_dir: PathBuf,
    pub registration_open: bool,
    pub jwt_secret_key: Vec<u8>,
    /// Where the signing key is kept when `JWT_SECRET_KEY` is not set.
    pub jwt_key_file: Option<PathBuf>,
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
    pub smtp: Option<SmtpConfig>,
    pub hwr_application_key: String,
    pub hwr_hmac: String,
    pub hwr_lang_override: String,
    pub hwr_host: String,
    pub https_cookie: bool,
    /// The first account needs the setup code from the log: always, except in the tests of other areas, which sign
    /// in to an empty server.
    pub first_account_needs_code: bool,
    pub trust_proxy: bool,
    /// The addresses (and networks) a forwarded client address is taken from when `trust_proxy` is on.
    pub trusted_proxies: Vec<(std::net::IpAddr, u8)>,
    /// `RM_HOME_NETWORKS`: the home networks a tablet is linked on with its root password, where the server cannot
    /// see them itself (in a container); empty when not set.
    pub home_networks: Vec<(std::net::IpAddr, u8)>,
    pub mqtt_port: String,
    /// `RM_MAX_CONNECTIONS`: connections open at once on the HTTP listener.
    pub max_connections: usize,
    /// `RM_MAX_CONNECTIONS_PER_ADDRESS`: connections at once from one address, requests at once from one proxied client.
    pub max_connections_per_address: usize,
    /// `MQTT_LISTEN_ADDRESS`: where MQTT listens when it is set; see [`Config::mqtt_address`].
    pub mqtt_listen_address: Option<std::net::IpAddr>,
    pub ice_servers: Vec<Value>,
    pub hash_schema_version: String,
    /// The recipient that "Send by email" on the reMarkable writes into the user's Obsidian vault instead of mailing.
    pub vault_email: String,
}

/// The vault address unless `RM_VAULT_EMAIL` names another: `.invalid` is reserved (RFC 2606), so it is never a
/// real mailbox.
pub const VAULT_EMAIL: &str = "obsidian@vault.invalid";

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

/// Same truthiness as Go's strconv.ParseBool, errors count as false.
fn env_bool(name: &str) -> bool {
    matches!(env(name).as_str(), "1" | "t" | "T" | "TRUE" | "true" | "True")
}

/// Where a reverse proxy runs when `RM_TRUSTED_PROXIES` does not say: this machine only. A proxy in another container
/// reaches the server from that container's address, and one on the host of a container from the network's gateway;
/// either has to be listed.
const LOOPBACK: &str = "127.0.0.0/8, ::1";

/// `RM_TRUSTED_PROXIES`: addresses and networks (`192.0.2.7`, `198.51.100.0/24`, `2001:db8::/32`), separated by
/// commas or spaces; empty means this machine only.
fn proxies(list: &str) -> Result<Vec<(std::net::IpAddr, u8)>> {
    networks("RM_TRUSTED_PROXIES", if list.trim().is_empty() { LOOPBACK } else { list })
}

/// Addresses and networks (`192.0.2.7`, `198.51.100.0/24`, `2001:db8::/32`), separated by commas or spaces; `name` is
/// the setting's, for the error.
fn networks(name: &str, list: &str) -> Result<Vec<(std::net::IpAddr, u8)>> {
    list.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).map(|item| {
        let (ip, bits) = item.split_once('/').unwrap_or((item, ""));
        let ip: std::net::IpAddr = ip.parse().with_context(|| format!("{name}: {item:?} is not an address"))?;
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let bits = if bits.is_empty() { max } else { bits.parse::<u8>().ok().filter(|b| *b <= max).with_context(|| format!("{name}: {item:?} has no valid prefix length"))? };
        Ok((ip.to_canonical(), bits))
    }).collect()
}

/// `RM_HOME_NETWORKS`: only private networks, as the root password goes only there.
fn home_networks(list: &str) -> Result<Vec<(std::net::IpAddr, u8)>> {
    let nets = networks("RM_HOME_NETWORKS", list)?;
    for (ip, bits) in &nets {
        let private = match ip {
            std::net::IpAddr::V4(v4) => (v4.is_private() || v4.is_link_local()) && *bits >= 8,
            std::net::IpAddr::V6(v6) => (v6.segments()[0] & 0xfe00) == 0xfc00 && *bits >= 7,
        };
        anyhow::ensure!(private, "RM_HOME_NETWORKS: {ip}/{bits} is not a private home network (as 192.168.1.0/24)");
    }
    Ok(nets)
}

fn in_network(ip: std::net::IpAddr, (net, bits): (std::net::IpAddr, u8)) -> bool {
    let mask = |len: u32, bits: u8| if bits == 0 { 0u128 } else { u128::MAX << (len - u32::from(bits)) };
    match (ip, net) {
        (std::net::IpAddr::V4(a), std::net::IpAddr::V4(n)) => (u128::from(u32::from(a)) ^ u128::from(u32::from(n))) & mask(32, bits) & 0xffff_ffff == 0,
        (std::net::IpAddr::V6(a), std::net::IpAddr::V6(n)) => (u128::from(a) ^ u128::from(n)) & mask(128, bits) == 0,
        _ => false,
    }
}

impl Config {
    /// Whether a forwarded client address is taken from `peer`: only with `RM_TRUST_PROXY` on, and only from a proxy
    /// in `RM_TRUSTED_PROXIES`.
    pub fn is_trusted_proxy(&self, peer: std::net::IpAddr) -> bool {
        let peer = peer.to_canonical();
        self.trust_proxy && self.trusted_proxies.iter().any(|n| in_network(peer, *n))
    }
}

/// The fewest bytes a `JWT_SECRET_KEY` may have.
pub const MIN_SECRET_LEN: usize = 32;
/// The file in the data folder that keeps the signing key the server made when `JWT_SECRET_KEY` is not set.
pub const KEY_FILE: &str = "jwt.key";
const MAKE_ONE: &str = "make one with: openssl rand -base64 48";

/// A `JWT_SECRET_KEY` the server signs with: not the placeholder of the example files, and at least
/// [`MIN_SECRET_LEN`] bytes.
pub fn check_secret(secret: &str) -> Result<()> {
    if secret.to_ascii_uppercase().contains("CHANGE_ME") {
        bail!("JWT_SECRET_KEY is still the placeholder CHANGE_ME: {MAKE_ONE}");
    }
    if secret.len() < MIN_SECRET_LEN {
        bail!("JWT_SECRET_KEY has {} bytes and needs at least {MIN_SECRET_LEN}: {MAKE_ONE}", secret.len());
    }
    Ok(())
}

/// The key the server signs with when `JWT_SECRET_KEY` is not set: the one kept in `DATADIR/jwt.key`, or a new random
/// one written there once (mode 0600), so a restart keeps every login and paired device.
/// The data folder exists, is the server's alone (0700) and can be written; a folder another user owns (made before
/// the image ran as its own user) is named with the one command that fixes it.
fn prepare_data_dir(dir: &std::path::Path) -> Result<()> {
    let fix = |e: std::io::Error| {
        anyhow::anyhow!(
            "the data folder {} can not be written ({e}). The server runs as user 65532: give it the folder once on the \
             host, in the folder of compose.yml: sudo chown -R 65532:65532 ./data (with another layout, the host folder \
             mounted at {} instead of ./data)",
            dir.display(),
            dir.display()
        )
    };
    std::fs::create_dir_all(dir).map_err(fix)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // only its owner can change it: a folder that is not ours is left as it is
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    // a name of its own each time: two checks at once never write or remove the same file
    static PROBES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = PROBES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let probe = dir.join(format!(".write-check.{}.{n}", std::process::id()));
    std::fs::write(&probe, b"").map_err(fix)?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

pub fn stored_secret(data_dir: &std::path::Path) -> Result<(String, PathBuf)> {
    let path = data_dir.join(KEY_FILE);
    let read = |path: &std::path::Path| -> Result<String> {
        let kept = std::fs::read_to_string(path).with_context(|| format!("cannot read the signing key in {}", path.display()))?;
        let kept = kept.trim().to_string();
        if kept.len() < MIN_SECRET_LEN {
            bail!("the signing key in {} is shorter than {MIN_SECRET_LEN} bytes: remove the file to have a new one made, or set JWT_SECRET_KEY ({MAKE_ONE})", path.display());
        }
        Ok(kept)
    };
    if path.exists() {
        return Ok((read(&path)?, path));
    }
    std::fs::create_dir_all(data_dir).with_context(|| format!("cannot create the data folder {}", data_dir.display()))?;
    let made = hex::encode((0..32).map(|_| rand::random::<u8>()).collect::<Vec<u8>>());
    // written whole beside it, then linked into place, which fails when another start was first: then its key is used
    let part = data_dir.join(format!(".{KEY_FILE}.{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        use std::io::Write;
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&part)?;
        f.write_all(format!("{made}\n").as_bytes())?;
        f.sync_all()
    };
    let linked = write().and_then(|()| std::fs::hard_link(&part, &path));
    let _ = std::fs::remove_file(&part);
    match linked {
        Ok(()) => Ok((made, path)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok((read(&path)?, path)),
        Err(e) => Err(e).with_context(|| format!("cannot keep the signing key in {}", path.display())),
    }
}

pub fn derive_key(secret: &[u8]) -> Vec<u8> {
    let mut dk = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(secret, b"todo some salt", 10000, &mut dk);
    dk.to_vec()
}

/// Returns (cloud host) parsed out of a storage url, validating scheme and host.
fn parse_storage_url(u: &str) -> Result<(String, bool, bool)> {
    let (scheme, rest) = u.split_once("://").context("missing scheme (http|https)")?;
    if scheme != "http" && scheme != "https" {
        bail!("missing scheme (http|https)");
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map(|x| x.1).unwrap_or(host);
    if host.is_empty() {
        bail!("missing host");
    }
    let has_port = match host.rfind(':') {
        Some(i) => !host.ends_with(']') && host[i + 1..].chars().all(|c| c.is_ascii_digit()) && i + 1 < host.len(),
        None => false,
    };
    Ok((host.to_string(), has_port, scheme == "https"))
}

/// `LISTEN_ADDRESS`: an IPv4 or IPv6 address; empty is every IPv4 interface.
fn listen_address(v: &str) -> Result<std::net::IpAddr> {
    match v.trim() {
        "" => Ok(std::net::Ipv4Addr::UNSPECIFIED.into()),
        a => a.parse().with_context(|| format!("invalid LISTEN_ADDRESS {a:?}")),
    }
}

/// A count setting: a positive number, or `default` when it is empty.
fn count(name: &str, v: &str, default: usize) -> Result<usize> {
    match v.trim() {
        "" => Ok(default),
        n => n.parse::<usize>().ok().filter(|n| *n > 0).with_context(|| format!("{name} must be a number above 0, got: {n}")),
    }
}

/// `MQTT_LISTEN_ADDRESS`: none when it is empty.
fn mqtt_listen_address(v: &str) -> Result<Option<std::net::IpAddr>> {
    match v.trim() {
        "" => Ok(None),
        a => a.parse().map(Some).with_context(|| format!("invalid MQTT_LISTEN_ADDRESS {a:?}")),
    }
}

impl Config {
    /// Where MQTT listens: `MQTT_LISTEN_ADDRESS` when it is set; else, with TLS, the HTTP listener's address, and
    /// without TLS only this machine (loopback), since plain MQTT carries the tablet's token readable.
    pub fn mqtt_address(&self, tls: bool) -> std::net::IpAddr {
        match self.mqtt_listen_address {
            Some(a) => a,
            None if tls => self.listen_address,
            None if self.listen_address.is_ipv6() => std::net::Ipv6Addr::LOCALHOST.into(),
            None => std::net::Ipv4Addr::LOCALHOST.into(),
        }
    }

    pub fn from_env() -> Result<Config> {
        let data_dir = match env("DATADIR") {
            d if !d.is_empty() => PathBuf::from(d),
            _ => std::env::current_dir()?.join(DEFAULT_DATA_DIR),
        };
        let port = match env("PORT") {
            p if !p.is_empty() => p,
            _ => DEFAULT_PORT.to_string(),
        };

        let secret = env("JWT_SECRET_KEY");
        if !secret.is_empty() {
            check_secret(&secret)?;
        }
        prepare_data_dir(&data_dir)?;
        let (secret, jwt_key_file) = if secret.is_empty() {
            let (kept, path) = stored_secret(&data_dir)?;
            (kept, Some(path))
        } else {
            check_secret(&secret)?;
            (secret, None)
        };
        let jwt_secret_key = derive_key(secret.as_bytes());

        let cert = env("TLS_CERT");
        let key = env("TLS_KEY");
        // upstream PR #511: refuse to start half-configured, it silently served plain http before
        if cert.is_empty() != key.is_empty() {
            bail!("TLS_CERT and TLS_KEY must both be set (or both unset) to enable HTTPS");
        }
        let (tls_cert, tls_key) = if cert.is_empty() {
            (None, None)
        } else {
            (Some(PathBuf::from(cert)), Some(PathBuf::from(key)))
        };

        let mut cloud_host = DEFAULT_HOST.to_string();
        let mut storage_url = env(ENV_STORAGE_URL);
        if storage_url.is_empty() {
            storage_url = format!("https://{DEFAULT_HOST}");
        } else {
            let (host, has_port, https) = parse_storage_url(&storage_url)
                .with_context(|| format!("{ENV_STORAGE_URL} '{storage_url}' cannot be parsed"))?;
            if has_port {
                tracing::warn!("{ENV_STORAGE_URL} >= 3.15 doesnt support :port, only https, sync will fail!");
            }
            if !https {
                tracing::warn!("{ENV_STORAGE_URL} >= 3.15 only https is supported, sync will fail!");
            }
            cloud_host = host;
        }

        let server = env("RM_SMTP_SERVER");
        let smtp = if server.is_empty() {
            None
        } else {
            let from = env("RM_SMTP_FROM");
            Some(SmtpConfig {
                server,
                username: env("RM_SMTP_USERNAME"),
                password: env("RM_SMTP_PASSWORD"),
                helo: env("RM_SMTP_HELO"),
                no_tls: env_bool("RM_SMTP_NOTLS"),
                start_tls: env_bool("RM_SMTP_STARTTLS"),
                insecure_tls: env_bool("RM_SMTP_INSECURE_TLS"),
                from_override: if from.is_empty() { None } else { Some(from) },
            })
        };

        let listen_address = listen_address(&env("LISTEN_ADDRESS"))?;

        let mqtt_port = match env("MQTT_PORT") {
            p if !p.is_empty() => p,
            _ => "8883".to_string(),
        };

        let mut ice_servers: Vec<Value> = Vec::new();
        let ice_json = env("ICE_SERVERS");
        if !ice_json.is_empty() {
            match serde_json::from_str::<Vec<Value>>(&ice_json) {
                Ok(v) => ice_servers = v,
                Err(e) => tracing::warn!("Failed to parse ICE_SERVERS: {e}"),
            }
        }
        if ice_servers.is_empty() {
            ice_servers = vec![json!({"url": "stun:stun.l.google.com:19302", "username": "", "credential": ""})];
        }
        let ice_servers = normalize_ice_servers(ice_servers);

        let hash_schema_version = match env("HASH_SCHEMA_VERSION").as_str() {
            "" | "3" => "3".to_string(),
            "4" => "4".to_string(),
            other => bail!("HASH_SCHEMA_VERSION must be either '3' or '4', got: {other}"),
        };

        let vault_email = match env("RM_VAULT_EMAIL").trim() {
            "" => VAULT_EMAIL.to_string(),
            v => match crate::email::parse_address(v) {
                Ok(a) => a.address.to_lowercase(),
                Err(_) => bail!("RM_VAULT_EMAIL must be an e-mail address, got: {v}"),
            },
        };

        Ok(Config {
            port,
            storage_url,
            cloud_host,
            data_dir,
            registration_open: env_bool("OPEN_REGISTRATION"),
            jwt_secret_key,
            jwt_key_file,
            tls_cert,
            tls_key,
            smtp,
            hwr_application_key: env("RMAPI_HWR_APPLICATIONKEY"),
            hwr_hmac: env("RMAPI_HWR_HMAC"),
            hwr_lang_override: env("RMAPI_HWR_LANG_OVERRIDE"),
            hwr_host: env("RMAPI_HWR_HOST"),
            https_cookie: env_bool("RM_HTTPS_COOKIE"),
            first_account_needs_code: true,
            trust_proxy: env_bool("RM_TRUST_PROXY"),
            trusted_proxies: proxies(&env("RM_TRUSTED_PROXIES"))?,
            home_networks: home_networks(&env("RM_HOME_NETWORKS"))?,
            mqtt_port,
            max_connections: count("RM_MAX_CONNECTIONS", &env("RM_MAX_CONNECTIONS"), DEFAULT_MAX_CONNECTIONS)?,
            max_connections_per_address: count("RM_MAX_CONNECTIONS_PER_ADDRESS", &env("RM_MAX_CONNECTIONS_PER_ADDRESS"), DEFAULT_MAX_CONNECTIONS_PER_ADDRESS)?,
            mqtt_listen_address: mqtt_listen_address(&env("MQTT_LISTEN_ADDRESS"))?,
            listen_address,
            ice_servers,
            hash_schema_version,
            vault_email,
        })
    }

    pub fn verify(&self) {
        if let Some(path) = &self.jwt_key_file {
            tracing::info!("JWT_SECRET_KEY is not set: signing with the key kept in {}", path.display());
        }
        if !self.https_cookie {
            tracing::warn!("RM_HTTPS_COOKIE is not set, use only when not using https!");
        }
        if self.trust_proxy && env("RM_TRUSTED_PROXIES").trim().is_empty() {
            tracing::warn!(
                "RM_TRUST_PROXY is on without RM_TRUSTED_PROXIES: a forwarded client address is taken only from a proxy on \
                 this machine (127.0.0.1, ::1). A proxy in another container comes from that container's address, and one on \
                 the host from the network's gateway: add RM_TRUSTED_PROXIES with that address; the log names it at the \
                 first sign-in through the proxy"
            );
        }
        if self.smtp.is_none() {
            tracing::warn!("smtp not configured, no emails will be sent");
        }
        if self.hwr_application_key.is_empty() {
            tracing::info!("if you want HWR, provide the myScript applicationKey in: RMAPI_HWR_APPLICATIONKEY");
        }
        if self.hwr_hmac.is_empty() {
            tracing::info!("provide the myScript hmac in: RMAPI_HWR_HMAC");
        }
        if self.tls_cert.is_none() {
            tracing::info!("For HTTPS, provide TLS_CERT and TLS_KEY");
        } else {
            tracing::info!("MQTT will use provided TLS certificate");
        }
        tracing::info!("WebRTC configured with {} ICE server(s)", self.ice_servers.len());
    }
}

/// The tablet wants every ICE server as a single `url`; RTCIceServer `urls` (string or array) is split up.
pub fn normalize_ice_servers(servers: Vec<Value>) -> Vec<Value> {
    let mut out = Vec::with_capacity(servers.len());
    for s in servers {
        let Some(m) = s.as_object() else {
            out.push(s);
            continue;
        };
        let has_key = m.contains_key("url") || m.contains_key("urls");
        let mut urls: Vec<String> = Vec::new();
        for k in ["url", "urls"] {
            match m.get(k) {
                Some(Value::String(u)) if !u.is_empty() => urls.push(u.clone()),
                Some(Value::Array(a)) => urls.extend(a.iter().filter_map(|x| x.as_str()).filter(|x| !x.is_empty()).map(String::from)),
                _ => {}
            }
        }
        if urls.is_empty() {
            if !has_key {
                out.push(s.clone());
            }
            continue;
        }
        for u in urls {
            let mut entry = Map::new();
            entry.insert("url".into(), Value::String(u));
            for (k, v) in m {
                if k != "url" && k != "urls" {
                    entry.insert(k.clone(), v.clone());
                }
            }
            out.push(Value::Object(entry));
        }
    }
    out
}

pub fn env_vars_help() -> String {
    format!(
        r#"
Environment Variables:

General:
	JWT_SECRET_KEY	Secret for signing JWT tokens, at least 32 bytes (openssl rand -base64 48);
			unset, one is made once and kept in DATADIR/jwt.key
	STORAGE_URL	Url the tablet can resolve (default: {DEFAULT_HOST})
			needs to be set to the hostname or proxy if behind a proxy
			especially if you want other tools to work (eg rmapi)
	LOGLEVEL	Log verbosity level (debug, info, warn) (default: info)
	LOGFORMAT	Log format: json (default: text)
	PORT		Port (default: {DEFAULT_PORT})
	LISTEN_ADDRESS	Address to listen on, for HTTP and MQTT (default: 0.0.0.0, every interface)
	DATADIR		Local storage folder (default: {DEFAULT_DATA_DIR})
	TLS_CERT	Path to the server certificate.
	TLS_KEY		Path to the server certificate key.
	RM_LOGFILE	Write logs to file
	RM_HTTPS_COOKIE Send auth cookie only via https
	RM_MAX_CONNECTIONS	Connections open at once on the HTTP listener (default: {DEFAULT_MAX_CONNECTIONS})
	RM_MAX_CONNECTIONS_PER_ADDRESS	Connections at once from one address, requests at once from one client
			behind a trusted proxy (default: {DEFAULT_MAX_CONNECTIONS_PER_ADDRESS})
	RM_TRUST_PROXY	Take the client's address from X-Forwarded-For/X-Real-IP set by a trusted proxy
	RM_TRUSTED_PROXIES	The proxies' addresses or networks, comma separated (default: this machine only)
	RM_HOME_NETWORKS	The home networks a tablet is linked on with its root password, comma separated (as 192.168.1.0/24)
	HASH_SCHEMA_VERSION	Hash tree schema version: "3" or "4" (default: 3)
	OPEN_REGISTRATION	Allow registration (from localhost only)

MQTT (for screenshare):
	MQTT_PORT	MQTT TCP port (default: 8883)
	MQTT_LISTEN_ADDRESS	Address MQTT listens on (default: LISTEN_ADDRESS with TLS_CERT and TLS_KEY,
			else 127.0.0.1, this machine only, since plain MQTT carries the tablet's token readable)
	ICE_SERVERS	ICE servers for WebRTC (JSON array format)
			Example: [{{"urls":["stun:stun.l.google.com:19302"]}}]
			With auth: [{{"urls":["turn:server:port"],"username":"user","credential":"pass"}}]

Emails, smtp:
	RM_SMTP_SERVER
	RM_SMTP_USERNAME
	RM_SMTP_PASSWORD
	RM_SMTP_NOTLS	no tls/plaintext, for testing or something
	RM_SMTP_STARTTLS	use STARTTLS
	RM_SMTP_INSECURE_TLS	don't check the server certificate (not recommended)
	RM_SMTP_HELO	custom HELO (if your email server needs it)
	RM_SMTP_FROM	override the email's From:
	RM_VAULT_EMAIL	the address that puts what the tablet sends by email into the user's Obsidian vault
			(default: obsidian@vault.invalid)

Events and storage (all optional):
	RM_PAGE_SIZE	paper assumed for pages that do not state their size, e.g. 954x1696 (Paper Pro Move), 1620x2160 (Paper Pro); default 1404x1872
	RM_NATS_URL	forward account events to a NATS server, nats://[user:pass@|token@]host[:4222]
			subject: rmfakecloud.<user>.<kind>
	RM_S3_ENDPOINT	mirror the sync data to an S3 compatible store, e.g. http://minio:9000
	RM_S3_BUCKET
	RM_S3_ACCESS_KEY
	RM_S3_SECRET_KEY
	RM_S3_REGION	(default: us-east-1)
	RM_S3_PREFIX	key prefix inside the bucket

myScript hwr (needs a developer account):
	RMAPI_HWR_APPLICATIONKEY
	RMAPI_HWR_HMAC
	RMAPI_HWR_LANG_OVERRIDE      override the language specified in myScript requests
	RMAPI_HWR_HOST      custom myScript host URL (default: https://cloud.myscript.com)
"#
    )
}

#[cfg(test)]
impl Config {
    /// Settings for tests: nothing configured, a fixed key.
    pub fn for_tests() -> Config {
        Config {
            port: "3000".into(),
            storage_url: String::new(),
            cloud_host: String::new(),
            data_dir: std::env::temp_dir(),
            registration_open: false,
            jwt_secret_key: vec![7; 32],
            jwt_key_file: None,
            tls_cert: None,
            tls_key: None,
            smtp: None,
            hwr_application_key: String::new(),
            hwr_hmac: String::new(),
            hwr_lang_override: String::new(),
            hwr_host: String::new(),
            https_cookie: false,
            first_account_needs_code: false,
            trust_proxy: false,
            trusted_proxies: Vec::new(),
            home_networks: Vec::new(),
            mqtt_port: String::new(),
            max_connections: DEFAULT_MAX_CONNECTIONS,
            max_connections_per_address: DEFAULT_MAX_CONNECTIONS_PER_ADDRESS,
            mqtt_listen_address: None,
            listen_address: std::net::Ipv4Addr::LOCALHOST.into(),
            ice_servers: Vec::new(),
            hash_schema_version: "3".into(),
            vault_email: VAULT_EMAIL.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_data_folder_is_kept_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        prepare_data_dir(&data).unwrap();
        assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0, "the write check leaves nothing behind");
    }

    #[cfg(unix)]
    #[test]
    fn a_data_folder_that_can_not_be_written_names_the_fix() {
        use std::os::unix::fs::PermissionsExt;
        // root writes anywhere: the refusal can only be seen as another user
        if std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m)).unwrap_or(0) == 0 {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        let err = format!("{:#}", prepare_data_dir(&locked.join("data")).unwrap_err());
        assert!(err.contains("sudo chown -R 65532:65532 ./data"), "{err}");
    }

    #[test]
    fn only_listed_proxies_are_trusted() {
        let mut cfg = Config::for_tests();
        cfg.trusted_proxies = proxies("").unwrap();
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        assert!(!cfg.is_trusted_proxy(ip("127.0.0.1")), "nothing is trusted while RM_TRUST_PROXY is off");
        cfg.trust_proxy = true;
        for local in ["127.0.0.1", "::1", "::ffff:127.0.0.1"] {
            assert!(cfg.is_trusted_proxy(ip(local)), "{local}");
        }
        // with no list, a private network is no proxy: its gateway has to be listed
        for other in ["172.18.0.1", "192.168.1.20", "10.1.2.3", "fd00::1", "203.0.113.9", "198.51.100.1", "2001:db8::1"] {
            assert!(!cfg.is_trusted_proxy(ip(other)), "{other}");
        }
        for public in ["203.0.113.9", "198.51.100.1", "2001:db8::1", "172.32.0.1"] {
            assert!(!cfg.is_trusted_proxy(ip(public)), "{public}");
        }
        cfg.trusted_proxies = proxies("192.0.2.7, 198.51.100.0/24 2001:db8::/32").unwrap();
        assert!(cfg.is_trusted_proxy(ip("192.0.2.7")) && !cfg.is_trusted_proxy(ip("192.0.2.8")));
        assert!(cfg.is_trusted_proxy(ip("198.51.100.200")) && cfg.is_trusted_proxy(ip("2001:db8:1::5")));
        assert!(!cfg.is_trusted_proxy(ip("127.0.0.1")), "a list replaces the local networks");
        assert!(proxies("192.0.2.0/33").is_err() && proxies("proxy.example.com").is_err());
    }

    #[test]
    fn the_home_networks_are_private_networks_only() {
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        assert_eq!(home_networks("").unwrap(), vec![]);
        let nets = home_networks("10.0.0.0/8, fd12:3456::/64 172.16.0.0/12").unwrap();
        assert_eq!(nets, vec![(ip("10.0.0.0"), 8), (ip("fd12:3456::"), 64), (ip("172.16.0.0"), 12)]);
        assert!(home_networks("192.168.0.0/16").is_ok());
        // a public network, the whole address space, a Tailscale address or a name could send the password anywhere
        for bad in ["192.0.2.0/24", "0.0.0.0/0", "10.0.0.0/7", "100.64.0.0/10", "2001:db8::/32", "home.example.com", "10.0.0.0/33"] {
            assert!(home_networks(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_placeholder_is_refused() {
        let e = check_secret("CHANGE_ME").unwrap_err().to_string();
        assert!(e.contains("openssl rand -base64 48"), "{e}");
        assert!(check_secret(&format!("change_me{}", "x".repeat(40))).is_err());
    }

    #[test]
    fn a_short_secret_is_refused() {
        let e = check_secret(&"x".repeat(MIN_SECRET_LEN - 1)).unwrap_err().to_string();
        assert!(e.contains("needs at least 32") && e.contains("openssl rand -base64 48"), "{e}");
        assert!(check_secret("").is_err());
    }

    #[test]
    fn a_real_secret_signs_as_before() {
        let secret = "q7Vh0y2Jd9Kc4mZb8Rt1Wn6Lp3Xs5Fa0Gu2Ie7Oj9Ny4Bk1Mv";
        assert!(check_secret(secret).is_ok());
        assert!(check_secret(&"x".repeat(MIN_SECRET_LEN)).is_ok());
    }

    #[test]
    fn a_stored_key_that_is_too_short_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(KEY_FILE), "short\n").unwrap();
        let e = stored_secret(dir.path()).unwrap_err().to_string();
        assert!(e.contains("shorter than 32"), "{e}");
    }

    #[test]
    fn the_example_settings_are_refused() {
        let example = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/deploy/env.example")).unwrap();
        let value = example.lines().find_map(|l| l.strip_prefix("JWT_SECRET_KEY=")).expect("the example sets JWT_SECRET_KEY");
        assert!(check_secret(value).is_err());
    }

    #[test]
    fn a_made_key_is_kept_and_used_again() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (made, path) = stored_secret(&data).unwrap();
        assert_eq!(made.len(), 64);
        assert_eq!(path, data.join(KEY_FILE));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("{made}\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(stored_secret(&data).unwrap().0, made);
        // nothing but the key is left behind
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 1);
    }

    #[test]
    fn listen_address_defaults_to_every_interface() {
        assert_eq!(listen_address("").unwrap().to_string(), "0.0.0.0");
        assert_eq!(listen_address(" 127.0.0.1 ").unwrap().to_string(), "127.0.0.1");
        assert_eq!(listen_address("::").unwrap().to_string(), "::");
        assert!(listen_address("localhost").is_err());
    }

    #[test]
    fn plain_mqtt_stays_on_this_machine_unless_a_setting_says_otherwise() {
        let mut cfg = Config::for_tests();
        cfg.listen_address = listen_address("").unwrap();
        assert_eq!(cfg.mqtt_address(true).to_string(), "0.0.0.0");
        assert_eq!(cfg.mqtt_address(false).to_string(), "127.0.0.1");
        cfg.listen_address = listen_address("::").unwrap();
        assert_eq!(cfg.mqtt_address(false).to_string(), "::1");
        cfg.mqtt_listen_address = mqtt_listen_address(" 0.0.0.0 ").unwrap();
        assert_eq!(cfg.mqtt_address(false).to_string(), "0.0.0.0");
        assert_eq!(mqtt_listen_address("").unwrap(), None);
        assert!(mqtt_listen_address("everywhere").is_err());
    }

    #[test]
    fn max_connections_is_a_positive_number() {
        assert_eq!(count("RM_MAX_CONNECTIONS", "", DEFAULT_MAX_CONNECTIONS).unwrap(), DEFAULT_MAX_CONNECTIONS);
        assert_eq!(count("RM_MAX_CONNECTIONS", " 64 ", 1).unwrap(), 64);
        assert!(count("RM_MAX_CONNECTIONS", "0", 1).is_err() && count("RM_MAX_CONNECTIONS_PER_ADDRESS", "many", 1).unwrap_err().to_string().contains("PER_ADDRESS"));
    }

    #[test]
    fn ice_urls_are_split() {
        let out = normalize_ice_servers(vec![json!({"urls": ["stun:a", "turn:b"], "username": "u"}), json!({"url": "stun:c"})]);
        assert_eq!(out.len(), 3);
        assert_eq!(out[1], json!({"url": "turn:b", "username": "u"}));
    }

    #[test]
    fn storage_url_parsing() {
        assert_eq!(parse_storage_url("https://my.host").unwrap(), ("my.host".into(), false, true));
        assert_eq!(parse_storage_url("http://my.host:3000/x").unwrap(), ("my.host:3000".into(), true, false));
        assert!(parse_storage_url("my.host").is_err());
    }
}
