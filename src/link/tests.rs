//! The link against an SSH server in this process that plays the tablet: Dropbear's greeting, a root password, the
//! key the link installs, and the dispatcher's actions for that key (or, to test the check, any command).

use super::*;
use russh::server::{self, Auth, Msg, Session};
use russh::{Channel, ChannelId};
use std::collections::HashMap;

const PASSWORD: &str = "correct-horse-battery";

#[derive(Default)]
struct State {
    /// the input of a write is lost on the way, as BusyBox's head without -c lost it
    lose_input: bool,
    /// what the dispatcher says of xovi after a start: "" for yes, or "no", or "none"
    mods: &'static str,
    /// the keys the tablet takes, as the install command wrote them
    keys: Vec<PublicKey>,
    /// every command run with the password, and its input
    ran: Vec<(String, String)>,
    /// the patches the dispatcher wrote, by name
    patches: Vec<(String, String)>,
    /// the interface's starts in the last 10 minutes, and how many seconds ago each was (oldest first)
    starts: u32,
    ages: Vec<u64>,
    restarted: u32,
    /// the pairing code written, and the address the proxy was installed for
    code: String,
    proxy: String,
    /// the sha256 of the proxy's installer on the tablet, and whether one was written
    installer: String,
    installer_written: bool,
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
        if self.by_key && !self.unforced && command == "program" {
            // a made-up program: a free font standing in for the owner's copy, and a font typed text does not use
            let stand_in = std::fs::read(format!("{}/tests/fixtures/fonts/IBMPlexSans-Medium.ttf", env!("CARGO_MANIFEST_DIR"))).unwrap();
            return (0, super::qrc::tests::program(&[("reMarkableSans-Regular.ttf", &stand_in, 4), ("Icons.ttf", b"not a font", 0), ("main.qml", b"x", 0)]), String::new());
        }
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
                "starts" => {
                    let st = self.state.lock().unwrap();
                    let ages: String = st.ages.iter().map(|a| format!(" {a}")).collect();
                    (0, format!("homecloud-link starts {}{ages}\n", st.starts), String::new())
                }
                "restart" => {
                    let mut st = self.state.lock().unwrap();
                    if st.starts + 1 > MOST_STARTS {
                        return (3, String::new(), "homecloud-link: the interface started too often\n".into());
                    }
                    st.starts += 1;
                    st.restarted += 1;
                    (0, format!("homecloud-link restarted {}\n", if st.mods.is_empty() { "yes" } else { st.mods }), String::new())
                }
                "token" => (0, "homecloud-link token yes\n".into(), String::new()),
                "installed" => {
                    let st = self.state.lock().unwrap();
                    (0, format!("homecloud-link installed {}\n", if st.installer.is_empty() { "none" } else { &st.installer }), String::new())
                }
                c if c.starts_with("installer ") => {
                    let mut st = self.state.lock().unwrap();
                    let got = if st.lose_input { super::proxy::sha256(b"") } else { super::proxy::sha256(input) };
                    if got != c.trim_start_matches("installer ") {
                        return (4, String::new(), "homecloud-link: the installer did not arrive whole; the old file stays\n".into());
                    }
                    st.installer = got;
                    st.installer_written = true;
                    (0, "homecloud-link written /home/root/rmfakecloud/install.sh\n".into(), String::new())
                }
                c if c.starts_with("code ") => {
                    self.state.lock().unwrap().code = c.trim_start_matches("code ").to_string();
                    (0, "homecloud-link written /home/root/.config/homecloud/pair-code\n".into(), String::new())
                }
                c if c.starts_with("proxy ") => {
                    let mut st = self.state.lock().unwrap();
                    if st.starts + 2 > MOST_STARTS {
                        return (3, String::new(), "homecloud-link: the interface started too often\n".into());
                    }
                    st.proxy = c.trim_start_matches("proxy ").to_string();
                    // the installer's own start, then xovi's
                    st.starts += 2;
                    st.restarted += 2;
                    (0, format!("homecloud-link proxy installed {}\n", if st.mods.is_empty() { "yes" } else { st.mods }), String::new())
                }
                c if c.starts_with("patch ") => {
                    let mut words = c.split(' ').skip(1);
                    let (name, want) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
                    if !["homecloud-3.29.qmd", "pairing-3.29.qmd"].contains(&name) {
                        return (2, String::new(), "homecloud-link: not a patch of the link\n".into());
                    }
                    let input = if self.state.lock().unwrap().lose_input { &b""[..] } else { input };
                    // the dispatcher keeps a file only when it arrived whole
                    if input.is_empty() || super::proxy::sha256(input) != want {
                        return (4, String::new(), format!("homecloud-link: {XOVI_PATCHES}/{name} did not arrive whole; the old file stays\n"));
                    }
                    self.state.lock().unwrap().patches.push((name.to_string(), String::from_utf8_lossy(input).into_owned()));
                    (0, format!("homecloud-link written {XOVI_PATCHES}/{name}\n"), String::new())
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
        "/etc/shadow",
        "/etc/ssl/openssl.cnf",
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
    let plan = Plan { action: "test", steps: vec![link_plan().steps[0].clone(), Step::Write { path: "/etc/passwd".into(), what: "x".into() }] };
    assert!(plan.check().unwrap_err().contains("/etc/passwd"));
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
    assert_eq!(links.run(DEVICE, Action::FetchTemplates, &Input { templates: templates.clone(), ..Input::default() }).await.unwrap_err(), LinkError::NotLinked);
    links.probe(DEVICE, &address).await.unwrap();
    links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap();
    let written = state.lock().unwrap().ran.len();
    let result = links.run(DEVICE, Action::FetchTemplates, &Input { templates: templates.clone(), ..Input::default() }).await.unwrap();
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

#[tokio::test]
async fn the_patches_are_installed_and_the_interface_restarts_only_within_the_limit() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (address, state) = tablet(host_key(1), "SSH-2.0-dropbear_2025.89", false).await;
    links.probe(DEVICE, &address).await.unwrap();
    links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap();
    let ran = state.lock().unwrap().ran.len();

    let plan = Action::InstallPatches.plan();
    assert!(plan.check().is_ok());
    let paths: Vec<String> = plan.steps.iter().map(|s| match s { Step::Write { path, .. } => path.clone(), _ => panic!("{s:?}") }).collect();
    assert_eq!(paths, [format!("{XOVI_PATCHES}/homecloud-3.29.qmd"), format!("{XOVI_PATCHES}/pairing-3.29.qmd")]);

    let result = links.run(DEVICE, Action::InstallPatches, &Input::default()).await.unwrap();
    assert_eq!(result["written"].as_array().unwrap().len(), 2);
    {
        let st = state.lock().unwrap();
        assert_eq!(st.patches.len(), 2);
        for ((name, body), (want, text)) in st.patches.iter().zip(crate::tablet::PATCHES) {
            assert_eq!((name.as_str(), body.as_str()), (*want, *text));
        }
        assert_eq!(st.ran.len(), ran, "the patches go through the dispatcher, not a shell");
        assert_eq!(st.restarted, 0, "installing the patches restarts nothing");
    }

    // two starts in the last 10 minutes: one more is allowed, and the mods loaded again
    state.lock().unwrap().starts = 2;
    let done = links.run(DEVICE, Action::Restart, &Input::default()).await.unwrap();
    assert_eq!((done["restarted"].as_bool(), done["mods"].as_bool()), (Some(true), Some(true)));
    assert_eq!(state.lock().unwrap().restarted, 1);
    // now three: refused, and nothing restarts; it says when, from the oldest start (8 minutes ago: in 2 minutes)
    state.lock().unwrap().ages = vec![480, 300, 20];
    let err = links.run(DEVICE, Action::Restart, &Input::default()).await.unwrap_err();
    assert_eq!((err.clone(), err.to_string()), (LinkError::Restarts(Some(2)), "Try again in about 2 minutes".to_string()));
    assert_eq!(state.lock().unwrap().restarted, 1);
    // a dispatcher older than 9 says no times
    state.lock().unwrap().ages.clear();
    assert_eq!(links.run(DEVICE, Action::Restart, &Input::default()).await.unwrap_err().to_string(), "Try again in a few minutes");
    // a restart after which xovi is not loaded says so instead of success
    {
        let mut st = state.lock().unwrap();
        st.starts = 0;
        st.mods = "no";
    }
    let err = links.run(DEVICE, Action::Restart, &Input::default()).await.unwrap_err();
    assert!(err.to_string().contains("mods did not load"), "{err}");
    // a tablet without xovi restarts plainly
    state.lock().unwrap().mods = "none";
    assert_eq!(links.run(DEVICE, Action::Restart, &Input::default()).await.unwrap()["mods"], false);
    assert_eq!(Action::from_name("install-patches"), Some(Action::InstallPatches));
    assert_eq!(Action::from_name("restart"), Some(Action::Restart));
}

#[tokio::test]
async fn a_tablet_linked_before_pairing_is_paired_and_its_link_joins_the_device() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (address, state) = tablet(host_key(1), "SSH-2.0-dropbear_2025.89", false).await;
    let id = links.create("admin").unwrap();
    assert!(unpaired(&id) && valid_device(&id) && links.info(&id).unwrap().owner == "admin");
    links.probe(&id, &address).await.unwrap();
    assert_eq!(links.info(&id).unwrap().owner, "admin", "first contact keeps who began the link");
    let linked = links.link(&id, Secret::new(PASSWORD)).await.unwrap();
    assert!(linked.linked && linked.dispatcher == DISPATCHER_VERSION);

