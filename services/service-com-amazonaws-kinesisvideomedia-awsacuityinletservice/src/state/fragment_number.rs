// SPDX-License-Identifier: CC0-1.0

//! The fragment number a stream's media log mints, and how a number a REQUEST carried is
//! read back.
//!
//! A fragment number is the identifier a consumer stores and replays a stream from
//! (`StartSelector$AfterFragmentNumber`, `Fragment$FragmentNumber`), and Kinesis Video
//! Streams issues it per STREAM: no two streams of one account are ever issued the same
//! number, and a number one stream issued names no fragment of another — so a consumer that
//! resumes the wrong stream with a checkpointed number is told so instead of being served
//! another stream's media.
//!
//! That is a property of the NUMBER, not of a lookup: the service reads the value a request
//! carried back as the identifier it issued, which is what lets it tell a value it never
//! issued from one issued for a different stream. So a number this service mints STATES what
//! it is — a version, the stream it belongs to, the position in that stream's numbering, and
//! a checksum over all three — written as the decimal digits the modelled
//! `FragmentNumberString` admits (`^[0-9]+$`, 1 to 128 characters,
//! `smithy_query(query="shape", shape="FragmentNumberString")`), at one fixed width:
//!
//! ```text
//!   9  00000000000000000123  000000000000000001  12345678
//!   ^  ^                     ^                   ^
//!   |  the stream's key      the position        the checksum
//!   the version
//! ```
//!
//! Reading one back therefore has exactly the two outcomes this plane reports, and they are
//! the two sentences it reports them with
//! ([`crate::ops::get_media`]): a value that is no fragment number at all — any other width,
//! or another version than the one this service issues — is refused as an invalid VERSION,
//! and one that is a fragment number but not of the stream the request addressed, or whose
//! digits do not add up, is refused as an invalid CHECKSUM.
//!
//! The numbering itself stays what it was: the position is the stream's own counter, minted
//! from `1` upwards in the order fragments are received over the stream's whole lifetime
//! ([`super::MediaStream::next_fragment_number`]), so one number never names two chunks of a
//! stream and the numbers of one stream rise with ingestion order — which, at this fixed
//! width and with one key per stream, is also the order the decimal VALUES rise in, the order
//! both read planes report a stream's fragments in
//! (`::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::fragment_number_order`).

use ::sha2::{Digest, Sha256};

/// The version every fragment number this service issues states, as its leading digit.
///
/// It is what tells a fragment number from any other decimal value a caller may send, and so
/// the field the "invalid version" refusal is about. Non-zero, so the number it leads never
/// carries a leading zero and one fragment has one spelling.
const VERSION_DIGIT: char = '9';

/// How many digits the stream's key takes: the whole of a 64-bit value's decimal width, so
/// every key is written in full.
const STREAM_KEY_DIGITS: usize = 20;

/// How many digits the position in the stream's numbering takes. Wider than any count of
/// fragments an ingest can reach, so the field never overflows into the one beside it.
const POSITION_DIGITS: usize = 18;

/// How many digits the checksum takes.
const CHECKSUM_DIGITS: usize = 8;

/// The modulus the checksum is taken at, from its width.
const CHECKSUM_MODULUS: u64 = 100_000_000;

/// How many digits one fragment number has, in total: one version, the stream's key, the
/// position and the checksum.
pub const FRAGMENT_NUMBER_DIGITS: usize = 1 + STREAM_KEY_DIGITS + POSITION_DIGITS + CHECKSUM_DIGITS;

/// Why a value a request carried is no fragment number of the stream it addressed.
///
/// The two readings a fragment number has, which the read plane states as the two sentences
/// it refuses such a value with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FragmentNumberFault {
    /// The value is no fragment number at all: another width, or a version this service does
    /// not issue.
    Version,
    /// The value IS a fragment number, but not one issued for the stream the request
    /// addressed — or its digits do not add up to the checksum it states.
    Checksum,
}

/// The fragment number the stream `stream_arn` names issues for `position` in its own
/// numbering.
///
/// The one place a fragment number is written, so what a log mints and what a later request
/// is read against cannot drift apart.
#[must_use]
pub fn fragment_number_text(stream_arn: &str, position: u64) -> String {
    let key_width = STREAM_KEY_DIGITS;
    let position_width = POSITION_DIGITS;
    let checksum_width = CHECKSUM_DIGITS;
    let fields = format!(
        "{VERSION_DIGIT}{:0>key_width$}{:0>position_width$}",
        stream_key(stream_arn),
        position
    );
    let checksum = checksum_of(&fields);
    format!("{fields}{checksum:0>checksum_width$}")
}

