// SPDX-License-Identifier: MIT
// Bounded kernel handoff from the retained Uke authentication helper.

use std::io;
use std::time::{Duration, Instant};

#[derive(PartialEq, Eq)]
pub(super) struct Secret<const N: usize>(pub(super) [u8; N]);

impl<const N: usize> Default for Secret<N> {
    fn default() -> Self { Self([0; N]) }
}

impl<const N: usize> Drop for Secret<N> {
    fn drop(&mut self) {
        for byte in &mut self.0 { unsafe { std::ptr::write_volatile(byte, 0); } }
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Request {
    pub(super) epoch: u32,
    uid: Secret<16>,
    challenge: Secret<16>,
    host: Secret<16>,
}

pub(super) fn require(valid: bool, reason: &'static str) -> io::Result<()> {
    valid.then_some(()).ok_or_else(|| io::Error::other(reason))
}

fn decode(input: &[u8]) -> io::Result<Secret<16>> {
    require(input.len() == 32, "Invalid kernel authentication field length")?;
    let nibble = |byte| match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(io::Error::other("Invalid kernel authentication encoding")),
    };
    let mut out = Secret::default();
    for (output, field) in out.0.iter_mut().zip(input.chunks_exact(2)) {
        *output = 16 * nibble(field[0])? + nibble(field[1])?;
    }
    Ok(out)
}

impl Request {
    pub(super) fn parse(input: &[u8]) -> io::Result<Self> {
        require((1..=160).contains(&input.len()), "Invalid kernel authentication request size")?;
        let mut words = input.split(|byte| matches!(*byte, b' ' | b'\t' | b'\n')).filter(|word| !word.is_empty());
        let mut fields = [&[][..]; 5];
        for field in &mut fields {
            *field = words.next().ok_or_else(|| io::Error::other("Incomplete kernel authentication request"))?;
        }
        let [version, epoch, uid, challenge, host] = fields;
        require(words.next().is_none() && version == b"1", "Unknown kernel authentication ABI or trailing data")?;
        let epoch = std::str::from_utf8(epoch).ok().filter(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|value| value.parse().ok()).ok_or_else(|| io::Error::other("Invalid kernel authentication epoch"))?;
        Ok(Self { epoch, uid: decode(uid)?, challenge: decode(challenge)?, host: decode(host)? })
    }

