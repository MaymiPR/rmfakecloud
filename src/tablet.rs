//! What a reMarkable is set up with from the web ui's "Add a tablet": `tablet/setup.sh`, served with the patches of
//! `tablet/` appended after its end, so one download holds everything and the reMarkable fetches nothing itself.

use crate::api::S;
use axum::extract::State;
use axum::http::header;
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
async fn setup_script(State(app): State<S>) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/x-shellscript; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], setup(&app.cfg.storage_url))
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
