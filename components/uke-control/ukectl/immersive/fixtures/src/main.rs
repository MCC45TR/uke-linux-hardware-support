// SPDX-License-Identifier: MIT
// Host test helper. Insert T.35 metadata before each AV1 frame.
use dolby_vision::rpu::{dovi_rpu::DoviRpu, generate::GenerateConfig};
use std::fs;

fn main() {
    let rpu = DoviRpu::profile81_config(&GenerateConfig::default()).unwrap();
    let mut meta = vec![4];
    meta.extend(rpu.write_av1_rpu_metadata_obu_t35_complete().unwrap());
    meta.push(0x80);
    let base = fs::read("base.obu").unwrap();
    let mut output = Vec::new();
    let mut i = 0;
    while i < base.len() {
        let start = i;
        let header = base[i];
        assert_eq!(header & 7, 2);
        i += 1;
        for shift in (0..56).step_by(7) {
            let byte = base[i];
            i += 1;
            // Accumulate size after consuming the LEB128 header.
            if byte & 128 == 0 {
                let size = base[start + 1..i]
                    .iter()
                    .rev()
                    .fold(0usize, |v, b| (v << 7) | usize::from(b & 127));
                i += size;
                break;
            }
            assert!(shift < 49);
        }
        if header >> 3 == 6 {
            output.push(42);
            let mut size = meta.len();
            while size >= 128 {
                output.push((size as u8) | 128);
                size >>= 7;
            }
            output.push(size as u8);
            output.extend_from_slice(&meta);
        }
        output.extend_from_slice(&base[start..i]);
    }
    fs::write("dv.obu", output).unwrap();
}
