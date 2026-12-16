//! The link against an SSH server in this process that plays the tablet: Dropbear's greeting, a root password, the
//! key the link installs, and the dispatcher's actions for that key (or, to test the check, any command).

use super::*;
use russh::server::{self, Auth, Msg, Session};
use russh::{Channel, ChannelId};
use std::collections::HashMap;

const PASSWORD: &str = "correct-horse-battery";

#[derive(Default)]
struct State {
    /// the keys the tablet takes, as the install command wrote them
    keys: Vec<PublicKey>,
    /// every command run with the password, and its input
    ran: Vec<(String, String)>,
}

#[derive(Clone)]
struct Tablet {
    state: Arc<Mutex<State>>,
    /// the key runs any command, as if authorized_keys had no forced command
    unforced: bool,
    /// the dispatcher's version it answers with
    dispatcher: u32,
    by_key: bool,
    pending: HashMap<ChannelId, (String, Vec<u8>)>,
}

impl Tablet {
    fn answer(&mut self, command: &str, input: &[u8]) -> (u32, Vec<u8>, String) {
        let (code, out, err) = self.answer_text(command, input);
        if self.by_key && !self.unforced && command == "templates" {
            let mut t = super::tar::tests::entry("Lines.template", b'0', TEMPLATE.as_bytes());
            t.extend(super::tar::tests::entry("Broken.template", b'0', b"not a template"));
            t.extend(super::tar::tests::entry("notes.txt", b'0', b"x"));
            t.extend(vec![0u8; 1024]);
            return (0, t, String::new());
        }
        (code, out.into_bytes(), err)
    }

    fn answer_text(&mut self, command: &str, input: &[u8]) -> (u32, String, String) {
        if self.by_key && !self.unforced {
            return match command {
                "status" => (0, format!("homecloud-link ok 3.29.1.0 {} reMarkable Chiappa\n", self.dispatcher), String::new()),
                "unlink" => {
                    self.state.lock().unwrap().keys.clear();
                    (0, "homecloud-link unlinked\n".into(), String::new())
                }
                _ => (2, String::new(), "homecloud-link: not an action of the link\n".into()),
            };
        }
        if self.by_key {
            return match command {
                "status" => (0, format!("homecloud-link ok 3.29.1.0 {}\n", self.dispatcher), String::new()),
                c => (0, format!("{}\n", c.trim_start_matches("echo ")), String::new()),
            };
        }
        let input = String::from_utf8_lossy(input).into_owned();
        let mut st = self.state.lock().unwrap();
        st.ran.push((command.to_string(), input.clone()));
        if command == "cat /etc/os-release" {
            return (0, "ID=remarkable\nIMG_VERSION=\"3.29.1.0\"\n".into(), String::new());
        }
        if command.contains(KEYS_PATH) {
            for line in input.lines() {
                let key: Vec<&str> = line.split_whitespace().skip_while(|w| *w != "ssh-ed25519").take(2).collect();
                if let Ok(k) = PublicKey::from_openssh(&key.join(" ")) {
                    st.keys.push(k);
                }
            }
        }
        (0, String::new(), String::new())
    }
}

