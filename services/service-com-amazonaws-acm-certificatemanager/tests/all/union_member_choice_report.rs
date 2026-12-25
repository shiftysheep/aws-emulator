// SPDX-License-Identifier: CC0-1.0

//! How ACM's organization-scoped Certificate INVENTORY surface refuses a UNION position a
//! request filled without choosing one of that union's members, over the wire (`POST /`,
//! `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE under test: a union models a CHOICE, so a position of that surface carrying none of
//! its union's members is refused `400 ValidationException` with the invalid-members report —
//! `The request has one or more invalid members: <JSON pointer to the position>
//! REQUIRED_FIELD_MISSING: Must set exactly one of <the union's members>` — where the pointer
//! is built from the member names the model declares plus, inside a list, the index the
//! request put the element at, and the alternatives are the union's members as the model
//! declares them. Nothing of the request's own values appears in it, and no Smithy shape name
//! does either.
//!
//! The unions come from the model
//! (`smithy_query(query="closure", operation="GetInventoryInsights")` and
//! `smithy_query(query="shape", shape="com.amazonaws.acm#InventoryFilterStatement,\
//! com.amazonaws.acm#InventoryFilterPredicate")`): `InventoryAggregateRequest` with six
//! members, the recursive `InventoryFilterStatement` with four, and
//! `InventoryFilterPredicate` with seventeen.
//!
//! The rows span what the rule generalises over: the operation, the union (three of them, of
//! three sizes), the DEPTH the position sits at (a top-level member, an element of a
//! top-level list, a statement nested through `And`, `Or` and `Not`, a predicate under
//! `Filter`), the INDEX inside a list (the first element and a later one), and a member stated
//! as an explicit `null`, which is a member the request does not set. The contrast rows fill
//! the same positions WITH a member, so every refusal above is the empty choice's doing rather
//! than a position this emulator cannot take.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{call, error_code, error_message, router};

/// The fixed text the report opens with.
const INVALID_MEMBERS: &str = "The request has one or more invalid members: ";

/// `com.amazonaws.acm#InventoryAggregateRequest`'s members, as the model declares them.
const AGGREGATE_ALTERNATIVES: &str =
    "ExpiryWindow, IssuanceType, Region, InUse, KeyAlgorithm or HighestFindingSeverity";

/// `com.amazonaws.acm#InventoryFilterStatement`'s members, as the model declares them.
const STATEMENT_ALTERNATIVES: &str = "And, Or, Not or Filter";

/// `com.amazonaws.acm#InventoryFilterPredicate`'s members, as the model declares them.
const PREDICATE_ALTERNATIVES: &str = "Identifier, MaterialType, AccountId, Region, IssuanceType, \
     KeyAlgorithm, UsageStatus, Issuer, Domain, NotAfter, RelatedResourceType, \
     HighestFindingSeverity, AcmCertificateArn, PcaCertificateArn, PcaCertificateAuthorityArn, \
     IssuerWords or SignatureAlgorithm";

/// A `CertificateIdentifier` the inventory's published expression admits
/// (`^[a-z0-9]{1,64}$`), for the rows that fill a predicate rather than leave it empty.
const IDENTIFIER: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90";

/// The whole message a position at `pointer` must be refused with, over `alternatives`.
fn report(pointer: &str, alternatives: &str) -> String {
    format!("{INVALID_MEMBERS}{pointer} REQUIRED_FIELD_MISSING: Must set exactly one of {alternatives}")
}

