//! An in-process SMB 2 server for the tests: SMB 2.1 over TCP, NTLMv2 with the password checked, signed
//! answers, and one share read from a folder on disk. It answers what the SMB source asks (TREE_CONNECT, CREATE,
//! QUERY_DIRECTORY, READ, CLOSE) and nothing more. Two other modes stand in for NASes the source must refuse or give
//! up on: one that answers only in SMB1, and one that accepts the connection and never answers.

use hmac::{Hmac, Mac};
use md4::{Digest, Md4};
use md5::Md5;
use sha2::Sha256;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Smb2,
    Smb1Only,
    Silent,
    /// SMB 2, with the account locked: a right password is answered STATUS_ACCOUNT_LOCKED_OUT
    Locked,
    /// something else on the port: an HTTP answer to anything
    NotSmb,
}

pub struct FakeSmb {
    pub addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FakeSmb {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Clone)]
struct Conf {
    mode: Mode,
    share: String,
    root: PathBuf,
    user: String,
    password: String,
}

impl FakeSmb {
    /// Serves `root` as the share `share` to `user` with `password`.
    pub async fn start(mode: Mode, share: &str, root: &Path, user: &str, password: &str) -> FakeSmb {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let conf = Conf { mode, share: share.into(), root: root.into(), user: user.into(), password: password.into() };
        let task = tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                let conf = conf.clone();
                tokio::spawn(async move {
                    let _ = serve(s, conf).await;
                });
            }
        });
        FakeSmb { addr, task }
    }
}

const STATUS_SUCCESS: u32 = 0;
const STATUS_MORE_PROCESSING_REQUIRED: u32 = 0xC000_0016;
const STATUS_LOGON_FAILURE: u32 = 0xC000_006D;
const STATUS_ACCOUNT_LOCKED_OUT: u32 = 0xC000_0234;
const STATUS_BAD_NETWORK_NAME: u32 = 0xC000_00CC;
const STATUS_OBJECT_NAME_NOT_FOUND: u32 = 0xC000_0034;
const STATUS_NOT_SUPPORTED: u32 = 0xC000_00BB;
const STATUS_NO_MORE_FILES: u32 = 0x8000_0006;
const STATUS_END_OF_FILE: u32 = 0xC000_0011;
const STATUS_FILE_CLOSED: u32 = 0xC000_0128;
const STATUS_ACCESS_DENIED: u32 = 0xC000_0022;
const STATUS_NOT_A_DIRECTORY: u32 = 0xC000_0103;
const STATUS_FILE_IS_A_DIRECTORY: u32 = 0xC000_00BA;

const OID_SPNEGO: &[u8] = &[0x2b, 0x06, 0x01, 0x05, 0x05, 0x02];
const OID_NTLM: &[u8] = &[0x2b, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x02, 0x0a];

struct Open {
    path: PathBuf,
    dir: bool,
    /// how many entries of the listing were sent; a listing goes out in as many answers as the client's buffer needs
    sent: usize,
}

#[derive(Default)]
struct Session {
    challenge: [u8; 8],
    key: Option<[u8; 16]>,
    session_id: u64,
    trees: HashMap<u32, ()>,
    opens: HashMap<u64, Open>,
    next_id: u64,
}

async fn serve(mut s: TcpStream, conf: Conf) -> std::io::Result<()> {
    let mut st = Session { session_id: 0x4400_0000_0000_0001, next_id: 1, ..Default::default() };
    loop {
        let mut len = [0u8; 4];
        s.read_exact(&mut len).await?;
        let n = u32::from_be_bytes([0, len[1], len[2], len[3]]) as usize;
        let mut msg = vec![0u8; n];
        s.read_exact(&mut msg).await?;
        match conf.mode {
            Mode::Silent => continue,
            Mode::Smb1Only => {
                // an SMB1 NEGOTIATE answer: 0xFF 'SMB', command 0x72
                let mut r = vec![0xff, b'S', b'M', b'B', 0x72];
                r.resize(32 + 3, 0);
                write_frame(&mut s, &r).await?;
                continue;
            }
            Mode::NotSmb => {
                let r = b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n";
                s.write_all(r).await?;
                continue;
            }
            Mode::Smb2 | Mode::Locked => {}
        }
        if msg.len() < 64 || &msg[0..4] != b"\xfeSMB" {
            return Ok(());
        }
        // one message at a time; a compound is answered part by part
        let mut at = 0;
        loop {
            let next = u32le(&msg, at + 20) as usize;
            let end = if next == 0 { msg.len() } else { at + next };
            let reply = handle(&msg[at..end], &mut st, &conf);
            write_frame(&mut s, &reply).await?;
            if next == 0 {
                break;
            }
            at = end;
        }
    }
}