    let plan = Action::Pair.plan_for("http://192.0.2.10:3000");
    assert!(plan.check().is_ok(), "{plan:?}");
    let input = Input { code: "abcdefgh".into(), upstream: "http://192.0.2.10:3000".into(), ..Input::default() };
    // an address the proxy answers for itself is refused before anything is written
    let bad = Input { upstream: "https://local.appspot.com".into(), ..Input::default() };
    assert!(matches!(links.run(&id, Action::Pair, &bad).await, Err(LinkError::Refused(_))));
    assert!(state.lock().unwrap().code.is_empty());
    // a patch that does not arrive whole stops Pair before the proxy and any restart
    state.lock().unwrap().lose_input = true;
    let err = links.run(&id, Action::Pair, &input).await.unwrap_err();
    assert!(err.to_string().contains("did not arrive whole"), "{err}");
    {
        let mut st = state.lock().unwrap();
        assert!(st.patches.is_empty() && st.proxy.is_empty() && st.restarted == 0 && st.code.is_empty());
        st.lose_input = false;
    }
    // past the restart limit Pair writes nothing
    // Pair makes two starts (the installer's and xovi's): with two in the window already it is refused
    state.lock().unwrap().starts = 2;
    assert_eq!(links.run(&id, Action::Pair, &input).await.unwrap_err(), LinkError::Restarts(None));
    assert!(state.lock().unwrap().code.is_empty() && state.lock().unwrap().patches.is_empty());
    state.lock().unwrap().starts = 0;
    // the tablet has the pinned installer already: it is not downloaded or written again
    state.lock().unwrap().installer = super::proxy::for_board("reMarkable Chiappa").unwrap().1.to_string();
    let result = links.run(&id, Action::Pair, &input).await.unwrap();
    assert_eq!(result["written"].as_array().unwrap().len(), 2);
    assert_eq!(result["installer"], false);
    assert_eq!(result["token"], true, "Pair says the tablet still holds a device token");
    {
        let st = state.lock().unwrap();
        assert!(!st.installer_written);
        assert_eq!(st.code, "abcdefgh");
        assert_eq!((st.proxy.as_str(), st.restarted), ("http://192.0.2.10:3000", 2));
    }
    // the page waits for the tablet while the code works
    let waiting = links.info(&id).unwrap();
    assert!(waiting.pairing_left().is_some_and(|left| left > 290) && waiting.pair_token == Some(true) && !waiting.pair_typed);
    // Pair again while the code works: a new code only, nothing written or restarted
    {
        let mut st = state.lock().unwrap();
        st.starts = 3;
        st.patches.clear();
    }
    let again = Input { code: "ijklmnop".into(), ..input.clone() };
    let result = links.run(&id, Action::Pair, &again).await.unwrap();
    assert_eq!((result["again"].as_bool(), result["token"].as_bool()), (Some(true), Some(true)));
    {
        let mut st = state.lock().unwrap();
        assert_eq!((st.code.as_str(), st.restarted, st.patches.len()), ("ijklmnop", 2, 0));
        st.starts = 0;
    }
    assert!(!links.paired("abcdefgh", "RM03A0000000000"), "the code before is not this link's any more");
    // once the code ran out, Pair does it all again
    let mut old = links.info(&id).unwrap();
    old.pair_at = "2020-01-01T00:00:00Z".into();
    links.save(&id, &old).unwrap();
    assert!(links.info(&id).unwrap().pairing_left().is_none());
    let input = Input { code: "abcdefgh".into(), ..input };
    links.run(&id, Action::Pair, &input).await.unwrap();
    assert_eq!(state.lock().unwrap().restarted, 4);

