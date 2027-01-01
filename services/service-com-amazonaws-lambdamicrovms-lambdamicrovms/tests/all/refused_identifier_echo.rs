// SPDX-License-Identifier: CC0-1.0

//! What a `@length` refusal of this service QUOTES: the value the request carried, whole.
//!
//! An AWS constraint clause states the rejected value as the request sent it — `<N>
//! validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint:
//! Member must have length less than or equal to <max>` — however long that value was, and
//! the maximum it names is the one the model declares for that member. The framework's own
//! validating walk renders a longer value through an echo ceiling of its own (a byte-bounded
//! prefix plus a marker naming the whole value's byte count), which is wire text AWS never
//! emits and which shows a caller a value it never sent.
//!
//! Each test states that rule and exercises it over a SET of inputs — every position a
//! refused value can sit in (a path label, a query value, a body member), both maxima this
//! model declares for such a member, and several overruns of each — rather than the one case
//! any row happens to carry. The wire harness (`emulator`, `call`, …) is the one
//! `microvm_lifecycle` owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::microvm_lifecycle::{as_uri_value, call, emulator};

/// One request surface whose `@length`-bounded member a caller can overrun: the operation it
/// serves, how the request addresses it, and the member and maximum the model declares.
///
/// Sources: `smithy_query(query="operation", operation="GetMicrovm,TerminateMicrovm,\
/// SuspendMicrovm,ResumeMicrovm,ListMicrovms,RunMicrovm,GetMicrovmImage,DeleteMicrovmImage,\
/// GetMicrovmImageVersion,ListMicrovmImageVersions,GetMicrovmImageBuild,\
/// ListMicrovmImageBuilds,ListManagedMicrovmImageVersions,ListMicrovmImages")` — the
/// identifier members target `MicrovmIdentifier` / `MicrovmImageIdentifier` (`@length` 1..256)
/// and `ListMicrovmImages$nameFilter` targets a 1..2048 string.
struct Surface {
    /// The operation this request names, as the model names it.
    operation: &'static str,
    /// The HTTP method the model binds it to.
    method: &'static str,
    /// The request URI, with the over-long value interpolated where the request carries it.
    uri: fn(&str) -> String,
    /// The request body, with the over-long value interpolated, or `None` for a request that
    /// carries none.
    body: Option<fn(&str) -> Value>,
    /// The member the clause must name.
    member: &'static str,
    /// The `@length` maximum the model declares for that member.
    maximum: usize,
}

/// Every surface of this service that carries a caller-supplied identifier, plus the two
/// other positions such a value sits in — a query value and a body member — so the rule is
/// exercised wherever the framework's walk could elide a value rather than on one route.
fn surfaces() -> Vec<Surface> {
    vec![
        Surface {
            operation: "GetMicrovm",
            method: "GET",
            uri: |value| format!("/2025-09-09/microvms/{value}"),
            body: None,
            member: "microvmIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "TerminateMicrovm",
            method: "DELETE",
            uri: |value| format!("/2025-09-09/microvms/{value}"),
            body: None,
            member: "microvmIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "SuspendMicrovm",
            method: "POST",
            uri: |value| format!("/2025-09-09/microvms/{value}/suspend"),
            body: None,
            member: "microvmIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "ResumeMicrovm",
            method: "POST",
            uri: |value| format!("/2025-09-09/microvms/{value}/resume"),
            body: None,
            member: "microvmIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "ListMicrovms",
            method: "GET",
            uri: |value| format!("/2025-09-09/microvms?imageIdentifier={value}"),
            body: None,
            member: "imageIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "RunMicrovm",
            method: "POST",
            uri: |_| "/2025-09-09/microvms".to_string(),
            body: Some(|value| json!({"imageIdentifier": value})),
            member: "imageIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "GetMicrovmImage",
            method: "GET",
            uri: |value| format!("/2025-09-09/microvm-images/{value}"),
            body: None,
            member: "imageIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "DeleteMicrovmImage",
            method: "DELETE",
            uri: |value| format!("/2025-09-09/microvm-images/{value}"),
            body: None,
            member: "imageIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "GetMicrovmImageVersion",
            method: "GET",
            uri: |value| format!("/2025-09-09/microvm-images/{value}/versions/1"),
            body: None,
            member: "imageIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "ListMicrovmImageVersions",
            method: "GET",
            uri: |value| format!("/2025-09-09/microvm-images/{value}/versions"),
            body: None,
            member: "imageIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "GetMicrovmImageBuild",
            method: "GET",
            uri: |value| format!("/2025-09-09/microvm-images/{value}/versions/1/builds/build-1"),
            body: None,
            member: "imageIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "ListMicrovmImageBuilds",
            method: "GET",
            uri: |value| format!("/2025-09-09/microvm-images/{value}/versions/1/builds"),
            body: None,
            member: "imageIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "ListManagedMicrovmImageVersions",
            method: "GET",
            uri: |value| format!("/2025-09-09/managed-microvm-images/{value}/versions"),
            body: None,
            member: "imageIdentifier",
            maximum: 256,
        },
        Surface {
            operation: "ListMicrovmImages",
            method: "GET",
            uri: |value| format!("/2025-09-09/microvm-images?nameFilter={value}"),
            body: None,
            member: "nameFilter",
            maximum: 2048,
        },
    ]
}

