// SPDX-License-Identifier: MIT
//! Mono speech front end for the fitted AUX0..3 array, at 48 kHz.
//! Estimate relative arrival times, never infer angles from an unmeasured geometry.
use std::ffi::{c_char, c_ulong, c_void};
use std::ptr::null_mut;
const WINDOW: usize = 960;
const DELAY: usize = 64;
const MASK: usize = 2047;

struct Array {
    ring: [[f32; MASK + 1]; 4],
    pos: usize,
    remaining: usize,
    old: [Option<usize>; 3],
    next: [Option<usize>; 3],
    noise: f32,
    noisy: bool,
    attenuation: f32,
    smooth: [f32; 4],
    voice: [[f32; MASK + 1]; 4],
}
impl Default for Array {
    fn default() -> Self {
        Self {
            ring: [[0.; MASK + 1]; 4],
            voice: [[0.; MASK + 1]; 4],
            pos: 0,
            remaining: WINDOW + 2 * DELAY,
            old: [None; 3],
            next: [None; 3],
            noise: 0.,
            noisy: false,
            attenuation: 1.,
            smooth: [0.; 4],
        }
    }
}
impl Array {
    // Compare a speech-band difference signal to suppress DC and slow drift.
    fn score(&self, mic: usize, delay: usize) -> f32 {
        let (mut xx, mut yy, mut xy) = (0., 0., 0.);
        for k in (0..WINDOW).step_by(6) {
            let t = self.pos + 2048 - 1 - k;
            let x = self.voice[0][(t - DELAY) & MASK];
            let y = self.voice[mic][(t - delay) & MASK];
            xx += x * x;
            yy += y * y;
            xy += x * y;
        }
        if xx < 1e-8 || yy < 0.0625 * xx || yy > 16. * xx {
            return 0.;
        }
        xy / (xx * yy).sqrt()
    }
    fn update(&mut self) {
        self.old = self.next;
        let mut level = 0.;
        for k in 0..WINDOW {
            let x = self.ring[0][(self.pos + 2047 - k) & MASK];
            level += x * x;
        }
        let rms = (level / WINDOW as f32).sqrt();
        let mut coherent = 0;
        for i in 0..3 {
            let mut best = if self.noisy { 0.64 } else { 0.5 };
            let mut offset = None;
            if rms > 0.0001 {
                for d in 0..=2 * DELAY {
                    let score = self.score(i + 1, d);
                    if score > best {
                        best = score;
                        offset = Some(d);
                    }
                }
                if offset.is_some() {
                    coherent += 1;
                }
            }
            self.next[i] = offset;
        }
        // Estimate diffuse background only when there is no coherent talker.
        // Hysteresis avoids abrupt profile changes near the noise threshold.
        if coherent == 0 {
            self.noise += (rms - self.noise) * if rms < self.noise { 0.12 } else { 0.035 };
        }
        if self.noise > 0.009 {
            self.noisy = true;
        }
        if self.noise < 0.004 {
            self.noisy = false;
        }
        self.remaining = WINDOW;
    }
    fn mix(&self, offsets: [Option<usize>; 3]) -> f32 {
        let mut sum = self.ring[0][(self.pos + 2048 - DELAY) & MASK];
        let mut n = 1.;
        for (i, offset) in offsets.into_iter().enumerate() {
            if let Some(d) = offset {
                sum += self.ring[i + 1][(self.pos + 2048 - d) & MASK];
                n += 1.;
            }
        }
        sum / n
    }
    fn sample(&mut self, frame: [f32; 4]) -> f32 {
        for (i, x) in frame.into_iter().enumerate() {
            let x = if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
            let prev = self.smooth[i];
            self.smooth[i] += 0.32 * (x - prev);
            self.voice[i][self.pos] = self.smooth[i] - prev;
            self.ring[i][self.pos] = x;
        }
        let gain = if self.noisy && self.next == [None; 3] {
            0.55
        } else {
            1.
        };
        self.attenuation += (gain - self.attenuation) * 0.003;
        let y = self.mix(self.next);
        let fade = (self.remaining as f32 / WINDOW as f32).min(1.);
        let out = (y + (self.mix(self.old) - y) * fade) * self.attenuation;
        self.pos = (self.pos + 1) & MASK;
        self.remaining -= 1;
        if self.remaining == 0 {
            self.update();
        }
        out.clamp(-1., 1.)
    }
}