impl server::Handler for Tablet {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == "root" && password == PASSWORD { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_publickey(&mut self, user: &str, key: server::VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        let known = user == "root" && self.state.lock().unwrap().keys.iter().any(|k| k.key_data() == key.public_key.key_data());
        self.by_key = known;
        Ok(if known { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(&mut self, _channel: Channel<Msg>, reply: server::ChannelOpenHandle, _session: &mut Session) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(&mut self, channel: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        self.pending.insert(channel, (String::from_utf8_lossy(data).into_owned(), Vec::new()));
        session.channel_success(channel)?;
        Ok(())
    }

    async fn data(&mut self, channel: ChannelId, data: &[u8], _session: &mut Session) -> Result<(), Self::Error> {
        if let Some((_, input)) = self.pending.get_mut(&channel) {
            input.extend_from_slice(data);
        }
        Ok(())
    }

    async fn channel_eof(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        let Some((command, input)) = self.pending.remove(&channel) else { return Ok(()) };
        let (code, out, err) = self.answer(&command, &input);
        if !out.is_empty() {
            session.data(channel, out)?;
        }
        if !err.is_empty() {
            session.extended_data(channel, 1, err.into_bytes())?;
        }
        session.exit_status_request(channel, code)?;
        session.eof(channel)?;
        session.close(channel)?;
        Ok(())
    }
}

/// A tablet on a port of this machine, with its host key and greeting.
async fn tablet(host: PrivateKey, greeting: &'static str, unforced: bool) -> (String, Arc<Mutex<State>>) {
    tablet_with(host, greeting, unforced, DISPATCHER_VERSION).await
}

async fn tablet_with(host: PrivateKey, greeting: &'static str, unforced: bool, dispatcher: u32) -> (String, Arc<Mutex<State>>) {
    let state = Arc::new(Mutex::new(State::default()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let config = Arc::new(server::Config {
        server_id: russh::SshId::Standard(greeting.into()),
        keys: vec![host],
        auth_rejection_time: Duration::from_millis(1),
        auth_rejection_time_initial: Some(Duration::from_millis(1)),
        ..Default::default()
    });
    let shared = state.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let handler = Tablet { state: shared.clone(), unforced, dispatcher, by_key: false, pending: HashMap::new() };
            let _ = server::run_stream(config.clone(), socket, handler).await;
        }
    });
    (address, state)
}

fn host_key(seed: u8) -> PrivateKey {
    PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[seed; 32]))
}

const TEMPLATE: &str = r#"{"orientation": "portrait", "constants": [{"pitch": 70}], "items": [{"type": "group", "boundingBox": {"x": 0, "y": 140, "width": "templateWidth", "height": "pitch"}, "repeat": {"rows": "down"}, "children": [{"type": "path", "data": ["M", 0, 0, "L", "parentWidth", 0]}]}]}"#;

const DEVICE: &str = "00000000-0000-4000-8000-000000000001";

#[tokio::test]
async fn a_tablet_is_linked_checked_and_unlinked() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (address, state) = tablet(host_key(1), "SSH-2.0-dropbear_2025.89", false).await;

    let pending = links.probe(DEVICE, &address).await.unwrap();
    assert!(!pending.linked);
    assert_eq!(fingerprint(&pending.host_key), host_key(1).public_key().fingerprint(HashAlg::Sha256).to_string());
    assert!(state.lock().unwrap().ran.is_empty(), "first contact writes nothing");

    let linked = links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap();
    assert!(linked.linked && linked.version == "3.29.1.0", "{linked:?}");
    let ran = state.lock().unwrap().ran.clone();
    assert_eq!(ran.len(), 3, "the version, the dispatcher and the key line");
    assert_eq!(ran[1].1, DISPATCHER);
    assert!(ran[2].1.starts_with("no-port-forwarding,no-agent-forwarding,no-X11-forwarding,no-pty,command=\"/home/root/.homecloud/link.sh rmfakecloud-link-"));

    let folder = data.path().join("tablets").join(DEVICE);
    assert!(folder.join("id_ed25519").exists() && folder.join("link.json").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(folder.join("id_ed25519")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
    }
    let checked = links.check(DEVICE).await.unwrap();
    assert!(checked.linked && checked.board == "reMarkable Chiappa", "the board is kept: {checked:?}");
    assert_eq!(crate::product::name("remarkable", DEVICE, &links.info(DEVICE).unwrap().board), "reMarkable Paper Pro Move");
    assert_eq!(links.all().len(), 1);

    assert_eq!(links.unlink(DEVICE).await, Ok(true));
    assert!(state.lock().unwrap().keys.is_empty(), "the key is taken off the tablet");
    assert!(!folder.exists() && links.all().is_empty());
}

#[tokio::test]
async fn a_changed_host_key_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (address, _) = tablet(host_key(1), "SSH-2.0-dropbear_2025.89", false).await;
    links.probe(DEVICE, &address).await.unwrap();
    // the same address answers with another host key
    let mut info = links.info(DEVICE).unwrap();
    let (other, state) = tablet(host_key(2), "SSH-2.0-dropbear_2025.89", false).await;
    info.address = other;
    links.save(DEVICE, &info).unwrap();
    assert_eq!(links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap_err(), LinkError::HostKeyChanged);
    assert_eq!(links.check(DEVICE).await.unwrap_err(), LinkError::HostKeyChanged);
    assert!(state.lock().unwrap().ran.is_empty(), "nothing is sent to a tablet whose key changed");
}

#[tokio::test]
async fn another_ssh_server_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (address, _) = tablet(host_key(1), "SSH-2.0-Tailscale", false).await;
    let e = links.probe(DEVICE, &address).await.unwrap_err();
    assert_eq!(e, LinkError::NotDropbear("SSH-2.0-Tailscale".into()));
    assert!(e.to_string().contains("Wi-Fi or USB address"));
    assert!(links.info(DEVICE).is_none());
}

