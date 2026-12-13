use std::collections::HashMap;
use crate::suggestions::WordIndex;

const SAMPLES: usize = 24;
const MAX_WORD: usize = 24;
const CANDIDATES: usize = 5;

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
}

pub(crate) struct Stroke {
    keys: HashMap<char, Key>,
    path: [Point; SAMPLES],
    scale: f32,
}

pub(crate) fn display_word(word: &str, turkish: bool, shift: bool, caps: bool) -> String {
    if !shift && !caps {
        return word.to_owned();
    }
    if caps {
        return if turkish {
            word.replace('i', "İ").to_uppercase()
        } else {
            word.to_uppercase()
        };
    }
    let mut letters = word.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    let mut result = if turkish && first == 'i' {
        "İ".into()
    } else {
        first.to_uppercase().collect::<String>()
    };
    result.push_str(letters.as_str());
    result
}

impl Stroke {
    pub(crate) fn from_rows<'a>(
        keys: impl Iterator<Item = &'a str>,
        trace: impl Iterator<Item = &'a str>,
    ) -> Option<Self> {
        let keys: HashMap<_, _> = keys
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
        let starts_on_letter = keys
            .values()
            .any(|key| path[0].distance_squared(key.center) <= (key.radius * 1.4).powi(2));
        (starts_on_letter && length >= scale * 1.5).then_some(Self { keys, path, scale })
    }

    pub(crate) fn candidates(&self, words: &WordIndex) -> Vec<String> {
        let mut best = Vec::<(f32, &str)>::with_capacity(CANDIDATES);
        // Same bound as score(), applied once per initial in lexical order.
        for word in words.starting_with(|ch| self.key(ch).is_some_and(|key| {
            self.path[0].distance_squared(key.center) <= (key.radius * 1.6).powi(2)
        })) {
            if let Some(cost) = self.score(word) {
                let rank = best.partition_point(|(existing, _)| *existing <= cost);
                if rank < CANDIDATES {
                    if best.len() == CANDIDATES {
                        best.pop();
                    }
                    best.insert(rank, (cost, word));
                }
            }
        }
        best.into_iter().map(|(_, word)| word.to_owned()).collect()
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

    fn score(&self, word: &str) -> Option<f32> {
        let first = self.key(word.chars().next()?)?;
        let last = self.key(word.chars().next_back()?)?;
        let start_error = self.path[0].distance_squared(first.center);
        let end_error = self.path[SAMPLES - 1].distance_squared(last.center);
        if start_error > (first.radius * 1.6).powi(2) || end_error > (last.radius * 1.6).powi(2) {
            return None;
        }
        let mut centers = [Point::default(); MAX_WORD];
        let mut count = 0;
        let mut previous = None;
        for (index, letter) in word.chars().enumerate() {
            if index == MAX_WORD {
                return None;
            }
            if previous != Some(letter) {
                *centers.get_mut(count)? = self.key(letter)?.center;
                count += 1;
                previous = Some(letter);
            }
        }
        let (shape, _) = resample(&centers[..count])?;
        let mean_error = self
            .path
            .iter()
            .zip(shape)
            .map(|(actual, ideal)| actual.distance_squared(ideal))
            .sum::<f32>()
            / SAMPLES as f32;
        let score = (mean_error + 0.15 * (start_error + end_error)) / self.scale.powi(2);
        (score <= 2.25).then_some(score)
    }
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
            stroke.candidates(&words).first().map(String::as_str),
            Some("hello")
        );
        let reverse = Stroke::from_rows(keys.into_iter(), trace.into_iter().rev()).unwrap();
        assert!(reverse.candidates(&words).is_empty());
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
            stroke.candidates(&words).first().map(String::as_str),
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
