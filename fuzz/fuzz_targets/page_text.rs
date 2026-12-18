//! A `.rm` page of any content is read, its typed text taken and changed, and written back, without a panic, an abort
//! or an allocation out of proportion to its size. A page that parses is written back byte for byte.
#![no_main]

use libfuzzer_sys::fuzz_target;
use rmconvert::rmtext::{self, RmFile};

const AUTHOR: &str = "00000000-0000-4000-8000-000000000001";

fuzz_target!(|data: &[u8]| {
    let _ = rmtext::page_text(data);
    let _ = rmtext::apart_ids(data, AUTHOR, 0, None);
    let _ = rmtext::without_ours(data, AUTHOR, 0, true);
    let Ok(mut file) = RmFile::parse(data) else { return };
    assert_eq!(file.to_bytes(), data, "a page that parses is written back as it was");
    let _ = file.text();
    let _ = file.authors();
    let _ = file.max_clock();
    let author = uuid::Uuid::parse_str(AUTHOR).expect("a uuid");
    let _ = rmtext::apply_text(&mut file, "# A\n\n- b\n- **c**\n", &author);
    let _ = file.to_bytes();
});
