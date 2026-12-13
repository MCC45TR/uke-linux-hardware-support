// SPDX-License-Identifier: MIT
#[derive(Default, Clone, Copy)]
struct Slot {
    id: Option<i32>,
    x: i32,
    y: i32,
}

#[derive(Default)]
pub(super) struct Reader {
    bounds: [i32; 4],
    slot: usize,
    slots: [Slot; 16],
    last: [Slot; 16],
}

impl Reader {
    pub(super) fn configure(&mut self, data: &[u8]) -> Result<(), &'static str> {
        if data.len() != 16 {
            return Err("invalid ABS ranges");
        }
        for (v, b) in self.bounds.iter_mut().zip(data.chunks_exact(4)) {
            *v = i32::from_le_bytes(b.try_into().unwrap());
        }
        if self.bounds.chunks_exact(2).any(|r| r[0] >= r[1]) {
            return Err("empty ABS range");
        }
        Ok(())
    }

    fn frame(&mut self) -> Vec<u8> {
        let mut frame = Vec::new();
        let norm = |x: i32, i: usize| {
            let (lo, hi) = (i64::from(self.bounds[i]), i64::from(self.bounds[i + 1]));
            (((i64::from(x).clamp(lo, hi) - lo) * 65535) / (hi - lo)) as u16
        };
        for (now, old) in self.slots.iter().zip(self.last) {
            let mut push = |id: i32, s: Slot, phase: u8| {
                frame.extend_from_slice(&id.to_le_bytes());
                frame.extend_from_slice(&norm(s.x, 0).to_le_bytes());
                frame.extend_from_slice(&norm(s.y, 2).to_le_bytes());
                frame.push(phase);
            };
            if let Some(id) = old.id
                && now.id != old.id
            {
                push(id, old, 3);
            }
            if let Some(id) = now.id {
                push(
                    id,
                    *now,
                    if old.id != now.id {
                        1
                    } else if now.x != old.x || now.y != old.y {
                        2
                    } else {
                        0
                    },
                );
            }
        }
        self.last = self.slots;
        frame
    }

    pub(super) fn read(&mut self, data: &[u8]) -> Result<Vec<Vec<u8>>, &'static str> {
        if !data.len().is_multiple_of(24) {
            return Err("short input_event");
        }
        let mut frames = Vec::new();
        for e in data.chunks_exact(24) {
            let kind = u16::from_le_bytes([e[16], e[17]]);
            let code = u16::from_le_bytes([e[18], e[19]]);
            let value = i32::from_le_bytes(e[20..].try_into().unwrap());
            match (kind, code) {
                (0, 3) => return Err("touch synchronization lost"),
                (0, 0) => {
                    let frame = self.frame();
                    if !frame.is_empty() {
                        frames.push(frame);
                    }
                }
                (3, 47) if (0..16).contains(&value) => self.slot = value as usize,
                (3, 47) => return Err("invalid multitouch slot"),
                (3, 53) => self.slots[self.slot].x = value,
                (3, 54) => self.slots[self.slot].y = value,
                (3, 57) => self.slots[self.slot].id = (value >= 0).then_some(value),
                _ => (),
            }
        }
        Ok(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(kind: u16, code: u16, value: i32) -> [u8; 24] {
        let mut e = [0; 24];
        e[16..18].copy_from_slice(&kind.to_le_bytes());
        e[18..20].copy_from_slice(&code.to_le_bytes());
        e[20..].copy_from_slice(&value.to_le_bytes());
        e
    }
    #[test]
    fn every_nt36532_axis_step_survives_the_broker_packet() {
        let mut reader = Reader { bounds: [0, 31999, 0, 21359], ..Default::default() };
        reader.slots[0].id = Some(3);
        for (axis, max) in [(0,31999),(1,21359)] {
            let mut prev = None;
            for step in 0..=max {
                if axis == 0 { reader.slots[0].x = step; } else { reader.slots[0].y = step; }
                let frame = reader.frame();
                let offset = 4 + axis * 2;
                let coord = u16::from_le_bytes([frame[offset], frame[offset+1]]);
                assert!(prev.is_none_or(|v| coord > v));
                prev = Some(coord);
            }
            assert_eq!(prev,Some(65535));
        }
    }

    #[test]
    fn preserves_slots_across_packets_and_releases() {
        let mut r = Reader {
            bounds: [0, 3200, 0, 2136],
            ..Default::default()
        };
        assert!(r.read(&event(3, 57, 42)).unwrap().is_empty());
        let f = r
            .read(
                &[
                    event(3, 53, 3200),
                    event(3, 47, 1),
                    event(3, 57, 66),
                    event(0, 0, 0),
                ]
                .concat(),
            )
            .unwrap();
        assert_eq!(&f[0][4..9], &[255, 255, 0, 0, 1]);
        assert_eq!(f[0][17], 1);
        let f = r
            .read(&[event(3, 57, -1), event(0, 0, 0)].concat())
            .unwrap();
        assert_eq!((f[0][8], f[0][17]), (0, 3));
        assert!(r.read(&event(0, 3, 0)).is_err());
        assert!(r.read(&event(3, 47, -1)).is_err());
    }
}
