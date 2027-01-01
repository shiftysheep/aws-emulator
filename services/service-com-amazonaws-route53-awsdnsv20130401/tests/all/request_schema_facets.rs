// SPDX-License-Identifier: CC0-1.0

//! RULE: a value a Route 53 request carries in its XML BODY is validated against this
//! service's request schema WHILE THE BODY IS PARSED, so a value that breaks a facet of
//! the schema type its element is declared with is refused as that parse failure — not
//! through the per-member envelope a refusal of the request's PARAMETERS is stated in.
//!
//! The refusal names the facet (`cvc-maxLength-valid`, `cvc-minLength-valid`,
//! `cvc-pattern-valid`), the submitted value IN FULL, the facet's own value, the schema
//! type whose facet it is, and the position in the submitted document where the value
//! ends — all of which the member envelope says nothing about, so a client that
//! classifies a failure by its shape (re-serialize the document, or re-prompt for one
//! field) cannot tell a body-schema rejection from a parameter rejection without it.
//!
//! The rows span what the rule generalises over: the facet (both length bounds and the
//! pattern), the schema type and its own bound, the operation (eight of them, with element
//! names that two different documents declare under two different types), the depth the
//! element sits at in the document (a child of the request, one inside a nested structure,
//! and one inside a list element) and how far past the bound the value went. The control
//! rows are the other half of the rule: a value AT the bound passes the schema and
//! reaches the handler, which answers about the resource instead.
//!
//! The harness (`router`, `call`, `Reply`) comes from `hosted_zone_records`, so every
//! request goes through the same router a socket-served request goes through.

use super::hosted_zone_records::{call, router};

/// The one input error this service's model declares for an input it cannot use
/// (`smithy_query(query="shape",shape="InvalidInput")`).
const INVALID_INPUT: &str = "InvalidInput";

/// The namespace every request document of this API is sent under.
const XMLNS: &str = "https://route53.amazonaws.com/doc/2013-04-01/";

/// A hosted zone id of the right form that no zone carries, for the control rows: a
/// request whose body the schema ACCEPTS reaches the handler, which answers about the
/// resource.
const UNKNOWN_ZONE: &str = "Z1D633PJN98FT9";

/// One request whose body carries a value the request schema refuses.
struct Row {
    case: &'static str,
    method: &'static str,
    uri: String,
    /// The whole request document, on one line, as a client sends it.
    body: String,
    /// The element whose value is refused; its end tag is where the position the
    /// refusal names points.
    element: &'static str,
    /// The facet clause the parse failure carries, after the position.
    violation: String,
}

/// A request document whose root is `request` and whose content is `inner`.
fn document(request: &str, inner: &str) -> String {
    format!("<{request} xmlns=\"{XMLNS}\">{inner}</{request}>")
}

/// The whole message a schema violation is stated in: the parse failure, naming where in
/// the submitted document the value ends and which facet it broke.
///
/// The position is read off the document itself — the column the value ends at is the
/// `<` of the element's end tag — so a row states the rule rather than a hand-counted
/// number.
///
/// `pub(crate)` so a sibling suite asserting a schema violation states it in the SAME frame
/// rather than growing a second copy of it.
pub(crate) fn parse_failure(body: &str, element: &str, violation: &str) -> String {
    let ends_at = body
        .find(&format!("</{element}>"))
        .unwrap_or_else(|| panic!("the body must carry the element {element:?}"));
    format!(
        "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; \
         lineNumber: 1; columnNumber: {}; {violation}",
        ends_at + 1
    )
}

/// The clause a length facet states.
///
/// `pub(crate)` for the same reason [`parse_failure`] is.
pub(crate) fn length_facet(facet: &str, value: &str, bound: usize, schema_type: &str) -> String {
    format!(
        "cvc-{facet}-valid: Value '{value}' with length = '{}' is not facet-valid with \
         respect to {facet} '{bound}' for type '{schema_type}'.",
        value.chars().count()
    )
}

/// A value of `length` ASCII letters.
fn value_of(length: usize) -> String {
    "n".repeat(length)
}

/// The body of a `CreateKeySigningKey` request asking for `status`. Every other element
/// of it satisfies its own facets, so the status is the first value the schema judges.
fn key_signing_key_body(status: &str) -> String {
    document(
        "CreateKeySigningKeyRequest",
        &format!(
            "<CallerReference>ksk-facets</CallerReference>\
             <HostedZoneId>{UNKNOWN_ZONE}</HostedZoneId>\
             <KeyManagementServiceArn>arn:aws:kms:us-east-1:123456789012:key/k\
             </KeyManagementServiceArn><Name>ksk</Name><Status>{status}</Status>"
        ),
    )
}