async fn write_frame(s: &mut TcpStream, b: &[u8]) -> std::io::Result<()> {
    let n = b.len() as u32;
    let mut f = vec![0, (n >> 16) as u8, (n >> 8) as u8, n as u8];
    f.extend_from_slice(b);
    s.write_all(&f).await
}

fn u16le(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map(|x| u16::from_le_bytes([x[0], x[1]])).unwrap_or(0)
}
fn u32le(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}
fn u64le(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}
fn slice(b: &[u8], off: usize, len: usize) -> &[u8] {
    b.get(off..off + len).unwrap_or(&[])
}
fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect()
}
fn from_utf16(b: &[u8]) -> String {
    String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())
}

fn handle(req: &[u8], st: &mut Session, conf: &Conf) -> Vec<u8> {
    let cmd = u16le(req, 12);
    let body = &req[64..];
    let (status, out) = match cmd {
        0x00 => negotiate(),
        0x01 => session_setup(req, body, st, conf),
        0x02 => (STATUS_SUCCESS, vec![4, 0, 0, 0]),
        0x03 => tree_connect(req, body, st, conf),
        0x04 => (STATUS_SUCCESS, vec![4, 0, 0, 0]),
        0x05 => create(req, body, st, conf),
        0x06 => close(body, st),
        0x08 => read(body, st),
        0x0d => (STATUS_SUCCESS, vec![4, 0, 0, 0]),
        0x0e => query_directory(body, st),
        _ => (STATUS_NOT_SUPPORTED, vec![]),
    };
    let body = if status != STATUS_SUCCESS && status != STATUS_MORE_PROCESSING_REQUIRED && out.is_empty() { vec![9, 0, 0, 0, 0, 0, 0, 0, 0] } else { out };
    let mut h = req[..64].to_vec();
    h[8..12].copy_from_slice(&status.to_le_bytes());
    h[14..16].copy_from_slice(&64u16.to_le_bytes()); // credits granted
    let flags = u32le(req, 16) | 0x1; // SERVER_TO_REDIR
    h[16..20].copy_from_slice(&(flags & !0x8).to_le_bytes());
    h[20..24].copy_from_slice(&0u32.to_le_bytes());
    if cmd == 0x01 {
        h[40..48].copy_from_slice(&st.session_id.to_le_bytes());
    }
    if cmd == 0x03 && status == STATUS_SUCCESS {
        h[36..40].copy_from_slice(&1u32.to_le_bytes());
    }
    h[48..64].fill(0);
    let mut msg = h;
    msg.extend_from_slice(&body);
    // a session's answers are signed once its key is known (SMB 2.1: HMAC-SHA256 with the session key)
    let session = u64le(&msg, 40);
    if let Some(key) = st.key {
        if session != 0 && status != STATUS_MORE_PROCESSING_REQUIRED {
            let f = u32le(&msg, 16) | 0x8;
            msg[16..20].copy_from_slice(&f.to_le_bytes());
            let mut m = <Hmac<Sha256> as Mac>::new_from_slice(&key).unwrap();
            m.update(&msg);
            let sig = m.finalize().into_bytes();
            msg[48..64].copy_from_slice(&sig[..16]);
        }
    }
    msg
}

fn negotiate() -> (u32, Vec<u8>) {
    let init = spnego_init();
    let mut b = Vec::new();
    b.extend_from_slice(&65u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // signing enabled
    b.extend_from_slice(&0x0210u16.to_le_bytes()); // SMB 2.1
    b.extend_from_slice(&0u16.to_le_bytes());
    b.extend_from_slice(&[0x5a; 16]); // server guid
    b.extend_from_slice(&0u32.to_le_bytes()); // capabilities
    for _ in 0..3 {
        b.extend_from_slice(&65536u32.to_le_bytes());
    }
    b.extend_from_slice(&filetime_now().to_le_bytes());
    b.extend_from_slice(&0u64.to_le_bytes());
    b.extend_from_slice(&128u16.to_le_bytes());
    b.extend_from_slice(&(init.len() as u16).to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&init);
    (STATUS_SUCCESS, b)
}

fn filetime_now() -> u64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    (d.as_secs() + 11_644_473_600) * 10_000_000
}

fn filetime(t: std::time::SystemTime) -> u64 {
    let d = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (d.as_secs() + 11_644_473_600) * 10_000_000 + u64::from(d.subsec_nanos() / 100)
}

// ---- DER

fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let n = content.len();
    if n < 0x80 {
        out.push(n as u8);
    } else if n < 0x100 {
        out.extend_from_slice(&[0x81, n as u8]);
    } else {
        out.extend_from_slice(&[0x82, (n >> 8) as u8, n as u8]);
    }
    out.extend_from_slice(content);
    out
}

fn spnego_init() -> Vec<u8> {
    let mech_types = der(0x30, &der(0x06, OID_NTLM));
    let init = der(0xa0, &der(0x30, &der(0xa0, &mech_types)));
    let mut inner = der(0x06, OID_SPNEGO);
    inner.extend_from_slice(&init);
    der(0x60, &inner)
}

// ---- NTLM

const NTLM_FLAGS: u32 = 0x0000_0001 // unicode
    | 0x0000_0004 // request target
    | 0x0000_0010 // sign
    | 0x0000_0200 // NTLM
    | 0x0000_8000 // always sign
    | 0x0002_0000 // target type server
    | 0x0008_0000 // extended session security
    | 0x0080_0000 // target info
    | 0x0200_0000 // version
    | 0x2000_0000 // 128 bit
    | 0x4000_0000 // key exchange
    | 0x8000_0000; // 56 bit

fn ntlm_challenge(challenge: [u8; 8]) -> Vec<u8> {
    let name = utf16("FAKE");
    let mut info = Vec::new();
    for (id, v) in [(2u16, &name), (1u16, &name)] {
        info.extend_from_slice(&id.to_le_bytes());
        info.extend_from_slice(&(v.len() as u16).to_le_bytes());
        info.extend_from_slice(v);
    }
    info.extend_from_slice(&7u16.to_le_bytes());
    info.extend_from_slice(&8u16.to_le_bytes());
    info.extend_from_slice(&filetime_now().to_le_bytes());
    info.extend_from_slice(&[0, 0, 0, 0]);
    let mut m = b"NTLMSSP\0".to_vec();
    m.extend_from_slice(&2u32.to_le_bytes());
    let name_off = 56u32;
    m.extend_from_slice(&(name.len() as u16).to_le_bytes());
    m.extend_from_slice(&(name.len() as u16).to_le_bytes());
    m.extend_from_slice(&name_off.to_le_bytes());
    m.extend_from_slice(&NTLM_FLAGS.to_le_bytes());
    m.extend_from_slice(&challenge);
    m.extend_from_slice(&[0; 8]);
    let info_off = name_off + name.len() as u32;
    m.extend_from_slice(&(info.len() as u16).to_le_bytes());
    m.extend_from_slice(&(info.len() as u16).to_le_bytes());
    m.extend_from_slice(&info_off.to_le_bytes());
    m.extend_from_slice(&[10, 0, 0x61, 0x4a, 0, 0, 0, 15]);
    m.extend_from_slice(&name);
    m.extend_from_slice(&info);
    m
}

fn hmac_md5(key: &[u8], parts: &[&[u8]]) -> [u8; 16] {
    let mut m = <Hmac<Md5> as Mac>::new_from_slice(key).unwrap();
    for p in parts {
        m.update(p);
    }
    m.finalize().into_bytes().into()
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: Vec<u8> = (0..=255).collect();
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter()
        .map(|b| {
            i = i.wrapping_add(1);
            j = j.wrapping_add(s[i as usize]);
            s.swap(i as usize, j as usize);
            b ^ s[s[i as usize].wrapping_add(s[j as usize]) as usize]
        })
        .collect()
}

fn field(m: &[u8], at: usize) -> &[u8] {
    slice(m, u32le(m, at + 4) as usize, u16le(m, at) as usize)
}

/// Checks an AUTHENTICATE message against the password; the exported session key when it matches.
fn ntlm_check(m: &[u8], challenge: &[u8; 8], conf: &Conf) -> Option<[u8; 16]> {
    if m.get(..8)? != b"NTLMSSP\0" || u32le(m, 8) != 3 {
        return None;
    }
    let nt = field(m, 20);
    let domain = from_utf16(field(m, 28));
    let user = from_utf16(field(m, 36));
    let enc_key = field(m, 52);
    if nt.len() < 16 || !user.eq_ignore_ascii_case(&conf.user) {
        return None;
    }
    let nt_hash: [u8; 16] = Md4::digest(utf16(&conf.password)).into();
    let owf = hmac_md5(&nt_hash, &[&utf16(&(user.to_uppercase() + &domain))]);
    let proof = hmac_md5(&owf, &[challenge, &nt[16..]]);
    if proof[..] != nt[..16] {
        return None;
    }
    let base = hmac_md5(&owf, &[&proof]);
    let key = if u32le(m, 60) & 0x4000_0000 != 0 && enc_key.len() == 16 { rc4(&base, enc_key).try_into().ok()? } else { base };
    Some(key)
}