    pub(super) fn command(&self) -> Secret<128> {
        let mut output = Secret::default();
        output.0[..4].copy_from_slice(&1u32.to_le_bytes());
        output.0[4..8].copy_from_slice(&0x2020u32.to_le_bytes());
        let hex = b"0123456789ABCDEF";
        for (&byte, encoded) in self.uid.0.iter().zip(output.0[12..44].chunks_exact_mut(2)) {
            encoded[0] = hex[usize::from(byte >> 4)];
            encoded[1] = hex[usize::from(byte & 15)];
        }
        output.0[44..52].copy_from_slice(b"00000002");
        output.0[52..68].copy_from_slice(&self.challenge.0);
        output
    }
}

pub(super) fn token(response: &[u8]) -> io::Result<Secret<16>> {
    require((24..=128).contains(&response.len()), "Truncated, replaced or oversized authentication reply")?;
    require(response[..4] == [0; 4], "Authentication TA returned an error; no token was submitted")?;
    let mut token = Secret::default();
    token.0.copy_from_slice(&response[8..24]);
    require(token.0 != [0; 16] && token.0 != [0xff; 16], "Authentication TA returned no usable token")?;
    Ok(token)
}

pub(super) trait Bridge {
    fn current(&mut self) -> io::Result<Option<Request>>;
    fn submit(&mut self, epoch: u32, token: &Secret<16>) -> io::Result<bool>;
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Submitted,
    Discarded,
    Replaced,
}

pub(super) fn process(
    request: &Request,
    issue: impl FnOnce(&Request) -> io::Result<Secret<16>>,
    bridge: &mut impl Bridge,
    mut now: impl FnMut() -> Instant,
) -> io::Result<Outcome> {
    const MAX_AGE: Duration = Duration::from_secs(4);
    let start = now();
    let token = issue(request)?;
    if now().duration_since(start) >= MAX_AGE { return Ok(Outcome::Discarded); }
    // Reading sysfs acknowledges POLLPRI, including a replacement that
    // arrived while the TA was busy. Tell the service to recheck before poll.
    let Some(current) = bridge.current()? else { return Ok(Outcome::Discarded); };
    if &current != request { return Ok(Outcome::Replaced); }
    if now().duration_since(start) >= MAX_AGE { return Ok(Outcome::Discarded); }
    Ok(if bridge.submit(request.epoch, &token)? { Outcome::Submitted } else { Outcome::Discarded })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    const FIXTURE: &str = "1 17 000102030405060708090a0b0c0d0e0f 101112131415161718191a1b1c1d1e1f 202122232425262728292a2b2c2d2e2f\n";

    #[test]
    fn preserves_a_replacement_observed_during_token_validation() {
        struct Replacement;
        impl Bridge for Replacement {
            fn current(&mut self) -> io::Result<Option<Request>> {
                Request::parse(FIXTURE.replace(" 17 ", " 18 ").as_bytes()).map(Some)
            }
            fn submit(&mut self, _: u32, _: &Secret<16>) -> io::Result<bool> {
                panic!("submitted a token for a stale request")
            }
        }
        let old = Request::parse(FIXTURE.as_bytes()).unwrap();
        let outcome = process(&old, |_| Ok(Secret([7; 16])), &mut Replacement, Instant::now).unwrap();
        assert_eq!(outcome, Outcome::Replaced);
    }

    #[test]
    fn refuses_a_full_size_miauth_error_even_with_token_bytes() {
        let mut reply = [0u8; 128];
        reply[..4].copy_from_slice(&0xaa00000du32.to_le_bytes());
        reply[8..24].fill(7);
        assert!(token(&reply).is_err());
    }

    #[test]
    fn keeps_bounded_abi_and_refuses_incomplete_or_invalid_synthetic_fields() {
        let request = Request::parse(FIXTURE.as_bytes()).unwrap();
        let command = request.command();
        assert_eq!(&command.0[12..44], b"000102030405060708090A0B0C0D0E0F");
        assert_eq!(&command.0[44..52], b"00000002");
        assert_eq!(&command.0[52..68], &(16..32).collect::<Vec<u8>>());
        assert!(command.0[68..].iter().all(|byte| *byte == 0));
        for invalid in [FIXTURE.trim_end().to_owned() + " trailing", FIXTURE.replace(" 17 ", " +17 "),
            FIXTURE.replace("0d0e0f", "0d0e0x"), FIXTURE.replace('\n', "\r\n"), FIXTURE[2..30].to_owned()]
        {
            assert!(Request::parse(invalid.as_bytes()).is_err());
        }
    }

    #[test]
    fn forwards_only_a_fresh_unchanged_challenge_with_usable_response() {
        struct Fixture { current: Option<Request>, submitted: bool }
        impl Bridge for Fixture {
            fn current(&mut self) -> io::Result<Option<Request>> { Ok(self.current.take()) }
            fn submit(&mut self, epoch: u32, token: &Secret<16>) -> io::Result<bool> {
                assert_eq!(epoch, 17);
                assert!(token.0 == [7; 16]);
                self.submitted = true;
                Ok(true)
            }
        }
        let request = || Request::parse(FIXTURE.as_bytes()).unwrap();
        let start = Instant::now();
        for (times, unchanged, expected) in [([0, 1, 2], true, true), ([0, 4, 4], true, false),
            ([0, 2, 4], true, false), ([0, 1, 2], false, false)]
        {
            let mut sequence = VecDeque::from(times.map(|time| start + Duration::from_secs(time)));
            let mut bridge = Fixture { current: unchanged.then(request), submitted: false };
            let passed = process(&request(), |_| Ok(Secret([7; 16])), &mut bridge, || sequence.pop_front().unwrap()).unwrap();
            assert_eq!(passed, if expected { Outcome::Submitted } else { Outcome::Discarded });
            assert_eq!(bridge.submitted, expected);
        }
        let mut bytes = [0; 24];
        assert!(token(&bytes[..23]).is_err());
        assert!(token(&bytes).is_err());
        bytes[8..].fill(0xff);
        assert!(token(&bytes).is_err());
        bytes[8..].fill(7);
        assert!(token(&bytes).is_ok());
        bytes[0] = 1;
        assert!(token(&bytes).is_err());
    }
}