/// The body of a `ChangeCidrCollection` request putting one block at `location`.
fn cidr_change_body(location: &str) -> String {
    document(
        "ChangeCidrCollectionRequest",
        &format!(
            "<Changes><member><LocationName>{location}</LocationName><Action>PUT</Action>\
             <CidrList><Cidr>192.0.2.0/24</Cidr></CidrList></member></Changes>"
        ),
    )
}

/// The body of a `CreateCidrCollection` request asking for `name` under `reference`.
fn create_cidr_collection_body(name: &str, reference: &str) -> String {
    document(
        "CreateCidrCollectionRequest",
        &format!("<CallerReference>{reference}</CallerReference><Name>{name}</Name>"),
    )
}

/// The body of a `CreateReusableDelegationSet` request made under `reference`, naming
/// `zone` as the hosted zone whose delegation set is to be reused (or none at all).
fn create_delegation_set_body(reference: &str, zone: Option<&str>) -> String {
    let zone = zone
        .map(|zone| format!("<HostedZoneId>{zone}</HostedZoneId>"))
        .unwrap_or_default();
    document(
        "CreateReusableDelegationSetRequest",
        &format!("<CallerReference>{reference}</CallerReference>{zone}"),
    )
}

/// Every request whose body the schema refuses.
fn refused_rows() -> Vec<Row> {
    // The bounds and the pattern are the model's own, read off the type each element is
    // declared with (`smithy_query(query="shape",shape="ResourceDescription,\
    // TrafficPolicyComment,CidrLocationNameDefaultNotAllowed,SigningKeyStatus,\
    // CollectionName,CidrNonce,Nonce,ResourceId")`).
    let over_zone_comment = value_of(257);
    let far_over_zone_comment = value_of(512);
    let over_policy_comment = value_of(1025);
    let over_location = value_of(17);
    let over_status = value_of(151);
    let over_collection_name = value_of(65);
    let over_cidr_reference = value_of(65);
    let over_nonce = value_of(129);
    let over_resource_id = value_of(33);

    let zone_comment = document(
        "UpdateHostedZoneCommentRequest",
        &format!("<Comment>{over_zone_comment}</Comment>"),
    );
    let far_zone_comment = document(
        "UpdateHostedZoneCommentRequest",
        &format!("<Comment>{far_over_zone_comment}</Comment>"),
    );
    let created_zone_comment = document(
        "CreateHostedZoneRequest",
        &format!(
            "<Name>facets.example.com</Name><CallerReference>facet-zone</CallerReference>\
             <HostedZoneConfig><Comment>{over_zone_comment}</Comment></HostedZoneConfig>"
        ),
    );
    let policy_comment = document(
        "UpdateTrafficPolicyCommentRequest",
        &format!("<Comment>{over_policy_comment}</Comment>"),
    );
    let created_policy_comment = document(
        "CreateTrafficPolicyRequest",
        &format!(
            "<Name>facets</Name><Document>{{}}</Document>\
             <Comment>{over_policy_comment}</Comment>"
        ),
    );
    let short_status = key_signing_key_body("ACTI");
    let long_status = key_signing_key_body(&over_status);
    let dotted_location = cidr_change_body("edge.a");
    let long_location = cidr_change_body(&over_location);
    let long_collection_name = create_cidr_collection_body(&over_collection_name, "facet-name");
    let dotted_collection_name = create_cidr_collection_body("edge.a", "facet-pattern");
    let long_cidr_reference = create_cidr_collection_body("facets", &over_cidr_reference);
    let long_delegation_reference = create_delegation_set_body(&over_nonce, None);
    let long_delegation_zone =
        create_delegation_set_body("facet-delegation", Some(&over_resource_id));

    vec![
        Row {
            case: "a hosted zone comment one character past its type's maximum",
            method: "POST",
            uri: format!("/2013-04-01/hostedzone/{UNKNOWN_ZONE}"),
            violation: length_facet(
                "maxLength",
                &over_zone_comment,
                256,
                "ResourceDescription",
            ),
            element: "Comment",
            body: zone_comment,
        },
        Row {
            case: "a hosted zone comment twice its type's maximum",
            method: "POST",
            uri: format!("/2013-04-01/hostedzone/{UNKNOWN_ZONE}"),
            violation: length_facet(
                "maxLength",
                &far_over_zone_comment,
                256,
                "ResourceDescription",
            ),
            element: "Comment",
            body: far_zone_comment,
        },
        Row {
            case: "the comment of a zone being created, inside its config structure",
            method: "POST",
            uri: "/2013-04-01/hostedzone".to_string(),
            violation: length_facet(
                "maxLength",
                &over_zone_comment,
                256,
                "ResourceDescription",
            ),
            element: "Comment",
            body: created_zone_comment,
        },
        Row {
            case: "a traffic policy comment, the same element name under another type",
            method: "POST",
            uri: "/2013-04-01/trafficpolicy/0b3a1e2c/1".to_string(),
            violation: length_facet(
                "maxLength",
                &over_policy_comment,
                1024,
                "TrafficPolicyComment",
            ),
            element: "Comment",
            body: policy_comment,
        },
        Row {
            case: "the comment of a policy being created",
            method: "POST",
            uri: "/2013-04-01/trafficpolicy".to_string(),
            violation: length_facet(
                "maxLength",
                &over_policy_comment,
                1024,
                "TrafficPolicyComment",
            ),
            element: "Comment",
            body: created_policy_comment,
        },
        Row {
            case: "a key-signing key status one character short of its type's minimum",
            method: "POST",
            uri: "/2013-04-01/keysigningkey".to_string(),
            violation: length_facet("minLength", "ACTI", 5, "KeySigningKeyStatus"),
            element: "Status",
            body: short_status,
        },
        Row {
            case: "a key-signing key status one character past its type's maximum",
            method: "POST",
            uri: "/2013-04-01/keysigningkey".to_string(),
            violation: length_facet("maxLength", &over_status, 150, "KeySigningKeyStatus"),
            element: "Status",
            body: long_status,
        },
        Row {
            case: "a CIDR location name outside its type's pattern, inside a list element",
            method: "POST",
            uri: "/2013-04-01/cidrcollection/8f4c7b3e-1a2b-4c3d-9e8f-0a1b2c3d4e5f".to_string(),
            violation: "cvc-pattern-valid: Value 'edge.a' is not facet-valid with respect to \
                        pattern '[0-9A-Za-z_\\-]+' for type \
                        'CidrLocationNameDefaultNotAllowed'."
                .to_string(),
            element: "LocationName",
            body: dotted_location,
        },
        Row {
            case: "a CIDR location name past its type's maximum",
            method: "POST",
            uri: "/2013-04-01/cidrcollection/8f4c7b3e-1a2b-4c3d-9e8f-0a1b2c3d4e5f".to_string(),
            violation: length_facet(
                "maxLength",
                &over_location,
                16,
                "CidrLocationNameDefaultNotAllowed",
            ),
            element: "LocationName",
            body: long_location,
        },
        Row {
            case: "a CIDR collection name past its type's maximum",
            method: "POST",
            uri: "/2013-04-01/cidrcollection".to_string(),
            violation: length_facet("maxLength", &over_collection_name, 64, "CollectionName"),
            element: "Name",
            body: long_collection_name,
        },
        Row {
            case: "a CIDR collection name outside its type's pattern",
            method: "POST",
            uri: "/2013-04-01/cidrcollection".to_string(),
            violation: "cvc-pattern-valid: Value 'edge.a' is not facet-valid with respect to \
                        pattern '[0-9A-Za-z_\\-]+' for type 'CollectionName'."
                .to_string(),
            element: "Name",
            body: dotted_collection_name,
        },
        Row {
            case: "the reference a CIDR collection is created under, past its type's maximum",
            method: "POST",
            uri: "/2013-04-01/cidrcollection".to_string(),
            violation: length_facet("maxLength", &over_cidr_reference, 64, "CidrNonce"),
            element: "CallerReference",
            body: long_cidr_reference,
        },
        Row {
            case: "the reference a delegation set is created under, past its type's maximum",
            method: "POST",
            uri: "/2013-04-01/delegationset".to_string(),
            violation: length_facet("maxLength", &over_nonce, 128, "Nonce"),
            element: "CallerReference",
            body: long_delegation_reference,
        },
        Row {
            case: "the zone a delegation set is created for, past its type's maximum",
            method: "POST",
            uri: "/2013-04-01/delegationset".to_string(),
            violation: length_facet("maxLength", &over_resource_id, 32, "ResourceId"),
            element: "HostedZoneId",
            body: long_delegation_zone,
        },
    ]
}

