// SPDX-License-Identifier: CC0-1.0

//! How a `GetMedia` request's `StartSelector` is READ: which values the type admits, how the
//! refusal of one outside that set states the admissible ones, and which companion member a
//! selector may carry beside the type it names.
//!
//! Two rules, one level above any single call:
//!
//! > 1. `StartSelector$StartSelectorType` targets an enumerated type, and a value outside
//! >    that set is refused HTTP 400 `ValidationException` in the shared AWS envelope whose
//! >    clause lists the values the member admits — in the order this family's front door
//! >    walks its own TABLE of them, which is neither the order the model declares them in
//! >    nor lexicographic, and which is a property of the enumerated TYPE rather than of the
//! >    member, the operation or the request. The whole set is listed whatever value was
//! >    sent, since it states what a caller has to satisfy rather than what it sent.
//! > 2. `StartSelector$AfterFragmentNumber` is the companion of ONE selector type \u2014
//! >    "FRAGMENT_NUMBER - Start with the chunk after a specific fragment … you must also
//! >    specify the AfterFragmentNumber parameter" \u2014 and a request carrying it beside any
//! >    other type names two starting points at once, which is refused HTTP 400
//! >    `InvalidArgumentException` stating that FRAGMENT_NUMBER cannot be specified with the
//! >    type the request chose, then the selector as sent, rather than served from one of the
//! >    two with the other ignored.
//!
//! The first table's rows span what the rule generalises over: how the sent value misses the
//! set (another case of a value in it, a value of another API's vocabulary, a near miss of
//! one of them, an empty string, a value with a trailing space), so every row is answered the
//! one sentence. The second's span every selector type other than `FRAGMENT_NUMBER`, crossed
//! with the forms the fragment number takes (one the addressed stream issued, one no stream
//! issued) and with the other companion members the selector carries beside it.

use crate::control_plane_stream_reads::{error_code, status, Harness};
use crate::get_media::issued_fragment_number;
use crate::refusal_message_fidelity::message;

/// The media the streams of this suite are seeded with.
const MEDIA: &[&[u8]] = &[b"selector-rules-one", b"selector-rules-two"];

/// The values `StartSelectorType` admits, in the order a refusal of a value outside the set
/// LISTS them — which is neither the model's declaration order (`FRAGMENT_NUMBER`,
/// `SERVER_TIMESTAMP`, `PRODUCER_TIMESTAMP`, `NOW`, `EARLIEST`, `CONTINUATION_TOKEN`,
/// `smithy_query(query="shape", shape="StartSelectorType",
/// model_path="services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json")`)
/// nor lexicographic.
///
/// Written out here rather than derived, so a test re-deriving the order could not follow a
/// drift of the derivation.
const STATED_VALUE_SET: &str =
    "[PRODUCER_TIMESTAMP, CONTINUATION_TOKEN, EARLIEST, NOW, FRAGMENT_NUMBER, SERVER_TIMESTAMP]";

/// The whole sentence a value outside the set is refused with: the shared AWS envelope over
/// one clause naming the member path the wire spells and the set it admits.
fn outside_the_value_set() -> String {
    format!(
        "1 validation error detected: Value at 'startSelector.startSelectorType' failed to \
         satisfy constraint: Member must satisfy enum value set: {STATED_VALUE_SET}"
    )
}

/// The sentence a selector naming a fragment number beside the start point `selector_type`
/// names is refused with, over the selector as the request sent it.
fn fragment_number_with(selector_type: &str, rendered_selector: &str) -> String {
    format!("FRAGMENT_NUMBER can NOT be specified with {selector_type} : {rendered_selector}")
}