    // the tablet pairs with that code: the link is the device's now, and its key keeps its first tag
    assert!(!links.paired("zzzzzzzz", "RM03A0000000000"), "another code is not this link's");
    assert!(links.paired("abcdefgh", "RM03A0000000000"));
    assert!(links.info(&id).is_none());
    let joined = links.info("RM03A0000000000").unwrap();
    assert!(joined.linked && joined.owner.is_empty() && joined.pair_code.is_empty());
    assert!(links.key_line("RM03A0000000000").unwrap().ends_with(&format!("rmfakecloud-link-{id}")));
    assert!(links.check("RM03A0000000000").await.unwrap().linked, "the same key still works");
    assert!(!links.paired("abcdefgh", "RM03B0000000000"), "a code joins once");
}

#[test]
fn the_wait_for_a_restart_counts_from_the_oldest_starts_that_have_to_leave() {
    // three starts, one more wanted: the oldest (9 minutes ago) leaves in a minute
    assert_eq!(super::wait(&[540, 200, 30], 3, 1), Some(1));
    // three starts, two more wanted (Pair): the two oldest have to leave; the second is 3 minutes old
    assert_eq!(super::wait(&[30, 540, 180], 3, 2), Some(7));
    // room already
    assert_eq!(super::wait(&[], 1, 2), Some(0));
    // no times said
    assert_eq!(super::wait(&[], 3, 1), None);
}