#[tokio::test]
async fn a_key_that_runs_any_command_is_not_a_link() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (address, _) = tablet(host_key(1), "SSH-2.0-dropbear_2025.89", true).await;
    links.probe(DEVICE, &address).await.unwrap();
    assert_eq!(links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap_err(), LinkError::NotForced);
    assert!(!links.info(DEVICE).unwrap().linked);
}

/// A refused password is said plainly, and the password is in no error and no log line.
#[tokio::test]
async fn the_password_is_never_logged() {
    let logged = Arc::new(Mutex::new(Vec::<u8>::new()));
    let sink = logged.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || Writer(sink.clone()))
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (address, _) = tablet(host_key(1), "SSH-2.0-dropbear_2025.89", false).await;
    links.probe(DEVICE, &address).await.unwrap();
    let typed = "a-wrong-password-7c1e";
    let e = links.link(DEVICE, Secret::new(typed)).await.unwrap_err();
    assert_eq!(e, LinkError::PasswordRefused);
    tracing::info!("after the refusal: {e} {:?}", Secret::new(typed));
    let logged = String::from_utf8(logged.lock().unwrap().clone()).unwrap();
    assert!(logged.contains("after the refusal"), "the log is captured");
    assert!(!logged.contains(typed) && !e.to_string().contains(typed), "{logged}");
    assert!(!format!("{e:?}").contains(typed));
    let paste = paste_command(DEVICE, &links.key_line(DEVICE).unwrap());
    assert!(paste.contains("HOMECLOUD_LINK") && !paste.contains(typed));
}

