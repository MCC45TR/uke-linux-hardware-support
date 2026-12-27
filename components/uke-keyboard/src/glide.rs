use crate::suggestions::WordIndex;
use std::collections::HashMap;

const SAMPLES: usize = 40;
const MAX_WORD: usize = 24;
const CANDIDATES: usize = 5;
// In squared key radii, including endpoint penalties. Elastic alignment
// costs less than a fixed pairing, so reject loose matches more strictly.
const MAX_COST: f32 = 1.0;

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
        let trace: Vec<_> = trace.take(96).map(parse_point).collect::<Option<_>>()?;
        let scale = keys.values().map(|key| key.radius).sum::<f32>() / keys.len() as f32;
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
        })
    }

    pub(crate) fn candidates(&self, words: &WordIndex, shift: bool, caps: bool) -> Vec<String> {
        let mut best = Vec::<(f32, usize)>::with_capacity(CANDIDATES);
        // Same bound as score(), applied once per initial in lexical order.
        for (index, word) in words.starting_with(|ch| {
            self.key(ch).is_some_and(|key| {
                self.path[0].distance_squared(key.center) <= (key.radius * 1.6).powi(2)
            })
        }) {
            let limit = best.get(CANDIDATES - 1).map_or(MAX_COST, |entry| entry.0);
            if let Some(cost) = self.score(word, limit) {
                let rank = best.partition_point(|(existing, _)| *existing <= cost);
                if rank < CANDIDATES {
                    if best.len() == CANDIDATES {
                        best.pop();
                    }
                    best.insert(rank, (cost, index));
                }
            }
        }
        best.into_iter()
            .map(|(_, i)| words.spelling(i, shift, caps))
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
        let ends = 0.30 * (start_error + end_error);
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
        for j in lo..hi {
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