/// RULE 1: every value outside the modelled set is refused `ValidationException` (400) with
/// the admissible values listed in the order this family states them, whatever the value sent
/// and whichever identifier addressed the stream.
#[tokio::test]
async fn a_selector_type_outside_the_set_lists_the_values_the_member_admits() {
    let harness = Harness::new();
    let arn = harness.create_stream("selector-type-set").await;
    harness.produce(Some("selector-type-set"), None, MEDIA);

    // (case, the value sent) — every row misses the set in a different way, and the clause
    // states the set rather than the value, so every row is answered the same sentence.
    let rows: Vec<(&str, &str)> = vec![
        ("another case of a value in the set", "now"),
        ("the lower-case spelling of another value", "earliest"),
        ("a value of another API's vocabulary", "OLDEST"),
        ("a near miss of a value in the set", "FRAGMENT-NUMBER"),
        ("a value in the set with a trailing space", "NOW "),
        ("a value no API uses", "SOMETIME_SOON"),
    ];

    let addressings: Vec<(&str, serde_json::Value)> = vec![
        (
            "by name",
            serde_json::json!({ "StreamName": "selector-type-set" }),
        ),
        ("by ARN", serde_json::json!({ "StreamARN": arn.clone() })),
    ];

    for (value_case, value) in &rows {
        for (addressing_case, addressing) in &addressings {
            let case = format!("{value_case} ({value:?}), addressed {addressing_case}");
            let response = harness
                .get_media(
                    addressing,
                    serde_json::json!({ "StartSelectorType": value }),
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
                "ValidationException",
                "case {case:?}: expected ValidationException, got {:?}",
                error_code(&response)
            );
            let answered = message(&response);
            let expected = outside_the_value_set();
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
            assert!(
                !answered.contains(value),
                "case {case:?}: the clause states the set the member admits and no value the \
                 request sent, but {answered:?} carries {value:?}"
            );
        }
    }

    // The positive control: every value the set DOES hold is read rather than refused, so the
    // rows above refuse what the model excludes and not every selector type.
    for selector_type in [
        "EARLIEST",
        "NOW",
        "PRODUCER_TIMESTAMP",
        "SERVER_TIMESTAMP",
        "FRAGMENT_NUMBER",
        "CONTINUATION_TOKEN",
    ] {
        let case = format!("the admitted value {selector_type:?}");
        let mut selector = serde_json::Map::new();
        selector.insert(
            "StartSelectorType".to_string(),
            serde_json::json!(selector_type),
        );
        // The companion member that type reads, so the call is refused by nothing else.
        match selector_type {
            "FRAGMENT_NUMBER" => {
                selector.insert(
                    "AfterFragmentNumber".to_string(),
                    serde_json::json!(issued_fragment_number(&arn, 1)),
                );
            }
            "PRODUCER_TIMESTAMP" | "SERVER_TIMESTAMP" => {
                selector.insert("StartTimestamp".to_string(), serde_json::json!(0.0));
            }
            _ => {}
        }
        let response = harness
            .get_media(
                &serde_json::json!({ "StreamName": "selector-type-set" }),
                serde_json::Value::Object(selector),
            )
            .await;
        // A CONTINUATION_TOKEN read carries no token here, so it is refused for the member it
        // reads rather than for the type: what the row pins is that the TYPE is admitted, so
        // the clause the set is listed in is not the answer.
        assert_ne!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: a value the set holds must not be refused as one outside it, got \
             {:?}",
            message(&response)
        );
    }
}