struct Writer(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Writer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_write_outside_the_allowed_places_fails_the_plan() {
    assert!(link_plan().check().is_ok());
    for path in ["/home/root/.homecloud/link.sh", "/home/root/.ssh/authorized_keys"] {
        assert!(check_write(path).is_ok(), "{path}");
    }
    for path in [
        "/etc/hosts",
        "/usr/bin/xochitl",
        "/home/root",
        "/home/root/../../boot/x",
        "/home/root//x",
        "/home/root/./x",
        "home/root/x",
        "/home/root/x\n/boot/y",
        "/boot/uboot.env",
        "/dev/mmcblk0p1",
        "/usr/sbin/fw_setenv",
        "/etc/swupdate.cfg",
        "/usr/share/remarkable/update/x",
    ] {
        assert!(check_write(path).is_err(), "{path}");
    }
    let plan = Plan { action: "test", steps: vec![link_plan().steps[0].clone(), Step::Write { path: "/etc/hosts".into(), what: "x".into() }] };
    assert!(plan.check().unwrap_err().contains("/etc/hosts"));
}

#[test]
fn only_private_addresses_are_linked() {
    for ip in ["10.11.99.1", "172.16.0.1", "192.168.1.2", "100.64.0.1", "100.127.255.254", "169.254.1.1", "127.0.0.1", "fd00::1", "fe80::1", "::1"] {
        assert!(private(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["192.0.2.10", "198.51.100.1", "8.8.8.8", "100.128.0.1", "2001:db8::1"] {
        assert!(!private(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["100.64.0.1", "100.101.102.103", "::ffff:100.64.0.1"] {
        assert!(tailscale(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["10.11.99.1", "192.168.1.2", "100.128.0.1"] {
        assert!(!tailscale(ip.parse().unwrap()), "{ip}");
    }
    assert_eq!(parse_address(" 10.11.99.1 "), Ok(("10.11.99.1".into(), 22)));
    assert_eq!(parse_address("192.168.1.2:2222"), Ok(("192.168.1.2".into(), 2222)));
    assert_eq!(parse_address("[fd00::1]:22"), Ok(("fd00::1".into(), 22)));
    assert_eq!(parse_address("tablet.example.com"), Ok(("tablet.example.com".into(), 22)));
    for bad in ["", "root@10.11.99.1", "10.11.99.1/24", "a b", "host:port", "http://10.11.99.1"] {
        assert!(parse_address(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_software_version_is_read_and_checked() {
    assert_eq!(version_of("NAME=x\nIMG_VERSION=\"3.29.1.0\"\n").as_deref(), Some("3.29.1.0"));
    assert_eq!(version_of("IMG_VERSION=3.29.1.0").as_deref(), Some("3.29.1.0"));
    assert!(version_of("VERSION_ID=6.0").is_none());
    assert!(supported("3.29.1.0") && !supported("3.30.0.1") && !supported(""));
}

#[tokio::test]
async fn the_tablet_s_templates_are_fetched() {
    let data = tempfile::tempdir().unwrap();
    let templates = data.path().join("templates");
    let links = Links::new(data.path());
    let (address, state) = tablet(host_key(1), "SSH-2.0-dropbear_2025.89", false).await;
    assert_eq!(links.run(DEVICE, Action::FetchTemplates, &templates).await.unwrap_err(), LinkError::NotLinked);
    links.probe(DEVICE, &address).await.unwrap();
    links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap();
    let written = state.lock().unwrap().ran.len();
    let result = links.run(DEVICE, Action::FetchTemplates, &templates).await.unwrap();
    assert_eq!(result["saved"], serde_json::json!(["Lines"]));
    let refused: Vec<&str> = result["refused"].as_array().unwrap().iter().map(|r| r["file"].as_str().unwrap()).collect();
    assert_eq!(refused, ["Broken.template", "notes.txt"]);
    assert_eq!(std::fs::read_to_string(templates.join("Lines.template")).unwrap(), TEMPLATE);
    assert!(!templates.join("Broken.template").exists());
    assert_eq!(state.lock().unwrap().ran.len(), written, "fetching writes nothing on the tablet");
    assert!(Action::FetchTemplates.plan().check().is_ok());
    assert_eq!(Action::from_name("fetch-templates"), Some(Action::FetchTemplates));
    assert_eq!(Action::from_name("rm -rf /"), None);
}

#[tokio::test]
async fn an_older_dispatcher_asks_for_the_link_again() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (address, _) = tablet_with(host_key(1), "SSH-2.0-dropbear_2025.89", false, 1).await;
    links.probe(DEVICE, &address).await.unwrap();
    assert_eq!(links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap_err(), LinkError::Outdated);
}

#[test]
fn the_dispatcher_s_version_is_the_server_s() {
    assert!(DISPATCHER.contains(&format!("\ndispatcher={DISPATCHER_VERSION}\n")));
}

#[tokio::test]
async fn a_tailscale_address_is_refused_before_anything_is_sent() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let e = links.probe(DEVICE, "100.64.0.1").await.unwrap_err();
    assert_eq!(e, LinkError::Tailscale);
    assert!(e.to_string().contains("home over Wi-Fi or USB"));
    assert!(links.info(DEVICE).is_none());
}

/// A tablet that says something before its SSH greeting: a listener that writes `first`, then passes the
/// connection on to `target`, or closes it when there is none.
async fn saying(first: &'static str, target: Option<String>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let target = target.clone();
            tokio::spawn(async move {
                use tokio::io::AsyncWriteExt;
                let _ = socket.write_all(first.as_bytes()).await;
                if let Some(t) = target {
                    if let Ok(mut server) = tokio::net::TcpStream::connect(t).await {
                        let _ = tokio::io::copy_bidirectional(&mut socket, &mut server).await;
                    }
                }
            });
        }
    });
    address
}

/// The reMarkable says its lock state before its greeting, as RFC 4253 section 4.2 allows.
#[tokio::test]
async fn a_tablet_that_says_unlocked_first_is_linked() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (inner, _) = tablet(host_key(1), "SSH-2.0-dropbear_2025.89", false).await;
    let address = saying("unlocked\r\n", Some(inner)).await;
    links.probe(DEVICE, &address).await.unwrap();
    assert!(links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap().linked);
}

#[tokio::test]
async fn a_locked_tablet_says_to_unlock_it() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let address = saying("locked\r\n", None).await;
    let e = links.probe(DEVICE, &address).await.unwrap_err();
    assert_eq!(e, LinkError::Locked);
    assert!(e.to_string().contains("unlock it first"));
}

#[tokio::test]
async fn the_greeting_skips_the_lines_before_the_identification() {
    let mut r: &[u8] = b"unlocked\r\nSSH-2.0-dropbear_2025.89\r\nrest";
    let (said, head) = greeting(&mut r).await;
    assert_eq!(said, Greeting::Id("SSH-2.0-dropbear_2025.89".into(), false));
    assert_eq!(head, b"SSH-2.0-dropbear_2025.89\r\nrest");
    let mut r: &[u8] = b"locked\nSSH-2.0-dropbear_2025.89\n";
    assert_eq!(greeting(&mut r).await.0, Greeting::Id("SSH-2.0-dropbear_2025.89".into(), true));
    let mut r: &[u8] = b"locked\r\n";
    assert_eq!(greeting(&mut r).await.0, Greeting::Closed(vec!["locked".into()]));
    let many = "x\n".repeat(30);
    let mut r: &[u8] = many.as_bytes();
    assert_eq!(greeting(&mut r).await.0, Greeting::Missing);
    let long = vec![b'x'; 10_000];
    let mut r: &[u8] = &long;
    assert_eq!(greeting(&mut r).await.0, Greeting::Missing);
}
