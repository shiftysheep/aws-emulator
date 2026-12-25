// SPDX-License-Identifier: CC0-1.0

//! The request that leaves out a member its operation requires in a HEADER, end to end over
//! HTTP.
//!
//! RULE: a `@required` member bound to a header is a member of the REQUEST, not part of its
//! address — the method and the URI pattern name the operation on their own — so a request
//! that carries no value for one still reaches that operation and is refused FOR THE ABSENT
//! MEMBER: HTTP 400, naming the member in the counted validation report, under the code this
//! API answers a request it cannot read with. It is never the report that this API serves no
//! such action (`404 InvalidAction`), which is what a caller is told about a path this API
//! does not publish at all.
//!
//! Why the two are so easily confused: the REST router scores a candidate route by its
//! `@required` header and query bindings, which is how a model that overloads one method and
//! URI template tells its operations apart by the shape of the request. Every route of this
//! model is bound to ONE operation, so that score can only ever withhold the route of a
//! request that left a required header out — and then the request resolves to no operation at
//! all. The seam that names it again is
//! `service::absent_required_header`, and this suite holds that seam against
//! the model: every operation whose input binds a `@required` member to a header has to be
//! covered by it, so a model that adds one is caught here rather than answered as an unknown
//! action.
//!
//! The rows span what the rule generalises over: the three HTTP methods these routes use
//! (PUT, POST, DELETE), requests that carry a document and requests that carry none, and
//! three resource kinds (a key value store, a connection function, an Anycast static IP
//! list). The negative rows matter as much: a path no route of this model binds, a path one
//! segment past a route's, and a method a route does not have all keep this API's own
//! unknown-action answer, so the rule cannot turn every unrouted request into a 400.
//!
//! Sources for the values written by hand here: the member SPELLING is the framework's own
//! (`aws_smithy_schema_server::constraints::path::member`), rendered through that function
//! rather than restated, so this suite cannot spell the member differently from the boundary
//! that raises the refusal; the frame the sentence states it in is the one AWS words an absent
//! member in, which the service's own envelope answers
//! (`service::envelope`'s absent-member restatement).

use serde_json::Value;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::service::absent_required_header;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};

/// This service's Smithy model, so the completeness check below reads the model itself rather
/// than a copy of it that can drift.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json"
));

/// The code this API answers a request it cannot read with.
const UNREADABLE_REQUEST_CODE: &str = "MalformedXML";

/// The code and status this API's front door answers a request whose method and path name
/// none of the actions it serves.
const UNKNOWN_ACTION_CODE: &str = "InvalidAction";
const UNKNOWN_ACTION_STATUS: u16 = 404;

/// One request that omits the header its operation requires: the case, the method, the path
/// and the document it carries (`None` for a route that binds no body).
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<String>,
}

/// The requests this suite drives, one per shape the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a key value store update, which carries a document",
            method: "PUT",
            path: format!("/{API_VERSION}/key-value-store/probe-absent-if-match"),
            body: Some(format!(
                "<UpdateKeyValueStoreRequest \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
                 <Comment>probing the absent header</Comment></UpdateKeyValueStoreRequest>"
            )),
        },
        Row {
            case: "a key value store delete, which carries none",
            method: "DELETE",
            path: format!("/{API_VERSION}/key-value-store/probe-absent-if-match"),
            body: None,
        },
        Row {
            case: "a connection function publish, which is a POST carrying none",
            method: "POST",
            path: format!("/{API_VERSION}/connection-function/probe-absent/publish"),
            body: None,
        },
        Row {
            case: "an Anycast IP list delete",
            method: "DELETE",
            path: format!("/{API_VERSION}/anycast-ip-list/ipl-7f3c1a9b2d4e6f80"),
            body: None,
        },
        Row {
            case: "an Anycast IP list update, which carries a document",
            method: "PUT",
            path: format!("/{API_VERSION}/anycast-ip-list/ipl-7f3c1a9b2d4e6f80"),
            body: Some(format!(
                "<UpdateAnycastIpListRequest \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
                 <IpAddressType>ipv4</IpAddressType></UpdateAnycastIpListRequest>"
            )),
        },
    ]
}

/// The sentence this API states one absent member with, for the member every one of these
/// routes requires in a header.
///
/// The member PATH is rendered by the framework's own path helper rather than written out, so
/// its spelling is the boundary's; the frame around it is the one AWS words an absent member
/// in — a clause states the value it is about before the member, and a member that is absent
/// supplied no value to state, so nothing stands between `Value` and `at`.
fn absent_if_match_sentence() -> String {
    format!(
        "1 validation error detected: Value at '{}' failed to satisfy constraint: Member must \
         not be null",
        ::aws_smithy_schema_server::constraints::path::member("IfMatch")
    )
}

