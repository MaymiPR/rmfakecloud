//! An `.rmdoc` archive of any content is unpacked and its document looked up, without a panic, an abort or an
//! allocation out of proportion to its size.
#![no_main]

use libfuzzer_sys::fuzz_target;
use rmconvert::switch;

fuzz_target!(|data: &[u8]| {
    let Ok(files) = switch::from_rmdoc(data) else { return };
    let Ok(id) = switch::id_of(&files) else { return };
    let _ = switch::form_of(&files, &id);
    let _ = switch::order_of(&files, &id);
});
