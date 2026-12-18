//! Property tests: rules that must hold for every input, tried on thousands of made-up ones. Each rule guards a
//! boundary: what a signed blob url stands for, which folder an account id names, and what a typed address may be.
//! The inputs come from a fixed seed, so a failure is the same on every run and names the input.

use std::net::{IpAddr, Ipv4Addr};

use crate::link::{parse_address, private};
use crate::storage::blob::{is_url_blob_id, is_url_uid, sign_url_params};

/// How many inputs each rule is tried on.
const CASES: usize = 4000;

/// A small generator with a fixed start (xorshift64*): the same inputs on every machine, and no new dependency.
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// A string of up to `max` pieces from `pieces`.
    fn text(&mut self, pieces: &[&str], max: usize) -> String {
        (0..self.below(max + 1)).map(|_| pieces[self.below(pieces.len())]).collect()
    }
}

/// What ids and names are made of here: plain characters, and everything that means something to a path, a url or
/// a shell.
const HOSTILE: &[&str] = &[
    "a", "b", "c", "0", "9", "Z", "-", "_", "@", "+", " ", ".", "..", "/", "\\", "\0", "\n", "\r", "%2f", "%00", "~", "$", "`", "*", "?", "é", "名",
    "root", "doc", "user@example.com",
];

#[test]
fn a_signature_tells_every_field_apart() {
    let key = b"a key that only this test has, of some length";
    let mut g = Gen(0x9E37_79B9_7F4A_7C15);
    let field = |g: &mut Gen| loop {
        let s = g.text(HOSTILE, 4);
        if !s.is_empty() {
            return s;
        }
    };
    for _ in 0..CASES {
        let a: Vec<String> = (0..4).map(|_| field(&mut g)).collect();
        // the same characters with one boundary moved, which is what a signature without field lengths confuses
        let joined = a.concat();
        let mut cuts: Vec<usize> = joined.char_indices().map(|(i, _)| i).filter(|i| *i > 0).collect();
        let mut b: Vec<String> = Vec::new();
        let mut from = 0;
        for _ in 0..3 {
            if cuts.is_empty() {
                break;
            }
            let at = cuts.remove(g.below(cuts.len()));
            if at <= from {
                continue;
            }
            b.push(joined[from..at].to_string());
            from = at;
            cuts.retain(|c| *c > from);
        }
        b.push(joined[from..].to_string());
        let c: Vec<String> = (0..4).map(|_| field(&mut g)).collect();
        let sign = |parts: &[String]| sign_url_params(&parts.iter().map(String::as_str).collect::<Vec<_>>(), key).unwrap();
        for other in [&b, &c] {
            if other.iter().any(String::is_empty) {
                continue;
            }
            assert_eq!(sign(&a) == sign(other), &a == other, "{a:?} and {other:?}");
        }
    }
}

#[tokio::test]
async fn an_account_id_names_one_folder_inside_the_users_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = crate::config::Config::for_tests();
    cfg.data_dir = dir.path().to_path_buf();
    let app = crate::api::App::new(std::sync::Arc::new(cfg)).unwrap();
    let users = app.st.user_path("someone").unwrap().parent().unwrap().to_path_buf();
    assert!(users.starts_with(dir.path()));
    let mut g = Gen(0xD1B5_4A32_D192_ED03);
    let mut taken = 0;
    for _ in 0..CASES {
        let uid = g.text(HOSTILE, 5);
        let path = app.st.user_path(&uid);
        assert_eq!(path.is_ok(), is_url_uid(&uid), "a signed url and the storage agree on {uid:?}");
        let Ok(path) = path else { continue };
        taken += 1;
        assert!(!uid.is_empty() && uid != "." && uid != ".." && !uid.contains(['/', '\\', '\0']), "{uid:?}");
        assert_eq!(path.parent(), Some(users.as_path()), "{uid:?}");
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some(uid.as_str()), "{uid:?}");
    }
    assert!(taken > CASES / 20, "the inputs hold ids that are taken too ({taken})");
}

#[test]
fn a_blob_id_in_a_signed_url_is_one_plain_name() {
    let mut g = Gen(0x94D0_49BB_1331_11EB);
    let mut taken = 0;
    for _ in 0..CASES {
        let id = g.text(HOSTILE, 5);
        if !is_url_blob_id(&id) {
            continue;
        }
        taken += 1;
        assert!(!id.is_empty() && !id.contains(['.', '/', '\\', '\0']), "{id:?}");
        let folder = std::path::Path::new("blobs");
        assert_eq!(folder.join(&id).parent(), Some(folder), "{id:?}");
    }
    assert!(taken > CASES / 20, "the inputs hold ids that are taken too ({taken})");
}

#[test]
fn a_typed_address_is_a_host_and_a_port_or_is_refused() {
    const PIECES: &[&str] = &[
        "a", "z", "0", "1", "9", "-", ".", ":", "::", "[", "]", "@", "/", " ", "\n", "\0", "%", "$(id)", "`", ";", "tablet", "example.com", "192.168.1.2", "10.11.99.1",
        "100.100.1.2", "fe80", "22", "65535", "65536", "é",
    ];
    let mut g = Gen(0xBF58_476D_1CE4_E5B9);
    let mut taken = 0;
    for _ in 0..CASES {
        let typed = g.text(PIECES, 6);
        let Ok((host, port)) = parse_address(&typed) else { continue };
        taken += 1;
        let plain = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
        assert!(plain || host.parse::<IpAddr>().is_ok(), "{typed:?} gave the host {host:?}");
        assert!(host.len() <= 253, "{typed:?}");
        // what was taken reads the same when typed again in full
        let again = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
        assert_eq!(parse_address(&again).ok(), Some((host.clone(), port)), "{typed:?} as {again:?}");
    }
    assert!(taken > CASES / 50, "the inputs hold addresses that are taken too ({taken})");
}

#[test]
fn a_private_address_is_in_a_private_range_and_no_other_is() {
    let listed = |o: [u8; 4]| o[0] == 10 || o[0] == 127 || (o[0] == 172 && (16..32).contains(&o[1])) || (o[0] == 192 && o[1] == 168) || (o[0] == 169 && o[1] == 254) || (o[0] == 100 && (64..128).contains(&o[1]));
    let mut g = Gen(0x2545_F491_4F6C_DD1D);
    // the first numbers that begin or end a range, so the edges are tried and not only the middle
    const EDGES: [u8; 16] = [0, 9, 10, 11, 99, 100, 101, 126, 127, 128, 168, 169, 170, 172, 192, 255];
    const SECOND: [u8; 14] = [0, 15, 16, 31, 32, 63, 64, 127, 128, 167, 168, 169, 254, 255];
    for case in 0..CASES {
        let o = if case % 2 == 0 {
            [EDGES[g.below(EDGES.len())], SECOND[g.below(SECOND.len())], g.below(256) as u8, g.below(256) as u8]
        } else {
            (g.next() as u32).to_be_bytes()
        };
        let v4 = Ipv4Addr::from(o);
        assert_eq!(private(IpAddr::V4(v4)), listed(o), "{v4}");
        assert_eq!(private(IpAddr::V6(v4.to_ipv6_mapped())), listed(o), "{v4} as an IPv6 address");
    }
}
