// SPDX-License-Identifier: CC0-1.0

//! The order ACM lists an enum's value set in, asserted on the two surfaces whose clause is
//! not the certificate operations', over the wire (`POST /`,
//! `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE under test: a clause about a value outside an enum's value set lists that set in the
//! order ACM states that ENUM's values in — the listing of the hash table the front door holds
//! those values in, which is neither the order the model declares them in nor a sort of them —
//! inside the clause of the layer serving the operation. The order belongs to the enumerated
//! type, so it is the same wherever that type is carried; what differs between these rows is
//! the clause around it.
//!
//! The enums and their declaration orders come from the model
//! (`smithy_query(query="shape", shape="com.amazonaws.acm#SortField,com.amazonaws.acm#TimeType")`):
//! `SortField` declares `NOT_AFTER`, `NOT_BEFORE`, `USAGE_COUNT`, `SUBJECT`,
//! `HIGHEST_FINDING_SEVERITY`, and `TimeType` declares `MINUTES`, `HOURS`, `DAYS`. The derived
//! listing of each is pinned, against the derivation and against those declaration orders, by
//! the unit tests beside the table that carries it (`crate::service::enum_value_sets`); this
//! suite is the wire half — that a refusal really states it, in the clause its surface words.
//!
//! The rows span the two surfaces (the organization-scoped Certificate inventory, whose clause
//! states the position alone in its own phrase, and the ACME surface, whose clause quotes the
//! value the request carried), the member depth (a top-level sort key, a member inside a
//! structure), and the two enums. Every value INSIDE each set is driven as well, so the
//! refusals are the value set's doing rather than a member this emulator cannot take.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{call, error_code, error_message, router, ACCOUNT, REGION};

/// The envelope a single-clause refusal of this service carries.
const ONE_ERROR: &str = "1 validation error detected: ";

/// Every `SortField` the model declares, in declaration order.
const SORT_FIELD: &[&str] = &[
    "NOT_AFTER",
    "NOT_BEFORE",
    "USAGE_COUNT",
    "SUBJECT",
    "HIGHEST_FINDING_SEVERITY",
];

/// The order ACM STATES `SortField`'s value set in.
const STATED_SORT_FIELD: &str =
    "NOT_BEFORE, SUBJECT, HIGHEST_FINDING_SEVERITY, NOT_AFTER, USAGE_COUNT";

/// Every `TimeType` the model declares, in declaration order.
const TIME_TYPE: &[&str] = &["MINUTES", "HOURS", "DAYS"];

/// The order ACM STATES `TimeType`'s value set in.
const STATED_TIME_TYPE: &str = "HOURS, DAYS, MINUTES";

/// An ACME endpoint ARN of the shape the model's expression admits: the rows below are
/// refused for the enum, so no endpoint has to exist for them.
fn endpoint_arn() -> String {
    format!("arn:aws:acm:{REGION}:{ACCOUNT}:acme-endpoint/11111111-2222-3333-4444-555555555555")
}

/// A `CreateAcmeExternalAccountBinding` body whose expiration is measured in `unit`.
fn binding_with(unit: &str) -> Value {
    json!({
        "AcmeEndpointArn": endpoint_arn(),
        "RoleArn": format!("arn:aws:iam::{ACCOUNT}:role/AcmeIssuer"),
        "Expiration": { "Value": 12, "Type": unit },
    })
}

/// RULE: each surface states the enum's own order, in its own clause.
#[tokio::test]
async fn an_enum_value_set_is_stated_in_each_surfaces_clause() {
    let router = router();

    // (case, operation, body, the whole message it must answer)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "the inventory search's sort key, whose clause states the position alone",
            "SearchInventory",
            json!({ "SortBy": "NOT_A_SORT_KEY" }),
            format!(
                "{ONE_ERROR}Value at 'sortBy' failed to satisfy constraint: Member must satisfy \
                 enum value set: [{STATED_SORT_FIELD}]"
            ),
        ),
        (
            "a legal sort key of the OTHER search, which this enum does not admit",
            "SearchInventory",
            json!({ "SortBy": "CREATED_AT" }),
            format!(
                "{ONE_ERROR}Value at 'sortBy' failed to satisfy constraint: Member must satisfy \
                 enum value set: [{STATED_SORT_FIELD}]"
            ),
        ),
        (
            "an expiration unit, whose clause quotes the value the request carried",
            "CreateAcmeExternalAccountBinding",
            binding_with("WEEKS"),
            format!(
                "{ONE_ERROR}Value 'WEEKS' at 'expiration.type' failed to satisfy constraint: \
                 Member must satisfy enum value set: [{STATED_TIME_TYPE}]"
            ),
        ),
        (
            "an expiration unit of the right word in the wrong case",
            "CreateAcmeExternalAccountBinding",
            binding_with("hours"),
            format!(
                "{ONE_ERROR}Value 'hours' at 'expiration.type' failed to satisfy constraint: \
                 Member must satisfy enum value set: [{STATED_TIME_TYPE}]"
            ),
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
            "case {case:?} ({operation}): expected the stated value set order, got {stated:?}"
        );
    }
}

/// RULE: the stated order holds exactly the modelled values, once each, and is neither the
/// declaration order nor a sort of them — read off the message the wire answered, so this is
/// a statement about what a caller is told.
#[tokio::test]
async fn the_stated_order_re_orders_the_modelled_values() {
    // (the enum, its declaration order, the order a clause states it in)
    let rows: [(&str, &[&str], &str); 2] = [
        ("SortField", SORT_FIELD, STATED_SORT_FIELD),
        ("TimeType", TIME_TYPE, STATED_TIME_TYPE),
    ];

    for (name, declared, stated) in rows {
        let listed: Vec<&str> = stated.split(", ").collect();
        let mut sorted_listed: Vec<&str> = listed.clone();
        let mut sorted_declared: Vec<&str> = declared.to_vec();
        sorted_listed.sort_unstable();
        sorted_declared.sort_unstable();
        assert_eq!(
            sorted_listed, sorted_declared,
            "case {name}: the stated set must hold exactly the modelled values, got {listed:?}"
        );
        assert_ne!(
            listed,
            declared.to_vec(),
            "case {name}: the stated order is not the declaration order"
        );
        assert_ne!(
            listed, sorted_declared,
            "case {name}: the stated order is not a sort of the values"
        );
    }
}

/// RULE: every value INSIDE each set is taken, so the refusals above are the value set's doing
/// rather than a member this emulator cannot take.
#[tokio::test]
async fn every_modelled_value_is_taken() {
    let router = router();

    for sort_key in SORT_FIELD {
        let (_, response) = call(&router, "SearchInventory", &json!({ "SortBy": sort_key })).await;
        let stated = error_message(&response);
        assert!(
            !stated.contains("enum value set"),
            "case sortBy {sort_key:?}: a modelled sort key must not be refused for the value \
             set, got {stated:?}"
        );
    }

    for unit in TIME_TYPE {
        let (_, response) = call(
            &router,
            "CreateAcmeExternalAccountBinding",
            &binding_with(unit),
        )
        .await;
        let stated = error_message(&response);
        assert!(
            !stated.contains("enum value set"),
            "case expiration.type {unit:?}: a modelled unit must not be refused for the value \
             set, got {stated:?}"
        );
    }
}