#[tokio::test]
async fn a_link_with_the_older_dispatcher_keeps_working_and_asks_again_for_the_new_actions() {
    let data = tempfile::tempdir().unwrap();
    let links = Links::new(data.path());
    let (address, state) = tablet_with(host_key(1), "SSH-2.0-dropbear_2025.89", false, 2).await;
    links.probe(DEVICE, &address).await.unwrap();
    let linked = links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap();
    assert!(linked.linked && linked.dispatcher == 2);
    let templates = data.path().join("templates");
    assert!(links.run(DEVICE, Action::FetchTemplates, &Input { templates, ..Input::default() }).await.is_ok());
    assert_eq!(links.run(DEVICE, Action::InstallPatches, &Input::default()).await.unwrap_err(), LinkError::Outdated);
    assert!(state.lock().unwrap().patches.is_empty());
}

#[test]
fn the_proxy_writes_only_its_own_system_files() {
    let plan = Action::Reapply.plan_for("http://192.0.2.10:3000");
    assert!(plan.check().is_ok(), "{plan:?}");
    assert_eq!(plan.steps.iter().filter(|s| matches!(s, Step::Write { path, .. } if !path.starts_with("/home/root/"))).count(), 4);
    assert!(Action::Pair.plan_for("http://192.0.2.10:3000").check().is_ok());
    for bad in ["/etc/passwd", "/etc/shadow", "/usr/bin/xochitl", "/etc/ssl/../shadow", "/etc/hostsx"] {
        assert!(check_write(bad).is_err(), "{bad}");
    }
}

