// SPDX-License-Identifier: CC0-1.0

//! The identifiers the APPSYNC_JS runtime MINTS for the code it runs: `util.autoId`,
//! `util.autoKsuid` and `util.autoUlid`.
//!
//! Each of the three answers a fresh identifier of its own kind, and each kind is a published
//! format rather than a value of this emulator's choosing:
//!
//! * an `autoId` is "a 128-bit randomly generated UUID" ([`auto_id`]);
//! * a KSUID is 20 bytes — four of them the generation time in seconds from the KSUID epoch
//!   ([`KSUID_EPOCH_SECONDS`]), the other sixteen the payload — written as 27 characters of
//!   base62 ([`auto_ksuid`]);
//! * a ULID is 16 bytes — six of them the generation time in milliseconds, the other ten the
//!   randomness — written as 26 characters of Crockford base32 ([`auto_ulid`]).
//!
//! So two calls made inside ONE request differ in their random half and agree about the
//! instant, which is what makes either value a key a caller can both sort by time and rely on
//! to be its own.
//!
//! The randomness is drawn the way this crate draws every unpredictable value it mints: from
//! the clock and from a counter this process advances, both put through the bijection the
//! service's own opaque ids are minted with (`crate::state::splitmix64`), the counter being
//! what tells two calls made in the same nanosecond apart. Nothing here reads the host beyond
//! the clock, and nothing is stored.

use super::{now_nanos, splitmix64, AtomicU64, Ordering};

/// A fresh identifier for `util.autoId`, in the UUID form AppSync's own ids take.
pub(super) fn auto_id() -> String {
    let bytes = minted_bytes();
    let mut uuid = [0_u8; 16];
    uuid.copy_from_slice(&bytes[..16]);
    ::uuid::Builder::from_random_bytes(uuid)
        .into_uuid()
        .to_string()
}

/// A fresh identifier for `util.autoKsuid`: the 27-character base62 KSUID of this call,
/// whose first four bytes are the second it was minted in, counted from the KSUID epoch
/// ([`KSUID_EPOCH_SECONDS`]), and whose remaining sixteen are its payload.
///
/// The seconds are held in four bytes, so an instant before the epoch or past the 2`^`32
/// seconds those bytes count is written as the nearest second they can hold rather than
/// wrapping to another time.
pub fn auto_ksuid() -> String {
    let stamp = u32::try_from(
        now_seconds()
            .saturating_sub(KSUID_EPOCH_SECONDS)
            .min(u64::from(u32::MAX)),
    )
    .unwrap_or(u32::MAX);
    let mut bytes = [0_u8; KSUID_BYTES];
    bytes[..4].copy_from_slice(&stamp.to_be_bytes());
    bytes[4..].copy_from_slice(&minted_bytes());
    base62(&bytes, KSUID_LEN)
}

/// A fresh identifier for `util.autoUlid`: the 26-character Crockford base32 ULID of this
/// call, whose first ten characters are the millisecond it was minted in and whose last
/// sixteen are its randomness.
///
/// The milliseconds are held in 48 bits, so an instant past the ones those bits count is
/// written as the last millisecond they can hold rather than wrapping.
pub fn auto_ulid() -> String {
    let stamp = now_millis().min(MAX_ULID_MILLIS);
    let random = minted_bytes();
    let mut value: u128 = u128::from(stamp) << ULID_RANDOM_BITS;
    for (place, byte) in random[..ULID_RANDOM_BYTES].iter().enumerate() {
        let shift = ULID_RANDOM_BITS - 8 * (u32::try_from(place).unwrap_or_default() + 1);
        value |= u128::from(*byte) << shift;
    }
    crockford_base32(value)
}

/// Sixteen fresh bytes nothing can predict, drawn as the module docs describe.
fn minted_bytes() -> [u8; MINTED_BYTES] {
    static TURNS: AtomicU64 = AtomicU64::new(0);
    let turn = TURNS.fetch_add(1, Ordering::Relaxed);
    let high = splitmix64(now_nanos() ^ turn);
    let low = splitmix64(high ^ turn.rotate_left(32));
    let mut bytes = [0_u8; MINTED_BYTES];
    bytes[..8].copy_from_slice(&high.to_be_bytes());
    bytes[8..].copy_from_slice(&low.to_be_bytes());
    bytes
}

