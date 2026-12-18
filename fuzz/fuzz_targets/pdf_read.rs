//! A PDF of any content is opened and its pages' text and sizes read, without a panic, an abort or an allocation out
//! of proportion to its size.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = rmconvert::pdf::read_pdf(data, true);
});