fn session_setup(_req: &[u8], body: &[u8], st: &mut Session, conf: &Conf) -> (u32, Vec<u8>) {
    let blob = slice(body, (u16le(body, 12) as usize).saturating_sub(64), u16le(body, 14) as usize).to_vec();
    let reply = |flags: u16, token: Vec<u8>| {
        let mut b = Vec::new();
        b.extend_from_slice(&9u16.to_le_bytes());
        b.extend_from_slice(&flags.to_le_bytes());
        b.extend_from_slice(&72u16.to_le_bytes());
        b.extend_from_slice(&(token.len() as u16).to_le_bytes());
        b.extend_from_slice(&token);
        b
    };
    // NTLMSSP bare, as the client sends it (a server may also take it inside SPNEGO)
    if blob.starts_with(b"NTLMSSP\0") && u32le(&blob, 8) == 1 {
        st.challenge = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
        return (STATUS_MORE_PROCESSING_REQUIRED, reply(0, ntlm_challenge(st.challenge)));
    }
    if blob.starts_with(b"NTLMSSP\0") && u32le(&blob, 8) == 3 {
        return match ntlm_check(&blob, &st.challenge, conf) {
            Some(_) if conf.mode == Mode::Locked => (STATUS_ACCOUNT_LOCKED_OUT, vec![]),
            Some(key) => {
                st.key = Some(key);
                (STATUS_SUCCESS, reply(0, vec![]))
            }
            None => (STATUS_LOGON_FAILURE, vec![]),
        };
    }
    (STATUS_LOGON_FAILURE, vec![])
}

fn tree_connect(_req: &[u8], body: &[u8], st: &mut Session, conf: &Conf) -> (u32, Vec<u8>) {
    let path = from_utf16(slice(body, (u16le(body, 4) as usize).saturating_sub(64), u16le(body, 6) as usize));
    let share = path.rsplit('\\').next().unwrap_or("");
    if st.key.is_none() {
        return (STATUS_ACCESS_DENIED, vec![]);
    }
    if !share.eq_ignore_ascii_case(&conf.share) {
        return (STATUS_BAD_NETWORK_NAME, vec![]);
    }
    st.trees.insert(1, ());
    let mut b = Vec::new();
    b.extend_from_slice(&16u16.to_le_bytes());
    b.push(1); // disk
    b.push(0);
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0x001f_01ffu32.to_le_bytes());
    (STATUS_SUCCESS, b)
}

