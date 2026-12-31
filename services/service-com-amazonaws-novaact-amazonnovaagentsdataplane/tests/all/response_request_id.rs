// SPDX-License-Identifier: CC0-1.0

//! The request a response of this service names itself with, end to end over the wire.
//!
//! Every row drives a real `restJson1` request through the router the emulator mounts and
//! reads the RESPONSE HEADER an SDK surfaces as the call's response-metadata request id —
//! so what is asserted is what a client (and any layer relaying its answers) can observe,
//! not an internal call.
//!
//! The rule under test, asserted over a TABLE of answers rather than one recorded request:
//! every response this service sends names the request it answered in the
//! `x-amzn-requestid` header, whichever layer rendered it, and no two calls are named by
//! one id.
//!
//! The rows vary what the rule generalises over: whether the answer is a success or a
//! refusal, the HTTP status (201, 200, 202, 400, 404, 409 and the framework's own routing
//! failure), the resource family the call addresses, whether the call mutates or reports,
//! and the LAYER that produced the answer — a handler's output, a handler-raised modelled
//! refusal, a constraint refusal the boundary validator raised while an operation was being
//! served, and an answer no operation produced at all.
//!
//! What the rule does not change, and this suite pins beside it: the status each call
//! answers with, and the body of a refusal — its `__type` and its `message` — stay exactly
//! what the layer that rendered them wrote.

use serde_json::{json, Value};

use crate::workflow_lifecycle::Emulator;

/// The header AWS reports a response's own request id in, and the name an SDK reads its
/// response metadata's request id off. Written out as the literal a client sees rather
/// than taken from a constant of the service's, so changing that constant fails this suite
/// instead of moving with it.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The id a client reads as "no id at all": the all-zeros UUID. No response may report it.
const PLACEHOLDER_ID: &str = "00000000-0000-0000-0000-000000000000";

/// The region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The definition the reporting rows read back, created before the table runs.
const HELD: &str = "reported-definition";

/// The definition the delete row takes away, created before the table runs so the delete
/// row is a delete of a definition that really was held.
const DOOMED: &str = "reported-doomed";

/// A name `WorkflowDefinitionName` admits that no create of this suite ever used, which is
/// what the not-found rows name.
const ABSENT: &str = "reported-absent";

/// A well-formed `UuidString` no record was ever minted for — what the nested not-found row
/// names (`smithy_query(query="shape",shape="UuidString")`).
const ABSENT_UUID: &str = "00000000-0000-4000-8000-000000000000";

/// A `name` outside `WorkflowDefinitionName`'s modelled expression
/// (`^[a-zA-Z0-9_-]{1,40}$`), which is what drives the boundary validator's refusal.
const REFUSED_NAME: &str = "not a valid name!";

/// One answer of this service: the call that produces it, and the status it comes back
/// with.
struct Answer {
    /// What this row varies; named in every assertion.
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The status that call answers with, so a row that stopped reaching the layer it is
    /// about fails instead of silently asserting the id of some other answer. `None` for
    /// the row whose status is the framework's own rendering of a request naming no
    /// modelled route, which this suite does not pin: what it is about is that such an
    /// answer names its request too.
    status: Option<u16>,
}

