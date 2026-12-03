#![no_main]
//! Frame parser and reassembly on arbitrary transport bytes.

use libfuzzer_sys::fuzz_target;
use linauto_protocol::frame::{Assembler, FrameDecoder};

fuzz_target!(|data: &[u8]| {
    let mut dec = FrameDecoder::new();
    let mut asm = Assembler::new(1 << 16);
    for chunk in data.chunks(97) {
        dec.push(chunk);
        while let Some(f) = dec.next_frame() {
            let pos = f.position();
            let _ = asm.push(f.channel, pos, f.body);
        }
    }
});
