//! The regular files of a tar stream (ustar, with GNU long names as the tablet's tar writes them), by name.
//! Folders, links and other entries are skipped; a stream that is cut short or malformed ends the list where it
//! breaks.

pub fn files(data: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut at = 0;
    // the name a GNU long-name entry gave the next header
    let mut long: Option<String> = None;
    while at + 512 <= data.len() {
        let header = &data[at..at + 512];
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let field = |from: usize, to: usize| {
            let f = &header[from..to];
            let end = f.iter().position(|b| *b == 0).unwrap_or(f.len());
            String::from_utf8_lossy(&f[..end]).into_owned()
        };
        let Ok(size) = usize::from_str_radix(field(124, 136).trim(), 8) else { break };
        let kind = header[156];
        let prefix = if &header[257..262] == b"ustar" { field(345, 500) } else { String::new() };
        let body = at + 512;
        if body + size > data.len() {
            break;
        }
        if kind == b'L' {
            let d = &data[body..body + size];
            long = Some(String::from_utf8_lossy(&d[..d.iter().position(|b| *b == 0).unwrap_or(d.len())]).into_owned());
            at = body + size.div_ceil(512) * 512;
            continue;
        }
        let name = match long.take() {
            Some(n) => n,
            None if prefix.is_empty() => field(0, 100),
            None => format!("{prefix}/{}", field(0, 100)),
        };
        if kind == b'0' || kind == 0 {
            out.push((name.trim_start_matches("./").to_string(), data[body..body + size].to_vec()));
        }
        at = body + size.div_ceil(512) * 512;
    }
    out
}

#[cfg(test)]
pub mod tests {
    /// A ustar header and body, as BusyBox writes them.
    pub fn entry(name: &str, kind: u8, body: &[u8]) -> Vec<u8> {
        let mut h = vec![0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..107].copy_from_slice(b"0000644");
        h[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
        h[156] = kind;
        h[257..263].copy_from_slice(b"ustar\0");
        h[148..156].copy_from_slice(b"        ");
        let sum: u32 = h.iter().map(|b| *b as u32).sum();
        h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        let mut out = h;
        out.extend_from_slice(body);
        out.resize(out.len().div_ceil(512) * 512, 0);
        out
    }

    #[test]
    fn the_files_of_a_tar_stream_are_read() {
        let mut t = entry("./Lines.template", b'0', b"{\"a\":1}");
        t.extend(entry("sub", b'5', b""));
        t.extend(entry("Grid.template", b'0', &[7u8; 700]));
        t.extend(vec![0u8; 1024]);
        let files = super::files(&t);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0], ("Lines.template".to_string(), b"{\"a\":1}".to_vec()));
        assert_eq!(files[1].0, "Grid.template");
        assert_eq!(files[1].1.len(), 700);
        // cut short: what came before is kept
        assert_eq!(super::files(&t[..600]).len(), 1);
        assert!(super::files(b"not a tar").is_empty());
    }
}
