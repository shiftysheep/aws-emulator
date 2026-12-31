// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for how this service refuses a value for a query-string FILTER
//! whose accepted values it PUBLISHES.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one recorded request:
//!
//! 1. A value outside the set such a filter accepts is refused `400 ValidationException`
//!    stating `Invalid <parameter> (allowed values are: <the values it accepts>)` — naming
//!    the request PARAMETER a caller sent rather than the type the value was parsed into, and
//!    listing what a caller may send instead.
//! 2. That refusal arrives in the envelope the LAYER that measured the value answers: its
//!    whole refusal — its own tagged message, its `Fields` as the JSON text they travel in,
//!    and its classification — nested inside `Message`, with the exception's own `Reason`
//!    carried holding no value. Which inner message that nested envelope carries follows the
//!    validator: the lens catalog's filter repeats its finding, the share plane's states the
//!    class of the failure and leaves the accepted values to the field.
//! 3. The accepted set is what the filter SERVES, not what its type declares: the share
//!    plane's status filter accepts fewer values than `ShareStatus` publishes, and a value
//!    the type admits and the filter does not is refused the same way. Every value a filter
//!    DOES accept is served.
//!
//! A parameter this service publishes no accepted set for keeps the refusal that names the
//! TYPE it was parsed into; `super::schema_finding_wording` and `super::pillar_filter_refusal`
//! pin that form.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization and the boundary walk all run as they do in production. The HTTP client
//! is the shared `super::workload_harness`; every refusal here is answered before the lens in
//! the path is resolved, so no row needs a lens of its own.

use serde_json::{json, Value};

use super::workload_harness::{Answer, Client};

/// The wire error code every refusal in this file carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The classification the nested refusal carries, inside the message.
const REASON_FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The `Message` of a refusal whose findings are ALL in `Fields`: the class of the failure,
/// with no variable part.
const FIELDS_FAILED: &str = "The validation of one or more fields has failed.";

/// What the inner message of a nested refusal states.
#[derive(Clone, Copy)]
enum InnerMessage {
    /// The finding itself, repeated.
    Finding,
    /// The class of the failure alone.
    Class,
}

/// One filter whose accepted values this service publishes.
struct Filter {
    case: &'static str,
    /// The read the filter narrows, as a URI with the filter's value interpolated last.
    uri: &'static str,
    /// The request parameter the value arrives in — the subject of the sentence.
    parameter: &'static str,
    /// The field the finding is reported under.
    field: &'static str,
    /// The values the filter accepts, in the order the service lists them.
    accepted: &'static [&'static str],
    inner: InnerMessage,
    /// Values outside that set: tokens of no vocabulary, published members in the wrong case,
    /// values of a sibling type, and — where the type declares more than the filter accepts —
    /// a value the TYPE publishes.
    refused: &'static [&'static str],
}

/// Every such filter of this service.
///
/// `ListLenses$LensStatus` targets `LensStatusType` (`ALL`, `DRAFT`, `PUBLISHED`) and
/// `ListLensShares$Status` targets `ShareStatus` (`ACCEPTED`, `REJECTED`, `PENDING`,
/// `REVOKED`, `EXPIRED`, `ASSOCIATING`, `ASSOCIATED`, `FAILED`)
/// (`smithy_query(query="operation", operation="ListLenses,ListLensShares")`,
/// `smithy_query(query="shape", shape="LensStatusType,ShareStatus")`) — so the share plane's
/// filter accepts one value fewer than its type declares, which is what rule 3 is about.
fn filters() -> Vec<Filter> {
    vec![
        Filter {
            case: "ListLenses$LensStatus",
            uri: "/lenses?LensStatus=",
            parameter: "LensStatus",
            field: "LensStatus",
            accepted: &["ALL", "PUBLISHED", "DRAFT"],
            inner: InnerMessage::Finding,
            refused: &["SIM2REAL", "draft", "all", "CUSTOM_SELF", "EVERYTHING"],
        },
        Filter {
            case: "ListLensShares$Status",
            uri: "/lenses/wellarchitected/shares?Status=",
            parameter: "Status",
            field: "LensStatus",
            accepted: &[
                "PENDING",
                "EXPIRED",
                "ACCEPTED",
                "REJECTED",
                "ASSOCIATING",
                "ASSOCIATED",
                "FAILED",
            ],
            inner: InnerMessage::Class,
            // `REVOKED` is the member `ShareStatus` declares and this filter does not accept.
            refused: &["WITHDRAWN", "accepted", "PUBLISHED", "REVOKED"],
        },
    ]
}

/// The sentence a refused value for `parameter` states, over the values it accepts.
fn invalid_filter_sentence(parameter: &str, accepted: &[&str]) -> String {
    format!(
        "Invalid {parameter} (allowed values are: {})",
        accepted.join(", ")
    )
}

/// The whole `Message` the nested envelope carries for one finding.
fn nested_message(field: &str, sentence: &str, inner: InnerMessage) -> String {
    let stated = match inner {
        InnerMessage::Finding => sentence.to_string(),
        InnerMessage::Class => FIELDS_FAILED.to_string(),
    };
    let fields = format!("[{{\"Name\":\"{field}\",\"Message\":\"{sentence}\"}}]");
    format!(
        "[Validation] {{\"message\":\"[Validation] {stated}\",\"fields\":{},\"reason\":\"{}\"}}",
        Value::String(fields),
        REASON_FIELD_VALIDATION_FAILED
    )
}

/// Assert the shared facts of a refusal and hand back its body.
fn refused_body(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {answer:?}"
    );
    assert_eq!(
        answer.error_code, VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {answer:?}"
    );
    answer.body.clone()
}

/// Rules 1 and 2, over every such filter crossed with the forms a value outside its accepted
/// set takes.
#[tokio::test]
async fn a_value_a_filter_does_not_accept_names_the_parameter_and_lists_what_it_accepts() {
    let client = Client::new();
    for filter in filters() {
        let sentence = invalid_filter_sentence(filter.parameter, filter.accepted);
        let expected = nested_message(filter.field, &sentence, filter.inner);
        for sent in filter.refused {
            let case = format!("{} {sent}", filter.case);
            let answer = client
                .send("GET", &format!("{}{sent}", filter.uri), None)
                .await;
            let body = refused_body(&answer, &case);
            assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: the layer's whole refusal must arrive nested in Message, got \
                 {body:?}"
            );
            assert_eq!(
                body.get("Reason").and_then(Value::as_str),
                Some(""),
                "case {case:?}: the classification a caller reads is the nested one, got \
                 {body:?}"
            );
            assert_eq!(
                body.get("Fields"),
                Some(&json!([{ "Name": filter.field, "Message": sentence }])),
                "case {case:?}: Fields must repeat the inner finding, got {body:?}"
            );
        }
    }
}

/// Rule 3: every value a filter accepts is served, so the refusals above are about the value
/// and not about the filter.
///
/// That a share can be HELD in the one status the share-plane filter does not accept — so the
/// refusal is about what the filter accepts rather than about a state the service cannot
/// reach — is pinned by `super::lens_share_listing`, which seeds a share in every published
/// status.
#[tokio::test]
async fn every_value_a_filter_accepts_is_served() {
    let client = Client::new();
    for filter in filters() {
        for sent in filter.accepted {
            let case = format!("{} {sent}", filter.case);
            let answer = client
                .send("GET", &format!("{}{sent}", filter.uri), None)
                .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a value the filter accepts must be served, got {answer:?}"
            );
        }
    }
}