/// Every layer of this service that can answer, over the definitions the reporting and
/// delete rows need.
///
/// The ROW ORDER matters: the create of a held name is a conflict only once that name is
/// held, and the delete row is last so the rows that read a definition back still find one.
async fn answers(emulator: &Emulator) -> Vec<Answer> {
    for name in [HELD, DOOMED] {
        let (status, body) = emulator.create_definition(name).await;
        assert_eq!(
            status, 201,
            "the suite's own definition {name} must be created, got {status} with {body}"
        );
    }
    let (status, run) = emulator.create_run(HELD).await;
    assert_eq!(
        status, 201,
        "the suite's own workflow run must be created, got {status} with {run}"
    );

    vec![
        Answer {
            case: "a mutating create's success",
            method: "PUT",
            path: "/workflow-definitions".to_string(),
            body: Some(json!({ "name": "reported-fresh" })),
            status: Some(201),
        },
        Answer {
            case: "a nested create's success, under another resource family",
            method: "PUT",
            path: format!("/workflow-definitions/{HELD}/workflow-runs"),
            body: Some(json!({
                "modelId": "nova-act-v1",
                "clientInfo": { "compatibilityVersion": 1 },
            })),
            status: Some(201),
        },
        Answer {
            case: "a reporting read's success",
            method: "GET",
            path: format!("/workflow-definitions/{HELD}"),
            body: None,
            status: Some(200),
        },
        Answer {
            case: "a listing's success, whose answer carries a collection",
            method: "POST",
            path: "/workflow-definitions".to_string(),
            body: Some(json!({})),
            status: Some(200),
        },
        Answer {
            case: "a catalog read of a resource family with no stored record",
            method: "POST",
            path: "/models?clientCompatibilityVersion=1".to_string(),
            body: None,
            status: Some(200),
        },
        Answer {
            case: "a handler-raised modelled refusal: no definition answers to that name",
            method: "GET",
            path: format!("/workflow-definitions/{ABSENT}"),
            body: None,
            status: Some(404),
        },
        Answer {
            case: "a handler-raised modelled refusal about a nested resource",
            method: "GET",
            path: format!("/workflow-definitions/{HELD}/workflow-runs/{ABSENT_UUID}"),
            body: None,
            status: Some(404),
        },
        Answer {
            case: "a re-create of a name the account already holds",
            method: "PUT",
            path: "/workflow-definitions".to_string(),
            body: Some(json!({ "name": HELD })),
            status: Some(409),
        },
        Answer {
            // A constraint refusal the boundary validator raised while an operation was
            // being served: `name` must match its modelled expression, so a value outside
            // it is refused before the handler runs.
            case: "a boundary constraint refusal",
            method: "PUT",
            path: "/workflow-definitions".to_string(),
            body: Some(json!({ "name": REFUSED_NAME })),
            status: Some(400),
        },
        Answer {
            // An answer NO operation produced: a method and URI this service's model binds
            // no operation to, rendered by the framework's routing-failure renderer. WHICH
            // failure status that renderer answers is not this suite's subject, so the row
            // requires a failure and nothing narrower.
            case: "a request naming no modelled route",
            method: "GET",
            path: "/there-is-no-such-route".to_string(),
            body: None,
            status: None,
        },
        Answer {
            case: "a delete's success, which answers its own accepted status",
            method: "DELETE",
            path: format!("/workflow-definitions/{DOOMED}"),
            body: None,
            status: Some(202),
        },
    ]
}

/// Make one call and answer `(status, the request id it reported, body)`.
///
/// The request is built by this crate's own harness, so the suite states no request shape
/// or credential scope of its own. The request id is `None` for a response that named no
/// request, which is the divergence this suite is about.
async fn call(emulator: &Emulator, answer: &Answer) -> (u16, Option<String>, Value) {
    let (status, headers, parsed) = emulator
        .call_reported(answer.method, &answer.path, answer.body.clone())
        .await;
    let reported = headers
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    (status, reported, parsed)
}

/// Whether `id` has the form almost every AWS service names a request by: the hyphenated
/// 8-4-4-4-12 groups of LOWERCASE hex digits of a version-4 UUID.
///
/// Stated here rather than read off the service, so the FORM is pinned by this suite.
fn is_uuid_shaped(id: &str) -> bool {
    let mut groups = id.split('-');
    for width in [8usize, 4, 4, 4, 12] {
        match groups.next() {
            Some(group) => {
                let hex = group.len() == width
                    && group
                        .bytes()
                        .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase());
                if !hex {
                    return false;
                }
            }
            None => return false,
        }
    }
    groups.next().is_none()
}

