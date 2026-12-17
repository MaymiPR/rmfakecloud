//! apk's versions and dependency lines, as Vellum's package index writes them: `1.104.5-r1`, `19.0.1_rc2-r0`,
//! `remarkable-os>=3.28`, `!tripletap`.

use std::cmp::Ordering;

/// A version's parts: the dotted numbers, a letter after them, the `_suffix`es, and the package release (`-rN`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Parts {
    numbers: Vec<u64>,
    letter: Option<char>,
    suffixes: Vec<(i8, u64)>,
    release: u64,
}

/// How a `_suffix` sorts: the pre-releases before the release itself (0), the others after it.
fn suffix_rank(s: &str) -> Option<i8> {
    Some(match s {
        "alpha" => -4,
        "beta" => -3,
        "pre" => -2,
        "rc" => -1,
        "cvs" => 1,
        "svn" => 2,
        "git" => 3,
        "hg" => 4,
        "p" => 5,
        _ => return None,
    })
}

fn parts(v: &str) -> Parts {
    let (main, release) = match v.rsplit_once("-r") {
        Some((m, r)) if !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()) => (m, r.parse().unwrap_or(0)),
        _ => (v, 0),
    };
    let mut pieces = main.split('_');
    let head = pieces.next().unwrap_or("");
    let mut numbers = Vec::new();
    let mut letter = None;
    for n in head.split('.') {
        let digits: String = n.chars().take_while(|c| c.is_ascii_digit()).collect();
        numbers.push(digits.parse().unwrap_or(0));
        letter = n[digits.len()..].chars().next().filter(|c| c.is_ascii_lowercase());
    }
    let suffixes = pieces
        .filter_map(|s| {
            let name: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
            Some((suffix_rank(&name)?, s[name.len()..].parse().unwrap_or(0)))
        })
        .collect();
    Parts { numbers, letter, suffixes, release }
}

/// Compares two versions the way apk does for the versions Vellum publishes: number by number (a version with more
/// numbers is the later one when the others agree), then the letter, the suffixes, the release.
pub fn compare(a: &str, b: &str) -> Ordering {
    let (a, b) = (parts(a), parts(b));
    for (x, y) in a.numbers.iter().zip(&b.numbers) {
        match x.cmp(y) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    a.numbers
        .len()
        .cmp(&b.numbers.len())
        .then_with(|| a.letter.cmp(&b.letter))
        .then_with(|| {
            let n = a.suffixes.len().max(b.suffixes.len());
            (0..n)
                .map(|i| a.suffixes.get(i).copied().unwrap_or((0, 0)).cmp(&b.suffixes.get(i).copied().unwrap_or((0, 0))))
                .find(|o| o.is_ne())
                .unwrap_or(Ordering::Equal)
        })
        .then_with(|| a.release.cmp(&b.release))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Less,
    LessEq,
    Eq,
    GreaterEq,
    Greater,
    /// `~`: the version starts with the given one
    Fuzzy,
}

/// One word of a `D:` (depends) or `i:` (install if) line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dep {
    pub name: String,
    pub limit: Option<(Op, String)>,
    /// `!name`: the package must not be installed (in the versions the limit gives)
    pub not: bool,
}

impl Dep {
    pub fn parse(word: &str) -> Option<Dep> {
        let (not, rest) = match word.strip_prefix('!') {
            Some(r) => (true, r),
            None => (false, word),
        };
        let at = rest.find(['<', '>', '=', '~']).unwrap_or(rest.len());
        let (name, limit) = rest.split_at(at);
        if name.is_empty() {
            return None;
        }
        let limit = if limit.is_empty() {
            None
        } else {
            let (op, v) = [("<=", Op::LessEq), (">=", Op::GreaterEq), ("<", Op::Less), (">", Op::Greater), ("=", Op::Eq), ("~", Op::Fuzzy)]
                .iter()
                .find_map(|(s, op)| limit.strip_prefix(s).map(|v| (*op, v)))?;
            Some((op, v.to_string()))
        };
        Some(Dep { name: name.to_string(), limit, not })
    }

    /// Whether `version` meets the limit (any version does when there is none).
    pub fn allows(&self, version: &str) -> bool {
        match &self.limit {
            None => true,
            Some((op, want)) => {
                let o = compare(version, want);
                match op {
                    Op::Less => o.is_lt(),
                    Op::LessEq => o.is_le(),
                    Op::Eq => o.is_eq() || (!want.contains("-r") && compare(version.rsplit_once("-r").map_or(version, |(m, _)| m), want).is_eq()),
                    Op::GreaterEq => o.is_ge(),
                    Op::Greater => o.is_gt(),
                    Op::Fuzzy => version == want || version.starts_with(&format!("{want}.")) || version.starts_with(&format!("{want}-")) || version.starts_with(want.as_str()),
                }
            }
        }
    }

    /// The limit in words: "3.28 or later", "before 3.30".
    pub fn words(&self) -> String {
        match &self.limit {
            None => String::new(),
            Some((op, v)) => match op {
                Op::Less => format!("before {v}"),
                Op::LessEq => format!("{v} or earlier"),
                Op::Eq => v.clone(),
                Op::GreaterEq => format!("{v} or later"),
                Op::Greater => format!("after {v}"),
                Op::Fuzzy => format!("{v}.x"),
            },
        }
    }
}

pub fn deps(line: &str) -> Vec<Dep> {
    line.split_whitespace().filter_map(Dep::parse).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_sort_as_apk_sorts_them() {
        let lt = |a, b| assert_eq!(compare(a, b), Ordering::Less, "{a} < {b}");
        lt("0.3.1-r0", "0.3.3-r3");
        lt("0.3.3-r2", "0.3.3-r3");
        lt("1.9", "1.10");
        lt("1.100.0-r0", "1.104.5-r1");
        lt("3.29", "3.29.1.0");
        lt("3.29.1.0-r0", "3.30");
        lt("1.0_rc1", "1.0");
        lt("1.0", "1.0_p1");
        lt("1.0a", "1.0b");
        assert_eq!(compare("19.0.1-r1", "19.0.1-r1"), Ordering::Equal);
        assert_eq!(compare("1.0", "1.0-r0"), Ordering::Equal);
    }

    #[test]
    fn dependency_words_are_read() {
        assert_eq!(Dep::parse("remarkable-os>=3.28"), Some(Dep { name: "remarkable-os".into(), limit: Some((Op::GreaterEq, "3.28".into())), not: false }));
        assert_eq!(Dep::parse("!tripletap"), Some(Dep { name: "tripletap".into(), limit: None, not: true }));
        assert_eq!(Dep::parse("/bin/sh").unwrap().name, "/bin/sh");
        assert_eq!(Dep::parse("!qt-resource-rebuilder<18.0.0").unwrap().limit, Some((Op::Less, "18.0.0".into())));
        assert_eq!(Dep::parse("!"), None);
        let d = Dep::parse("xovi-extensions=19.0.1-r1").unwrap();
        assert!(d.allows("19.0.1-r1") && !d.allows("19.0.1-r2"));
        assert!(Dep::parse("remarkable-os<3.30").unwrap().allows("3.29.1.0-r0"));
        assert!(!Dep::parse("remarkable-os<3.29").unwrap().allows("3.29.1.0-r0"));
        assert!(Dep::parse("xovi=0.3.3").unwrap().allows("0.3.3-r3"));
    }
}