/// RULE 2: a selector naming a fragment number beside any start point other than
/// FRAGMENT_NUMBER is refused `InvalidArgumentException` (400) stating that the two cannot be
/// combined and then the selector as sent, while the same fragment number with
/// FRAGMENT_NUMBER is served.
#[tokio::test]
async fn a_fragment_number_beside_another_start_point_is_refused() {
    let harness = Harness::new();
    let _arn = harness.create_stream("selector-cross-members").await;
    let held = harness.produce(Some("selector-cross-members"), None, MEDIA);
    let addressing = serde_json::json!({ "StreamName": "selector-cross-members" });
    let on_the_stream = held
        .first()
        .cloned()
        .expect("the seeded stream issued a fragment number");
    // A value the addressed stream never issued: the pairing is refused before the fragment
    // number itself is read, so what the value is cannot decide the answer.
    let never_issued = "987654321".to_string();

    // A token of this stream, so the CONTINUATION_TOKEN rows carry the member that type
    // reads as well.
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
    let token = crate::get_media::split_payload("setup \"mint a token\"", seeding_read.body(), MEDIA)
        .first()
        .map(|chunk| chunk.tag("AWS_KINESISVIDEO_CONTINUATION_TOKEN"))
        .unwrap_or_default();
    assert!(
        !token.is_empty(),
        "setup \"mint a token\": the first chunk must carry a continuation token"
    );

    // (the selector type, the companion members it carries of its own, how the selector reads
    // back with the fragment number `<value>` in it) — every type other than FRAGMENT_NUMBER,
    // each with the member it reads beside the fragment number, so the refusal is about the
    // pairing and not about a missing companion.
    let types: Vec<(&str, serde_json::Map<String, serde_json::Value>, String)> = vec![
        (
            "EARLIEST",
            serde_json::Map::new(),
            "StartSelector(startSelectorType=EARLIEST, afterFragmentNumber=<value>, \
             startTimestamp=null, continuationToken=null)"
                .to_string(),
        ),
        (
            "NOW",
            serde_json::Map::new(),
            "StartSelector(startSelectorType=NOW, afterFragmentNumber=<value>, \
             startTimestamp=null, continuationToken=null)"
                .to_string(),
        ),
        (
            "PRODUCER_TIMESTAMP",
            [("StartTimestamp".to_string(), serde_json::json!(0.0))]
                .into_iter()
                .collect(),
            "StartSelector(startSelectorType=PRODUCER_TIMESTAMP, afterFragmentNumber=<value>, \
             startTimestamp=1970-01-01T00:00:00Z, continuationToken=null)"
                .to_string(),
        ),
        (
            "SERVER_TIMESTAMP",
            [("StartTimestamp".to_string(), serde_json::json!(0.0))]
                .into_iter()
                .collect(),
            "StartSelector(startSelectorType=SERVER_TIMESTAMP, afterFragmentNumber=<value>, \
             startTimestamp=1970-01-01T00:00:00Z, continuationToken=null)"
                .to_string(),
        ),
        (
            "CONTINUATION_TOKEN",
            [(
                "ContinuationToken".to_string(),
                serde_json::json!(token.clone()),
            )]
            .into_iter()
            .collect(),
            format!(
                "StartSelector(startSelectorType=CONTINUATION_TOKEN, \
                 afterFragmentNumber=<value>, startTimestamp=null, continuationToken={token})"
            ),
        ),
    ];

    for (selector_type, companions, rendered) in &types {
        for (value_case, value) in [
            ("a fragment number this stream issued", &on_the_stream),
            ("a value no stream issued", &never_issued),
        ] {
            let case = format!("{selector_type} carrying {value_case}");
            let mut selector = companions.clone();
            selector.insert(
                "StartSelectorType".to_string(),
                serde_json::json!(selector_type),
            );
            selector.insert("AfterFragmentNumber".to_string(), serde_json::json!(value));
            let response = harness
                .get_media(&addressing, serde_json::Value::Object(selector))
                .await;
            assert_eq!(
                status(&response),
                400,
                "case {case:?}: expected HTTP 400, got {} ({}) {:?}",
                status(&response),
                error_code(&response),
                message(&response)
            );
            assert_eq!(
                error_code(&response),
                "InvalidArgumentException",
                "case {case:?}: expected InvalidArgumentException, got {:?}",
                error_code(&response)
            );
            let expected = fragment_number_with(selector_type, &rendered.replace("<value>", value));
            let answered = message(&response);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    // The positive control: the same fragment number with the type it IS the companion of is
    // served, so the rows above refuse the pairing rather than the member.
    let served = harness
        .get_media(
            &addressing,
            serde_json::json!({
                "StartSelectorType": "FRAGMENT_NUMBER",
                "AfterFragmentNumber": on_the_stream,
            }),
        )
        .await;
    assert_eq!(
        status(&served),
        200,
        "case \"FRAGMENT_NUMBER with the fragment number it reads\": expected HTTP 200, got {} \
         ({}) {:?}",
        status(&served),
        error_code(&served),
        message(&served)
    );
    // And every type still reads its own start point with no fragment number beside it.
    for (selector_type, companions, _) in &types {
        let case = format!("{selector_type} alone");
        let mut selector = companions.clone();
        selector.insert(
            "StartSelectorType".to_string(),
            serde_json::json!(selector_type),
        );
        let response = harness
            .get_media(&addressing, serde_json::Value::Object(selector))
            .await;
        assert_eq!(
            status(&response),
            200,
            "case {case:?}: expected HTTP 200, got {} ({}) {:?}",
            status(&response),
            error_code(&response),
            message(&response)
        );
    }
}
