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

/// Short waits, for a NAS that goes quiet: the test sees the request given up in seconds.
fn quick() -> Limits {
    Limits { message: Duration::from_millis(500), connect: Duration::from_secs(4), list: Duration::from_secs(10), download: Duration::from_secs(10), max_file: 64 * 1024 * 1024 }
}

/// Waits long enough for a fake NAS that answers, also while the whole suite loads the machine (a 20 MB read is many
/// messages, and one slow answer must not end it).
fn roomy() -> Limits {
    Limits { message: Duration::from_secs(10), connect: Duration::from_secs(20), list: Duration::from_secs(60), download: Duration::from_secs(120), max_file: 64 * 1024 * 1024 }
}

async fn nas(mode: Mode, root: &std::path::Path) -> FakeSmb {
    FakeSmb::start(mode, "books", root, USER, PASSWORD).await
}

fn source(fake: &FakeSmb, share: &str, folder: &str, password: &str) -> Source {
    Source::new(&fake.addr.to_string(), share, folder, USER, password).unwrap().with_reach(crate::integrations::net::Reach::ANY).with_limits(roomy())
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

/// A saved NAS is checked with its saved settings by its id: the row's dot turns green without a press on Test
/// connection, says why when it cannot connect, and only for the user's own NAS.
#[tokio::test]
async fn a_saved_nas_is_checked_by_its_id() {
    let d = share();
    let fake = nas(Mode::Smb2, d.path()).await;
    let mut user = crate::user::User::new("owner", "CHANGE_ME").unwrap();
    user.is_admin = true; // the fake NAS listens on this machine, in the server's own network
    let saved = |id: &str, password: &str| crate::user::IntegrationConfig {
        id: id.into(),
        provider: PROVIDER.into(),
        name: "NAS".into(),
        address: fake.addr.to_string(),
        share: "books".into(),
        path: "docs".into(),
        username: USER.into(),
        password: password.into(),
        ..Default::default()
    };
    user.integrations = vec![saved("nas-saved-ok", PASSWORD), saved("nas-saved-bad", "wrong")];
    assert!(last_check("nas-saved-ok").is_none(), "nothing known before the first check");
    let ok = check_saved(&user, "nas-saved-ok").await.unwrap();
    assert!(ok.ok, "{ok:?}");
    assert_eq!(ok.message, "Connected. 1 folder and 2 files to import here.");
    assert_eq!(last_check("nas-saved-ok"), Some(ok), "the row's dot reads it");
    let bad = check_saved(&user, "nas-saved-bad").await.unwrap();
    assert_eq!((bad.ok, bad.message.as_str()), (false, "The NAS did not accept the user name or password."));
    assert!(check_saved(&user, "someone-else-s").await.is_none());
    // an account that is not an administrator does not reach a NAS in the server's own network, and is told so
    user.is_admin = false;
    let inside = check_saved(&user, "nas-saved-ok").await.unwrap();
    assert!(!inside.ok, "{inside:?}");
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
    let r = source(&fake, "books", "docs", PASSWORD).with_limits(quick()).read_dir("/").await;
    assert_eq!(r.unwrap_err(), Failure::NoAnswer(fake.addr.to_string()));
    assert!(started.elapsed() < Duration::from_secs(6), "gave up after {:?}", started.elapsed());
}

#[tokio::test]
async fn a_closed_port_is_told_from_a_silent_nas() {
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = closed.local_addr().unwrap();
    drop(closed);
    let s = Source::new(&addr.to_string(), "books", "", USER, PASSWORD).unwrap().with_reach(crate::integrations::net::Reach::ANY).with_limits(quick());
    let f = s.read_dir("/").await.unwrap_err();
    assert_eq!(f, Failure::Refused(addr.to_string()));
    assert!(f.to_string().contains("Switch on file sharing (SMB)"), "{f}");
}

#[tokio::test]
async fn every_refusal_says_what_to_do() {
    let d = share();
    let at = |fake: &FakeSmb| fake.addr.to_string();
    let locked = nas(Mode::Locked, d.path()).await;
    assert_eq!(source(&locked, "books", "docs", PASSWORD).read_dir("/").await.unwrap_err(), Failure::AccountLocked);
    let http = nas(Mode::NotSmb, d.path()).await;
    assert_eq!(source(&http, "books", "docs", PASSWORD).read_dir("/").await.unwrap_err(), Failure::NotSmb(at(&http)));
    let ok = nas(Mode::Smb2, d.path()).await;
    let guest = Source::new(&at(&ok), "books", "docs", "", "").unwrap().with_reach(crate::integrations::net::Reach::ANY).with_limits(roomy());
    assert_eq!(guest.read_dir("/").await.unwrap_err(), Failure::GuestRefused);
    // the words the owner reads
    let said: Vec<String> = [Failure::Login, Failure::ShareMissing("films".into()), Failure::Smb1Only, Failure::NoAnswer("192.0.2.10".into()), Failure::FolderMissing("/nothing".into())]
        .iter()
        .map(|f| f.to_string())
        .collect();
    assert_eq!(
        said,
        [
            "The NAS did not accept the user name or password.",
            "The NAS has no share named films.",
            "The NAS offers only SMB1, which is not safe and is not used. Switch on SMB2 or SMB3 on the NAS.",
            "The NAS does not answer at 192.0.2.10. Check that it is on and that file sharing (SMB) is switched on.",
            "The folder /nothing is not on the share.",
        ]
    );
}

#[tokio::test]
async fn a_large_folder_comes_whole() {
    let d = tempfile::tempdir().unwrap();
    let big = d.path().join("big");
    std::fs::create_dir(&big).unwrap();
    for i in 0..3000 {
        let name = if i % 3 == 0 { format!("notes {i:04}.txt") } else { format!("a rather long book title number {i:04}.pdf") };
        std::fs::write(big.join(name), b"%PDF").unwrap();
    }
    let fake = nas(Mode::Smb2, d.path()).await;
    let started = Instant::now();
    let list = source(&fake, "books", "big", PASSWORD).read_dir("/").await.unwrap();
    assert_eq!(list.len(), 2000, "every PDF, over several answers of the NAS");
    assert!(list.windows(2).all(|w| w[0].name.to_lowercase() <= w[1].name.to_lowercase()), "sorted by name");
    assert!(started.elapsed() < Duration::from_secs(8), "listed in {:?}", started.elapsed());
}

#[tokio::test]
async fn a_large_file_comes_whole_and_a_too_large_one_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let data: Vec<u8> = (0..20 * 1024 * 1024u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    std::fs::write(d.path().join("scan.pdf"), &data).unwrap();
    let fake = nas(Mode::Smb2, d.path()).await;
    let got = source(&fake, "books", "", PASSWORD).download("/scan.pdf").await.unwrap();
    assert!(got == data, "20 MB read back the same");
    let small = Limits { max_file: 1024 * 1024, ..roomy() };
    let s = Source::new(&fake.addr.to_string(), "books", "", USER, PASSWORD).unwrap().with_reach(crate::integrations::net::Reach::ANY).with_limits(small);
    assert_eq!(s.download("/scan.pdf").await, Err(Failure::TooBig));
}

#[tokio::test]
async fn the_remarkable_walks_nested_folders() {
    use crate::integrations::{decode_name, encode_name, Download, StorageProvider, ROOT_FOLDER};
    let d = share();
    let deeper = d.path().join("docs").join("sub").join("deeper");
    std::fs::create_dir_all(&deeper).unwrap();
    std::fs::write(deeper.join("d.pdf"), b"%PDF-1.4 deep").unwrap();
    let fake = nas(Mode::Smb2, d.path()).await;
    let p = StorageProvider::Smb { source: source(&fake, "books", "docs", PASSWORD), id: "nas-test".into() };
    // what the reMarkable asks: the top, three levels deep, over one connection
    let top = p.list(ROOT_FOLDER, 3).await.unwrap();
    assert_eq!(top.name, "NAS");
    let sub = top.sub_folders.iter().find(|f| f.name == "sub").expect("sub");
    let deep = sub.sub_folders.iter().find(|f| f.name == "deeper").expect("deeper");
    let file = deep.files.first().expect("d.pdf");
    assert_eq!((file.name.as_str(), file.file_extension.as_str()), ("d", "pdf"));
    assert_eq!(decode_name(&file.id).unwrap(), "/sub/deeper/d.pdf");
    // a folder opened later by its id, and the file imported
    let opened = p.list(&deep.id, 1).await.unwrap();
    assert_eq!(opened.files.len(), 1);
    match p.download(&file.id).await.unwrap() {
        Download::Bytes(b) => assert_eq!(b, b"%PDF-1.4 deep"),
        _ => panic!("the NAS gives bytes"),
    }
    assert!(p.download(&encode_name("/../secret.pdf")).await.is_err(), "the file outside the folder stays out");
    assert!(last_check("nas-test").is_some_and(|c| !c.ok), "the last use is noted for the row's dot");
    assert!(p.upload(ROOT_FOLDER, "x", "pdf", vec![1]).await.is_err(), "nothing is written to the NAS");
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
    assert_eq!((webdav.to_ui_json()["Password"].as_str(), webdav.to_ui_json()["PasswordSet"].as_bool()), (Some(""), Some(true)));
}

#[test]
fn the_saved_password_goes_only_to_its_own_nas() {
    let saved = crate::user::IntegrationConfig { provider: PROVIDER.into(), address: "nas.example.com".into(), share: "Books".into(), username: USER.into(), password: PASSWORD.into(), ..Default::default() };
    for (address, share, user) in [("nas.example.com", "Books", USER), ("smb://NAS.example.com:445", "/books/", USER), ("\\\\nas.example.com", "books", " reader ")] {
        assert_eq!(saved_password(address, share, user, &saved).unwrap(), PASSWORD, "{address} {share} {user}");
    }
    for (address, share, user) in [("192.0.2.10", "Books", USER), ("nas.example.com:4450", "Books", USER), ("nas.example.com", "films", USER), ("nas.example.com", "Books", "admin")] {
        assert_eq!(saved_password(address, share, user, &saved), Err(Failure::PasswordNeeded), "{address} {share} {user}");
    }
}
