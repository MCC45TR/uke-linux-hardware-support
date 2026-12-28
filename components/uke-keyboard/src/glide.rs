use crate::suggestions::WordIndex;
use std::collections::HashMap;

const SAMPLES: usize = 40;
const MAX_WORD: usize = 24;
const CANDIDATES: usize = 5;
// In squared key radii, including endpoint penalties. Elastic alignment
// costs less than a fixed pairing, so reject loose matches more strictly.
const MAX_COST: f32 = 1.0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f32,
    y: f32,
}

impl Point {
    fn distance_squared(self, other: Self) -> f32 {
        (self.x - other.x).powi(2) + (self.y - other.y).powi(2)
    }

    fn at(self, other: Self, fraction: f32) -> Self {
        Self {
            x: self.x + (other.x - self.x) * fraction,
            y: self.y + (other.y - self.y) * fraction,
        }
    }
}

#[derive(Clone, Copy)]
struct Key {
    center: Point,
    radius: f32,
    miss: f32,
}

pub(crate) struct Stroke {
    keys: HashMap<char, Key>,
    path: Box<[Point; SAMPLES]>,
    scale: f32,
    repeats: Vec<char>,
}

impl Stroke {
    pub(crate) fn from_rows<'a>(
        keys: impl Iterator<Item = &'a str>,
        trace: impl Iterator<Item = &'a str>,
    ) -> Option<Self> {
        let mut keys: HashMap<_, _> = keys
            .take(96)
            .filter_map(|row| {
                let (letter, rest) = row.split_once(',')?;
                let mut chars = letter.chars();
                let letter = chars.next().filter(|c| c.is_alphabetic())?;
                if chars.next().is_some() {
                    return None;
                }
                let (center, radius) = rest.rsplit_once(',')?;
                Some((
                    letter,
                    Key {
                        center: parse_point(center)?,
                        miss: 0.0,
                        radius: coordinate(radius)?.clamp(3.0, 256.0),
                    },
                ))
            })
            .collect();
        if keys.len() < 3 {
            return None;
        }
        let mut trace: Vec<_> = trace.take(96).map(parse_point).collect::<Option<_>>()?;
        let scale = keys.values().map(|key| key.radius).sum::<f32>() / keys.len() as f32;
        let repeats = loops(&mut trace, &keys, scale);
        smooth(&mut trace, scale);
        let (path, length) = resample(&trace)?;
        if length < scale * 1.5
            || !keys
                .values()
                .any(|key| path[0].distance_squared(key.center) <= (key.radius * 1.4).powi(2))
        {
            return None;
        }
        // A shortcut across a corner is normal, but a candidate should
        // still approach every letter. Measure once per key on the actual
        // segments so sparse or irregular motion does not miss a crossing.
        for key in keys.values_mut() {
            key.miss = trace
                .windows(2)
                .map(|w| {
                    let (a, b) = (w[0], w[1]);
                    let dot =
                        (key.center.x - a.x) * (b.x - a.x) + (key.center.y - a.y) * (b.y - a.y);
                    let t = (dot / a.distance_squared(b).max(f32::EPSILON)).clamp(0.0, 1.0);
                    key.center.distance_squared(a.at(b, t))
                })
                .fold(f32::INFINITY, f32::min)
                .sqrt();
        }
        // Keep the larger sample array out of unrelated panel messages.
        Some(Self {
            keys,
            path: Box::new(path),
            scale,
            repeats,
        })
    }

    pub(crate) fn candidates(&self, words: &WordIndex, shift: bool, caps: bool) -> Vec<String> {
        let mut best = Vec::<(f32, usize, usize)>::with_capacity(CANDIDATES);
        // Same bound as score(), applied once per initial in lexical order.
        words.scan(
            |ch| {
                self.key(ch).is_some_and(|key| {
                    self.path[0].distance_squared(key.center) <= (key.radius * 1.6).powi(2)
                })
            },
            |index, word| {
                let limit = best.get(CANDIDATES - 1).map_or(MAX_COST, |entry| entry.0);
                if let Some(cost) = self.score(word, limit) {
                    // Prefer the spelling with fewer unobserved letters
                    // only when geometry and loop evidence are tied.
                    let letters = word.chars().count();
                    let rank =
                        best.partition_point(|&(existing, n, _)| (existing, n) <= (cost, letters));
                    if rank < CANDIDATES {
                        if best.len() == CANDIDATES {
                            best.pop();
                        }
                        best.insert(rank, (cost, letters, index));
                    }
                }
            },
        );
        best.into_iter()
            .map(|(_, _, i)| words.spelling(i, shift, caps))
            .collect()
    }

    fn key(&self, letter: char) -> Option<Key> {
        self.keys.get(&letter).copied().or_else(|| {
            // The alternative-key popup provides these letters on some layouts.
            let base = match letter {
                'â' => 'a',
                'î' => 'i',
                'û' => 'u',
                'ё' => 'е',
                _ => return None,
            };
            self.keys.get(&base).copied()
        })
    }

    fn score(&self, word: &str, limit: f32) -> Option<f32> {
        let first = self.key(word.chars().next()?)?;
        let last = self.key(word.chars().next_back()?)?;
        let start_error = self.path[0].distance_squared(first.center);
        let end_error = self.path[SAMPLES - 1].distance_squared(last.center);
        if start_error > (first.radius * 1.6).powi(2) || end_error > (last.radius * 1.6).powi(2) {
            return None;
        }
        let scale2 = self.scale.powi(2);
        let mut ends = 0.30 * (start_error + end_error);
        if !self.repeats.is_empty() {
            let mut previous = None;
            let mut matched = 0;
            for ch in word.chars().take(MAX_WORD) {
                if previous == Some(ch) && self.repeats.get(matched) == Some(&ch) {
                    matched += 1;
                }
                previous = Some(ch);
            }
            // Keep singles available when the loop is ambiguous.
            ends += scale2 * 0.38 * (self.repeats.len() - matched) as f32;
        }
        let budget = (limit * scale2 - ends) * SAMPLES as f32;
        if budget <= 0.0 {
            return None;
        }
        let mut keys = [first; MAX_WORD];
        let mut count = 1;
        for (index, letter) in word.chars().enumerate().skip(1) {
            if index == MAX_WORD {
                return None;
            }
            let key = self.key(letter)?;
            if key.miss > 2.4 * self.scale {
                return None;
            }
            // Repeated letters and popup variants can share one location.
            if keys[count - 1].center.distance_squared(key.center) > f32::EPSILON {
                // Intermediate letters on the same straight row introduce
                // no turn. Normalize before rounding so floating-point
                // roundoff cannot distinguish geometrically identical paths.
                if count >= 2 {
                    let a = keys[count - 2].center;
                    let b = keys[count - 1].center;
                    let c = key.center;
                    if a.y == b.y && b.y == c.y && (b.x - a.x) * (c.x - b.x) > 0. {
                        count -= 1;
                    }
                }
                keys[count] = key;
                count += 1;
            }
        }
        if count < 2 {
            return None;
        }
        // A path through a key's center keeps its exact corner. When the
        // finger cuts across, shorten each adjacent leg by at most a quarter.
        // Preserve the endpoints and never round past a neighbouring turn.
        let mut rounded = [Point::default(); MAX_WORD * 2];
        rounded[0] = first.center;
        let mut n = 1;
        for triple in keys[..count].windows(3) {
            let key = triple[1];
            let cut = key.miss.min(0.85 * self.scale);
            for point in [triple[0].center, triple[2].center] {
                let span = key.center.distance_squared(point).sqrt();
                rounded[n] = key.center.at(point, (cut / span).min(0.25));
                n += 1;
            }
        }
        rounded[n] = last.center;
        let (shape, _) = resample(&rounded[..=n])?;
        let cost = alignment(&self.path, &shape, scale2, budget)?;
        let score = (cost / SAMPLES as f32 + ends) / scale2;
        (score <= limit).then_some(score)
    }
}