/// One row: what it exercises, the operation, the request, and the report it must answer.
fn rows() -> Vec<(&'static str, &'static str, Value, String)> {
    vec![
        (
            "the first element of the requested aggregates",
            "GetInventoryInsights",
            json!({ "RequestedAggregates": [{}] }),
            report("/RequestedAggregates/0", AGGREGATE_ALTERNATIVES),
        ),
        (
            "a later element, whose index comes from the request",
            "GetInventoryInsights",
            json!({ "RequestedAggregates": [{ "Region": {} }, { "InUse": {} }, {}] }),
            report("/RequestedAggregates/2", AGGREGATE_ALTERNATIVES),
        ),
        (
            "an element whose only member is an explicit null, which sets none",
            "GetInventoryInsights",
            json!({ "RequestedAggregates": [{ "ExpiryWindow": null }] }),
            report("/RequestedAggregates/0", AGGREGATE_ALTERNATIVES),
        ),
        (
            "the search filter itself, a top-level union member",
            "SearchInventory",
            json!({ "Filter": {} }),
            report("/Filter", STATEMENT_ALTERNATIVES),
        ),
        (
            "a statement inside an And list",
            "SearchInventory",
            json!({ "Filter": { "And": [{}] } }),
            report("/Filter/And/0", STATEMENT_ALTERNATIVES),
        ),
        (
            "a later statement inside an Or list",
            "SearchInventory",
            json!({
                "Filter": {
                    "Or": [{ "Filter": { "Identifier": IDENTIFIER } }, {}],
                },
            }),
            report("/Filter/Or/1", STATEMENT_ALTERNATIVES),
        ),
        (
            "the statement a Not negates",
            "SearchInventory",
            json!({ "Filter": { "Not": {} } }),
            report("/Filter/Not", STATEMENT_ALTERNATIVES),
        ),
        (
            "the predicate under a Filter, a union of seventeen conditions",
            "SearchInventory",
            json!({ "Filter": { "Filter": {} } }),
            report("/Filter/Filter", PREDICATE_ALTERNATIVES),
        ),
        (
            "a predicate two statements deep",
            "SearchInventory",
            json!({ "Filter": { "And": [{ "Not": { "Filter": {} } }] } }),
            report("/Filter/And/0/Not/Filter", PREDICATE_ALTERNATIVES),
        ),
    ]
}

/// RULE: every such position is refused with the report naming that position and the
/// alternatives exactly one of which it had to carry.
#[tokio::test]
async fn a_union_position_with_no_member_is_refused_with_the_invalid_members_report() {
    let router = router();

    for (case, operation, body, expected) in rows() {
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
            "case {case:?} ({operation}): expected the invalid-members report, got {stated:?}"
        );
        // The report names the request's own position and the model's alternatives, never
        // the Smithy shape the reader of the union was reading.
        assert!(
            !stated.contains("union '"),
            "case {case:?} ({operation}): the report must not name the Smithy shape, got \
             {stated:?}"
        );
        assert!(
            !stated.contains(IDENTIFIER),
            "case {case:?} ({operation}): the report must carry no value of the request, got \
             {stated:?}"
        );
    }
}

/// RULE (the contrast): a position that DOES choose a member is not refused that way, so the
/// report above is the empty choice's doing rather than a position this emulator cannot take.
///
/// These requests reach the surface's own authorization, which answers an account that manages
/// no organization: what each row asserts is that no invalid-members report is stated, whatever
/// the answer.
#[tokio::test]
async fn a_position_that_chooses_a_member_states_no_report() {
    let router = router();
    // (case, operation, a request filling the same positions with a member)
    let filled: &[(&str, &str, Value)] = &[
        (
            "every aggregate the union admits",
            "GetInventoryInsights",
            json!({
                "RequestedAggregates": [
                    { "ExpiryWindow": {} },
                    { "IssuanceType": {} },
                    { "Region": {} },
                    { "InUse": {} },
                    { "KeyAlgorithm": {} },
                    { "HighestFindingSeverity": {} },
                ],
            }),
        ),
        (
            "a filter that chooses at every level",
            "SearchInventory",
            json!({
                "Filter": {
                    "And": [
                        { "Filter": { "Identifier": IDENTIFIER } },
                        { "Not": { "Filter": { "UsageStatus": "IN_USE" } } },
                    ],
                },
            }),
        ),
    ];

    for (case, operation, body) in filled {
        let (_, response) = call(&router, operation, body).await;
        let stated = error_message(&response);
        assert!(
            !stated.contains(INVALID_MEMBERS),
            "case {case:?} ({operation}): a chosen member must state no invalid-members report, \
             got {stated:?}"
        );
    }
}
