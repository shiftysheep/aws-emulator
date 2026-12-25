// SPDX-License-Identifier: CC0-1.0

//! WHICH value a constraint clause states at a COLLECTION member, over the wire (`POST /`,
//! `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE under test: a `@length` on a list is checked ON the member, before anything descends
//! into its elements, so the only rendering the validating walk has for the rejected value is
//! its own count summary (`<n> items`) — which no caller sent. The clause of the layer that
//! QUOTES a value states the COLLECTION the request carried there instead, rendered as a
//! collection renders: the elements between brackets, comma-separated, each structure element
//! as its shape's name over the members the shape declares (`Tag(key=<key>, value=<value>)`),
//! and `[]` for a collection carrying none. The layers that state no value keep the position
//! alone, collection or not.
//!
//! The member and its bounds come from the model
//! (`smithy_query(query="operation", operation="CreateAcmeEndpoint,\
//! CreateAcmeExternalAccountBinding,AddTagsToCertificate")`): `Tags` and `CertificateTags`
//! target `TagList`, `@length` 1..50 over a `Tag` of `Key` (required) and `Value`.
//!
//! The rows span what the rule generalises over: which END of the bound the collection fell
//! outside (the minimum, which only an empty collection breaks, and the maximum, which needs
//! the elements rendered), the operation and the member carrying the list, the number of
//! elements rendered (none, one, one past the maximum), an element whose optional member the
//! request left unset, and — as the contrast — the same empty list at a member of the layer
//! that states no value at all.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{call, error_code, error_message, router, ACCOUNT, REGION};

/// The envelope a single-clause refusal of this service carries.
const ONE_ERROR: &str = "1 validation error detected: ";

/// How a clause of the layer serving the certificate and tag operations names the subject of
/// a position the request carried a value at: the position alone.
const WITHHOLDING_SUBJECT: &str = "Value of the input at";

/// The `@length` minimum `TagList` declares, as its requirement reads.
const AT_LEAST_ONE: &str = "Member must have length greater than or equal to 1";

/// The `@length` maximum `TagList` declares, as its requirement reads.
const AT_MOST_FIFTY: &str = "Member must have length less than or equal to 50";

/// How many tags one past that maximum is.
const PAST_THE_MAXIMUM: usize = 51;

/// A request body `CreateAcmeEndpoint` serves but for the tag list under test: the two
/// members the model requires, and nothing else that could add a second clause.
fn endpoint_with(member: &str, tags: Value) -> Value {
    json!({
        "AuthorizationBehavior": "PRE_APPROVED",
        "CertificateAuthority": { "PublicCertificateAuthority": {} },
        member: tags,
    })
}

/// `count` tags, each with both members set — the elements a clause renders one for one.
fn tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "Key": format!("cost-center-{index:02}"), "Value": format!("unit-{index:02}") }))
            .collect(),
    )
}

/// Those same tags as the clause renders them: the shape's name over the members the shape
/// declares, in declaration order, between brackets.
fn rendered_tags(count: usize) -> String {
    let elements: Vec<String> = (0..count)
        .map(|index| format!("Tag(key=cost-center-{index:02}, value=unit-{index:02})"))
        .collect();
    format!("[{}]", elements.join(", "))
}

