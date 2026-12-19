#![no_main]
//! Opens arbitrary bytes as a .kphoto: the container's reader, then the KDM state its content holds.

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = kition_photo_format::read(data);
    let _ = kdm_model::kphoto::open(data);
});