#[tokio::test]
async fn a_body_value_outside_its_schema_types_facet_is_refused_by_the_parse() {
    let router = router();
    for row in refused_rows() {
        let reply = call(&router, row.method, &row.uri, &row.body).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, INVALID_INPUT),
            "case {:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
            row.case,
            reply.status,
            reply.body
        );
        let expected = parse_failure(&row.body, row.element, &row.violation);
        let message = reply.first("Error/Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {:?}: expected the parse failure {expected:?}, got {message:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_body_value_inside_its_schema_types_facet_reaches_the_handler() {
    // The other half of the rule: a value AT the bound, and one inside the pattern, break
    // no facet, so the request is parsed and the handler answers about the resource it
    // names — which here does not exist, so each row is a not-found rather than a parse
    // failure. The rows carry the same elements the table above refuses.
    let router = router();
    let at_the_zone_comment_bound = value_of(256);
    let at_the_policy_comment_bound = value_of(1024);
    let at_the_location_bound = value_of(16);

    // (case, method, uri, body)
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "a hosted zone comment at its type's maximum",
            "POST",
            format!("/2013-04-01/hostedzone/{UNKNOWN_ZONE}"),
            document(
                "UpdateHostedZoneCommentRequest",
                &format!("<Comment>{at_the_zone_comment_bound}</Comment>"),
            ),
        ),
        (
            "a traffic policy comment at its type's maximum",
            "POST",
            "/2013-04-01/trafficpolicy/0b3a1e2c/1".to_string(),
            document(
                "UpdateTrafficPolicyCommentRequest",
                &format!("<Comment>{at_the_policy_comment_bound}</Comment>"),
            ),
        ),
        (
            "a CIDR location name at its type's maximum, inside the pattern",
            "POST",
            "/2013-04-01/cidrcollection/8f4c7b3e-1a2b-4c3d-9e8f-0a1b2c3d4e5f".to_string(),
            cidr_change_body(&at_the_location_bound),
        ),
        (
            "a key-signing key status at its type's minimum",
            "POST",
            "/2013-04-01/keysigningkey".to_string(),
            key_signing_key_body("ACTIV"),
        ),
    ];

    for (case, method, uri, body) in rows {
        let reply = call(&router, method, &uri, &body).await;
        let message = reply.first("Error/Message").unwrap_or_default();
        assert!(
            !message.starts_with("Invalid XML ;"),
            "case {case:?}: a value inside every facet must be parsed, got {message:?}"
        );
        assert!(
            reply.status >= 400,
            "case {case:?}: the row names no resource of the store, so the handler must \
             answer a failure of its own, got {} with body {}",
            reply.status,
            reply.body
        );
    }
}