// Constant-velocity Kalman filter in sample time. Both axes share the
// covariance because the same isotropic process and sensor noise apply.
// Sparse jumps and corners reset velocity instead of extrapolating past a key.
fn smooth(points: &mut [Point], scale: f32) {
    if points.len() < 4 {
        return;
    }
    let mut position = points[0];
    let mut velocity = Point::default();
    let r = (0.08 * scale).powi(2);
    let q = (0.07 * scale).powi(2);
    let (mut pp, mut pv, mut vv) = (r, 0., 4. * r);
    let mut previous = position;
    for i in 1..points.len() - 1 {
        let z = points[i];
        let next = points[i + 1];
        let delta = Point {
            x: z.x - previous.x,
            y: z.y - previous.y,
        };
        let dot = delta.x * (next.x - z.x) + delta.y * (next.y - z.y);
        let predicted = Point {
            x: position.x + velocity.x,
            y: position.y + velocity.y,
        };
        if i == 1
            || dot <= 0.
            || z.distance_squared(previous).max(z.distance_squared(next)) > (0.50 * scale).powi(2)
            || z.distance_squared(predicted) > (0.48 * scale).powi(2)
        {
            position = z;
            velocity = delta;
            (pp, pv, vv) = (r, 0., 4. * r);
        } else {
            let a = pp + 2. * pv + vv + 0.25 * q;
            let b = pv + vv + 0.5 * q;
            let kp = a / (a + r);
            let kv = b / (a + r);
            position = predicted.at(z, kp);
            velocity.x += kv * (z.x - predicted.x);
            velocity.y += kv * (z.y - predicted.y);
            (pp, pv, vv) = (a * (1. - kp), b * (1. - kp), vv + q - kv * b);
            points[i] = position;
        }
        previous = z;
    }
}

