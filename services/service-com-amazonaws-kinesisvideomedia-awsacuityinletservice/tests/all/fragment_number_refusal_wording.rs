// SPDX-License-Identifier: CC0-1.0

//! The WORDING of `GetMedia`'s third state-level refusal: a `StartSelector` of type
//! `FRAGMENT_NUMBER` whose `AfterFragmentNumber` is not a fragment number of the stream the
//! request addressed.
//!
//! The rule under test, one level above any single call:
//!
//! > A fragment number is the identifier a STREAM issues, so the service reads the value a
//! > request carried back as that identifier rather than looking it up: a value it cannot
//! > read as a fragment number at all is refused HTTP 400 `InvalidArgumentException` with the
//! > fixed text `Invalid version : `, a space, and then the value exactly as the request sent
//! > it, while a value that IS a fragment number but not one issued for the addressed stream
//! > is refused the same class with the fixed sentence `Invalid checksum`. Neither sentence
//! > carries a value this service's STATE holds: not the stream's registered name, not the
//! > ARN the control plane minted for it, and nothing about which fragments it does hold. So
//! > the refusal states which of the caller's own values missed the requirement and tells it
//! > nothing about the streams this emulator serves.
//!
//! The rows span what the rule generalises over: the value's LENGTH (the modelled minimum and
//! maximum, one digit either side of a fragment number's own width), its VALUE (zero, an
//! arbitrary mid-length number), its FORM (a spelling of a value the log does hold, a number
//! of the right shape whose digits do not add up, a number shaped like a fragment number
//! Kinesis Video Streams itself issues), WHICH stream issued it (another stream of this
//! account, and a stream of the same name created again), and how the stream was addressed
//! (by name and by the minted ARN). The same value is refused against TWO streams whose
//! registered names and ARNs differ, which is what pins the sentence as independent of the
//! state: a message carrying anything the registry holds could not read the same for both.

use crate::control_plane_stream_reads::{error_code, status, Harness};
use crate::get_media::issued_fragment_number;
use crate::refusal_message_fidelity::message;

/// The media each stream of this suite is seeded with: three chunks, so each stream issues
/// three fragment numbers of its own.
const MEDIA: &[&[u8]] = &[b"first-chunk", b"second-chunk", b"third-chunk"];

/// The modelled bounds the length rows are built against: `StartSelector$AfterFragmentNumber`
/// targets `FragmentNumberString`, `@length(min: 1, max: 128)` and `@pattern("^[0-9]+$")`
/// (`smithy_query(query="shape", shape="StartSelector",
/// model_path="services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json")`).
/// A value outside either constraint is refused by the boundary validator instead, which is
/// a different refusal and not this one.
const FRAGMENT_NUMBER_MIN_LENGTH: usize = 1;
const FRAGMENT_NUMBER_MAX_LENGTH: usize = 128;

/// The sentence Kinesis Video Streams refuses a value that is no fragment number with,
/// written out here rather than read off the handler's own renderer: a test that re-asserted
/// that renderer would follow any drift of it instead of pinning the wording. The fixed text
/// is `Invalid version : ` followed by one more space, then the value the request carried.
fn invalid_version(value: &str) -> String {
    format!("Invalid version :  {value}")
}

/// The sentence a value that IS a fragment number but not one of the addressed stream is
/// refused with: fixed text end to end, with no part of it from the request or from this
/// service's state.
const INVALID_CHECKSUM: &str = "Invalid checksum";