#[tokio::test]
async fn a_body_value_at_its_schema_types_bound_is_parsed_and_the_request_is_served() {
    // The other half of the rule where the handler SERVES the request: a value exactly at
    // its type's bound, and one inside its type's pattern, breaks no facet, so the body is
    // parsed and the resource is created. The rows are the creates the table above refuses
    // one character past the same bounds — the collection's name and the reference it is
    // created under, and the reference a reusable delegation set is created under.
    let router = router();
    // (case, uri, body)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a CIDR collection name at its type's maximum",
            "/2013-04-01/cidrcollection".to_string(),
            create_cidr_collection_body(&value_of(64), "bound-name"),
        ),
        (
            "a CIDR collection name of every character its type's pattern admits",
            "/2013-04-01/cidrcollection".to_string(),
            create_cidr_collection_body("Edge_a-1", "bound-pattern"),
        ),
        (
            "the reference a CIDR collection is created under, at its type's maximum",
            "/2013-04-01/cidrcollection".to_string(),
            create_cidr_collection_body("bound-reference", &value_of(64)),
        ),
        (
            "the reference a delegation set is created under, at its type's maximum",
            "/2013-04-01/delegationset".to_string(),
            create_delegation_set_body(&value_of(128), None),
        ),
    ];

    for (case, uri, body) in rows {
        let reply = call(&router, "POST", &uri, &body).await;
        let message = reply.first("Error/Message").unwrap_or_default();
        assert!(
            !message.starts_with("Invalid XML ;"),
            "case {case:?}: a value inside every facet must be parsed, got {message:?}"
        );
        assert_eq!(
            reply.status, 201,
            "case {case:?}: the request names a resource the account does not hold yet, so \
             it must be created, got {} with body {}",
            reply.status, reply.body
        );
    }
}
