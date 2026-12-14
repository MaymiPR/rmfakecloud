//! Rebuild when the web ui was rebuilt: it is embedded into the binary.
use std::path::Path;
use std::time::{Duration, SystemTime};

fn main() {
    // A checkout that has not built the web ui has no ui/dist, and a missing path counts as changed on every build,
    // which compiles the server again for each cargo call. An empty folder embeds nothing. It is dated in the past,
    // so the build that makes it does not count it as a change either (best effort: a folder's date cannot be set on
    // every system, and then only the next build compiles once more).
    let dist = Path::new("ui/dist");
    if !dist.exists() {
        if let Err(e) = std::fs::create_dir_all(dist) {
            println!("cargo:warning=could not create ui/dist: {e}");
        } else if let Ok(f) = std::fs::File::open(dist) {
            let _ = f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(946_684_800));
        }
    }
    println!("cargo:rerun-if-changed=ui/dist");
}