/// The path below the share, resolved like a lax server: `..` stays inside the share.
fn resolve(conf: &Conf, name: &str) -> PathBuf {
    let mut parts: Vec<&str> = Vec::new();
    for c in name.split(['\\', '/']) {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    let mut p = conf.root.clone();
    for c in parts {
        p.push(c);
    }
    p
}

fn create(_req: &[u8], body: &[u8], st: &mut Session, conf: &Conf) -> (u32, Vec<u8>) {
    let name = from_utf16(slice(body, (u16le(body, 44) as usize).saturating_sub(64), u16le(body, 46) as usize));
    let options = u32le(body, 40);
    let path = resolve(conf, &name);
    let Ok(md) = std::fs::metadata(&path) else { return (STATUS_OBJECT_NAME_NOT_FOUND, vec![]) };
    if options & 0x1 != 0 && !md.is_dir() {
        return (STATUS_NOT_A_DIRECTORY, vec![]);
    }
    if options & 0x40 != 0 && md.is_dir() {
        return (STATUS_FILE_IS_A_DIRECTORY, vec![]);
    }
    let id = st.next_id;
    st.next_id += 1;
    st.opens.insert(id, Open { path, dir: md.is_dir(), sent: 0 });
    let t = md.modified().map(filetime).unwrap_or(0);
    let mut b = Vec::new();
    b.extend_from_slice(&89u16.to_le_bytes());
    b.push(0);
    b.push(0);
    b.extend_from_slice(&1u32.to_le_bytes()); // opened
    for _ in 0..4 {
        b.extend_from_slice(&t.to_le_bytes());
    }
    b.extend_from_slice(&md.len().to_le_bytes());
    b.extend_from_slice(&md.len().to_le_bytes());
    b.extend_from_slice(&(if md.is_dir() { 0x10u32 } else { 0x80 }).to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&id.to_le_bytes());
    b.extend_from_slice(&id.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.push(0);
    (STATUS_SUCCESS, b)
}

fn close(body: &[u8], st: &mut Session) -> (u32, Vec<u8>) {
    if st.opens.remove(&u64le(body, 8)).is_none() {
        return (STATUS_FILE_CLOSED, vec![]);
    }
    let mut b = 60u16.to_le_bytes().to_vec();
    b.resize(60, 0);
    (STATUS_SUCCESS, b)
}

fn read(body: &[u8], st: &mut Session) -> (u32, Vec<u8>) {
    let len = u32le(body, 4) as usize;
    let off = u64le(body, 8) as usize;
    let Some(o) = st.opens.get(&u64le(body, 16)) else { return (STATUS_FILE_CLOSED, vec![]) };
    use std::io::{Read, Seek};
    let Ok(mut f) = std::fs::File::open(&o.path) else { return (STATUS_ACCESS_DENIED, vec![]) };
    let size = f.metadata().map(|m| m.len() as usize).unwrap_or(0);
    if off >= size {
        return (STATUS_END_OF_FILE, vec![]);
    }
    let mut part = vec![0u8; len.min(size - off)];
    if f.seek(std::io::SeekFrom::Start(off as u64)).and_then(|_| f.read_exact(&mut part)).is_err() {
        return (STATUS_ACCESS_DENIED, vec![]);
    }
    let mut b = Vec::new();
    b.extend_from_slice(&17u16.to_le_bytes());
    b.push(80);
    b.push(0);
    b.extend_from_slice(&(part.len() as u32).to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&part);
    (STATUS_SUCCESS, b)
}

fn query_directory(body: &[u8], st: &mut Session) -> (u32, Vec<u8>) {
    let class = body[2];
    let flags = body[3];
    let Some(o) = st.opens.get_mut(&u64le(body, 8)) else { return (STATUS_FILE_CLOSED, vec![]) };
    if !o.dir {
        return (STATUS_NOT_A_DIRECTORY, vec![]);
    }
    let room = u32le(body, 28) as usize;
    if flags & 0x11 != 0 {
        o.sent = 0;
    }
    // FileDirectoryInformation (1), FileFullDirectoryInformation (2), FileIdBothDirectoryInformation (37),
    // FileBothDirectoryInformation (3), FileIdFullDirectoryInformation (38): the fixed part before the name
    let fixed = match class {
        1 => 64,
        2 => 68,
        3 => 94,
        37 => 104,
        38 => 80,
        _ => return (STATUS_NOT_SUPPORTED, vec![]),
    };
    let mut entries: Vec<(String, u64, bool, u64)> = vec![(".".into(), 0, true, 0), ("..".into(), 0, true, 0)];
    let mut names: Vec<_> = std::fs::read_dir(&o.path).map(|r| r.filter_map(|e| e.ok()).collect()).unwrap_or_default();
    names.sort_by_key(|e| e.file_name());
    for e in names {
        let md = e.metadata().unwrap();
        entries.push((e.file_name().to_string_lossy().into_owned(), md.len(), md.is_dir(), md.modified().map(filetime).unwrap_or(0)));
    }
    if o.sent >= entries.len() {
        return (STATUS_NO_MORE_FILES, vec![]);
    }
    let mut out = Vec::new();
    let mut last = 0usize;
    for (name, size, dir, t) in entries.iter().skip(o.sent) {
        let pad = (8 - out.len() % 8) % 8;
        if !out.is_empty() && out.len() + pad + fixed + name.len() * 2 > room {
            break;
        }
        o.sent += 1;
        out.resize(out.len() + pad, 0);
        let start = out.len();
        if start > 0 {
            let next = (start - last) as u32;
            out[last..last + 4].copy_from_slice(&next.to_le_bytes());
        }
        last = start;
        let n = utf16(name);
        let mut e = vec![0u8; fixed];
        e[8..16].copy_from_slice(&t.to_le_bytes());
        e[16..24].copy_from_slice(&t.to_le_bytes());
        e[24..32].copy_from_slice(&t.to_le_bytes());
        e[32..40].copy_from_slice(&t.to_le_bytes());
        e[40..48].copy_from_slice(&size.to_le_bytes());
        e[48..56].copy_from_slice(&size.to_le_bytes());
        e[56..60].copy_from_slice(&(if *dir { 0x10u32 } else { 0x80 }).to_le_bytes());
        e[60..64].copy_from_slice(&(n.len() as u32).to_le_bytes());
        out.extend_from_slice(&e);
        out.extend_from_slice(&n);
    }
    let mut b = Vec::new();
    b.extend_from_slice(&9u16.to_le_bytes());
    b.extend_from_slice(&72u16.to_le_bytes());
    b.extend_from_slice(&(out.len() as u32).to_le_bytes());
    b.extend_from_slice(&out);
    (STATUS_SUCCESS, b)
}