/// A value of `length` characters, built from an alphabet every one of which travels in a URI
/// path, a query value and a JSON string unchanged — so what the test sends is what the
/// server reads back, whichever position the surface carries it in.
fn value_of(length: usize) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789-_.";
    (0..length)
        .map(|at| char::from(ALPHABET[at % ALPHABET.len()]))
        .collect()
}

/// The clause AWS states for a value past a member's `@length` maximum.
fn expected_message(value: &str, member: &str, maximum: usize) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must have length less than or equal to {maximum}"
    )
}

/// One request against `surface` carrying `value` where that surface takes it.
async fn refused(router: &MultiServiceRouter, surface: &Surface, value: &str) -> (u16, Value) {
    let uri = (surface.uri)(as_uri_value(value));
    let body = surface.body.map(|build| build(value));
    call(router, surface.method, &uri, body).await
}

/// RULE: a value past a member's `@length` maximum is refused HTTP 400 `ValidationException`
/// whose clause quotes that value exactly as the request carried it — no prefix, no byte
/// count, nothing elided — and names the member and the maximum the model declares for it.
#[tokio::test]
async fn a_length_refusal_quotes_the_whole_submitted_value() {
    let router = emulator();

    // Overruns of each maximum: the shortest one, a few multiples of it, and one far past
    // the 256-byte ceiling the framework's own walk renders a value through — the rule is
    // about the value the request carried, not about any one length of it.
    let overruns: [usize; 4] = [1, 2, 64, 768];

    for surface in surfaces() {
        for overrun in overruns {
            let value = value_of(surface.maximum + overrun);
            let case = format!(
                "{} at {} with {} characters",
                surface.operation,
                surface.member,
                value.len()
            );
            let (status, body) = refused(&router, &surface, &value).await;

            assert_eq!(
                status, 400,
                "case {case:?}: a value past the maximum is refused 400, got {status} {body}"
            );
            assert_eq!(
                body["__type"].as_str(),
                Some("ValidationException"),
                "case {case:?}: expected ValidationException, got {body}"
            );
            let expected = expected_message(&value, surface.member, surface.maximum);
            assert_eq!(
                body["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {:?}",
                body["message"]
            );
        }
    }
}

/// RULE: the clause carries the submitted value and nothing of the framework's own rendering
/// of it — no `... [<n> bytes]` marker, and the quoted text is the value byte for byte.
#[tokio::test]
async fn a_length_clause_carries_no_elision_marker() {
    let router = emulator();

    for surface in surfaces() {
        // One length per surface, chosen past the framework's own echo ceiling so a clause
        // that elides is visible here.
        let value = value_of(surface.maximum + 300);
        let case = format!("{} at {}", surface.operation, surface.member);
        let (status, body) = refused(&router, &surface, &value).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value past the maximum is refused 400, got {status} {body}"
        );

        let message = body["message"].as_str().unwrap_or_default().to_string();
        for marker in ["... [", " bytes]"] {
            assert!(
                !message.contains(marker),
                "case {case:?}: the clause must carry no {marker:?} of the framework's own, \
                 got {message:?}"
            );
        }
        let quoted = message
            .split_once("Value '")
            .map(|(_, rest)| rest)
            .and_then(|rest| rest.rsplit_once("' at '"))
            .map(|(quoted, _)| quoted.to_string())
            .unwrap_or_default();
        assert_eq!(
            quoted, value,
            "case {case:?}: the clause must quote the submitted value, got {quoted:?}"
        );
    }
}