/// The position in the numbering of the stream `stream_arn` names that `value` states, or
/// why `value` is no fragment number of that stream.
///
/// The whole value decides it: the width and the version first — a value of any other shape
/// is no fragment number, whatever stream it is presented against — then the stream's own key
/// and the checksum the number states over its fields, which is what a number issued for
/// ANOTHER stream fails here.
pub fn fragment_position_of(value: &str, stream_arn: &str) -> Result<u64, FragmentNumberFault> {
    let fields = stated_fields(value).ok_or(FragmentNumberFault::Version)?;
    if fields.stream_key != stream_key(stream_arn) || fields.checksum != checksum_of(fields.stated) {
        return Err(FragmentNumberFault::Checksum);
    }
    Ok(fields.position)
}

/// The position in its own stream's numbering that `value` states, for a value this service
/// MINTED — the numbers one media log holds.
///
/// Reads the field alone: which stream the number belongs to is already known for a number
/// read off that stream's own log, and is what [`fragment_position_of`] decides for a value a
/// request carried. `None` for text that is no fragment number.
#[must_use]
pub fn fragment_position_in(value: &str) -> Option<u64> {
    stated_fields(value).map(|fields| fields.position)
}

/// What one fragment number states: the fields it carries, and the digits the checksum is
/// taken over.
struct StatedFields<'a> {
    /// The key of the stream the number was issued for.
    stream_key: u64,
    /// The position in that stream's numbering.
    position: u64,
    /// The checksum the number states.
    checksum: u64,
    /// The digits that checksum is taken over: the version, the key and the position.
    stated: &'a str,
}

/// The fields `value` states, when it is written the one way this service writes a fragment
/// number: `None` for every other text, which is no fragment number whatever stream it is
/// presented against.
fn stated_fields(value: &str) -> Option<StatedFields<'_>> {
    if value.len() != FRAGMENT_NUMBER_DIGITS || !value.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let (stated, checksum) = value.split_at(FRAGMENT_NUMBER_DIGITS - CHECKSUM_DIGITS);
    let (version, rest) = stated.split_at(1);
    if !version.starts_with(VERSION_DIGIT) {
        return None;
    }
    let (stream_key, position) = rest.split_at(STREAM_KEY_DIGITS);
    Some(StatedFields {
        stream_key: stream_key.parse().ok()?,
        position: position.parse().ok()?,
        checksum: checksum.parse().ok()?,
        stated,
    })
}

/// The key the stream `stream_arn` names issues its fragment numbers under: a digest of the
/// identity the control plane minted for THIS incarnation of the stream.
///
/// Taken over the ARN, because that is the one identity both planes address a stream by and
/// it carries the stream's creation instant: a stream deleted and created again under one
/// name issues numbers of its own rather than inheriting the previous incarnation's, and a
/// stream whose media log this store has dropped goes on issuing the numbers it was issuing
/// before, since the key is computed from the stream rather than held beside its media.
fn stream_key(stream_arn: &str) -> u64 {
    let digest = Sha256::digest(stream_arn.as_bytes());
    let mut leading = [0u8; 8];
    leading.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(leading)
}

