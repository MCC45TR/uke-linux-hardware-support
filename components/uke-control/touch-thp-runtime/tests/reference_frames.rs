// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write as _;
use std::io::Write as _;
use std::process::{Command, Stdio};

use uke_touch_thp::core::TouchCore;
use uke_touch_thp::daemon::Contacts;
use uke_touch_thp::geometry::Geometry;
use uke_touch_thp::packet::{Frame, NODE_COUNT};

fn add_peak(
    matrix: &mut [i32; NODE_COUNT],
    center_row: usize,
    center_column: usize,
    strength: i32,
) {
    for (index, value) in matrix.iter_mut().enumerate() {
        let distance = (index / 60).abs_diff(center_row) + (index % 60).abs_diff(center_column);
        let sample = strength - distance as i32 * 145;
        if sample > 55 {
            *value = (*value).max(sample);
        }
    }
}

#[test]
#[ignore = "requires a native executable built from the retained NT36532 reference"]
fn retains_native_multiframe_coordinates_tracking_and_refusal_to_publish_palms() {
    let reference = std::env::var_os("UKE_THP_REFERENCE").expect("retained reference executable");
    let geometry = Geometry {
        width: 32_000,
        height: 21_360,
        rows: std::array::from_fn(|row| 12 + row as i32 * 53),
        columns: std::array::from_fn(|column| 18 + column as i32 * 53),
    };
    let mut core = TouchCore::new(&geometry);
    let mut child = Command::new(reference)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut reference_input = child.stdin.take().unwrap();
    let mut original_rows = Vec::new();
    for index in 0..88 {
        let counter = if index == 7 { 6 } else { index };
        let mut frame = Frame {
            matrix: [0; NODE_COUNT],
            counter,
            scan_mode: if index % 2 == 0 { 2 } else { 4 },
        };
        let reset = matches!(index, 0 | 68);
        match index {
            1..=11 => add_peak(&mut frame.matrix, 0, (index / 2) as usize, 620),
            12..=16 => (),
            17..=31 => {
                let movement = (index - 17) as usize;
                let center = 14 + movement / 4;
                add_peak(&mut frame.matrix, 17, center, 670 + i32::from(index % 3) * 20);
                add_peak(&mut frame.matrix, 17, center + 5, 725);
                add_peak(&mut frame.matrix, 17, center + 11, 635 - i32::from(index % 4) * 20);
                for column in center..center + 11 {
                    frame.matrix[17 * 60 + column] = frame.matrix[17 * 60 + column].max(155);
                }
                if index >= 23 {
                    add_peak(&mut frame.matrix, 29, 38 + movement / 5, 475);
                }
            }
            32..=37 => {
                for row in 15..25 {
                    for column in 19..29 {
                        frame.matrix[row * 60 + column] = 505 + (row + column) as i32;
                    }
                }
                frame.matrix[20 * 60 + 24] = 820;
            }
            38..=50 => (),
            51..=67 => {
                let offset = (index - 51) as usize;
                add_peak(&mut frame.matrix, 36 + (offset % 4), 53 + (offset % 7), 720);
                add_peak(&mut frame.matrix, 8, 10 + offset / 2, 520);
                frame.matrix[6 * 60 + 12] = 101;
            }
            69..=80 => frame.matrix.fill(i32::from(index - 68) * 6),
            81..=86 => {
                for (node, value) in frame.matrix.iter_mut().enumerate() {
                    *value = 65 + ((node * 13 + usize::from(index) * 17) % 83) as i32;
                }
                add_peak(&mut frame.matrix, 10, 10, 850);
                add_peak(&mut frame.matrix, 20, 20, 680);
                add_peak(&mut frame.matrix, 30, 30, 480);
            }
            _ => (),
        }
        let reference_counter = if reset { -i32::from(counter) - 1 } else { i32::from(counter) };
        let mut record = format!("{reference_counter} {}", frame.scan_mode);
        for value in frame.matrix {
            write!(record, " {value}").unwrap();
        }
        writeln!(reference_input, "{record}").unwrap();
        if reset {
            core.reset_from(&frame);
        }
        let slots = core.process(&frame);
        let mut row = slots.len().to_string();
        for slot in slots {
            write!(row, " {} {} {} {}", slot.number, slot.tracking_id, slot.x, slot.y).unwrap();
        }
        original_rows.push(row);
    }
    drop(reference_input);
    let expected = child.wait_with_output().unwrap();
    assert!(expected.status.success());
    let reference_text = String::from_utf8(expected.stdout).unwrap();
    let reference_rows: Vec<_> = reference_text.lines().collect();
    assert_eq!(reference_rows.len(), original_rows.len());
    assert!(reference_rows[1..12].iter().any(|row| *row != "0"));
    assert!(reference_rows[32..38].iter().all(|row| *row == "0"));
    for (index, (actual, expected)) in original_rows.iter().zip(reference_rows).enumerate() {
        assert_eq!(actual, expected, "NT36532 fixture frame {index}");
    }
}
