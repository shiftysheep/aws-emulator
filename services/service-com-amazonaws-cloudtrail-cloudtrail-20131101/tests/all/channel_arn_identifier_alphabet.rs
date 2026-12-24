// SPDX-License-Identifier: CC0-1.0

//! The ALPHABET a channel ARN's resource identifier is written in, and which of the two
//! channel refusals a value outside it earns.
//!
//! Every case goes over the wire through the shared [`Emulator`] harness — an `awsJson1_1`
//! `POST /` dispatched by the same `MultiServiceRouter` the production router serves — so
//! what is asserted is what a client sees: the HTTP status, the error code, and the message.
//!
//! The rule under test: a channel identifier written as an ARN names a channel only when its
//! resource half is written the way every published channel identifier is — ASCII letters,
//! digits and hyphens: the `UUID` CloudTrail mints a channel id as, and the digits of the ARN
//! format the model's own `CloudTrailARNInvalidException` doc shows
//! (`arn:aws:cloudtrail:us-east-2:123456789012:channel/01234567890`). The member's modelled
//! `@pattern` is wider than that (`ChannelArn`: `^[a-zA-Z0-9._/\-:]+$`, which also admits
//! `.`, `_`, `/` and `:` so it can spell the ARN's own separators), so a value carrying one
//! of those INSIDE the resource identifier passes modelled validation and is still no channel
//! ARN: it is refused with `ChannelARNInvalidException` and the ARN-format sentence, not
//! reported as an absent channel — the two mean different things to a caller (fix the input
//! versus create the channel). An identifier whose resource half IS in that alphabet and
//! names nothing is the absent channel.
//!
//! The rule belongs to the shared channel-identifier reader (`state::channels`), so it is
//! asserted over every operation that resolves one.

use serde_json::{json, Value};

use super::emulator::{Emulator, HOME_REGION};

/// The HTTP status every channel refusal of this service carries — including
/// `ChannelNotFoundException`, which the model annotates `@httpError(404)` and CloudTrail
/// answers 400 for on the wire.
const REFUSED_STATUS: u16 = 400;

/// The account every ARN this emulator mints names.
const ACCOUNT: &str = "000000000000";

/// A channel ARN naming `id` in [`HOME_REGION`].
fn channel_arn(id: &str) -> String {
    format!("arn:aws:cloudtrail:{HOME_REGION}:{ACCOUNT}:channel/{id}")
}

/// The id CloudTrail minted for a channel: the canonical `8-4-4-4-12` lowercase-hex `UUID`.
const MINTED_ID: &str = "5f0c2e9a-7d41-4b8e-a3c6-91e2d4b07f15";

/// How a channel operation addresses a channel: the member it names it in, and the request
/// the rest of that operation needs.
struct ChannelCall {
    operation: &'static str,
    member: &'static str,
    /// The other members the request carries, so the call is refused for the identifier and
    /// not for something the request left out.
    rest: fn() -> Value,
}

/// The operations that resolve a caller-supplied channel identifier through the registry's
/// own reader and word the refusal in the registry's shared sentences. (The TAGGING
/// operations resolve a channel ARN through the shared tagging-ARN reader, which has
/// recorded wording of its own — `tests/all/resource_tagging*.rs` covers those.)
const CHANNEL_CALLS: [ChannelCall; 3] = [
    ChannelCall {
        operation: "GetChannel",
        member: "Channel",
        rest: || json!({}),
    },
    ChannelCall {
        operation: "DeleteChannel",
        member: "Channel",
        rest: || json!({}),
    },
    ChannelCall {
        operation: "UpdateChannel",
        member: "Channel",
        rest: || json!({"Name": "renamed-channel"}),
    },
];

/// The request `call` makes for `identifier`.
fn request(call: &ChannelCall, identifier: &str) -> Value {
    let mut body = (call.rest)();
    body[call.member] = json!(identifier);
    body
}

/// RULE: a channel ARN whose resource identifier carries a character outside the identifier
/// alphabet is refused as a malformed ARN, naming the value the request carried.
///
/// The rows span the characters the member's `@pattern` admits that the identifier alphabet
/// does not (`_`, `.`, `/`, `:`), where in the identifier each sits (inside a minted id, at
/// its start, at its end, as the whole of it) and the empty identifier — and they are driven
/// against every operation that resolves a channel identifier.
#[tokio::test]
async fn a_channel_arn_whose_identifier_leaves_the_alphabet_is_malformed() {
    let emulator = Emulator::new();

    // (case, the resource half of the ARN)
    let identifiers: Vec<(String, String)> = {
        let mut rows: Vec<(String, String)> = Vec::new();
        for outside in ['_', '.', '/', ':'] {
            rows.push((
                format!("a minted id whose first separator is {outside:?}"),
                MINTED_ID.replacen('-', &outside.to_string(), 1),
            ));
            rows.push((
                format!("a minted id opening with {outside:?}"),
                format!("{outside}{MINTED_ID}"),
            ));
            rows.push((
                format!("a minted id closing with {outside:?}"),
                format!("{MINTED_ID}{outside}"),
            ));
            rows.push((
                format!("an identifier that is only {outside:?}"),
                outside.to_string(),
            ));
        }
        rows.push(("an empty identifier".to_string(), String::new()));
        rows
    };

    for call in &CHANNEL_CALLS {
        for (case, identifier) in &identifiers {
            let arn = channel_arn(identifier);
            let case = format!("{} with {case}", call.operation);
            let reply = emulator.call(call.operation, &request(call, &arn)).await;
            reply.expect_error(&case, REFUSED_STATUS, "ChannelARNInvalidException");
            let expected = format!("The format of the channel ARN {arn} is not valid.");
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }
    }
}

/// RULE: the other side of the same rule — a channel ARN whose resource identifier IS in the
/// alphabet names a channel, so one that no channel carries is reported ABSENT rather than
/// malformed.
///
/// The rows span the identifier forms that alphabet admits: the minted `UUID` form, the
/// digits the model's published ARN format shows, letters alone, and a hyphenated mix.
#[tokio::test]
async fn a_channel_arn_inside_the_alphabet_naming_nothing_is_absent() {
    let emulator = Emulator::new();

    let identifiers = [
        ("the minted UUID form", MINTED_ID.to_string()),
        (
            "the digits the published ARN format shows",
            "01234567890".to_string(),
        ),
        ("letters alone", "abcdef".to_string()),
        ("a hyphenated mix", "ab-12-CD".to_string()),
    ];

    for call in &CHANNEL_CALLS {
        for (case, identifier) in &identifiers {
            let arn = channel_arn(identifier);
            let case = format!("{} with {case}", call.operation);
            let reply = emulator.call(call.operation, &request(call, &arn)).await;
            reply.expect_error(&case, REFUSED_STATUS, "ChannelNotFoundException");
            let expected = format!("The channel {arn} was not found.");
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }
    }
}