/// How many fresh bytes one call draws: the payload of a KSUID, which is the longest of the
/// three identifiers' random halves.
const MINTED_BYTES: usize = 16;

/// The instant a KSUID's four timestamp bytes count seconds from: 1 400 000 000 seconds
/// after the Unix epoch, which is the KSUID format's own epoch.
pub(super) const KSUID_EPOCH_SECONDS: u64 = 1_400_000_000;

/// How many bytes a KSUID holds: four of timestamp and sixteen of payload.
const KSUID_BYTES: usize = 20;

/// How many characters a KSUID is written as, which is the width 20 bytes take in base62.
pub(super) const KSUID_LEN: usize = 27;

/// The alphabet a KSUID is written in: base62, digits before the upper case before the lower.
pub(super) const BASE62_ALPHABET: &[u8; 62] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// How many characters a ULID is written as: ten of timestamp and sixteen of randomness.
pub(super) const ULID_LEN: usize = 26;

/// How many bits of randomness a ULID carries, which is what its last sixteen characters
/// hold.
const ULID_RANDOM_BITS: u32 = 80;

/// How many bytes those bits take.
const ULID_RANDOM_BYTES: usize = 10;

/// The largest millisecond a ULID's 48-bit timestamp can hold.
const MAX_ULID_MILLIS: u64 = (1_u64 << 48) - 1;

/// The alphabet a ULID is written in: Crockford's base32, which leaves out the letters a
/// reader confuses with a digit (`I`, `L`, `O`, `U`).
pub(super) const CROCKFORD_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// `bytes` as a big-endian number written in base62, padded with the alphabet's zero to
/// `width` characters.
///
/// The division is over the byte string itself, which is how a number wider than any integer
/// this target holds is converted: each pass divides the whole string by the base and keeps
/// the remainder as the next digit, least significant first.
fn base62(bytes: &[u8], width: usize) -> String {
    let base = u32::try_from(BASE62_ALPHABET.len()).unwrap_or(62);
    let mut digits: Vec<u8> = Vec::with_capacity(width);
    let mut value = bytes.to_vec();
    while value.iter().any(|byte| *byte != 0) {
        let mut carry = 0_u32;
        for byte in &mut value {
            let current = (carry << 8) | u32::from(*byte);
            *byte = u8::try_from(current / base).unwrap_or_default();
            carry = current % base;
        }
        digits.push(BASE62_ALPHABET[carry as usize]);
    }
    while digits.len() < width {
        digits.push(BASE62_ALPHABET[0]);
    }
    digits.reverse();
    String::from_utf8(digits).unwrap_or_default()
}

/// `value` as [`ULID_LEN`] characters of Crockford base32, most significant first — the
/// 128-bit number a ULID is.
fn crockford_base32(value: u128) -> String {
    (0..ULID_LEN)
        .map(|place| {
            let shift = 5 * (ULID_LEN - 1 - place);
            let digit = ((value >> shift) & 0x1f) as usize;
            char::from(CROCKFORD_ALPHABET[digit])
        })
        .collect()
}

/// The second this call was made in, counted from the Unix epoch.
fn now_seconds() -> u64 {
    now_millis() / 1_000
}

