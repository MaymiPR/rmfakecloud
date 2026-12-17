//! The NAS source against the fake NAS in `fake.rs`: the same SMB 2 the client speaks to a real one, the password
//! checked, the answers signed.

use super::fake::{FakeSmb, Mode};
use super::*;
use std::time::Instant;

const USER: &str = "reader";
const PASSWORD: &str = "CHANGE_ME-pw";

/// A share with a chosen folder `docs`, and a file beside it that must stay out of reach.
fn share() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let docs = d.path().join("docs");
    std::fs::create_dir_all(docs.join("sub")).unwrap();
    std::fs::write(docs.join("a.pdf"), b"%PDF-1.4 a").unwrap();
    std::fs::write(docs.join("b.epub"), b"PK epub").unwrap();
    std::fs::write(docs.join("notes.txt"), b"not for the reMarkable").unwrap();
    std::fs::write(docs.join(".hidden.pdf"), b"%PDF-1.4 hidden").unwrap();
    std::fs::write(docs.join("sub").join("c.pdf"), vec![7u8; 200_000]).unwrap();
    std::fs::write(d.path().join("secret.pdf"), b"%PDF-1.4 outside the folder").unwrap();
    d
}

fn quick() -> Limits {
    Limits { message: Duration::from_millis(500), connect: Duration::from_secs(2), list: Duration::from_secs(5), download: Duration::from_secs(5) }
}

async fn nas(mode: Mode, root: &std::path::Path) -> FakeSmb {
    FakeSmb::start(mode, "books", root, USER, PASSWORD).await
}

fn source(fake: &FakeSmb, share: &str, folder: &str, password: &str) -> Source {
    Source::new(&fake.addr.to_string(), share, folder, USER, password).unwrap().with_limits(quick())
}

fn names(list: &[DirEntry]) -> Vec<(String, bool)> {
    list.iter().map(|e| (e.name.clone(), e.is_dir)).collect()
}

#[tokio::test]
async fn lists_the_chosen_folder_and_imports_a_file() {
    let d = share();
    let fake = nas(Mode::Smb2, d.path()).await;
    let s = source(&fake, "books", "docs", PASSWORD);
    let top = s.read_dir("/").await.unwrap();
    // folders first; only PDF and EPUB files; nothing hidden
    assert_eq!(names(&top), vec![("sub".into(), true), ("a.pdf".into(), false), ("b.epub".into(), false)]);
    assert_eq!(top[1].size, 10);
    assert!(top[1].modified.timestamp() > 0, "the file's time is read");
    assert_eq!(names(&s.read_dir("/sub").await.unwrap()), vec![("c.pdf".into(), false)]);
    assert_eq!(s.download("/a.pdf").await.unwrap(), b"%PDF-1.4 a");
    // a file larger than one read comes whole
    assert_eq!(s.download("/sub/c.pdf").await.unwrap(), vec![7u8; 200_000]);
    s.close().await;
}

#[tokio::test]
async fn paths_cannot_leave_the_chosen_folder() {
    let d = share();
    let fake = nas(Mode::Smb2, d.path()).await;
    let s = source(&fake, "books", "docs", PASSWORD);
    for p in ["/../secret.pdf", "/sub/../../secret.pdf", "..\\secret.pdf", "/./../../../secret.pdf"] {
        let r = s.download(p).await;
        assert!(matches!(r, Err(Failure::FolderMissing(_))), "{p}: {r:?}");
    }
    // a folder above the chosen one lists the chosen one
    assert!(!names(&s.read_dir("/..").await.unwrap()).iter().any(|(n, _)| n == "secret.pdf"));
    // a stream or a wildcard is not a path
    assert_eq!(s.download("/a.pdf:secret").await, Err(Failure::BadPath));
    assert_eq!(s.read_dir("/*").await.unwrap_err(), Failure::BadPath);
    assert_eq!(s.download("/").await, Err(Failure::BadPath));
}

#[tokio::test]
async fn only_pdf_and_epub_files_are_imported() {
    let d = share();
    let fake = nas(Mode::Smb2, d.path()).await;
    let s = source(&fake, "books", "docs", PASSWORD);
    assert_eq!(s.download("/notes.txt").await, Err(Failure::NotImportable));
    assert_eq!(s.download("/b.epub").await.unwrap(), b"PK epub");
}