// A deliberate small closed loop over a single key is evidence for a
// doubled letter. Remove its circumference before path matching. Merely
// revisiting a key or tracing a line out and back has too little area.
fn loops(trace: &mut Vec<Point>, keys: &HashMap<char, Key>, scale: f32) -> Vec<char> {
    let mut repeats = Vec::new();
    let mut start = 0;
    while start + 5 < trace.len() && repeats.len() < 4 {
        let origin = trace[start];
        let (mut min, mut max) = (origin, origin);
        let (mut area, mut length) = (0., 0.);
        let mut found = None;
        for end in start + 1..trace.len() {
            let a = trace[end - 1];
            let b = trace[end];
            length += a.distance_squared(b).sqrt();
            min.x = min.x.min(b.x);
            min.y = min.y.min(b.y);
            max.x = max.x.max(b.x);
            max.y = max.y.max(b.y);
            let (w, h) = (max.x - min.x, max.y - min.y);
            if w.max(h) > scale * 1.65 || length > scale * 5.5 {
                break;
            }
            area += (a.x - origin.x) * (b.y - origin.y) - (a.y - origin.y) * (b.x - origin.x);
            let gap = b.distance_squared(origin).sqrt();
            if end - start < 5
                || w.min(h) < scale * 0.45
                // Qt can coalesce several 120 Hz samples into one frame.
                // Permit a missing arc, but require a compact, round path
                // even after charging the closing chord to the perimeter.
                || gap > 0.62 * w.min(h)
                || 2. * std::f32::consts::PI * area.abs() < 0.68 * (length + gap).powi(2)
            {
                continue;
            }
            let center = min.at(max, 0.5);
            if let Some((&ch, _)) = keys
                .iter()
                .filter(|(_, key)| {
                    key.center.distance_squared(center) < (key.radius * 0.68).powi(2)
                })
                .min_by(|(a, ka), (b, kb)| {
                    ka.center
                        .distance_squared(center)
                        .total_cmp(&kb.center.distance_squared(center))
                        .then(a.cmp(b))
                })
            {
                found = Some((end, ch, center));
                break;
            }
        }
        if let Some((end, ch, center)) = found {
            repeats.push(ch);
            trace[start] = center;
            trace.drain(start + 1..=end);
        }
        start += 1;
    }
    repeats
}