/// One operation that addresses a MicroVM by `microvmIdentifier`: the operation as the model
/// names it, the method the model binds it to, and the URI it carries the identifier in.
type MicrovmSurface = (&'static str, &'static str, fn(&str) -> String);

/// RULE: a value the member ADMITS is no length refusal at all — it passes the validating
/// walk and reaches the lookup, at every length the member admits, and the 404 it is answered
/// names the value as sent while it reads as a handle of this API and the fixed
/// `<invalid-microvm-id>` token once it does not
/// (`microvm_not_found_identifier_forms` spans the identifier FORMS of that same rule).
#[tokio::test]
async fn an_admitted_identifier_reaches_the_lookup_rather_than_a_length_refusal() {
    let router = emulator();

    // The four operations that address a MicroVM by `microvmIdentifier` and report a miss:
    // (operation, method, the URI it carries the identifier in).
    let rows: [MicrovmSurface; 4] = [
        ("GetMicrovm", "GET", |value| {
            format!("/2025-09-09/microvms/{value}")
        }),
        ("TerminateMicrovm", "DELETE", |value| {
            format!("/2025-09-09/microvms/{value}")
        }),
        ("SuspendMicrovm", "POST", |value| {
            format!("/2025-09-09/microvms/{value}/suspend")
        }),
        ("ResumeMicrovm", "POST", |value| {
            format!("/2025-09-09/microvms/{value}/resume")
        }),
    ];

    // Lengths span the member's whole admitted range, the maximum included. None of these
    // fillers carries the kind prefix a `microvmId` of this API is written with, so each is a
    // value this API could hold no MicroVM under: the lookup is reached — the answer is the
    // modelled 404 rather than a constraint clause — whatever the length. Which ADDRESS that
    // sentence names is the other half of the rule: a value inside the width and alphabet a
    // handle of this API is written in is named as sent, and one outside it is named by the
    // fixed token (`microvm_not_found_identifier_forms` spans those forms).
    for length in [1, 32, 150, 255, 256] {
        let value = value_of(length);
        let reads_as_a_handle = length <= 64
            && value
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'));
        for (operation, method, uri) in &rows {
            let case = format!("{operation} with {length} characters");
            let (status, body) = call(&router, method, &uri(as_uri_value(&value)), None).await;
            assert_eq!(
                status, 404,
                "case {case:?}: an identifier naming no MicroVM is a miss, got {status} {body}"
            );
            assert_eq!(
                body["__type"].as_str(),
                Some("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException, got {body}"
            );
            let expected = if reads_as_a_handle {
                format!("MicroVM not found: {value}")
            } else {
                "MicroVM not found: <invalid-microvm-id>".to_string()
            };
            assert_eq!(
                body["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {:?}",
                body["message"]
            );
        }
    }
}

/// RULE: the maximum is the member's own, so a value AT it is not refused for its length —
/// the bound is read off the model rather than applied as one fixed ceiling.
#[tokio::test]
async fn a_value_at_the_maximum_is_not_refused_for_its_length() {
    let router = emulator();

    for surface in surfaces() {
        // Both published bounds of the member's length: the maximum itself and the shortest
        // value the member admits.
        for length in [surface.maximum, 1] {
            let value = value_of(length);
            let case = format!(
                "{} at {} with {} characters",
                surface.operation, surface.member, length
            );
            let (status, body) = refused(&router, &surface, &value).await;
            let message = body["message"].as_str().unwrap_or_default().to_string();
            assert!(
                !message.contains("Member must have length"),
                "case {case:?}: a value within the maximum must not be refused for its \
                 length, got {status} {message:?}"
            );
            // A value the member admits passes the request-validation boundary: whatever the
            // surface then answers, it is not a constraint clause about that value.
            assert!(
                !message.contains("failed to satisfy constraint"),
                "case {case:?}: a value within the maximum must pass validation, got \
                 {status} {message:?}"
            );
        }
    }
}
