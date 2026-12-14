//! What a reMarkable is set up with from the web ui's "Add a tablet": `tablet/setup.sh`, served with the patches of
//! `tablet/` appended after its end, so one download holds everything and the reMarkable fetches nothing itself.

use crate::api::S;
use axum::extract::State;
use axum::http::{header, HeaderMap};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;

const SCRIPT: &str = include_str!("../tablet/setup.sh");
/// The patches the script writes, by the name it writes them under.
const PATCHES: &[(&str, &str)] = &[("homecloud-3.29.qmd", include_str!("../tablet/homecloud-3.29.qmd")), ("pairing-3.29.qmd", include_str!("../tablet/pairing-3.29.qmd"))];

pub fn routes() -> Router<S> {
    Router::new().route("/tablet/setup.sh", get(setup_script))
}

/// GET /tablet/setup.sh: public, as it holds nothing of an account; the pairing code is given to it on the reMarkable.
/// The address it offers for the cloud proxy is the one the web ui was opened at, which the computer that downloads it
/// reaches the server by.
async fn setup_script(State(app): State<S>, headers: HeaderMap) -> impl IntoResponse {
    let tls = app.cfg.tls_cert.is_some();
    let viewed = headers.get(header::HOST).and_then(|h| h.to_str().ok()).map(|host| {
        let proto = headers.get("x-forwarded-proto").and_then(|p| p.to_str().ok()).and_then(|p| p.split(',').next()).map(str::trim).filter(|p| *p == "http" || *p == "https");
        format!("{}://{host}", proto.unwrap_or(if tls { "https" } else { "http" }))
    });
    ([(header::CONTENT_TYPE, "text/x-shellscript; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], setup(&upstream_default(viewed.as_deref(), &app.cfg.storage_url)))
}

/// Whether the proxy on the reMarkable answers for this address itself: a name of reMarkable's cloud, which the
/// proxy's installer points at the reMarkable in /etc/hosts (or one its certificate covers), or the reMarkable itself.
/// The proxy passing everything on to such an address would pass it to itself.
pub fn redirected(url: &str) -> bool {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    let host = if let Some(v6) = authority.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { authority.split(':').next().unwrap_or("") };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let under = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    host.is_empty() || ["appspot.com", "remarkable.com", "remarkable.engineering", "rmfakecloud.localhost", "localhost"].iter().any(|d| under(d)) || host.starts_with("127.") || host == "::1" || host == "0.0.0.0"
}

/// The address the script offers for the proxy: where the web ui was opened, else the server's STORAGE_URL, when it
/// is not one the proxy answers for itself; else none, and the script asks for one.
fn upstream_default(viewed: Option<&str>, storage_url: &str) -> String {
    viewed.into_iter().chain([storage_url]).find(|u| !redirected(u)).map(|u| u.trim_end_matches('/').to_string()).unwrap_or_default()
}

fn setup(server: &str) -> String {
    // the address goes between single quotes in the script
    let mut out = SCRIPT.replacen("@SERVER@", &server.trim_end_matches('/').replace('\'', ""), 1);
    for (name, body) in PATCHES {
        out.push_str(&format!("#==> {name}\n{body}"));
        if !body.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setup_script_carries_every_patch_whole_after_its_end() {
        let s = setup("https://cloud.example.com/");
        assert!(s.starts_with("#!/bin/sh\n") && s.contains("SERVER='https://cloud.example.com'\n"), "the address is filled in");
        let (script, files) = s.split_once("\nexit 0\n").expect("the script ends before the files");
        assert!(!script.lines().any(|l| l.starts_with("#==> ")), "no line of the script itself is a marker");
        // as the script's awk reads them back: each file from its marker line to the next
        let mut found = Vec::new();
        for block in files.split("#==> ").skip(1) {
            let (name, body) = block.split_once('\n').unwrap();
            found.push(name.to_string());
            let original = PATCHES.iter().find(|(n, _)| *n == name).unwrap().1;
            assert_eq!(body.trim_end(), original.trim_end(), "{name} arrives whole");
        }
        assert_eq!(found, ["homecloud-3.29.qmd", "pairing-3.29.qmd"]);
        assert!(PATCHES.iter().all(|(_, b)| !b.lines().any(|l| l.starts_with("#==> "))), "no patch line looks like a marker");
        // a quote in the address cannot end the script's string
        assert!(setup("https://x.example.com/'; reboot; '").contains("SERVER='https://x.example.com/; reboot; '"));
    }

    #[test]
    fn the_proxy_is_never_offered_an_address_it_answers_for_itself() {
        for own in ["https://local.appspot.com", "https://LOCAL.appspot.com:443/", "https://internal.cloud.remarkable.com", "http://eu.tectonic.remarkable.com/x", "https://backtrace-proxy.cloud.remarkable.engineering", "https://x.rmfakecloud.localhost", "http://localhost:3000", "http://127.0.0.1:3000", "http://[::1]:3000", "https://user@my.remarkable.com", ""] {
            assert!(redirected(own), "{own}");
        }
        for fine in ["http://192.0.2.10:3000", "https://cloud.example.com", "http://pi:3000", "https://remarkable.example.com", "http://[2001:db8::1]:3000", "https://appspot.com.example.com"] {
            assert!(!redirected(fine), "{fine}");
        }
        // where the web ui was opened, unless the proxy answers for it; then STORAGE_URL, unless it does too
        assert_eq!(upstream_default(Some("http://192.0.2.10:3000"), "https://local.appspot.com"), "http://192.0.2.10:3000");
        assert_eq!(upstream_default(Some("https://local.appspot.com"), "https://cloud.example.com/"), "https://cloud.example.com");
        assert_eq!(upstream_default(Some("https://local.appspot.com"), "https://local.appspot.com"), "");
        assert_eq!(upstream_default(None, "https://local.appspot.com"), "");
    }

    /// The served script run by `sh` in a folder made to look like a reMarkable, with answers from a file. Skipped
    /// where there is no `sh`.
    #[test]
    fn the_setup_script_writes_only_what_was_said_yes_to() {
        use std::process::Command;
        if Command::new("sh").arg("-c").arg("exit 0").status().map(|s| !s.success()).unwrap_or(true) {
            eprintln!("no sh here: skipped");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let at = |p: &str| root.join(p);
        for d in ["usr/bin", "etc", "home/root/xovi/exthome/qt-resource-rebuilder", "home/root/rmfakecloud"] {
            std::fs::create_dir_all(at(d)).unwrap();
        }
        std::fs::write(at("usr/bin/xochitl"), "").unwrap();
        std::fs::write(at("etc/os-release"), "ID=codex\nIMG_VERSION=\"3.29.1.0\"\n").unwrap();
        // the proxy's installer, which here only notes how it was called
        std::fs::write(at("home/root/rmfakecloud/install.sh"), "#!/bin/sh\necho \"$*\" > \"$(dirname \"$0\")/called\"\n").unwrap();
        let script = at("homecloud-setup.sh");
        std::fs::write(&script, setup("https://cloud.example.com")).unwrap();
        let unix = |p: &std::path::Path| p.to_string_lossy().replace('\\', "/");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for f in ["usr/bin/xochitl", "home/root/rmfakecloud/install.sh"] {
                std::fs::set_permissions(at(f), std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let run = |answers: &str, args: &[&str]| {
            std::fs::write(at("answers"), answers).unwrap();
            let out = Command::new("sh").arg(unix(&script)).args(args).env("HOMECLOUD_ROOT", unix(root)).env("HOMECLOUD_TTY", unix(&at("answers"))).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{text}");
            text
        };
        let xovi = "home/root/xovi/exthome/qt-resource-rebuilder";
        let pair = "home/root/.config/homecloud/pair-code";

        // no to the first patch, yes to the second, the proxy at the address typed, yes to the code
        let said = run("n\ny\nhttp://192.0.2.10:3000\ny\ny\n", &["abcdefgh"]);
        assert!(!at(&format!("{xovi}/homecloud-3.29.qmd")).exists(), "{said}");
        assert_eq!(std::fs::read_to_string(at(&format!("{xovi}/pairing-3.29.qmd"))).unwrap().trim_end(), PATCHES[1].1.trim_end());
        assert_eq!(std::fs::read_to_string(at("home/root/rmfakecloud/called")).unwrap().trim(), "install http://192.0.2.10:3000");
        assert_eq!(std::fs::read_to_string(at(pair)).unwrap(), "abcdefgh\n");
        assert!(said.contains("Write ") && said.contains("Skipped."), "every write is asked for: {said}");

        // repair: the proxy only, at the given address, and nothing said yes to is no write
        std::fs::remove_file(at(pair)).unwrap();
        std::fs::remove_file(at("home/root/rmfakecloud/called")).unwrap();
        let said = run("y\n", &["--repair", "--upstream", "http://192.0.2.11:3000", "abcdefgh"]);
        assert_eq!(std::fs::read_to_string(at("home/root/rmfakecloud/called")).unwrap().trim(), "install http://192.0.2.11:3000");
        assert!(!at(pair).exists() && !at(&format!("{xovi}/homecloud-3.29.qmd")).exists(), "{said}");
        std::fs::remove_file(at("home/root/rmfakecloud/called")).unwrap();
        run("", &["--repair", "--upstream", "http://192.0.2.12:3000"]);
        assert!(!at("home/root/rmfakecloud/called").exists(), "no answer is a no");
        // not a code of eight letters: never written
        let said = run("n\nn\nn\ny\n", &["--upstream", "http://192.0.2.10:3000", "ab;rm -rf"]);
        assert!(!at(pair).exists() && said.contains("is not a pairing code"), "{said}");

        let called = || std::fs::read_to_string(at("home/root/rmfakecloud/called")).ok().map(|c| c.trim().to_string());
        let forget = || {
            let _ = std::fs::remove_file(at("home/root/rmfakecloud/called"));
            let _ = std::fs::remove_file(at("home/root/rmfakecloud/restored"));
        };
        // the offered address, taken with an empty answer
        let said = run("\ny\n", &["--repair"]);
        assert_eq!(called().as_deref(), Some("install https://cloud.example.com"), "{said}");
        assert!(said.contains("[https://cloud.example.com]"), "{said}");
        forget();
        // a name the proxy answers for itself is refused, typed or given, and the question asked again
        let said = run("https://local.appspot.com\nhttp://192.0.2.10:3000\ny\n", &["--repair", "--upstream", "https://internal.cloud.remarkable.com"]);
        assert_eq!(called().as_deref(), Some("install http://192.0.2.10:3000"), "{said}");
        assert_eq!(said.matches("one of the names the proxy answers for itself").count(), 2, "{said}");
        forget();
        // no address offered when the server knows none but reMarkable's names: nothing typed, nothing run
        std::fs::write(&script, setup("")).unwrap();
        let said = run("\ny\n", &["--repair"]);
        assert!(called().is_none() && said.contains("No address") && !said.contains("[]"), "{said}");
        let said = run("https://LOCAL.appspot.com.\n\n", &["--repair"]);
        assert!(called().is_none() && said.contains("No address"), "{said}");
        // Vellum's mount-restore, where it is, runs after the installer under the same y, and not without it
        std::fs::create_dir_all(at("home/root/.vellum/bin")).unwrap();
        std::fs::write(at("home/root/.vellum/bin/mount-restore"), "#!/bin/sh\ntest -e \"$(dirname \"$0\")/../../rmfakecloud/called\" && echo yes > \"$(dirname \"$0\")/../../rmfakecloud/restored\"\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(at("home/root/.vellum/bin/mount-restore"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let said = run("n\n", &["--repair", "--upstream", "http://192.0.2.10:3000"]);
        assert!(called().is_none() && !at("home/root/rmfakecloud/restored").exists(), "{said}");
        let said = run("y\n", &["--repair", "--upstream", "http://192.0.2.10:3000"]);
        assert_eq!(called().as_deref(), Some("install http://192.0.2.10:3000"), "{said}");
        assert!(at("home/root/rmfakecloud/restored").exists(), "mount-restore ran after the installer: {said}");
    }

    #[test]
    fn the_setup_script_never_touches_the_system_s_own_parts() {
        let words: Vec<&str> = SCRIPT.split(|c: char| c.is_whitespace() || c == '(' || c == ';').collect();
        for bad in ["dd", "fw_setenv", "fw_printenv", "swupdate", "mkfs", "mount", "umount", "reboot"] {
            assert!(!words.contains(&bad), "{bad}");
        }
        for bad in ["/dev/mmc", "/dev/disk", "/dev/sd", "/boot", "/usr/share/remarkable/update", "update-engine", "rootfs"] {
            assert!(!SCRIPT.contains(bad), "{bad}");
        }
    }
}