/// RULE: every response this service sends names the request it answered in the
/// `x-amzn-requestid` header, whichever layer rendered it.
#[tokio::test]
async fn every_response_names_the_request_it_answered() {
    let emulator = Emulator::new(REGION);

    for answer in answers(&emulator).await {
        let case = answer.case;
        let (status, reported, body) = call(&emulator, &answer).await;
        match answer.status {
            Some(expected) => assert_eq!(
                status, expected,
                "case {case:?}: expected HTTP {expected}, got {status} with {body}"
            ),
            None => assert!(
                status >= 400,
                "case {case:?}: expected a failure status, got {status} with {body}"
            ),
        }
        let reported = reported.unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the response to name its request in \
                 {REQUEST_ID_HEADER:?}, got none and the body {body}"
            )
        });
        assert!(
            !reported.is_empty() && reported != PLACEHOLDER_ID && is_uuid_shaped(&reported),
            "case {case:?}: expected a UUID-shaped request id, got {reported:?}"
        );
    }
}

/// RULE (the id is the CALL's): two answers never name the same request, whether they are
/// successes or refusals, and whichever layer rendered them.
#[tokio::test]
async fn two_responses_never_name_the_same_request() {
    let emulator = Emulator::new(REGION);
    let mut reported: Vec<String> = Vec::new();

    for answer in answers(&emulator).await {
        // Twice per row, so the id is shown to be per CALL rather than per answer kind.
        // Only the id is read here: a repeat of a create answers the conflict its own row
        // covers, which still has to name its request.
        for attempt in 1..=2 {
            let case = format!("{} (attempt {attempt})", answer.case);
            let (_, named, body) = call(&emulator, &answer).await;
            let named = named.unwrap_or_else(|| {
                panic!("case {case:?}: expected a reported request id, got the body {body}")
            });
            reported.push(named);
        }
    }

    let mut distinct = reported.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        reported.len(),
        "case every answered call: expected one request id per call, got {reported:?}"
    );
}

/// RULE (naming the request changes nothing else): a refusal still carries the class and
/// the sentence its own renderer wrote, beside the id its response reports.
#[tokio::test]
async fn naming_the_request_leaves_the_answer_itself_alone() {
    let emulator = Emulator::new(REGION);
    let (status, created) = emulator.create_definition(HELD).await;
    assert_eq!(
        status, 201,
        "the suite's own definition must be created, got {status} with {created}"
    );

    // (the call, the status it answers, the error class its body names)
    let rows: Vec<(Answer, u16, &str)> = vec![
        (
            Answer {
                case: "a read of a definition no create minted",
                method: "GET",
                path: format!("/workflow-definitions/{ABSENT}"),
                body: None,
                status: Some(404),
            },
            404,
            "ResourceNotFoundException",
        ),
        (
            Answer {
                case: "a re-create of a name the account already holds",
                method: "PUT",
                path: "/workflow-definitions".to_string(),
                body: Some(json!({ "name": HELD })),
                status: Some(409),
            },
            409,
            "ConflictException",
        ),
        (
            Answer {
                case: "a name outside the member's modelled expression",
                method: "PUT",
                path: "/workflow-definitions".to_string(),
                body: Some(json!({ "name": REFUSED_NAME })),
                status: Some(400),
            },
            400,
            "ValidationException",
        ),
    ];

    for (answer, expected_status, class) in rows {
        let case = answer.case;
        let (status, reported, answered) = call(&emulator, &answer).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {answered}"
        );
        assert_eq!(
            answered["__type"], class,
            "case {case:?}: expected this service's own refusal class, got {answered}"
        );
        assert!(
            answered
                .get("message")
                .and_then(Value::as_str)
                .is_some_and(|sentence| !sentence.is_empty()),
            "case {case:?}: expected the refusal to keep its own sentence, got {answered}"
        );
        let reported = reported.unwrap_or_else(|| {
            panic!("case {case:?}: expected the refusal to name its request, got {answered}")
        });
        assert!(
            is_uuid_shaped(&reported),
            "case {case:?}: expected a UUID-shaped request id, got {reported:?}"
        );
    }
}
