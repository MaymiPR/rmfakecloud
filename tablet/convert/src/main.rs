//! rm-convert: the reMarkable's own converter. It runs on the tablet, listens on 127.0.0.1 and, when the menu
//! asks, makes a PDF of a notebook or a notebook of a PDF from the tablet's own files, with no server and no Wi-Fi.
//!
//! The new form is handed to the tablet's interface through the interface's own door for new documents, the USB
//! web interface (which answers on the tablet itself, with no cable). The form that is replaced is kept whole in
//! this program's folder and comes back at the next convert; moving it to the trash is the menu's part, done only
//! after this program says the new document is there.
//!
//! ```text
//! rm-convert serve [127.0.0.1:7391]     wait for the menu
//! rm-convert convert <id> [pdf|notebook|toggle]
//! rm-convert hand <file.rmdoc> <name> [folder id]     check the hand-over alone
//! rm-convert version
//! ```

mod http;
mod work;

use std::path::PathBuf;

/// Where things are on the tablet; each can be set another way for a test.
pub struct Places {
    /// the tablet's documents
    pub store: PathBuf,
    /// this program's own folder: `state.json`, `kept/`, and `fonts/` when the owner put fonts there
    pub home: PathBuf,
    /// the tablet's page templates
    pub templates: PathBuf,
    /// how a new document reaches the interface
    pub door: work::Door,
}

impl Places {
    fn from_env() -> Places {
        let var = |k: &str, d: &str| std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| d.to_string());
        Places {
            store: var("RM_CONVERT_STORE", "/home/root/.local/share/remarkable/xochitl").into(),
            home: var("RM_CONVERT_HOME", "/home/root/rm-convert").into(),
            templates: var("RM_CONVERT_TEMPLATES", "/usr/share/remarkable/templates").into(),
            door: work::Door::Web(var("RM_CONVERT_WEB", "10.11.99.1:80")),
        }
    }
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let places = Places::from_env();
    match args.first().map(String::as_str) {
        Some("serve") => {
            let addr = args.get(1).map(String::as_str).unwrap_or("127.0.0.1:7391");
            if let Err(e) = http::serve(addr, places) {
                eprintln!("rm-convert: {e:#}");
                std::process::exit(1);
            }
        }
        Some("convert") if args.len() >= 2 => {
            let to = args.get(2).map(String::as_str).unwrap_or("toggle");
            let out = work::convert_all(&places, std::slice::from_ref(&args[1]), to);
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        }
        // a check of the hand-over alone: gives the tablet's interface an .rmdoc under a name, into a folder
        Some("hand") if args.len() >= 3 => {
            let work::Door::Web(addr) = &places.door else { unreachable!() };
            let done = std::fs::read(&args[1]).map_err(anyhow::Error::from).and_then(|d| http::web_upload(addr, args.get(3).map(String::as_str).unwrap_or(""), &args[2], &d));
            match done {
                Ok(()) => println!("handed over"),
                Err(e) => {
                    eprintln!("rm-convert: {e:#}");
                    std::process::exit(1);
                }
            }
        }
        Some("version") => println!("rm-convert {VERSION}"),
        _ => {
            eprintln!("rm-convert {VERSION}\n  rm-convert serve [127.0.0.1:7391]\n  rm-convert convert <id> [pdf|notebook|toggle]\n  rm-convert hand <file.rmdoc> <name> [folder id]\n  rm-convert version");
            std::process::exit(2);
        }
    }
}