/// RULE: every value that is no fragment number of the addressed stream is refused 400
/// `InvalidArgumentException` with the sentence for the field it missed and no value this
/// service's state holds, whichever identifier form addressed the stream.
#[tokio::test]
async fn every_value_that_is_no_fragment_number_of_the_stream_states_which_field_it_missed() {
    let harness = Harness::new();

    // Two streams, so a sentence that leaked anything the registry holds could not read the
    // same for both: their registered names differ in length and content, and each carries
    // its own minted ARN. A third stream is what ISSUES the numbers the cross-stream rows
    // present, so those rows carry a value this account really minted.
    let alpha_arn = harness.create_stream("fragment-wording-alpha").await;
    let beta_arn = harness
        .create_stream("fragment-wording-beta-with-a-much-longer-name")
        .await;
    let elsewhere_arn = harness.create_stream("fragment-wording-elsewhere").await;
    let alpha_held = harness.produce(Some("fragment-wording-alpha"), None, MEDIA);
    let beta_held = harness.produce(None, Some(&beta_arn), MEDIA);
    let elsewhere_held = harness.produce(Some("fragment-wording-elsewhere"), None, MEDIA);
    for (case, held) in [
        ("alpha", &alpha_held),
        ("beta", &beta_held),
        ("elsewhere", &elsewhere_held),
    ] {
        assert_eq!(
            held.len(),
            MEDIA.len(),
            "setup {case:?}: every seeded chunk must be stored, got {held:?}"
        );
    }

    // A fragment number this ACCOUNT issued that names a fragment of neither addressed
    // stream, and one of a stream created again under a name nothing holds any more: both
    // are fragment numbers, so both miss the checksum rather than the version.
    let of_another_stream = elsewhere_held
        .first()
        .cloned()
        .expect("the third stream issued a fragment number");
    let of_a_later_incarnation = issued_fragment_number(
        &elsewhere_arn.replace(
            "fragment-wording-elsewhere",
            "fragment-wording-elsewhere-again",
        ),
        1,
    );
    // A number of the right shape whose digits do not add up: one digit of an issued number
    // rewritten, which no stream of any account issued.
    let mut digits_that_do_not_add_up = of_another_stream.clone();
    let last = digits_that_do_not_add_up.len() - 1;
    let flipped = if digits_that_do_not_add_up.as_bytes()[last] == b'0' {
        "1"
    } else {
        "0"
    };
    digits_that_do_not_add_up.replace_range(last.., flipped);
    let one_digit_short = of_another_stream[..of_another_stream.len() - 1].to_string();
    let one_digit_long = format!("{of_another_stream}0");

    // (case, the value, the sentence it is refused with)
    let rows: Vec<(&str, String, String)> = vec![
        ("zero", "0".to_string(), invalid_version("0")),
        (
            "a value at the modelled minimum length",
            "7".repeat(FRAGMENT_NUMBER_MIN_LENGTH),
            invalid_version(&"7".repeat(FRAGMENT_NUMBER_MIN_LENGTH)),
        ),
        (
            "a value at the modelled maximum length",
            "9".repeat(FRAGMENT_NUMBER_MAX_LENGTH),
            invalid_version(&"9".repeat(FRAGMENT_NUMBER_MAX_LENGTH)),
        ),
        (
            "an arbitrary mid-length number",
            "987654321".to_string(),
            invalid_version("987654321"),
        ),
        (
            "a number shaped like a real Kinesis Video fragment number",
            "91343852333181432392682062607743920146599560823".to_string(),
            INVALID_CHECKSUM.to_string(),
        ),
        (
            "one digit short of a fragment number",
            one_digit_short.clone(),
            invalid_version(&one_digit_short),
        ),
        (
            "one digit past a fragment number",
            one_digit_long.clone(),
            invalid_version(&one_digit_long),
        ),
        (
            "another spelling of a value this account issued",
            format!("0{of_another_stream}"),
            invalid_version(&format!("0{of_another_stream}")),
        ),
        (
            "a fragment number of another stream of this account",
            of_another_stream.clone(),
            INVALID_CHECKSUM.to_string(),
        ),
        (
            "a fragment number of a stream created again under another name",
            of_a_later_incarnation.clone(),
            INVALID_CHECKSUM.to_string(),
        ),
        (
            "a number of the right shape whose digits do not add up",
            digits_that_do_not_add_up.clone(),
            INVALID_CHECKSUM.to_string(),
        ),
    ];

    // (case, the addressing members, the stream's registered name, its minted ARN)
    let streams: Vec<(&str, serde_json::Value, &str, &str)> = vec![
        (
            "alpha by name",
            serde_json::json!({ "StreamName": "fragment-wording-alpha" }),
            "fragment-wording-alpha",
            alpha_arn.as_str(),
        ),
        (
            "alpha by ARN",
            serde_json::json!({ "StreamARN": alpha_arn.clone() }),
            "fragment-wording-alpha",
            alpha_arn.as_str(),
        ),
        (
            "beta by name",
            serde_json::json!({ "StreamName": "fragment-wording-beta-with-a-much-longer-name" }),
            "fragment-wording-beta-with-a-much-longer-name",
            beta_arn.as_str(),
        ),
        (
            "beta by ARN",
            serde_json::json!({ "StreamARN": beta_arn.clone() }),
            "fragment-wording-beta-with-a-much-longer-name",
            beta_arn.as_str(),
        ),
    ];

    for (value_case, value, expected) in &rows {
        // Every stream and addressing form's answer for THIS value, so the invariant — one
        // sentence per value, independent of which stream was addressed and how — is
        // asserted across the whole row rather than within one call.
        let mut answered_sentences: Vec<(String, String)> = Vec::new();
        for (stream_case, addressing, registered_name, arn) in &streams {
            let case = format!("{value_case}, addressed as {stream_case}");
            let response = harness
                .get_media(
                    addressing,
                    serde_json::json!({
                        "StartSelectorType": "FRAGMENT_NUMBER",
                        "AfterFragmentNumber": value,
                    }),
                )
                .await;
            assert_eq!(
                status(&response),
                400,
                "case {case:?}: expected HTTP 400, got {} ({})",
                status(&response),
                error_code(&response)
            );
            assert_eq!(
                error_code(&response),
                "InvalidArgumentException",
                "case {case:?}: expected InvalidArgumentException, got {:?}",
                error_code(&response)
            );
            let answered = message(&response);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
            assert!(
                !answered.contains(registered_name) && !answered.contains(arn),
                "case {case:?}: the refusal states no value this service's state holds, but \
                 {answered:?} carries one of {registered_name:?} / {arn:?}"
            );
            answered_sentences.push((case, answered));
        }

        let (first_case, first_sentence) = answered_sentences
            .first()
            .cloned()
            .expect("the stream table has rows");
        for (case, answered) in &answered_sentences {
            assert_eq!(
                *answered, first_sentence,
                "case {case:?}: the sentence depends on the value the request sent and on \
                 nothing in the state, so it must read exactly as case {first_case:?}'s \
                 ({first_sentence:?}), got {answered:?}"
            );
        }
    }

    // The positive control: every number a stream ISSUED still reads that stream, so the
    // rows above refuse a value that is no fragment number of the addressed stream rather
    // than every value.
    for (stream_case, addressing, held) in [
        (
            "alpha by name",
            serde_json::json!({ "StreamName": "fragment-wording-alpha" }),
            &alpha_held,
        ),
        (
            "beta by ARN",
            serde_json::json!({ "StreamARN": beta_arn.clone() }),
            &beta_held,
        ),
    ] {
        for fragment_number in held {
            let case = format!("a fragment number this stream issued, {stream_case}");
            let response = harness
                .get_media(
                    &addressing,
                    serde_json::json!({
                        "StartSelectorType": "FRAGMENT_NUMBER",
                        "AfterFragmentNumber": fragment_number,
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
        }
    }
}

/// RULE, at the other end of the same channel: how much media the addressed stream holds
/// decides nothing — a stream nothing has been produced to refuses the very same values with
/// the very same sentences, since the value is read back as the identifier it is rather than
/// looked up in a log.
#[tokio::test]
async fn an_empty_log_refuses_the_same_values_with_the_same_sentences() {
    let harness = Harness::new();
    let seeded_arn = harness.create_stream("fragment-wording-seeded").await;
    let held = harness.produce(Some("fragment-wording-seeded"), None, MEDIA);
    let empty_arn = harness.create_stream("fragment-wording-empty").await;
    let of_the_seeded_stream = held
        .first()
        .cloned()
        .expect("the seeded stream issued a fragment number");

    // (case, the value, the sentence) — one of each class the rule states.
    let values: Vec<(&str, String, String)> = vec![
        (
            "a value that is no fragment number",
            "987654321".to_string(),
            invalid_version("987654321"),
        ),
        (
            "a fragment number of the other stream",
            of_the_seeded_stream.clone(),
            INVALID_CHECKSUM.to_string(),
        ),
    ];

    for (value_case, value, expected) in &values {
        let case = format!("{value_case}, against a stream nothing has produced to");
        let response = harness
            .get_media(
                &serde_json::json!({ "StreamARN": empty_arn.clone() }),
                serde_json::json!({
                    "StartSelectorType": "FRAGMENT_NUMBER",
                    "AfterFragmentNumber": value,
                }),
            )
            .await;
        assert_eq!(
            status(&response),
            400,
            "case {case:?}: expected HTTP 400, got {} ({})",
            status(&response),
            error_code(&response)
        );
        assert_eq!(
            error_code(&response),
            "InvalidArgumentException",
            "case {case:?}: expected InvalidArgumentException, got {:?}",
            error_code(&response)
        );
        let answered = message(&response);
        assert_eq!(
            answered, *expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
        assert!(
            !answered.contains("fragment-wording-empty")
                && !answered.contains(empty_arn.as_str())
                && !answered.contains("fragment-wording-seeded")
                && !answered.contains(seeded_arn.as_str()),
            "case {case:?}: the refusal states no value this service's state holds, but \
             {answered:?} carries one"
        );
    }
}
