//! The strokes of a `.rm` page of any content are read, moved and erased without a panic, an abort or an allocation
//! out of proportion to its size.
#![no_main]

use libfuzzer_sys::fuzz_target;
use rmconvert::carry;

fuzz_target!(|data: &[u8]| {
    let author = uuid::Uuid::from_u128(1);
    let _ = carry::without_ink(data, author);
    let _ = carry::back(data, data, (1404.0, 1872.0), author);
});
