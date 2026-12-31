// SPDX-License-Identifier: CC0-1.0

//! The CLAUSE this endpoint states a constraint refusal with, end to end over
//! HTTP and across every operation and constraint class that raises one.
//!
//! One rule, asserted over a table that spans the class rather than over the one
//! request a trace happened to send: a value the model does not admit is refused
//! with the validating walk's own counted envelope, and every clause in it
//!
//! * names the member it is about and the requirement that member has to satisfy,
//! * carries NO value — not the bytes the caller submitted, not the `null` an
//!   absent member would render as,
//! * quotes a `@pattern` requirement OF ITS OWN as the expression ALONE, without
//!   the `^`/`$` pair the model writes around it to make the expression a full
//!   match, while a requirement NESTED in a declared constraint set states the
//!   expression as the model writes it,
//!
//! whichever class the constraint belongs to (a pattern, a `@length` bound, a
//! `@range` bound, an enumerated value set, or the enumerated KEY shape of a map,
//! which the walk ahead of a handler does not reach and the handler states in that
//! same envelope). A constraint one of a map's VALUES broke is stated at the MAP
//! MEMBER with the value shape's whole declared set, rather than at the offending
//! entry with the one constraint that failed.
//!
//! The harness is `archived_media_read_path`'s: the real `MultiServiceRouter` with
//! this service and the Kinesis Video Streams control plane registered, so every
//! request below walks routing, restJson1 deserialization, constraint validation
//! and — for the map key — the handler.

use crate::archived_media_read_path::{body_json, seeded, STREAM, T0_SECS};

/// The code and the status every refusal in this suite carries: the one the
/// validating walk answers a constraint refusal with on restJson1.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The expression `ResourceARN`'s `@pattern` declares, as a clause quotes it: the
/// model writes `^…$` around it
/// (`smithy_query(query="shape",shape="ResourceARN")`) and the clause states the
/// expression alone.
const RESOURCE_ARN_EXPRESSION: &str =
    r"arn:[a-z\d-]+:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+";

/// The expression `StreamName`'s `@pattern` declares, quoted the same way
/// (`smithy_query(query="shape",shape="StreamName")` — `^[a-zA-Z0-9_.-]+$`).
const STREAM_NAME_EXPRESSION: &str = "[a-zA-Z0-9_.-]+";

/// The expression `NextToken`'s `@pattern` declares, quoted the same way
/// (`smithy_query(query="operation",operation="GetImages")` —
/// `^[a-zA-Z0-9+/]+={0,2}$`).
const NEXT_TOKEN_EXPRESSION: &str = "[a-zA-Z0-9+/]+={0,2}";

/// The expression `FormatConfigValue`'s `@pattern` declares, as a NESTED set states
/// it — as the model writes it
/// (`smithy_query(query="shape",shape="FormatConfigValue")` — `@length` 0..256 and
/// `^[a-zA-Z_0-9]+$`) — because a nested set is the declared set of a shape rather
/// than this endpoint's own sentence about one value.
const FORMAT_CONFIG_VALUE_EXPRESSION: &str = "^[a-zA-Z_0-9]+$";

/// One row of the table: a request the model does not admit, and the whole
/// message the refusal states.
struct Case {
    /// What this row is about.
    case: &'static str,
    /// The operation's URI.
    path: &'static str,
    /// The request body.
    body: serde_json::Value,
    /// The `message` the refusal carries.
    expected: String,
}

