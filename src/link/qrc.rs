//! The Qt resources compiled into a program (rcc, format 2 and 3): the files of a resource tree, found in the
//! program's bytes without its symbols. Fetch fonts reads the reMarkable interface's fonts this way; the program
//! itself is never kept.
//!
//! rcc writes three arrays for each set of resources. The names: for each name its length in UTF-16 units (u16), its
//! hash (u32) and the name in UTF-16, all big-endian. The tree: one node of 22 bytes for each entry, the root first:
//! the name's offset (u32), flags (u16), then for a folder its number of children and the index of the first (u32,
//! u32), for a file its territory and language (u16, u16) and the offset of its data (u32), then the time it was
//! changed (u64). The data: for each file its length (u32) and its bytes, zstd- or zlib-compressed when the flags say
//! so. The arrays are found by what they hold: names whose hash is right, a tree whose every name is one of them, and
//! data whose lengths chain from one file to the next.

use std::collections::HashSet;
use std::io::Read;

const NODE: usize = 22;
const COMPRESSED_ZLIB: u16 = 1;
const DIRECTORY: u16 = 2;
const COMPRESSED_ZSTD: u16 = 4;
/// The most nodes a tree is read for, and the largest file unpacked.
const MOST_NODES: usize = 200_000;
const LARGEST_FILE: usize = 64 << 20;
/// Most files taken from one program, and most bytes of them unpacked in all.
const MOST_FILES: usize = 256;
const MOST_UNPACKED: usize = 256 << 20;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// Qt's hash of a resource name (`qt_hash`).
pub fn qt_hash(name: &str) -> u32 {
    let mut h: u32 = 0;
    for c in name.encode_utf16() {
        h = (h << 4).wrapping_add(u32::from(c));
        h ^= (h & 0xf000_0000) >> 23;
        h &= 0x0fff_ffff;
    }
    h
}

/// The name written at `at`, when one is there: printable, and with its hash right.
fn name_at(b: &[u8], at: usize) -> Option<(String, usize)> {
    let len = usize::from(u16_at(b, at)?);
    if len == 0 || len > 255 {
        return None;
    }
    let hash = u32_at(b, at + 2)?;
    let raw = b.get(at + 6..at + 6 + 2 * len)?;
    let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
    if units.iter().any(|&u| !(0x20..0xfffe).contains(&u) || u == u16::from(b'/')) {
        return None;
    }
    let name = String::from_utf16(&units).ok()?;
    (qt_hash(&name) == hash).then_some((name, 6 + 2 * len))
}

/// The starts of the name arrays: a name followed at once by another, with none just before.
fn name_arrays(b: &[u8]) -> (Vec<usize>, HashSet<usize>) {
    let mut valid = HashSet::new();
    let mut follows = HashSet::new();
    let mut at = 0;
    while at + 8 <= b.len() {
        // a name starts with a length below 256: its first byte is 0
        if b[at] == 0 && b[at + 1] != 0 {
            if let Some((_, size)) = name_at(b, at) {
                valid.insert(at);
                follows.insert(at + size);
            }
        }
        at += 1;
    }
    let mut starts: Vec<usize> = valid.iter().copied().filter(|a| !follows.contains(a)).collect();
    // an array has at least two names one after the other
    starts.retain(|&a| name_at(b, a).is_some_and(|(_, size)| valid.contains(&(a + size))));
    starts.sort_unstable();
    (starts, valid)
}

/// The roots of the trees: a folder named at offset 0 whose first child is node 1.
fn trees(b: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    let pattern = [0u8, 0, 0, 0, 0, 2];
    let mut at = 0;
    while let Some(i) = b.get(at..).and_then(|rest| rest.windows(6).position(|w| w == pattern)) {
        let t = at + i;
        if u32_at(b, t + 6).is_some_and(|n| n > 0 && (n as usize) < MOST_NODES) && u32_at(b, t + 10) == Some(1) && u64_at(b, t + 14) == Some(0) {
            out.push(t);
        }
        at = t + 1;
    }
    out
}

struct File {
    path: String,
    flags: u16,
    data: u32,
}