/// The dispatcher itself, run by `sh` in a folder made to look like a reMarkable: its paths moved under the folder,
/// and `journalctl`, `systemctl` and `pidof` stand-ins that note what they were asked. Skipped where there is no `sh`.
#[test]
fn the_dispatcher_restarts_through_xovi_and_counts_the_starts_it_makes() {
    use std::process::Command;
    if Command::new("sh").arg("-c").arg("exit 0").status().map(|s| !s.success()).unwrap_or(true) {
        eprintln!("no sh here: skipped");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let unix = |p: &std::path::Path| p.to_string_lossy().replace('\\', "/");
    // a path as sh sees it: "C:/x" is "/c/x" on Windows, where a colon would split PATH
    let root = match unix(dir.path()).split_once(":/") {
        Some((drive, rest)) if drive.len() == 1 => format!("/{}/{rest}", drive.to_lowercase()),
        _ => unix(dir.path()),
    };
    let at = |p: &str| dir.path().join(p);
    for d in ["bin", "home/root/xovi/exthome/qt-resource-rebuilder", "home/root/rmfakecloud", "home/root/.vellum/bin", "proc/123"] {
        std::fs::create_dir_all(at(d)).unwrap();
    }
    let script = |name: &str, body: &str| {
        std::fs::write(at(name), format!("#!/bin/sh\n{body}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(at(name), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    };
    let log = format!("{root}/log");
    // -o cat gives the messages, -o short-unix each with its time: 120 seconds apart, the last 60 seconds ago
    script(
        "bin/journalctl",
        &format!(
            "case \"$*\" in *short-unix*) t=$(($(date +%s) - 60 - 120 * $(grep -c . \"{root}/journal\"))); while read -r m; do t=$((t + 120)); echo \"$t.000001 tablet systemd[1]: $m\"; done < \"{root}/journal\" ;; *) cat \"{root}/journal\" ;; esac"
        ),
    );
    script("bin/systemctl", &format!("echo \"systemctl $*\" >> \"{log}\""));
    script("bin/pidof", "echo 123");
    // BusyBox's head on the tablet has no -c
    script("bin/head", "case \"$1\" in -c*) echo \"head: invalid option -- 'c'\" >&2; exit 1 ;; esac\nexec /usr/bin/head \"$@\"");
    script("home/root/rmfakecloud/install.sh", &format!("echo \"installer $*\" >> \"{log}\""));
    script("home/root/.vellum/bin/mount-restore", &format!("echo mount-restore >> \"{log}\""));
    // the stand-ins come first on the dispatcher's PATH
    let dispatcher = DISPATCHER
        .replacen("\n", &format!("\nPATH=\"{root}/bin:$PATH\"\n"), 1)
        .replace("/home/root/", &format!("{root}/home/root/"))
        .replace("\"/proc/", &format!("\"{root}/proc/"));
    std::fs::write(at("link.sh"), dispatcher).unwrap();
    let run_with = |action: &str, started: usize, input: &[u8]| {
        use std::io::Write;
        std::fs::write(at("journal"), "Started reMarkable main application.\n".repeat(started)).unwrap();
        let _ = std::fs::remove_file(at("log"));
        let mut child = Command::new("sh")
            .arg(unix(&at("link.sh")))
            .arg("rmfakecloud-link-test")
            .env("SSH_ORIGINAL_COMMAND", action)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // the input in pieces, as SSH hands it over
        let mut stdin = child.stdin.take().unwrap();
        for piece in input.chunks(1000) {
            let _ = stdin.write_all(piece);
            let _ = stdin.flush();
        }
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        let log = std::fs::read_to_string(at("log")).unwrap_or_default();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).trim().to_string(), log)
    };
    let run = |action: &str, started: usize| run_with(action, started, b"");
    let xovi_start = |on: bool| {
        if on {
            script("home/root/xovi/start", &format!("echo xovi-start >> \"{log}\""));
        } else {
            let _ = std::fs::remove_file(at("home/root/xovi/start"));
        }
    };
    std::fs::write(at("proc/123/maps"), "0000-1000 r-xp 0 00:00 1 /home/root/xovi/xovi.so\n").unwrap();

    // with xovi the interface restarts through xovi's start, and the mods are seen loaded
    xovi_start(true);
    let (code, said, log) = run("restart", 2);
    assert_eq!((code, said.as_str(), log.as_str()), (Some(0), "homecloud-link restarted yes", "xovi-start\n"));
    // the starts, and how long ago each was, oldest first
    let (code, said, _) = run("starts", 3);
    let ages: Vec<u64> = said.trim_start_matches("homecloud-link starts 3").split_whitespace().map(|a| a.parse().unwrap()).collect();
    assert_eq!(code, Some(0));
    assert!(ages.len() == 3 && ages.windows(2).all(|w| w[0] > w[1]) && (299..=302).contains(&ages[0]), "{said}");
    // three starts already: the window takes no more
    let (code, _, log) = run("restart", 3);
    assert_eq!((code, log.as_str()), (Some(3), ""));
    // the proxy makes two starts (the installer's, then xovi's): refused with two in the window, run with one, and
    // xovi's start comes after the installer and mount-restore
    let (code, _, log) = run("proxy http://192.0.2.10:3000", 2);
    assert_eq!((code, log.as_str()), (Some(3), ""));
    let (code, said, log) = run("proxy http://192.0.2.10:3000", 1);
    assert_eq!((code, said.as_str()), (Some(0), "homecloud-link proxy installed yes"));
    assert_eq!(log, "installer install http://192.0.2.10:3000\nmount-restore\nxovi-start\n");
    // a patch is kept only when it arrived whole: the right bytes, in pieces, with the sum the server sent
    let patch = format!("{root}/home/root/xovi/exthome/qt-resource-rebuilder/pairing-3.29.qmd");
    let at_patch = at("home/root/xovi/exthome/qt-resource-rebuilder/pairing-3.29.qmd");
    let body: Vec<u8> = (0..150_000u32).map(|i| b"made up patch\n"[(i % 14) as usize]).collect();
    let sum = super::proxy::sha256(&body);
    let (code, said, _) = run_with(&format!("patch pairing-3.29.qmd {sum}"), 0, &body);
    assert_eq!((code, said), (Some(0), format!("homecloud-link written {patch}")));
    assert_eq!(std::fs::read(&at_patch).unwrap(), body);
    // nothing arrived, or other bytes: refused, and the file before stays
    let (code, _, _) = run_with(&format!("patch pairing-3.29.qmd {sum}"), 0, b"");
    assert_eq!(code, Some(4));
    let (code, _, _) = run_with(&format!("patch pairing-3.29.qmd {sum}"), 0, &body[..1000]);
    assert_eq!(code, Some(4));
    assert_eq!(std::fs::read(&at_patch).unwrap(), body);
    assert!(!at("home/root/xovi/exthome/qt-resource-rebuilder/pairing-3.29.qmd.homecloud").exists());
    // the installer: only a pinned sum is taken, and then only its bytes
    let pinned = super::proxy::INSTALLERS[0].1;
    let (code, _, _) = run_with(&format!("installer {}", super::proxy::sha256(b"x")), 0, b"x");
    assert_eq!(code, Some(2));
    let (code, _, _) = run_with(&format!("installer {pinned}"), 0, b"not the installer");
    assert_eq!(code, Some(4));
    // the pairing code is read back after it is written
    let (code, said, _) = run("code abcdefgh", 0);
    assert_eq!((code, said.contains("pair-code")), (Some(0), true));
    assert_eq!(std::fs::read_to_string(at("home/root/.config/homecloud/pair-code")).unwrap(), "abcdefgh\n");
    // whether the interface holds a device token, never the token
    std::fs::create_dir_all(at("home/root/.config/remarkable")).unwrap();
    std::fs::write(at("home/root/.config/remarkable/xochitl.conf"), "[General]\nUserToken=CHANGE_ME\ndevicetoken=CHANGE_ME\n").unwrap();
    let (code, said, _) = run("token", 0);
    assert_eq!((code, said.as_str()), (Some(0), "homecloud-link token yes"));
    std::fs::write(at("home/root/.config/remarkable/xochitl.conf"), "[General]\ndevicetoken=\n").unwrap();
    assert_eq!(run("token", 0).1, "homecloud-link token no");
    // without xovi: a plain restart, and the proxy needs room for its own start only
    xovi_start(false);
    let (code, said, log) = run("restart", 2);
    assert_eq!((code, said.as_str(), log.as_str()), (Some(0), "homecloud-link restarted none", "systemctl restart xochitl\n"));
    let (code, said, _) = run("proxy http://192.0.2.10:3000", 2);
    assert_eq!((code, said.as_str()), (Some(0), "homecloud-link proxy installed none"));
}

#[tokio::test]
async fn the_fonts_in_the_tablets_interface_are_kept_and_the_program_is_not() {
    let data = tempfile::tempdir().unwrap();
    let fonts = data.path().join("fonts");
    let links = Links::new(data.path());
    let (address, _) = tablet(host_key(1), "SSH-2.0-dropbear_2025.89", false).await;
    links.probe(DEVICE, &address).await.unwrap();
    links.link(DEVICE, Secret::new(PASSWORD)).await.unwrap();
    let plan = Action::FetchFonts.plan();
    assert!(plan.check().is_ok() && !plan.steps.iter().any(|s| matches!(s, Step::Write { .. })), "nothing on the tablet changes");
    assert_eq!(Action::from_name("fetch-fonts"), Some(Action::FetchFonts));
    let result = links.run(DEVICE, Action::FetchFonts, &Input { fonts: fonts.clone(), ..Input::default() }).await.unwrap();
    assert_eq!(result["saved"][0]["file"], "reMarkableSans-Regular.ttf");
    assert_eq!(result["other"], 1, "{result}");
    let kept: Vec<String> = std::fs::read_dir(&fonts).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(kept, ["reMarkableSans-Regular.ttf"]);
    // nothing of the program is written anywhere in the data folder
    let all: Vec<_> = walkdir(data.path());
    assert!(all.iter().all(|p| !p.ends_with("xochitl") && std::fs::metadata(p).map_or(0, |m| m.len()) < 1 << 20), "{all:?}");
    // an older dispatcher is asked to link again
    let (address, _) = tablet_with(host_key(2), "SSH-2.0-dropbear_2025.89", false, 7).await;
    links.probe("RM03B0000000000", &address).await.unwrap();
    links.link("RM03B0000000000", Secret::new(PASSWORD)).await.unwrap();
    assert_eq!(links.run("RM03B0000000000", Action::FetchFonts, &Input { fonts, ..Input::default() }).await.unwrap_err(), LinkError::Outdated);
}

fn walkdir(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walkdir(&p));
        } else {
            out.push(p);
        }
    }
    out
}