/// The millisecond this call was made in, counted from the Unix epoch.
fn now_millis() -> u64 {
    ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a minted KSUID is [`KSUID_LEN`] characters of [`BASE62_ALPHABET`] whose first
    /// four decoded bytes are the second it was minted in, counted from
    /// [`KSUID_EPOCH_SECONDS`], and whose payload differs between calls.
    #[test]
    fn a_ksuid_carries_the_second_it_was_minted_in() {
        let before = now_seconds();
        let minted: Vec<String> = (0..8).map(|_| auto_ksuid()).collect();
        let after = now_seconds();
        for value in &minted {
            assert_eq!(
                value.chars().count(),
                KSUID_LEN,
                "case {value:?}: expected {KSUID_LEN} characters, got {}",
                value.chars().count()
            );
            assert!(
                value
                    .bytes()
                    .all(|byte| BASE62_ALPHABET.contains(&byte)),
                "case {value:?}: expected base62 characters only"
            );
            let seconds = decoded_ksuid_seconds(value);
            assert!(
                (before..=after).contains(&seconds),
                "case {value:?}: expected the second it was minted in, {before}..={after}, got \
                 {seconds}"
            );
        }
        let mut distinct = minted.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            minted.len(),
            "case \"several calls in one run\": expected a fresh payload per call, got {minted:?}"
        );
    }

    /// The Unix second the first four bytes of `ksuid` state, read back by decoding the
    /// whole base62 value.
    fn decoded_ksuid_seconds(ksuid: &str) -> u64 {
        let mut value = [0_u8; KSUID_BYTES];
        for digit in ksuid.bytes() {
            let place = BASE62_ALPHABET
                .iter()
                .position(|held| *held == digit)
                .unwrap_or_default();
            let mut carry = u32::try_from(place).unwrap_or_default();
            for byte in value.iter_mut().rev() {
                let current = u32::from(*byte) * 62 + carry;
                *byte = u8::try_from(current & 0xff).unwrap_or_default();
                carry = current >> 8;
            }
        }
        let stamp = u32::from_be_bytes([value[0], value[1], value[2], value[3]]);
        u64::from(stamp) + KSUID_EPOCH_SECONDS
    }

    /// RULE: a minted ULID is [`ULID_LEN`] characters of [`CROCKFORD_ALPHABET`] whose first
    /// ten characters are the millisecond it was minted in and whose last sixteen differ
    /// between calls.
    #[test]
    fn a_ulid_carries_the_millisecond_it_was_minted_in() {
        let before = now_millis();
        let minted: Vec<String> = (0..8).map(|_| auto_ulid()).collect();
        let after = now_millis();
        let mut randomness: Vec<String> = Vec::new();
        for value in &minted {
            assert_eq!(
                value.chars().count(),
                ULID_LEN,
                "case {value:?}: expected {ULID_LEN} characters, got {}",
                value.chars().count()
            );
            assert!(
                value.bytes().all(|byte| CROCKFORD_ALPHABET.contains(&byte)),
                "case {value:?}: expected Crockford base32 characters only"
            );
            let millis = decoded_ulid_millis(value);
            assert!(
                (before..=after).contains(&millis),
                "case {value:?}: expected the millisecond it was minted in, \
                 {before}..={after}, got {millis}"
            );
            randomness.push(value[ULID_LEN - 16..].to_string());
        }
        let mut distinct = randomness.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            randomness.len(),
            "case \"several calls in one run\": expected a fresh random part per call, got \
             {randomness:?}"
        );
    }

    /// The millisecond the first ten characters of `ulid` state.
    fn decoded_ulid_millis(ulid: &str) -> u64 {
        ulid.bytes().take(10).fold(0_u64, |carried, digit| {
            let place = CROCKFORD_ALPHABET
                .iter()
                .position(|held| *held == digit)
                .unwrap_or_default();
            carried * 32 + u64::try_from(place).unwrap_or_default()
        })
    }

    /// RULE's edge: the conversions are total — the zero value is written as the alphabet's
    /// zero, padded to the identifier's own width.
    #[test]
    fn the_zero_value_is_written_as_padded_zeroes() {
        assert_eq!(
            base62(&[0_u8; KSUID_BYTES], KSUID_LEN),
            "0".repeat(KSUID_LEN),
            "case \"a KSUID of zero bytes\": expected the padded zero"
        );
        assert_eq!(
            crockford_base32(0),
            "0".repeat(ULID_LEN),
            "case \"a ULID of zero\": expected the padded zero"
        );
    }
}
