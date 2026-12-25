// SPDX-License-Identifier: CC0-1.0

//! Which `StartSelector` member a `GetMedia` read actually READS.
//!
//! The rule under test, one level above any single call:
//!
//! > A `GetMedia` read resolves its cursor from the companion member its
//! > `StartSelectorType` names, and from that member alone: a companion member the chosen
//! > type does not read is not decoded, not range-checked and never a refusal, so the call
//! > answers exactly what the same request without that member answers — while the member
//! > the chosen type DOES read is validated, and a value it cannot be read at is refused
//! > `InvalidArgumentException` (HTTP 400).
//!
//! `StartSelector$StartSelectorType` states which member each type carries: a
//! `FRAGMENT_NUMBER` read "must also specify the `AfterFragmentNumber` parameter", a
//! `PRODUCER_TIMESTAMP` or `SERVER_TIMESTAMP` read specifies "the timestamp by adding
//! `StartTimestamp`", a `CONTINUATION_TOKEN` read reads "using the specified continuation
//! token", and of `NOW`, `EARLIEST` and `CONTINUATION_TOKEN` it says "you don't provide any
//! additional information in the `startSelector`";
//! `StartSelector$StartTimestamp` says the timestamp "is required if you choose the
//! PRODUCER_TIMESTAMP or the SERVER_TIMESTAMP as the `startSelectorType`".
//!
//! The first table spans what the rule generalises over: every modelled selector type,
//! crossed with every companion member that type does NOT read, crossed with the forms such
//! an unread value takes — a timestamp the epoch-millisecond space cannot hold at either
//! end, one at its largest representable second, a well-formed recent instant, a fragment
//! number no fragment of the stream carries, and a continuation token this service never
//! minted. The recorded call (`EARLIEST` carrying an unreadable `StartTimestamp`) is one row.
//!
//! The second table takes the other half of the rule: for the two types that DO read
//! `StartTimestamp`, each bound of the millisecond space and a value just outside it.

use bytes::Bytes;

use crate::control_plane_stream_reads::{error_code, status, Harness};
use crate::get_media::{assert_same_media_apart_from_credentials, split_payload};
use crate::refusal_message_fidelity::message;

/// The media every stream in this suite is seeded with: three chunks of different lengths
/// and contents, so a payload that served the wrong run of the log cannot pass.
const MEDIA: &[&[u8]] = &[b"companion-chunk-one", b"2", b"\x00\x01\xff-third-chunk"];

/// The sentence a `StartTimestamp` the epoch-millisecond space cannot hold is refused with,
/// written out here rather than read off the handler's own constant: a test that re-asserted
/// that constant would follow any drift of it instead of pinning the wording.
const OUT_OF_RANGE_MESSAGE: &str = "StartSelector.StartTimestamp is out of range.";

/// Every modelled `StartSelectorType` with the companion member it reads, from
/// `StartSelector`'s own member documentation quoted in this module's header
/// (`smithy_query(query="shape", shape="StartSelector")`). `None` is a type that reads none
/// of the three companions.
const SELECTOR_TYPES: &[(&str, Option<&str>)] = &[
    ("NOW", None),
    ("EARLIEST", None),
    ("FRAGMENT_NUMBER", Some("AfterFragmentNumber")),
    ("PRODUCER_TIMESTAMP", Some("StartTimestamp")),
    ("SERVER_TIMESTAMP", Some("StartTimestamp")),
    ("CONTINUATION_TOKEN", Some("ContinuationToken")),
];

/// An epoch second whose milliseconds overflow the signed 64-bit millisecond space, and one
/// that underflows it: the two values a cursor resolved from `StartTimestamp` cannot be read
/// at.
const SECONDS_ABOVE_THE_MILLISECOND_SPACE: f64 = 1.0e16;
const SECONDS_BELOW_THE_MILLISECOND_SPACE: f64 = -1.0e16;

/// The largest whole epoch second that IS still representable in that space
/// (`9.0e15 * 1000` is under `i64::MAX`), and a plain recent instant.
const SECONDS_AT_THE_TOP_OF_THE_MILLISECOND_SPACE: f64 = 9.0e15;
const A_RECENT_SECOND: f64 = 1_761_000_000.0;