/// The files of the tree at `t` with its names at `n`, or None when a node does not fit.
fn walk(b: &[u8], t: usize, n: usize, valid: &HashSet<usize>) -> Option<Vec<File>> {
    let mut files = Vec::new();
    let mut seen = 1usize;
    // folders to read: the index of the first child, how many, the path so far
    let mut todo = vec![(u32_at(b, t + 10)? as usize, u32_at(b, t + 6)? as usize, String::new())];
    while let Some((first, count, path)) = todo.pop() {
        seen += count;
        if first == 0 || seen > MOST_NODES {
            return None;
        }
        for i in first..first + count {
            let node = t + i * NODE;
            let name_off = n.checked_add(u32_at(b, node)? as usize)?;
            if !valid.contains(&name_off) {
                return None;
            }
            let (name, _) = name_at(b, name_off)?;
            let flags = u16_at(b, node + 4)?;
            let full = format!("{path}/{name}");
            if flags & DIRECTORY != 0 {
                let (children, child) = (u32_at(b, node + 6)? as usize, u32_at(b, node + 10)? as usize);
                if child <= i {
                    return None;
                }
                todo.push((child, children, full));
            } else {
                files.push(File { path: full, flags, data: u32_at(b, node + 10)? });
            }
        }
    }
    Some(files)
}

/// Where the data array starts: each file's length leads to the next file's data.
fn data_base(b: &[u8], files: &[File]) -> Option<usize> {
    let mut offsets: Vec<usize> = files.iter().map(|f| f.data as usize).collect();
    offsets.sort_unstable();
    offsets.dedup();
    let (&o0, rest) = offsets.split_first()?;
    let chains = |base: usize| {
        offsets.windows(2).all(|w| u32_at(b, base + w[0]).is_some_and(|len| len as usize + 4 == w[1] - w[0]))
            && offsets.last().is_some_and(|&l| u32_at(b, base + l).is_some_and(|len| base + l + 4 + len as usize <= b.len()))
    };
    if rest.is_empty() {
        return None;
    }
    let want = u32::try_from(rest[0] - o0 - 4).ok()?.to_be_bytes();
    let mut at = 0;
    while let Some(i) = b.get(at..).and_then(|r| r.windows(4).position(|w| w == want)) {
        let found = at + i;
        if let Some(base) = found.checked_sub(o0) {
            if chains(base) {
                return Some(base);
            }
        }
        at = found + 1;
    }
    None
}

fn unpack(raw: &[u8], flags: u16) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    if flags & COMPRESSED_ZSTD != 0 {
        let decoder = ruzstd::decoding::StreamingDecoder::new(raw).map_err(|e| format!("zstd: {e}"))?;
        decoder.take(LARGEST_FILE as u64 + 1).read_to_end(&mut out).map_err(|e| format!("zstd: {e}"))?;
    } else if flags & COMPRESSED_ZLIB != 0 {
        let stream = raw.get(4..).ok_or("zlib: too short")?;
        flate2::read::ZlibDecoder::new(stream).take(LARGEST_FILE as u64 + 1).read_to_end(&mut out).map_err(|e| format!("zlib: {e}"))?;
    } else {
        out = raw.to_vec();
    }
    if out.len() > LARGEST_FILE {
        return Err("larger than a font file is".into());
    }
    Ok(out)
}