// LADSPA 1.1 C ABI. No allocation or locks during processing.
struct Instance {
    ports: [*mut f32; 5],
    array: Array,
}
#[repr(C)]
struct Descriptor {
    id: c_ulong,
    label: *const c_char,
    properties: i32,
    name: *const c_char,
    maker: *const c_char,
    license: *const c_char,
    count: c_ulong,
    kinds: *const i32,
    names: *const *const c_char,
    hints: *const [i32; 3],
    data: *mut c_void,
    instantiate: extern "C" fn(*const Descriptor, c_ulong) -> *mut Instance,
    connect: unsafe extern "C" fn(*mut Instance, c_ulong, *mut f32),
    activate: unsafe extern "C" fn(*mut Instance),
    run: unsafe extern "C" fn(*mut Instance, c_ulong),
    add: Option<unsafe extern "C" fn(*mut Instance, c_ulong)>,
    gain: Option<unsafe extern "C" fn(*mut Instance, f32)>,
    deactivate: unsafe extern "C" fn(*mut Instance),
    cleanup: unsafe extern "C" fn(*mut Instance),
}
// All descriptor data and port names have static lifetime and are immutable.
unsafe impl Sync for Descriptor {}
extern "C" fn create(_: *const Descriptor, rate: c_ulong) -> *mut Instance {
    if rate != 48000 {
        return null_mut();
    }
    Box::into_raw(Box::new(Instance {
        ports: [null_mut(); 5],
        array: Array::default(),
    }))
}
unsafe extern "C" fn connect(p: *mut Instance, k: c_ulong, b: *mut f32) {
    if let Some(slot) = (*p).ports.as_mut_slice().get_mut(k as usize) {
        *slot = b;
    }
}
unsafe extern "C" fn reset(p: *mut Instance) {
    (*p).array = Array::default();
}
unsafe extern "C" fn run(p: *mut Instance, n: c_ulong) {
    let inst = &mut *p;
    let out = inst.ports[4];
    if out.is_null() {
        return;
    }
    for k in 0..n as usize {
        let frame = std::array::from_fn(|i| {
            if inst.ports[i].is_null() {
                0.
            } else {
                *inst.ports[i].add(k)
            }
        });
        *out.add(k) = inst.array.sample(frame);
    }
}
unsafe extern "C" fn free(p: *mut Instance) {
    drop(Box::from_raw(p));
}
static PLUGIN: Descriptor = Descriptor {
    id: 0x554b4501,
    label: c"uke_array".as_ptr(),
    properties: 4,
    name: c"Uke adaptive speech array".as_ptr(),
    maker: c"Uke Linux".as_ptr(),
    license: c"MIT".as_ptr(),
    count: 5,
    kinds: [9, 9, 9, 9, 10].as_ptr(),
    names: [
        c"AMIC1".as_ptr(),
        c"AMIC3".as_ptr(),
        c"AMIC4".as_ptr(),
        c"AMIC5".as_ptr(),
        c"Speech".as_ptr(),
    ]
    .as_ptr(),
    hints: [[0; 3]; 5].as_ptr(),
    data: null_mut(),
    instantiate: create,
    connect,
    activate: reset,
    run,
    add: None,
    gain: None,
    deactivate: reset,
    cleanup: free,
};
#[no_mangle]
extern "C" fn ladspa_descriptor(i: c_ulong) -> *const Descriptor {
    if i == 0 {
        &PLUGIN
    } else {
        std::ptr::null()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rand(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed as i32 as f32) * 1e-10
    }
    #[test]
    fn follows_moving_source_and_reduces_incoherent_error() {
        let mut a = Array::default();
        let mut seed = 432;
        let x: Vec<_> = (0..50000).map(|_| rand(&mut seed)).collect();
        for offsets in [[20, 7, 33, 1], [20, 39, 2, 32]] {
            let (mut before, mut after) = (0., 0.);
            for t in 100..24000 {
                let frame = offsets.map(|d| x[t - d] + rand(&mut seed) * 0.35);
                let y = a.sample(frame);
                if t > 5000 {
                    before += (frame[0] - x[t - 20]).powi(2);
                    after += (y - x[t - 20 - DELAY]).powi(2);
                }
            }
            assert_eq!(a.next, [1, 2, 3].map(|i| Some(DELAY + 20 - offsets[i])));
            assert!(after < before * 0.4, "{after} vs {before}");
        }
    }
    #[test]
    fn ambient_hysteresis_and_invalid_frames() {
        let mut a = Array::default();
        let mut seed = 321;
        for _ in 0..48000 {
            a.sample(std::array::from_fn(|_| rand(&mut seed)));
        }
        assert!(a.noisy && a.attenuation < 0.6);
        for _ in 0..48000 {
            assert!(a.sample([f32::NAN; 4]).is_finite());
        }
        assert!(!a.noisy);
        assert!(create(&PLUGIN, 44100).is_null());
    }
}