/// Send one row's request, with no `If-Match` header at all.
async fn without_the_header(router: &MultiServiceRouter, row: &Row) -> Answer {
    call(router, row.method, &row.path, row.body.as_deref(), None).await
}

/// RULE: a request that omits the member its operation requires in a header is refused for
/// that member — 400, the counted report naming it, under the code this API answers an
/// unreadable request with — and never as an action this API does not serve.
#[tokio::test]
async fn a_request_omitting_a_required_header_is_refused_for_the_absent_member() {
    let router = emulator();
    let expected_sentence = absent_if_match_sentence();

    for row in rows() {
        let case = row.case;
        let answer = without_the_header(&router, &row).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            UNREADABLE_REQUEST_CODE,
            "case {case}: expected {UNREADABLE_REQUEST_CODE}, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
        assert_eq!(
            answer.root().find_text("Message").unwrap_or_default(),
            expected_sentence,
            "case {case}: expected the boundary's absent-member sentence, got {}",
            answer.raw
        );
    }
}

/// RULE, the boundary of it: a request whose method and path name no route of this model
/// keeps this API's own unknown-action answer, so naming the absent header's routes cannot
/// turn every unrouted request into an absent-member refusal.
#[tokio::test]
async fn a_request_naming_no_route_keeps_the_unknown_action_answer() {
    let router = emulator();

    // (case, method, path) — a path this API does not publish, a path one segment past a
    // route of this class, the collection path of such a route with no label at all, and a
    // method that route does not have.
    let rows: [(&str, &str, String); 4] = [
        (
            "a path this API does not publish",
            "PUT",
            format!("/{API_VERSION}/not-a-resource/probe"),
        ),
        (
            "a path one segment past a route of this class",
            "PUT",
            format!("/{API_VERSION}/key-value-store/probe/extra"),
        ),
        (
            "the collection path with no label",
            "DELETE",
            format!("/{API_VERSION}/key-value-store"),
        ),
        (
            "a method the route does not have",
            "PATCH",
            format!("/{API_VERSION}/key-value-store/probe"),
        ),
    ];

    for (case, method, path) in rows {
        let answer = call(&router, method, &path, None, None).await;
        assert_eq!(
            answer.status, UNKNOWN_ACTION_STATUS,
            "case {case}: expected HTTP {UNKNOWN_ACTION_STATUS}, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            UNKNOWN_ACTION_CODE,
            "case {case}: expected {UNKNOWN_ACTION_CODE}, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
    }
}

/// Every operation this MODEL binds a `@required` member to a header on, read off the model:
/// an operation shape carrying `@http` whose input declares a member with
/// `smithy.api#required` and `smithy.api#httpHeader`.
fn operations_requiring_a_header() -> Vec<String> {
    let model: Value = serde_json::from_str(MODEL).expect("this service's Smithy model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model declares shapes")
        .clone();

    let mut operations: Vec<String> = Vec::new();
    for (shape_id, shape) in &shapes {
        if shape["type"].as_str() != Some("operation") {
            continue;
        }
        if shape["traits"].get("smithy.api#http").is_none() {
            continue;
        }
        let Some(input) = shape["input"]["target"]
            .as_str()
            .and_then(|target| shapes.get(target))
        else {
            continue;
        };
        let requires_a_header = input["members"]
            .as_object()
            .into_iter()
            .flatten()
            .any(|(_, member)| {
                member["traits"].get("smithy.api#required").is_some()
                    && member["traits"].get("smithy.api#httpHeader").is_some()
            });
        if requires_a_header {
            operations.push(
                shape_id
                    .rsplit('#')
                    .next()
                    .unwrap_or(shape_id.as_str())
                    .to_string(),
            );
        }
    }
    operations.sort();
    operations
}

/// RULE: the class is covered WHOLE. Every operation the model binds a `@required` header
/// member on is one the seam names, so the route of a request that leaves that header out is
/// found again and the operation refuses the absent member — for an operation the model adds
/// to this class too.
#[tokio::test]
async fn every_route_requiring_a_header_is_named_by_the_seam() {
    let declared = operations_requiring_a_header();
    assert!(
        !declared.is_empty(),
        "the model walk found no operation binding a required header; the walk, not the \
         service, is what broke"
    );
    let mut covered = absent_required_header::covered_operations();
    covered.sort_unstable();

    for operation in &declared {
        assert!(
            covered.contains(&operation.as_str()),
            "case {operation}: the model binds a required header member on it, so it must be \
             named by the absent-header seam; named: {covered:?}"
        );
    }
    // And nothing BEYOND the class: a row for an operation whose route always resolves would
    // claim a request the framework's own routing already answers.
    for operation in &covered {
        assert!(
            declared.iter().any(|declared| declared == operation),
            "case {operation}: the seam names it, but the model binds no required header \
             member on it; declared: {declared:?}"
        );
    }
}