/// The files compiled into `program` whose path `want` takes, unpacked: (path, bytes). An error when no resource tree
/// is found, so a program laid out otherwise is refused rather than read wrongly.
pub fn files(program: &[u8], mut want: impl FnMut(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>, String> {
    let (names, valid) = name_arrays(program);
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut unpacked = 0usize;
    let mut taken = std::collections::HashSet::new();
    let mut found = false;
    for t in trees(program) {
        let Some((files, _)) = names.iter().find_map(|&n| walk(program, t, n, &valid).filter(|f| !f.is_empty()).map(|f| (f, n))) else {
            continue;
        };
        found = true;
        let wanted: Vec<&File> = files.iter().filter(|f| !taken.contains(&f.path) && want(&f.path)).collect();
        if wanted.is_empty() {
            continue;
        }
        let base = data_base(program, &files).ok_or("the resources' data was not found where their tree says")?;
        for f in wanted {
            let at = base + f.data as usize;
            let len = u32_at(program, at).ok_or("a resource runs past the program's end")? as usize;
            let raw = program.get(at + 4..at + 4 + len).ok_or("a resource runs past the program's end")?;
            if out.len() == MOST_FILES {
                return Err(format!("the program holds more than {MOST_FILES} of the files asked for"));
            }
            let data = unpack(raw, f.flags)?;
            unpacked += data.len();
            if unpacked > MOST_UNPACKED {
                return Err("the files asked for are larger in all than a program's fonts are".into());
            }
            taken.insert(f.path.clone());
            out.push((f.path.clone(), data));
        }
    }
    if !found {
        return Err("no Qt resources were found in the program: its layout is not one this server reads".into());
    }
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A made-up program: bytes around one resource set, as rcc lays it out.
    pub fn program(entries: &[(&str, &[u8], u16)]) -> Vec<u8> {
        // names: the folder, then each file
        let mut names = Vec::new();
        let name_off = |names: &mut Vec<u8>, s: &str| {
            let at = names.len() as u32;
            let units: Vec<u16> = s.encode_utf16().collect();
            names.extend((units.len() as u16).to_be_bytes());
            names.extend(qt_hash(s).to_be_bytes());
            for u in units {
                names.extend(u.to_be_bytes());
            }
            at
        };
        let folder = name_off(&mut names, "fonts");
        let mut data = Vec::new();
        let mut nodes = Vec::new();
        // root, then the folder, then its files
        let node = |name: u32, flags: u16, a: u32, b: u32| {
            let mut n = Vec::new();
            n.extend(name.to_be_bytes());
            n.extend(flags.to_be_bytes());
            n.extend(a.to_be_bytes());
            n.extend(b.to_be_bytes());
            n.extend(0u64.to_be_bytes());
            n
        };
        nodes.extend(node(0, DIRECTORY, 1, 1));
        nodes.extend(node(folder, DIRECTORY, entries.len() as u32, 2));
        for (name, bytes, flags) in entries {
            let at = name_off(&mut names, name);
            let stored = match *flags {
                COMPRESSED_ZSTD => ruzstd::encoding::compress_to_vec(*bytes, ruzstd::encoding::CompressionLevel::Fastest),
                _ => bytes.to_vec(),
            };
            let off = data.len() as u32;
            data.extend((stored.len() as u32).to_be_bytes());
            data.extend(stored);
            // territory and language 0, then the data's offset
            nodes.extend(node(at, *flags, 0, off));
        }
        let mut out = b"\x7fELF made up, not a program".to_vec();
        out.extend([0xaa; 37]);
        out.extend(&data);
        out.extend([0x55; 11]);
        out.extend(&names);
        out.extend([0x33; 5]);
        out.extend(&nodes);
        out.extend([0x11; 19]);
        out
    }

    #[test]
    fn the_files_of_a_resource_tree_are_found_and_unpacked() {
        assert_eq!(qt_hash(""), 0);
        let font: Vec<u8> = (0..4000u32).map(|i| (i * 7 % 251) as u8).collect();
        let prog = program(&[("Made Up Sans.ttf", &font, COMPRESSED_ZSTD), ("readme.txt", b"not a font", 0), ("Other.otf", b"plain", 0)]);
        let got = files(&prog, |p| p.ends_with(".ttf") || p.ends_with(".otf")).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].0, "/fonts/Made Up Sans.ttf");
        assert_eq!(got[0].1, font);
        assert_eq!((got[1].0.as_str(), got[1].1.as_slice()), ("/fonts/Other.otf", b"plain".as_slice()));
    }

    #[test]
    fn a_program_s_files_are_taken_once_and_up_to_a_limit() {
        // a name asked for twice is unpacked once
        let mut asked = 0;
        let prog = program(&[("A.ttf", b"one", 0), ("B.ttf", b"two", 0)]);
        let got = files(&prog, |_| {
            asked += 1;
            true
        })
        .unwrap();
        assert_eq!((got.len(), asked), (2, 2));
        let names: Vec<String> = (0..=MOST_FILES).map(|i| format!("F{i}.ttf")).collect();
        let entries: Vec<(&str, &[u8], u16)> = names.iter().map(|n| (n.as_str(), &b"x"[..], 0)).collect();
        assert!(files(&program(&entries), |_| true).unwrap_err().contains("more than"));
        assert_eq!(files(&program(&entries[..MOST_FILES]), |_| true).unwrap().len(), MOST_FILES);
    }

    #[test]
    fn a_program_without_resources_is_refused() {
        assert!(files(&[0u8; 4096], |_| true).unwrap_err().contains("not one this server reads"));
        // a tree whose data cannot be found
        let mut prog = program(&[("A.ttf", b"one", 0), ("B.ttf", b"two two", 0)]);
        let at = prog.windows(3).position(|w| w == b"one").unwrap();
        prog[at - 4..at].copy_from_slice(&9999u32.to_be_bytes());
        assert!(files(&prog, |_| true).is_err());
    }
}