/// The companion values an unread member is probed with: the member, how the case names the
/// value, and the value itself. `AfterFragmentNumber` and `ContinuationToken` satisfy their
/// modelled `@length`/`@pattern` (1..128, `^[0-9]+$` and `^[a-zA-Z0-9_\.\-]+$`), so the
/// boundary validator admits them and the handler is what decides their fate; both values are
/// ones the arm that READS them refuses.
fn unread_probes() -> Vec<(&'static str, &'static str, serde_json::Value)> {
    vec![
        (
            "StartTimestamp",
            "an epoch second above the millisecond space",
            serde_json::json!(SECONDS_ABOVE_THE_MILLISECOND_SPACE),
        ),
        (
            "StartTimestamp",
            "an epoch second below the millisecond space",
            serde_json::json!(SECONDS_BELOW_THE_MILLISECOND_SPACE),
        ),
        (
            "StartTimestamp",
            "the largest epoch second the millisecond space holds",
            serde_json::json!(SECONDS_AT_THE_TOP_OF_THE_MILLISECOND_SPACE),
        ),
        (
            "StartTimestamp",
            "a well-formed recent instant",
            serde_json::json!(A_RECENT_SECOND),
        ),
        (
            "AfterFragmentNumber",
            "a fragment number no fragment of the stream carries",
            serde_json::json!("987654321"),
        ),
        (
            "ContinuationToken",
            "a token this service never minted",
            serde_json::json!("not-a-token-we-minted"),
        ),
    ]
}

/// The fragment numbers the chunks of `response` carry, in the order the payload wrote them.
fn delivered(case: &str, response: &http::Response<Bytes>, expected: &[&[u8]]) -> Vec<String> {
    split_payload(case, response.body(), expected)
        .iter()
        .map(|chunk| chunk.tag("AWS_KINESISVIDEO_FRAGMENT_NUMBER"))
        .collect()
}

/// RULE: a companion member the request's `StartSelectorType` does not read changes nothing
/// about the answer — the read is served exactly as the same request without it.
#[tokio::test]
async fn a_companion_member_the_selector_type_does_not_read_is_ignored() {
    let harness = Harness::new();
    let arn = harness.create_stream("unread-companions").await;
    let numbers = harness.produce(Some("unread-companions"), None, MEDIA);
    let addressing = serde_json::json!({ "StreamName": "unread-companions" });

    // The continuation token of the FIRST chunk, which the `CONTINUATION_TOKEN` baseline
    // resumes after: taken from a read of its own so no row depends on how a token is spelled.
    let seeding_read = harness
        .get_media(
            &addressing,
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&seeding_read),
        200,
        "setup \"mint a token\": expected HTTP 200, got {} ({})",
        status(&seeding_read),
        error_code(&seeding_read)
    );
    let first_token = split_payload("setup \"mint a token\"", seeding_read.body(), MEDIA)
        .first()
        .map(|chunk| chunk.tag("AWS_KINESISVIDEO_CONTINUATION_TOKEN"))
        .unwrap_or_default();
    assert!(
        !first_token.is_empty(),
        "setup \"mint a token\": the first chunk must carry a continuation token"
    );

    // Per selector type: the selector a request of that type carries on its own, and the
    // fragment numbers that selector must deliver over the seeded log of three fragments.
    let baselines: Vec<(&str, serde_json::Value, Vec<String>)> = vec![
        (
            "NOW",
            serde_json::json!({ "StartSelectorType": "NOW" }),
            numbers[2..].to_vec(),
        ),
        (
            "EARLIEST",
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
            numbers.clone(),
        ),
        (
            "FRAGMENT_NUMBER",
            serde_json::json!({
                "StartSelectorType": "FRAGMENT_NUMBER",
                "AfterFragmentNumber": numbers[0],
            }),
            numbers[1..].to_vec(),
        ),
        (
            "PRODUCER_TIMESTAMP",
            serde_json::json!({ "StartSelectorType": "PRODUCER_TIMESTAMP", "StartTimestamp": 0.0 }),
            numbers.clone(),
        ),
        (
            "SERVER_TIMESTAMP",
            serde_json::json!({ "StartSelectorType": "SERVER_TIMESTAMP", "StartTimestamp": 0.0 }),
            numbers.clone(),
        ),
        (
            "CONTINUATION_TOKEN",
            serde_json::json!({
                "StartSelectorType": "CONTINUATION_TOKEN",
                "ContinuationToken": first_token,
            }),
            numbers[1..].to_vec(),
        ),
    ];

    for (selector_type, baseline, expected_numbers) in baselines {
        let reads = SELECTOR_TYPES
            .iter()
            .find(|(name, _)| *name == selector_type)
            .map(|(_, member)| *member)
            .unwrap_or_else(|| panic!("case {selector_type:?}: the type must be a modelled one"));
        // The media the expected run of the log is made of, which is what the payload is
        // split by.
        let expected_media: Vec<&[u8]> = numbers
            .iter()
            .enumerate()
            .filter(|(_, number)| expected_numbers.contains(number))
            .map(|(index, _)| MEDIA[index])
            .collect();

        let base_case = format!("{selector_type} alone");
        let base_response = harness.get_media(&addressing, baseline.clone()).await;
        assert_eq!(
            status(&base_response),
            200,
            "case {base_case:?}: expected HTTP 200, got {} ({})",
            status(&base_response),
            error_code(&base_response)
        );
        assert_eq!(
            delivered(&base_case, &base_response, &expected_media),
            expected_numbers,
            "case {base_case:?}: expected fragments {expected_numbers:?}"
        );

        for (member, value_case, value) in unread_probes() {
            if reads == Some(member) {
                // The member this type DOES read: its value decides the cursor, so it is not
                // an unread companion and belongs to the refusal table below.
                continue;
            }
            let case = format!("{selector_type} carrying {member} = {value_case}");
            let mut selector = baseline.as_object().cloned().unwrap_or_default();
            selector.insert(member.to_string(), value.clone());
            let response = harness
                .get_media(&addressing, serde_json::Value::Object(selector))
                .await;
            assert_eq!(
                status(&response),
                200,
                "case {case:?}: an unread companion must not refuse the read, got {} ({}) {:?}",
                status(&response),
                error_code(&response),
                message(&response)
            );
            assert_eq!(
                delivered(&case, &response, &expected_media),
                expected_numbers,
                "case {case:?}: expected fragments {expected_numbers:?}"
            );
            // The payload the baseline answers, chunk for chunk, each read's own resumption
            // credential aside ([`assert_same_media_apart_from_credentials`]).
            assert_same_media_apart_from_credentials(
                &format!("{case}: the payload {base_case:?} answers"),
                base_response.body(),
                response.body(),
                &expected_media,
            );
        }
    }

    // The same rule by the stream's other identifier: addressing is not what makes an unread
    // companion harmless.
    let by_arn = serde_json::json!({ "StreamARN": arn });
    let case = "EARLIEST by ARN carrying an unreadable StartTimestamp";
    let response = harness
        .get_media(
            &by_arn,
            serde_json::json!({
                "StartSelectorType": "EARLIEST",
                "StartTimestamp": SECONDS_ABOVE_THE_MILLISECOND_SPACE,
            }),
        )
        .await;
    assert_eq!(
        status(&response),
        200,
        "case {case:?}: expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    assert_eq!(
        delivered(case, &response, MEDIA),
        numbers,
        "case {case:?}: expected every fragment {numbers:?}"
    );
}