/// The fixed first half of a one-clause refusal, over `member` and `requirement`.
fn one_clause(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// A `ClipFragmentSelector` the model admits, so a `GetClip` row is refused for
/// the member it is about and nothing else.
fn clip_selector() -> serde_json::Value {
    serde_json::json!({
        "FragmentSelectorType": "PRODUCER_TIMESTAMP",
        "TimestampRange": { "StartTimestamp": T0_SECS, "EndTimestamp": T0_SECS + 1000 },
    })
}

/// A `GetImages` request the model admits, with `extra` merged over it, so a row
/// is refused for the member it names alone.
fn images_request(extra: serde_json::Value) -> serde_json::Value {
    let mut body = serde_json::json!({
        "StreamName": STREAM,
        "ImageSelectorType": "PRODUCER_TIMESTAMP",
        "StartTimestamp": T0_SECS,
        "EndTimestamp": T0_SECS + 1,
        "Format": "JPEG",
    });
    let (Some(object), Some(extra)) = (body.as_object_mut(), extra.as_object()) else {
        return body;
    };
    for (name, value) in extra {
        object.insert(name.clone(), value.clone());
    }
    body
}

/// RULE: every constraint clause this endpoint states names the member and the
/// requirement, carries no value at all, and quotes a `@pattern` requirement
/// without the model's anchors — whatever the operation, the member and the
/// constraint class.
///
/// The rows differ along what the rule generalises over: the operation (four of
/// them), the constraint class (pattern, `@length` ceiling, `@range` ceiling,
/// `@range` floor, enumerated value set, a map's enumerated KEY shape), the shape
/// of the offending value (a string, an integer, a long, a map), and where the
/// member sits (top level, or nested inside a structure member).
#[tokio::test]
async fn every_constraint_clause_names_the_requirement_and_quotes_no_value() {
    let harness = seeded();
    let long_name = "a".repeat(257);
    let rows: Vec<Case> = vec![
        Case {
            case: "GetClip: a StreamARN of another service, outside the ARN pattern",
            path: "/getClip",
            body: serde_json::json!({
                "StreamARN": "arn:aws:kinesis:us-west-2:000000000000:stream/demo-stream/1",
                "ClipFragmentSelector": clip_selector(),
            }),
            expected: one_clause(
                "streamARN",
                &format!("Member must satisfy regular expression pattern: {RESOURCE_ARN_EXPRESSION}"),
            ),
        },
        Case {
            case: "GetClip: a StreamName one character over its length ceiling",
            path: "/getClip",
            body: serde_json::json!({
                "StreamName": long_name.clone(),
                "ClipFragmentSelector": clip_selector(),
            }),
            expected: one_clause(
                "streamName",
                "Member must have length less than or equal to 256",
            ),
        },
        Case {
            case: "GetClip: a StreamName outside its pattern",
            path: "/getClip",
            body: serde_json::json!({
                "StreamName": "not a stream name",
                "ClipFragmentSelector": clip_selector(),
            }),
            expected: one_clause(
                "streamName",
                &format!("Member must satisfy regular expression pattern: {STREAM_NAME_EXPRESSION}"),
            ),
        },
        Case {
            case: "GetImages: a HeightPixels one past its range ceiling",
            path: "/getImages",
            body: images_request(serde_json::json!({ "HeightPixels": 2161, "WidthPixels": 320 })),
            expected: one_clause(
                "heightPixels",
                "Member must have value less than or equal to 2160",
            ),
        },
        Case {
            case: "GetImages: a WidthPixels one past its range ceiling",
            path: "/getImages",
            body: images_request(serde_json::json!({ "WidthPixels": 3841, "HeightPixels": 240 })),
            expected: one_clause(
                "widthPixels",
                "Member must have value less than or equal to 3840",
            ),
        },
        Case {
            case: "GetImages: a HeightPixels one under its range floor",
            path: "/getImages",
            body: images_request(serde_json::json!({ "HeightPixels": 0, "WidthPixels": 320 })),
            expected: one_clause(
                "heightPixels",
                "Member must have value greater than or equal to 1",
            ),
        },
        Case {
            case: "GetImages: a MaxResults one past its range ceiling",
            path: "/getImages",
            body: images_request(serde_json::json!({ "MaxResults": 101 })),
            expected: one_clause(
                "maxResults",
                "Member must have value less than or equal to 100",
            ),
        },
        Case {
            case: "GetImages: a NextToken outside its pattern",
            path: "/getImages",
            body: images_request(serde_json::json!({ "NextToken": "not a token!" })),
            expected: one_clause(
                "nextToken",
                &format!("Member must satisfy regular expression pattern: {NEXT_TOKEN_EXPRESSION}"),
            ),
        },
        Case {
            case: "GetImages: a FormatConfig key outside the map's key shape",
            path: "/getImages",
            body: images_request(serde_json::json!({ "FormatConfig": { "NotAKey": "80" } })),
            expected: one_clause(
                "formatConfig",
                "Map keys must satisfy constraint: [Member must satisfy enum value set: \
                 [JPEGQuality]]",
            ),
        },
        Case {
            case: "GetImages: a FormatConfig value past the value shape's length ceiling",
            path: "/getImages",
            body: images_request(
                serde_json::json!({ "FormatConfig": { "JPEGQuality": "x".repeat(257) } }),
            ),
            expected: one_clause(
                "formatConfig",
                &format!(
                    "Map value must satisfy constraint: [Member must have length less than or \
                     equal to 256, Member must have length greater than or equal to 0, Member \
                     must satisfy regular expression pattern: {FORMAT_CONFIG_VALUE_EXPRESSION}]"
                ),
            ),
        },
        Case {
            case: "GetDASHStreamingSessionURL: a manifest page one past its range ceiling",
            path: "/getDASHStreamingSessionURL",
            body: serde_json::json!({
                "StreamName": STREAM,
                "MaxManifestFragmentResults": 5001,
            }),
            expected: one_clause(
                "maxManifestFragmentResults",
                "Member must have value less than or equal to 5000",
            ),
        },
        Case {
            case: "GetDASHStreamingSessionURL: an Expires one under its range floor",
            path: "/getDASHStreamingSessionURL",
            body: serde_json::json!({ "StreamName": STREAM, "Expires": 299 }),
            expected: one_clause(
                "expires",
                "Member must have value greater than or equal to 300",
            ),
        },
        Case {
            case: "GetHLSStreamingSessionURL: a nested selector type outside its enum",
            path: "/getHLSStreamingSessionURL",
            body: serde_json::json!({
                "StreamName": STREAM,
                "HLSFragmentSelector": { "FragmentSelectorType": "INGESTION_TIMESTAMP" },
            }),
            expected: one_clause(
                "hLSFragmentSelector.fragmentSelectorType",
                "Member must satisfy enum value set: [PRODUCER_TIMESTAMP, SERVER_TIMESTAMP]",
            ),
        },
        Case {
            case: "GetHLSStreamingSessionURL: a MaxMediaPlaylistFragmentResults past its ceiling",
            path: "/getHLSStreamingSessionURL",
            body: serde_json::json!({
                "StreamName": STREAM,
                "MaxMediaPlaylistFragmentResults": 5001,
            }),
            expected: one_clause(
                "maxMediaPlaylistFragmentResults",
                "Member must have value less than or equal to 5000",
            ),
        },
    ];

    for row in rows {
        let Case {
            case,
            path,
            body,
            expected,
        } = row;
        let response = harness.post(path, &body).await;
        assert_eq!(
            response.status().as_u16(),
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            response.status(),
            String::from_utf8_lossy(response.body())
        );
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            error_type, VALIDATION_EXCEPTION,
            "case {case:?}: restJson1 resolves the error shape from x-amzn-errortype, got \
             {error_type:?}"
        );
        let document = body_json(&response);
        let code = document["__type"].as_str().unwrap_or_default();
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {code:?}"
        );
        let message = document["message"].as_str().unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // A requirement of the clause's OWN quotes no anchored expression; a nested declared
        // set states the model's own text, anchors included — so the invariant is read over
        // the message up to the first bracketed set rather than waived for the whole message.
        let outside_the_nested_set = message
            .split_once("must satisfy constraint: [")
            .map_or(message, |(before, _)| before);
        assert!(
            !outside_the_nested_set.contains('^') && !outside_the_nested_set.contains('$'),
            "case {case:?}: a clause of its own quotes no anchored expression, got {message:?}"
        );
    }
}
