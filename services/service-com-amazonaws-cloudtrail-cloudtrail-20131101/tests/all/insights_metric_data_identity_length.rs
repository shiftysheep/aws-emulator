// SPDX-License-Identifier: CC0-1.0

//! `ListInsightsMetricData`: how long the series identity may be.
//!
//! Every case goes over the wire: an `awsJson1_1` `POST /` with
//! `X-Amz-Target: CloudTrail_20131101.ListInsightsMetricData` through the same
//! `MultiServiceRouter` the production router serves, so what is asserted here is what a
//! client sees — the HTTP status, the error code and the refusal text.
//!
//! The rule under test: `EventSource` and `EventName` name ONE series together, so the
//! service holds the value they derive — the source and the name joined by `_` — to a
//! maximum of its own, and a request naming an identity past that maximum is refused with
//! `InvalidParameterException` (HTTP 400) in the AWS constraint-violation envelope, which
//! quotes the derived value back, names the derived member it was measured as, and states
//! the maximum. The rule is about the JOINED value, so it holds whichever half is the long
//! one, and it decides the call before anything about the window, the granularity or the
//! trail does.

use serde_json::{json, Value};

use super::emulator::Emulator;

/// The operation under test.
const OPERATION: &str = "ListInsightsMetricData";

/// The HTTP status this `awsJson1_1` API answers a client refusal with:
/// `InvalidParameterException` is `@error("client")` with `@httpError(400)`.
const REFUSED_STATUS: u16 = 400;

/// The modelled error a request naming a series identity the service will not report on is
/// refused with: "the request includes a parameter that is not valid".
const REFUSAL_CODE: &str = "InvalidParameterException";

/// The maximum the service states for the derived series identity, in characters. It is the
/// same bound `EventSource` publishes for itself (`@length` 0..256,
/// `smithy_query(query="operation", operation="ListInsightsMetricData")`), applied to the
/// joined value.
const MAX_IDENTIFIER: usize = 256;

/// The longest `EventName` the model admits (`@length` 0..128, same query as above), so a
/// row can put the length on the NAME's side without crossing the member's own bound.
const MAX_EVENT_NAME: usize = 128;

/// The separator that joins the two halves into the value the maximum is applied to.
const SEPARATOR: char = '_';

/// An `EventSource` of exactly `length` characters, admitted by the member's own
/// `@pattern ^[a-z0-9_-]+\.amazonaws\.com$`: a run of `q` ahead of the suffix every source
/// ends in.
fn event_source(length: usize) -> String {
    let suffix = ".amazonaws.com";
    assert!(
        length > suffix.len(),
        "an EventSource of {length} characters cannot carry the suffix the pattern requires"
    );
    format!(
        "{}{suffix}",
        std::iter::repeat_n('q', length - suffix.len()).collect::<String>()
    )
}

/// An `EventName` of exactly `length` characters, admitted by the member's own
/// `@pattern ^[A-Za-z0-9_]+$`.
fn event_name(length: usize) -> String {
    std::iter::repeat_n('N', length).collect()
}

/// The identity the service derives from the pair, and measures.
fn identifier(source: &str, name: &str) -> String {
    format!("{source}{SEPARATOR}{name}")
}

/// The constraint-violation envelope AWS answers a value past a member's maximum with,
/// spelled out here as well as in the handler so what a client reads is asserted rather than
/// whatever the handler happens to build.
fn too_long(identifier: &str) -> String {
    format!(
        "1 validation error detected: Value '{identifier}' at 'identifier' failed to satisfy \
         constraint: Member must have length less than or equal to {MAX_IDENTIFIER}"
    )
}

/// One pair, and the identity it derives.
struct Case {
    case: String,
    source: String,
    name: String,
}

/// Every pair whose derived identity is AT the maximum or under it, over the ways the two
/// halves can share that length.
fn inside_the_maximum() -> Vec<Case> {
    vec![
        Case {
            case: "an identity of exactly the maximum, the length on the source".to_string(),
            source: event_source(MAX_IDENTIFIER - 1 - 10),
            name: event_name(10),
        },
        Case {
            case: "an identity of exactly the maximum, the length on the name".to_string(),
            source: event_source(MAX_IDENTIFIER - 1 - MAX_EVENT_NAME),
            name: event_name(MAX_EVENT_NAME),
        },
        Case {
            case: "an identity one character under the maximum".to_string(),
            source: event_source(MAX_IDENTIFIER - 2 - 10),
            name: event_name(10),
        },
        Case {
            case: "a source at its OWN maximum is past the identity maximum, so the \
                   longest served source is one character shorter than the identity bound"
                .to_string(),
            source: event_source(MAX_IDENTIFIER - 2),
            name: event_name(1),
        },
        Case {
            case: "a short pair, far inside the maximum".to_string(),
            source: "iam.amazonaws.com".to_string(),
            name: "CreateUser".to_string(),
        },
    ]
}