/// RULE: the member the selector type DOES read is validated — a `StartTimestamp` outside the
/// epoch-millisecond space is refused `InvalidArgumentException` (400) by the two types that
/// read it, and a value inside it is served.
#[tokio::test]
async fn the_timestamp_selectors_still_refuse_a_start_timestamp_they_cannot_read() {
    let harness = Harness::new();
    harness.create_stream("read-companion").await;
    let numbers = harness.produce(Some("read-companion"), None, MEDIA);
    let addressing = serde_json::json!({ "StreamName": "read-companion" });

    // (how the case names the value, the value, whether the millisecond space holds it)
    let values: &[(&str, f64, bool)] = &[
        (
            "an epoch second above the millisecond space",
            SECONDS_ABOVE_THE_MILLISECOND_SPACE,
            false,
        ),
        (
            "an epoch second below the millisecond space",
            SECONDS_BELOW_THE_MILLISECOND_SPACE,
            false,
        ),
        (
            "the largest epoch second the millisecond space holds",
            SECONDS_AT_THE_TOP_OF_THE_MILLISECOND_SPACE,
            true,
        ),
        ("a well-formed recent instant", A_RECENT_SECOND, true),
        ("the epoch itself", 0.0, true),
    ];

    for selector_type in ["PRODUCER_TIMESTAMP", "SERVER_TIMESTAMP"] {
        for (value_case, value, representable) in values {
            let case = format!("{selector_type} with {value_case}");
            let response = harness
                .get_media(
                    &addressing,
                    serde_json::json!({
                        "StartSelectorType": selector_type,
                        "StartTimestamp": value,
                    }),
                )
                .await;
            if *representable {
                assert_eq!(
                    status(&response),
                    200,
                    "case {case:?}: a readable instant must be served, got {} ({})",
                    status(&response),
                    error_code(&response)
                );
                continue;
            }
            assert_eq!(
                status(&response),
                400,
                "case {case:?}: expected HTTP 400, got {}",
                status(&response)
            );
            assert_eq!(
                error_code(&response),
                "InvalidArgumentException",
                "case {case:?}: expected InvalidArgumentException, got {:?}",
                error_code(&response)
            );
            assert_eq!(
                message(&response),
                OUT_OF_RANGE_MESSAGE,
                "case {case:?}: expected {OUT_OF_RANGE_MESSAGE:?}, got {:?}",
                message(&response)
            );
        }
    }

    // And the refusal changed nothing: the log still reads back whole.
    let after = harness
        .get_media(
            &addressing,
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&after),
        200,
        "case \"read back after the refusals\": expected HTTP 200, got {} ({})",
        status(&after),
        error_code(&after)
    );
    assert_eq!(
        delivered("read back after the refusals", &after, MEDIA),
        numbers,
        "case \"read back after the refusals\": expected every fragment {numbers:?}"
    );
}