#[tokio::test]
async fn the_reasons_are_plain() {
    let d = share();
    let fake = nas(Mode::Smb2, d.path()).await;
    assert_eq!(source(&fake, "books", "docs", "wrong").read_dir("/").await.unwrap_err(), Failure::Login);
    assert_eq!(source(&fake, "films", "docs", PASSWORD).read_dir("/").await.unwrap_err(), Failure::ShareMissing("films".into()));
    assert_eq!(source(&fake, "books", "nothing", PASSWORD).read_dir("/").await.unwrap_err(), Failure::FolderMissing("/nothing".into()));
    assert_eq!(Source::new("", "books", "", USER, PASSWORD).unwrap_err(), Failure::NoAddress);
    assert_eq!(Source::new("nas", " ", "", USER, PASSWORD).unwrap_err(), Failure::NoShare);
}

#[tokio::test]
async fn test_connection_says_what_it_found() {
    let d = share();
    let fake = nas(Mode::Smb2, d.path()).await;
    let ok = source(&fake, "books", "docs", PASSWORD).check().await;
    assert!(ok.ok, "{ok:?}");
    assert_eq!(ok.message, "Connected. 1 folder and 2 files to import here.");
    let bad = source(&fake, "books", "docs", "wrong").check().await;
    assert!(!bad.ok);
    assert_eq!(bad.message, "The NAS did not accept the user name or password.");
}

#[tokio::test]
async fn a_nas_with_only_smb1_is_refused() {
    let d = share();
    let fake = nas(Mode::Smb1Only, d.path()).await;
    assert_eq!(source(&fake, "books", "docs", PASSWORD).read_dir("/").await.unwrap_err(), Failure::Smb1Only);
}

#[tokio::test]
async fn a_nas_that_never_answers_does_not_hold_the_request() {
    let d = share();
    let fake = nas(Mode::Silent, d.path()).await;
    let started = Instant::now();
    let r = source(&fake, "books", "docs", PASSWORD).read_dir("/").await;
    assert_eq!(r.unwrap_err(), Failure::NoAnswer(fake.addr.to_string()));
    assert!(started.elapsed() < Duration::from_secs(6), "gave up after {:?}", started.elapsed());
    // a port nobody listens on
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = closed.local_addr().unwrap();
    drop(closed);
    let s = Source::new(&addr.to_string(), "books", "", USER, PASSWORD).unwrap().with_limits(quick());
    assert!(matches!(s.read_dir("/").await, Err(Failure::NoAnswer(_))));
}

#[test]
fn addresses_and_paths() {
    assert_eq!(host_port("nas.example.com").unwrap(), ("nas.example.com".into(), 445));
    assert_eq!(host_port(" 192.0.2.10:4450 ").unwrap(), ("192.0.2.10".into(), 4450));
    assert_eq!(host_port("smb://nas.example.com/books").unwrap(), ("nas.example.com".into(), 445));
    assert_eq!(host_port("\\\\nas\\books").unwrap(), ("nas".into(), 445));
    assert_eq!(host_port("[2001:db8::1]:445").unwrap(), ("2001:db8::1".into(), 445));
    assert_eq!(host_port("nas:x"), Err(Failure::NoAddress));
    assert_eq!(path_parts("/a/../../b\\c/./d").unwrap(), vec!["b", "c", "d"]);
    assert_eq!(path_parts("a:b"), Err(Failure::BadPath));
    assert!(importable("Book.EPUB") && importable("x.pdf") && !importable("x.pdf.txt"));
}

#[test]
fn the_password_never_reaches_the_browser_or_the_log() {
    let cfg = IntegrationConfig {
        id: "n1".into(),
        provider: PROVIDER.into(),
        name: "NAS".into(),
        address: "192.0.2.10".into(),
        share: "books".into(),
        path: "docs".into(),
        username: USER.into(),
        password: PASSWORD.into(),
        ..Default::default()
    };
    let ui = cfg.to_ui_json();
    assert_eq!(ui["Password"], "");
    assert_eq!(ui["PasswordSet"], true);
    assert_eq!(ui["Share"], "books");
    assert!(!ui.to_string().contains(PASSWORD));
    assert!(!format!("{:?}", Source::from_config(&cfg).unwrap()).contains(PASSWORD));
    // the other kinds answer as the Go server does
    let webdav = IntegrationConfig { provider: crate::integrations::WEBDAV.into(), password: "p".into(), ..Default::default() };
    assert_eq!(webdav.to_ui_json()["Password"], "p");
}