// One cell still depends on its left neighbour. Compute the independent
// geometry and incoming diagonal/vertical costs of four adjacent cells
// together. Only the horizontal term remains serial.
#[inline(always)]
fn batch(
    point: Point,
    four: &[Point; 4],
    previous: &[f32; 5],
    stretch: f32,
) -> ([f32; 4], [f32; 4]) {
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    {
        use std::arch::aarch64::*;
        // SAFETY: NEON is enabled and four repr(C) XY pairs supply eight
        // f32s. The five previous costs cover both overlapping four-lane loads.
        unsafe {
            let xy = vld2q_f32(four.as_ptr().cast());
            let x = vsubq_f32(xy.0, vdupq_n_f32(point.x));
            let y = vsubq_f32(xy.1, vdupq_n_f32(point.y));
            let mut out = [0.; 4];
            vst1q_f32(
                out.as_mut_ptr(),
                vaddq_f32(vmulq_f32(x, x), vmulq_f32(y, y)),
            );
            let mut base = [0.; 4];
            let p = previous.as_ptr();
            vst1q_f32(
                base.as_mut_ptr(),
                vminq_f32(
                    vld1q_f32(p),
                    vaddq_f32(vld1q_f32(p.add(1)), vdupq_n_f32(stretch)),
                ),
            );
            (out, base)
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::*;
        // SAFETY: x86-64 provides SSE2. Loads cover four XY pairs and overlapping
        // lanes 0..4 and 1..5 of the five previous costs. Stores cover four lanes.
        unsafe {
            let p = four.as_ptr().cast::<f32>();
            let a = _mm_loadu_ps(p);
            let b = _mm_loadu_ps(p.add(4));
            let x = _mm_sub_ps(_mm_shuffle_ps::<0x88>(a, b), _mm_set1_ps(point.x));
            let y = _mm_sub_ps(_mm_shuffle_ps::<0xdd>(a, b), _mm_set1_ps(point.y));
            let mut out = [0.; 4];
            _mm_storeu_ps(
                out.as_mut_ptr(),
                _mm_add_ps(_mm_mul_ps(x, x), _mm_mul_ps(y, y)),
            );
            let p = previous.as_ptr();
            let mut base = [0.; 4];
            _mm_storeu_ps(
                base.as_mut_ptr(),
                _mm_min_ps(
                    _mm_loadu_ps(p),
                    _mm_add_ps(_mm_loadu_ps(p.add(1)), _mm_set1_ps(stretch)),
                ),
            );
            (out, base)
        }
    }
    #[cfg(not(any(
        target_arch = "x86_64",
        all(target_arch = "aarch64", target_feature = "neon")
    )))]
    (
        four.map(|p| point.distance_squared(p)),
        std::array::from_fn(|j| previous[j].min(previous[j + 1] + stretch)),
    )
}

// Allow rounded turns to land a few samples early or late. Both paths
// must progress in order and pay for stretching. A tight diagonal band
// bounds time, and the two rows are reused for every sample.
fn alignment(
    path: &[Point; SAMPLES],
    shape: &[Point; SAMPLES],
    scale2: f32,
    budget: f32,
) -> Option<f32> {
    const BAND: usize = 4;
    let mut prev = &mut [f32::INFINITY; SAMPLES + 1];
    let mut row = &mut [f32::INFINITY; SAMPLES + 1];
    prev[0] = 0.0;
    let stretch = 0.12 * scale2;
    for (i, point) in path.iter().enumerate() {
        let lo = i.saturating_sub(BAND);
        let hi = (i + BAND + 1).min(SAMPLES);
        row[lo] = f32::INFINITY;
        let mut least = f32::INFINITY;
        let mut j = lo;
        while j + 4 <= hi {
            let (d, base) = batch(
                *point,
                shape[j..j + 4].try_into().unwrap(),
                prev[j..j + 5].try_into().unwrap(),
                stretch,
            );
            for k in 0..4 {
                let cost = base[k].min(row[j] + stretch) + d[k];
                row[j + 1] = cost;
                least = least.min(cost);
                j += 1;
            }
        }
        for j in j..hi {
            let penalty = prev[j].min(row[j].min(prev[j + 1]) + stretch);
            let cost = penalty + point.distance_squared(shape[j]);
            row[j + 1] = cost;
            least = least.min(cost);
        }
        if least > budget {
            return None;
        }
        std::mem::swap(&mut prev, &mut row);
    }
    Some(prev[SAMPLES])
}

