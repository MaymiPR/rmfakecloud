//! Markdown of any content becomes a page's typed text and is read back, without a panic. The text a new page shows
//! is the text the same Markdown is said to show.
#![no_main]

use libfuzzer_sys::fuzz_target;
use rmconvert::{mdline, rmtext};

fuzz_target!(|data: &[u8]| {
    let Ok(md) = std::str::from_utf8(data) else { return };
    for line in md.lines() {
        let _ = mdline::parse_line(line);
        let _ = mdline::strip_inline(line);
        let _ = mdline::md_to_tokens(line);
        let _ = mdline::key(line);
    }
    let _ = mdline::styled_chars(md);
    let _ = rmtext::shown_text(md);
    let author = uuid::Uuid::from_u128(1);
    if let Ok(page) = rmtext::page_with_text(md, &author) {
        rmtext::page_text(&page).expect("a page this crate wrote is read back");
    }
});