/// The whole message a quoting clause about `path` must answer with, over the collection
/// `rendered` and the requirement it failed.
fn quoted(rendered: &str, path: &str, requirement: &str) -> String {
    format!("{ONE_ERROR}Value '{rendered}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// RULE: the quoting layer states the collection the request carried, whichever end of the
/// bound it fell outside and whichever member carried it.
#[tokio::test]
async fn a_quoted_clause_states_the_collection_the_request_carried() {
    let router = router();

    // (case, operation, body, the message it must answer)
    let rows: Vec<(String, &str, Value, String)> = vec![
        (
            "an empty certificate tag list".to_string(),
            "CreateAcmeEndpoint",
            endpoint_with("CertificateTags", json!([])),
            quoted("[]", "certificateTags", AT_LEAST_ONE),
        ),
        (
            "an empty tag list on the same operation".to_string(),
            "CreateAcmeEndpoint",
            endpoint_with("Tags", json!([])),
            quoted("[]", "tags", AT_LEAST_ONE),
        ),
        (
            "an empty tag list on another ACME create".to_string(),
            "CreateAcmeExternalAccountBinding",
            json!({
                "AcmeEndpointArn": format!(
                    "arn:aws:acm:{REGION}:{ACCOUNT}:acme-endpoint/11111111-2222-3333-4444-555555555555"
                ),
                "RoleArn": format!("arn:aws:iam::{ACCOUNT}:role/AcmeIssuer"),
                "Tags": json!([]),
            }),
            quoted("[]", "tags", AT_LEAST_ONE),
        ),
        (
            format!("{PAST_THE_MAXIMUM} tags, one past the published maximum"),
            "CreateAcmeEndpoint",
            endpoint_with("CertificateTags", tags(PAST_THE_MAXIMUM)),
            quoted(
                &rendered_tags(PAST_THE_MAXIMUM),
                "certificateTags",
                AT_MOST_FIFTY,
            ),
        ),
        (
            "an element whose optional member the request left unset".to_string(),
            "CreateAcmeEndpoint",
            endpoint_with(
                "CertificateTags",
                Value::Array(
                    std::iter::once(json!({ "Key": "owner" }))
                        .chain((1..PAST_THE_MAXIMUM).map(|index| {
                            json!({ "Key": format!("cost-center-{index:02}"), "Value": format!("unit-{index:02}") })
                        }))
                        .collect(),
                ),
            ),
            {
                // The layer in front of this surface prints a structure over EVERY member its
                // shape declares, so a member the request left unset is printed unset.
                let mut elements = vec!["Tag(key=owner, value=null)".to_string()];
                elements.extend((1..PAST_THE_MAXIMUM).map(|index| {
                    format!("Tag(key=cost-center-{index:02}, value=unit-{index:02})")
                }));
                quoted(
                    &format!("[{}]", elements.join(", ")),
                    "certificateTags",
                    AT_MOST_FIFTY,
                )
            },
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} \
             {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the quoted collection, got {stated:?}"
        );
        // The walk's own count summary is no rendering a caller sent, so no clause carries
        // one.
        assert!(
            !stated.contains(" items'"),
            "case {case:?} ({operation}): a clause must not state the walk's count summary, \
             got {stated:?}"
        );
    }
}

/// RULE (the contrast): the layer that states no value keeps the position alone for the same
/// empty collection, so what the clause states is the LAYER's and not the collection's.
#[tokio::test]
async fn the_withholding_layer_states_the_position_alone_for_a_collection() {
    let router = router();
    let certificate_arn = format!(
        "arn:aws:acm:{REGION}:{ACCOUNT}:certificate/11111111-2222-3333-4444-555555555555"
    );
    // (case, operation, body, the member a clause must name)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "an empty tag list on a tag operation",
            "AddTagsToCertificate",
            json!({ "CertificateArn": certificate_arn, "Tags": [] }),
            "tags",
        ),
        (
            "an empty tag list on the sibling tag operation",
            "RemoveTagsFromCertificate",
            json!({ "CertificateArn": certificate_arn, "Tags": [] }),
            "tags",
        ),
    ];

    for (case, operation, body, path) in rows {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} \
             {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated,
            format!("{ONE_ERROR}{WITHHOLDING_SUBJECT} '{path}' failed to satisfy constraint: {AT_LEAST_ONE}"),
            "case {case:?} ({operation}): expected the position alone, got {stated:?}"
        );
    }
}

/// RULE: a collection INSIDE the published bounds is served, so every refusal above is the
/// bound's doing rather than a member this emulator cannot take.
#[tokio::test]
async fn a_collection_inside_the_bounds_is_served() {
    let router = router();
    // Both published bounds of the member, and one in between.
    for count in [1usize, 2, PAST_THE_MAXIMUM - 1] {
        let body = endpoint_with("CertificateTags", tags(count));
        let (status, response) = call(&router, "CreateAcmeEndpoint", &body).await;
        assert_eq!(
            status, 200,
            "case {count} tags: expected HTTP 200, got {status} {response}"
        );
    }
}
