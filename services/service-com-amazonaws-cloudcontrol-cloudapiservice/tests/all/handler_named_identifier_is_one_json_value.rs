// SPDX-License-Identifier: CC0-1.0

//! What a handler's not-found diagnostic NAMES the resource as, read back the way a client
//! reads it.
//!
//! The rule every case here holds the service to: **a handler is invoked with the resource
//! MODEL, so the resource its diagnostic names is the primary identifier of that model — for a
//! type whose schema points `primaryIdentifier` at a COMBINATION of properties, the identifier
//! object that schema declares: one key per pointer, carrying the segment of the reference that
//! property holds, and therefore exactly ONE JSON value. The delimited reference this API
//! carries such an identifier as is this API's own wire spelling of the combination and names
//! no resource in a handler's words.**
//!
//! A client reads that name back out of the message — every SDK and tool parses it as a JSON
//! document to recover the properties the resource is addressed by — so a diagnostic naming the
//! joined reference is one no client can read: `000000000000|sales|orders|pii` is not a JSON
//! document at all, and a parser handed it stops after the first value it finds.
//!
//! The rows differ along what the rule generalises over: how many properties the identifier is
//! made of (two, three, four), what its segments are (names, an ARN, an account id of leading
//! zeros, a service-scoped resource id), and which service holds the resources of the type. The
//! controls are the two kinds of type the rule does not cover: one identified by a SINGLE
//! property, named by that property's value, and one whose handler is recorded naming only the
//! resource's own identity.

use serde_json::{json, Value};

use super::emulator::{code, message, Emulator};
use super::refusal_wording::{assert_handler_not_found, generic_not_found, rendered_identifier};

/// The code a read answers for a resource the type's handler could not find.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The delimiter this API joins the segments of a compound primary identifier with.
const DELIMITER: char = '|';

/// The prefix a resource provider definition schema spells its own properties with, which is
/// how the keys of a primary-identifier object are written.
const POINTER_PREFIX: &str = "/properties/";

/// One row: a resource type whose schema declares a COMPOUND primary identifier, and the
/// properties that identifier is made of with the segment each one carries.
///
/// Source for each property list: the `primaryIdentifier` of the type's own resource provider
/// definition schema — `AWS::LakeFormation::DataCellsFilter` is addressed by the catalog, the
/// database, the table and the filter's own name (every call of that service about one filter
/// takes exactly those four), `AWS::EKS::AccessEntry` by the cluster and the principal, and
/// `AWS::ApplicationAutoScaling::ScalableTarget` by the scaled resource, the dimension and the
/// namespace.
struct Row {
    case: &'static str,
    type_name: &'static str,
    identity: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "four properties, the first of them an account id of leading zeros",
        type_name: "AWS::LakeFormation::DataCellsFilter",
        identity: &[
            ("TableCatalogId", "000000000000"),
            ("DatabaseName", "sales"),
            ("TableName", "orders"),
            ("Name", "pii"),
        ],
    },
    Row {
        case: "two properties, the second of them an ARN",
        type_name: "AWS::EKS::AccessEntry",
        identity: &[
            ("ClusterName", "fleet"),
            ("PrincipalArn", "arn:aws:iam::000000000000:role/operator"),
        ],
    },
    Row {
        case: "three properties, the first of them a service-scoped resource id",
        type_name: "AWS::ApplicationAutoScaling::ScalableTarget",
        identity: &[
            ("ResourceId", "table/absent"),
            ("ScalableDimension", "dynamodb:table:ReadCapacityUnits"),
            ("ServiceNamespace", "dynamodb"),
        ],
    },
];

/// The reference a request addresses the row's resource by: every segment, joined.
fn reference(row: &Row) -> String {
    row.identity
        .iter()
        .map(|(_, segment)| *segment)
        .collect::<Vec<&str>>()
        .join(&DELIMITER.to_string())
}

/// The identifier object the row's schema declares: one key per pointer, carrying that
/// property's segment.
fn identifier_object(row: &Row) -> Value {
    let mut map = serde_json::Map::new();
    for (property, segment) in row.identity {
        map.insert(
            format!("{POINTER_PREFIX}{property}"),
            Value::String((*segment).to_string()),
        );
    }
    Value::Object(map)
}

#[tokio::test]
async fn a_compound_identified_resource_is_named_as_one_json_identifier_object() {
    let emulator = Emulator::new();

    for row in ROWS {
        let reference = reference(row);
        let (status, body) = emulator.get(row.type_name, &reference).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status} with body {body:?}",
            row.case
        );
        assert!(
            code(&body).contains(NOT_FOUND_CODE),
            "case {:?}: expected {NOT_FOUND_CODE}, got {:?} in {body:?}",
            row.case,
            code(&body)
        );
        // What the diagnostic names, as a client reads it: the text between the fixed wording,
        // which has to be exactly one JSON value and nothing more.
        let stated = message(&body);
        let named = rendered_identifier(&stated, row.type_name, row.case);
        let parsed: Value = serde_json::from_str(&named).unwrap_or_else(|error| {
            panic!(
                "case {:?}: expected the named identifier to be one JSON value, got {named:?} \
                 ({error})",
                row.case
            )
        });
        assert_eq!(
            parsed,
            identifier_object(row),
            "case {:?}: expected the schema's identifier object, got {named:?}",
            row.case
        );
        // And the sentence around it is the uniform not-found, inside the envelope that
        // reports which handler invocation failed.
        assert_handler_not_found(
            &stated,
            row.type_name,
            &generic_not_found(row.type_name, &named),
            row.case,
        );
        // The reference the request carried is no JSON document, which is why the handler
        // names the object instead — stated here so a diagnostic that echoed it could not pass.
        assert!(
            serde_json::from_str::<Value>(&reference).is_err(),
            "case {:?}: the joined reference {reference:?} must not be a JSON document",
            row.case
        );
    }
}

/// The CONTROLS: the two kinds of type this rule does not cover are named exactly as before —
/// a type identified by one property by that property's value, and a type whose handler is
/// recorded naming only the resource's own identity by that segment alone.
#[tokio::test]
async fn a_type_the_rule_does_not_cover_is_named_as_its_handler_is_recorded_naming_it() {
    let emulator = Emulator::new();
    let authority = "arn:aws:acm-pca:us-east-1:000000000000:certificate-authority/\
                     11111111-2222-4333-8444-555555555555";
    let certificate = format!("{authority}/certificate/aabbccdd01");
    // (case, type, the reference the request carries, the resource the diagnostic names)
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "a type identified by one property the caller supplies",
            "AWS::SSM::Parameter",
            "/named/absent".to_string(),
            "/named/absent".to_string(),
        ),
        (
            "another such type, whose identifier carries no punctuation",
            "AWS::KinesisVideo::Stream",
            "absent-stream".to_string(),
            "absent-stream".to_string(),
        ),
        (
            "a compound type whose handler names the resource's own identity",
            "AWS::ACMPCA::Certificate",
            format!("{certificate}{DELIMITER}{authority}"),
            certificate.clone(),
        ),
    ];

    for (case, type_name, reference, named) in rows {
        let (status, body) = emulator.get(type_name, &reference).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_handler_not_found(
            &message(&body),
            type_name,
            &generic_not_found(type_name, &named),
            case,
        );
    }

    // Nothing above created anything: a read that found no resource mints no request.
    let listed = emulator.cc_ok("ListResourceRequests", json!({})).await;
    let summaries = listed
        .get("ResourceRequestStatusSummaries")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    assert_eq!(
        summaries, 0,
        "a read that found nothing must mint no resource operation, got {listed:?}"
    );
}