fn coordinate(text: &str) -> Option<f32> {
    let value = text.parse::<f32>().ok()?;
    (value.is_finite() && value.abs() <= 16384.0).then_some(value)
}

fn parse_point(row: &str) -> Option<Point> {
    let (x, y) = row.split_once(',')?;
    Some(Point {
        x: coordinate(x)?,
        y: coordinate(y)?,
    })
}

fn resample(points: &[Point]) -> Option<([Point; SAMPLES], f32)> {
    let length = points
        .windows(2)
        .map(|segment| segment[0].distance_squared(segment[1]).sqrt())
        .sum::<f32>();
    if length <= f32::EPSILON {
        return None;
    }
    let mut output = [*points.first()?; SAMPLES];
    let mut index = 1;
    let mut covered = 0.0;
    for segment in points.windows(2) {
        let span = segment[0].distance_squared(segment[1]).sqrt();
        if span <= f32::EPSILON {
            continue;
        }
        while index < SAMPLES - 1 {
            let distance = index as f32 * length / (SAMPLES - 1) as f32;
            if distance > covered + span {
                break;
            }
            output[index] = segment[0].at(segment[1], (distance - covered) / span);
            index += 1;
        }
        covered += span;
    }
    output[SAMPLES - 1] = *points.last()?;
    Some((output, length))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alignment_matches_scalar_at_band_edges_and_for_tight_budgets() {
        let scale2 = 324_f32;
        let path: [Point; SAMPLES] = std::array::from_fn(|i| Point {
            x: (i * 31 % 131) as f32,
            y: (i * 11 % 47) as f32,
        });
        for shift in 0..8 {
            let shape: [Point; SAMPLES] = std::array::from_fn(|i| path[(i + shift) % SAMPLES]);
            let mut reference = [[f32::INFINITY; SAMPLES + 1]; SAMPLES + 1];
            reference[0][0] = 0.;
            for i in 0..SAMPLES {
                for j in 0..SAMPLES {
                    if i.abs_diff(j) <= 4 {
                        let step = reference[i][j]
                            .min(reference[i][j + 1].min(reference[i + 1][j]) + 0.12 * scale2);
                        reference[i + 1][j + 1] = step + path[i].distance_squared(shape[j]);
                    }
                }
            }
            let expected = reference[SAMPLES][SAMPLES];
            assert_eq!(alignment(&path, &shape, scale2, expected), Some(expected));
            if expected > 0. {
                assert!(alignment(&path, &shape, scale2, 0.).is_none());
            }
        }
    }

    #[test]
    fn deliberate_loop_prefers_a_double_but_a_return_is_not_a_loop() {
        let keys = ["a,0,0,15", "n,30,0,15", "e,60,0,15"];
        let words = WordIndex::read(
            b"2
ane
anne
"
            .as_slice(),
            true,
        )
        .unwrap();
        for direction in [-1., 1.] {
            let mut path = vec![String::from("0,0"), String::from("15,0")];
            for n in 0..=8 {
                let angle = n as f32 * std::f32::consts::FRAC_PI_4 * direction;
                path.push(format!("{},{}", 30. - 7. * angle.cos(), 7. * angle.sin()));
            }
            path.push(String::from("60,0"));
            let stroke =
                Stroke::from_rows(keys.into_iter(), path.iter().map(String::as_str)).unwrap();
            assert_eq!(stroke.repeats, ['n']);
            assert_eq!(stroke.candidates(&words, false, false), ["anne", "ane"]);
        }
        for path in [
            ["0,0", "20,0", "30,0", "36,0", "31,0", "22,0", "60,0"],
            ["0,0", "27,0", "30,2", "32,0", "30,-2", "27,0", "60,0"],
        ] {
            let stroke = Stroke::from_rows(keys.into_iter(), path.into_iter()).unwrap();
            assert!(stroke.repeats.is_empty());
            assert_eq!(
                stroke.candidates(&words, false, false).first().unwrap(),
                "ane"
            );
        }
    }

    #[test]
    fn collinear_passage_does_not_change_the_cost_of_a_turn() {
        let keys = [
            "ç,360,111,18",
            "a,18,67,18",
            "ğ,378,22,18",
            "r,126,22,18",
            "ı,270,22,18",
            "t,162,22,18",
        ];
        let trace = ["360,111", "18,66", "370,23", "269,22", "126,22", "270,22"];
        let stroke = Stroke::from_rows(keys.into_iter(), trace.into_iter()).unwrap();
        let score = stroke.score("çağrı", MAX_COST);
        assert!(score.is_some());
        assert_eq!(score, stroke.score("çağırı", MAX_COST));
        let words = WordIndex::read("3\nçağırı\nçağırttı\nçağrı\n".as_bytes(), true).unwrap();
        assert_eq!(
            stroke.candidates(&words, false, false),
            ["çağrı", "çağırı", "çağırttı"]
        );
    }

    #[test]
    fn coalesced_circle_does_not_need_an_exact_return_sample() {
        let keys = ["a,18,56,18", "n,253,92,18", "e,91,19,18"];
        let trace = [
            "18,56", "225,89", "237,91", "246,85", "253,82", "257,84", "260,85", "262,96",
            "257,101", "250,101", "243,92", "233,87", "222,82", "91,19",
        ];
        let stroke = Stroke::from_rows(keys.into_iter(), trace.into_iter()).unwrap();
        let words = WordIndex::read(b"2\nane\nanne\n".as_slice(), true).unwrap();
        assert_eq!(stroke.candidates(&words, false, false)[0], "anne");
    }

    #[test]
    fn kalman_reduces_jitter_and_keeps_corners_and_endpoints() {
        let mut points: Vec<_> = (0..20)
            .map(|i| Point {
                x: i as f32 * 5.,
                y: if i % 2 == 0 { 1. } else { -1. },
            })
            .collect();
        points.push(Point { x: 90., y: 0. });
        smooth(&mut points, 20.);
        assert!(points[2..19].iter().map(|p| p.y.abs()).sum::<f32>() < 14.);
        assert_eq!((points[0].y, points[19].x, points[20].x), (1., 95., 90.));
    }

    #[test]
    fn vector_distances_match_scalar_at_unaligned_offsets() {
        let points: [Point; SAMPLES] = std::array::from_fn(|i| Point {
            x: 0.3 * i as f32,
            y: 10. - i as f32,
        });
        for window in points.windows(4) {
            let four: &[Point; 4] = window.try_into().unwrap();
            let previous = [f32::INFINITY, 0.25, 1.5, 3., 1.];
            let (d, base) = batch(points[7], four, &previous, 0.5);
            assert_eq!(d, four.map(|p| points[7].distance_squared(p)));
            assert_eq!(base, [0.75, 0.25, 1.5, 1.5]);
        }
    }

    #[test]
    fn rounded_turkish_turns_preserve_order_and_dotted_i() {
        let keys = [
            "i,430,60,20",
            "l,350,60,20",
            "m,288,100,20",
            "z,48,100,20",
            "ç,368,100,20",
            "k,310,60,20",
            "n,248,100,20",
            "ı,300,20,20",
        ];
        // Deliberately turn short of L and M, then cross the lower row.
        let trace = [
            "433,73", "409,68", "377,59", "378,53", "413,52", "414,57", "340,84", "318,91",
            "319,94", "406,77", "406,74", "230,88", "49,100",
        ];
        let stroke = Stroke::from_rows(keys.into_iter(), trace.into_iter()).unwrap();
        let words = WordIndex::read(
            "6\nilimiz\niçimiz\nikimiz\nikiz\niçiniz\nılımız\n".as_bytes(),
            true,
        )
        .unwrap();
        let choices = stroke.candidates(&words, true, false);
        assert_eq!(choices.first().map(String::as_str), Some("İlimiz"));
        assert!(!choices.iter().any(|s| s == "Ilımız"));
        let reverse = Stroke::from_rows(keys.into_iter(), trace.into_iter().rev()).unwrap();
        assert!(reverse.candidates(&words, false, false).is_empty());
    }

    #[test]
    fn sparse_crossings_are_valid_but_distant_and_scrambled_turns_are_not() {
        let keys = ["a,0,0,10", "b,40,0,10", "c,80,0,10", "d,40,60,10"];
        let words = WordIndex::read(b"4\nabc\nadc\nabdc\nacbc\n".as_slice(), false).unwrap();
        for trace in [
            vec!["0,0", "15,0", "80,0"],
            vec!["0,0", "40,0", "40,0", "79,0", "80,0"],
        ] {
            let stroke = Stroke::from_rows(keys.into_iter(), trace.into_iter()).unwrap();
            assert_eq!(stroke.candidates(&words, false, false), ["abc"]);
        }
        let stray = ["0,0", "10,48", "70,58", "3,4", "80,0"];
        let stroke = Stroke::from_rows(keys.into_iter(), stray.into_iter()).unwrap();
        assert!(stroke.candidates(&words, false, false).is_empty());
    }

    #[test]
    fn ranks_shape_and_keeps_repeated_letters() {
        let keys = [
            "h,16,42,10",
            "e,30,11,10",
            "l,74,42,10",
            "o,87,11,10",
            "p,98,17,10",
            "i,70,11,10",
            "a,12,26,10",
        ];
        let trace = [
            "16,42", "24,30", "30,11", "52,26", "74,42", "81,28", "87,11",
        ];
        let stroke = Stroke::from_rows(keys.into_iter(), trace.into_iter()).unwrap();
        let words = WordIndex::read(&b"5\nhalo\nhell\nhello\nhelp\nhilo\n"[..], false).unwrap();
        assert_eq!(
            stroke
                .candidates(&words, false, false)
                .first()
                .map(String::as_str),
            Some("hello")
        );
        let named = WordIndex::read("1\nHello\n".as_bytes(), false).unwrap();
        assert_eq!(stroke.candidates(&named, false, false), ["Hello"]);
        assert_eq!(stroke.candidates(&named, false, true), ["HELLO"]);
        let reverse = Stroke::from_rows(keys.into_iter(), trace.into_iter().rev()).unwrap();
        assert!(reverse.candidates(&words, false, false).is_empty());
    }

    #[test]
    fn recognizes_turkish_letters_and_rejects_invalid_strokes() {
        let keys = [
            "ç,16,10,9",
            "a,34,26,9",
            "ğ,55,9,9",
            "r,77,32,9",
            "ı,101,18,9",
        ];
        let trace = ["16,10", "34,26", "55,9", "77,32", "101,18"];
        let stroke = Stroke::from_rows(keys.into_iter(), trace.into_iter()).unwrap();
        let words = WordIndex::read("4\nçağrı\nçarı\nçağr\nağrı\n".as_bytes(), true).unwrap();
        assert_eq!(
            stroke
                .candidates(&words, false, false)
                .first()
                .map(String::as_str),
            Some("çağrı")
        );
        assert!(
            Stroke::from_rows(keys.into_iter(), ["16,10", "NaN,2", "20,10"].into_iter()).is_none()
        );
        assert!(
            Stroke::from_rows(keys.into_iter(), ["16,10", "17,10", "16,10"].into_iter()).is_none()
        );
    }
}