/// The checksum a fragment number states over the digits `fields`: a digest of them, reduced
/// to the field's own width.
fn checksum_of(fields: &str) -> u64 {
    let digest = Sha256::digest(fields.as_bytes());
    let mut leading = [0u8; 8];
    leading.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(leading) % CHECKSUM_MODULUS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two streams of one account, as the control plane mints their ARNs: one name, two
    /// incarnations, plus a stream of another name.
    const ALPHA: &str = "arn:aws:kinesisvideo:us-east-1:000000000000:stream/alpha/1700000000000";
    const BETA: &str = "arn:aws:kinesisvideo:us-east-1:000000000000:stream/beta/1700000000000";
    const ALPHA_AGAIN: &str =
        "arn:aws:kinesisvideo:us-east-1:000000000000:stream/alpha/1800000000000";

    /// The positions a stream's numbering reaches that the rows below span: the first, the
    /// ones around it, and far larger ones.
    const POSITIONS: &[u64] = &[1, 2, 3, 9, 10, 1_024, 999_999, 4_294_967_295];

    /// RULE: a fragment number states the position it was issued for in the stream it was
    /// issued for, and reads back as that position against that stream alone — against any
    /// other stream it is a number whose checksum does not hold.
    #[test]
    fn a_fragment_number_reads_back_only_against_the_stream_it_was_issued_for() {
        for position in POSITIONS.iter().copied() {
            for (case, arn) in [("alpha", ALPHA), ("beta", BETA), ("alpha again", ALPHA_AGAIN)] {
                let case = format!("{case} at position {position}");
                let number = fragment_number_text(arn, position);
                assert_eq!(
                    number.len(),
                    FRAGMENT_NUMBER_DIGITS,
                    "case {case:?}: a fragment number is {FRAGMENT_NUMBER_DIGITS} digits, \
                     got {number:?}"
                );
                assert!(
                    number.bytes().all(|digit| digit.is_ascii_digit()),
                    "case {case:?}: a fragment number is decimal digits, got {number:?}"
                );
                assert_eq!(
                    fragment_position_of(&number, arn),
                    Ok(position),
                    "case {case:?}: {number:?} must read back as position {position}"
                );
                assert_eq!(
                    fragment_position_in(&number),
                    Some(position),
                    "case {case:?}: {number:?} states position {position}"
                );
                for other in [ALPHA, BETA, ALPHA_AGAIN] {
                    if other == arn {
                        continue;
                    }
                    assert_eq!(
                        fragment_position_of(&number, other),
                        Err(FragmentNumberFault::Checksum),
                        "case {case:?}: {number:?} is no fragment number of {other}"
                    );
                }
            }
        }
    }

    /// RULE: no two streams of one account are issued one number, at any position of either
    /// stream's numbering.
    #[test]
    fn two_streams_are_never_issued_one_number() {
        let mut issued: Vec<(String, &str, u64)> = Vec::new();
        for arn in [ALPHA, BETA, ALPHA_AGAIN] {
            for position in POSITIONS.iter().copied() {
                issued.push((fragment_number_text(arn, position), arn, position));
            }
        }
        for (index, (number, arn, position)) in issued.iter().enumerate() {
            for (other, other_arn, other_position) in issued.iter().skip(index + 1) {
                assert_ne!(
                    number, other,
                    "case \"{arn} at {position} against {other_arn} at {other_position}\": \
                     two issued numbers must differ, both read {number:?}"
                );
            }
        }
    }

    /// RULE: within one stream the numbers rise with the positions they were issued for, so
    /// the value a number spells orders a stream's fragments by ingestion order.
    #[test]
    fn one_streams_numbers_rise_with_its_numbering() {
        for arn in [ALPHA, BETA, ALPHA_AGAIN] {
            let numbers: Vec<String> = POSITIONS
                .iter()
                .copied()
                .map(|position| fragment_number_text(arn, position))
                .collect();
            for window in numbers.windows(2) {
                let (earlier, later) = (&window[0], &window[1]);
                assert!(
                    earlier < later,
                    "case {arn:?}: {earlier:?} was issued before {later:?}, so it must spell the \
                     smaller value"
                );
            }
        }
    }

    /// RULE: a value that is no fragment number — any other width, a version this service does
    /// not issue, a non-decimal character — is refused as an invalid version, whatever stream
    /// it is presented against; a value of the right shape whose digits do not add up is
    /// refused as an invalid checksum.
    #[test]
    fn a_value_that_is_no_fragment_number_states_which_field_it_missed() {
        let issued = fragment_number_text(ALPHA, 7);
        let mut wrong_version = issued.clone();
        wrong_version.replace_range(..1, "8");
        let mut wrong_checksum = issued.clone();
        let last = wrong_checksum.len() - 1;
        let digit = if wrong_checksum.as_bytes()[last] == b'0' {
            "1"
        } else {
            "0"
        };
        wrong_checksum.replace_range(last.., digit);
        let mut wrong_position = issued.clone();
        wrong_position.replace_range(1 + STREAM_KEY_DIGITS..2 + STREAM_KEY_DIGITS, "5");
        // (case, the value, the fault it states) — the rows span the width (the modelled
        // minimum and maximum, one digit either side of a number's own width), the version
        // digit, and the fields a number of the right shape carries.
        let rows: Vec<(&str, String, FragmentNumberFault)> = vec![
            (
                "a value at the modelled minimum length",
                "7".to_string(),
                FragmentNumberFault::Version,
            ),
            (
                "a value at the modelled maximum length",
                "9".repeat(128),
                FragmentNumberFault::Version,
            ),
            (
                "an arbitrary mid-length number",
                "987654321".to_string(),
                FragmentNumberFault::Version,
            ),
            (
                "one digit short of a fragment number",
                issued[..issued.len() - 1].to_string(),
                FragmentNumberFault::Version,
            ),
            (
                "one digit past a fragment number",
                format!("{issued}0"),
                FragmentNumberFault::Version,
            ),
            (
                "a version this service does not issue",
                wrong_version,
                FragmentNumberFault::Version,
            ),
            (
                "a number of the right shape whose checksum does not hold",
                wrong_checksum,
                FragmentNumberFault::Checksum,
            ),
            (
                "a number of the right shape naming another position",
                wrong_position,
                FragmentNumberFault::Checksum,
            ),
        ];
        for (case, value, fault) in &rows {
            for arn in [ALPHA, BETA] {
                assert_eq!(
                    fragment_position_of(value, arn),
                    Err(*fault),
                    "case {case:?} against {arn}: expected {fault:?} for {value:?}"
                );
            }
        }
        // The positive control: the number as it was issued still reads back, so the rows
        // above refuse a value that is no fragment number rather than every value.
        assert_eq!(
            fragment_position_of(&issued, ALPHA),
            Ok(7),
            "case \"the issued number\": {issued:?} must still read back as position 7"
        );
    }
}