/// Every pair whose derived identity is PAST the maximum, over the ways it can pass it.
fn past_the_maximum() -> Vec<Case> {
    vec![
        Case {
            case: "an identity one character past the maximum, the length on the source"
                .to_string(),
            source: event_source(MAX_IDENTIFIER - 10),
            name: event_name(10),
        },
        Case {
            case: "an identity one character past the maximum, the length on the name"
                .to_string(),
            source: event_source(MAX_IDENTIFIER - MAX_EVENT_NAME),
            name: event_name(MAX_EVENT_NAME),
        },
        Case {
            case: "a source at its own published maximum, with the shortest name".to_string(),
            source: event_source(MAX_IDENTIFIER),
            name: event_name(1),
        },
        Case {
            case: "a source at its own maximum with a name at its own maximum".to_string(),
            source: event_source(MAX_IDENTIFIER),
            name: event_name(MAX_EVENT_NAME),
        },
        Case {
            case: "a short source with a name at its own maximum".to_string(),
            source: event_source(MAX_IDENTIFIER - MAX_EVENT_NAME + 1),
            name: event_name(MAX_EVENT_NAME),
        },
    ]
}

/// A request naming `source` and `name` for the call-rate series.
fn request(source: &str, name: &str) -> Value {
    json!({
        "EventSource": source,
        "EventName": name,
        "InsightType": "ApiCallRateInsight",
    })
}

/// RULE: a series identity past the service's maximum is refused in the constraint-violation
/// envelope, which quotes the derived value and states the member and the bound; an identity
/// at that maximum or under it names a series like any other and is served.
#[tokio::test]
async fn the_derived_series_identity_is_held_to_the_services_maximum() {
    let emulator = Emulator::new();

    for row in past_the_maximum() {
        let case = &row.case;
        let derived = identifier(&row.source, &row.name);
        let length = derived.chars().count();
        assert!(
            length > MAX_IDENTIFIER,
            "case {case:?}: the row derives {length} characters, which is not past the maximum"
        );
        let reply = emulator.call(OPERATION, &request(&row.source, &row.name)).await;
        reply.expect_error(case, REFUSED_STATUS, REFUSAL_CODE);
        let expected = too_long(&derived);
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?} ({length} characters): expected {expected:?}, got {:?}",
            reply.message()
        );
        // The identity decides the call before any data is reported, so the refusal carries
        // no part of a series a caller could mistake for a measured one.
        for member in ["Timestamps", "Values", "EventSource", "EventName"] {
            assert!(
                reply.body.get(member).is_none(),
                "case {case:?}: the refusal carries {member}, got {:?}",
                reply.body
            );
        }
    }

    for row in inside_the_maximum() {
        let case = &row.case;
        let derived = identifier(&row.source, &row.name);
        let length = derived.chars().count();
        assert!(
            length <= MAX_IDENTIFIER,
            "case {case:?}: the row derives {length} characters, which is past the maximum"
        );
        let reply = emulator.call(OPERATION, &request(&row.source, &row.name)).await;
        let served = reply.expect_ok(case).clone();
        assert_eq!(
            (
                served.get("EventSource").and_then(Value::as_str),
                served.get("EventName").and_then(Value::as_str),
            ),
            (Some(row.source.as_str()), Some(row.name.as_str())),
            "case {case:?} ({length} characters): expected the series the request named, got \
             {served:?}"
        );
    }
}

/// RULE: the identity's length is a constraint on the INPUT, so it is what refuses the call
/// however else the request is formed — before the `ErrorCode`/`InsightType` pairing, before
/// the granularity the service serves, and before the trail the request names is resolved.
#[tokio::test]
async fn the_identity_length_decides_the_call_before_every_other_condition() {
    let emulator = Emulator::new();
    let source = event_source(MAX_IDENTIFIER);
    let name = event_name(MAX_EVENT_NAME);
    let expected = too_long(&identifier(&source, &name));

    // (case, the members the request carries beside the over-long identity)
    let rows: [(&str, Value); 5] = [
        ("nothing else", json!({})),
        (
            "an InsightType whose series needs an ErrorCode, with none",
            json!({"InsightType": "ApiErrorRateInsight"}),
        ),
        (
            "an ErrorCode the named InsightType does not take",
            json!({"ErrorCode": "AccessDenied"}),
        ),
        (
            "a Period the service does not serve",
            json!({"Period": 120}),
        ),
        (
            "a TrailName naming no trail in this account and Region",
            json!({"TrailName": "no-such-trail"}),
        ),
    ];

    for (case, extra) in rows {
        let mut body = request(&source, &name);
        for (member, value) in extra.as_object().into_iter().flatten() {
            body[member.clone()] = value.clone();
        }
        let reply = emulator.call(OPERATION, &body).await;
        reply.expect_error(case, REFUSED_STATUS, REFUSAL_CODE);
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected the identity-length sentence, got {:?}",
            reply.message()
        );
    }
}
