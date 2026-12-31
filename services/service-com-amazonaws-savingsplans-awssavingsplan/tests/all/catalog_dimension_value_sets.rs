// SPDX-License-Identifier: CC0-1.0

//! What a catalog search answers when one of its DIMENSIONS is handed a value the
//! catalog does not name.
//!
//! The two searches narrow their answers by the dimensions the rate card is keyed by —
//! the service a line item bills under (`serviceCodes`, on both searches) and the
//! product it prices (`products`, on the rate search) — and those members are held to
//! the set of values the catalog names. The rule asserted here, over every way a value
//! can fall outside that set:
//!
//! * the refusal is ONE validation error stated at the LIST member: `Value
//!   '[<the whole list the request sent>]' at 'baseRequest.<member>' failed to satisfy
//!   constraint: Member must satisfy enum value set: [<the accepted values>]`, so a
//!   client that parses the path to point a caller at the offending field names the
//!   member it submitted, with the list it submitted beside it;
//! * the SAME sentence answers every reason the value is outside the set — an unlisted
//!   value, one spelled in the wrong case, one carrying a character the member's
//!   expression excludes and one past its length maximum — because the set, not the
//!   element shape's constraints, is what the member is held to;
//! * the accepted set never names the value that was rejected and never repeats a
//!   value, so it is remediation guidance rather than an echo;
//! * nothing the set holds is refused: each dimension is asserted from the inside too,
//!   including a service code AT the published length bound, which the offerings search
//!   admits and simply matches nothing.
//!
//! Everything goes through the same `MultiServiceRouter` the emulator boots, reusing
//! the harness in [`crate::savings_plans_lifecycle`].

use serde_json::{json, Value};

use crate::savings_plans_lifecycle::{text, Emulator};

/// The rate search's own name, the operation both dimensions are carried on.
const RATE_SEARCH: &str = "DescribeSavingsPlansOfferingRates";

/// The offerings search's own name, which carries the service dimension.
const OFFERING_SEARCH: &str = "DescribeSavingsPlansOfferings";

/// The services a savings-plan rate can bill under, in the order a clause lists them.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanRateServiceCode")` — the
/// enum `DescribeSavingsPlansOfferingRates$serviceCodes` targets through
/// `SavingsPlanRateServiceCodeList`, in declaration order.
const ACCEPTED_SERVICES: [&str; 15] = [
    "AmazonEC2",
    "AmazonECS",
    "AmazonEKS",
    "AWSLambda",
    "AmazonSageMaker",
    "AmazonRDS",
    "AuroraDSQL",
    "AmazonDynamoDB",
    "AmazonElastiCache",
    "AmazonDocDB",
    "AmazonNeptune",
    "AmazonTimestream",
    "AmazonMCS",
    "AWSDatabaseMigrationSvc",
    "AmazonES",
];

/// The products a savings plan can price, in the order a clause lists them.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanProductType")` — the enum
/// `DescribeSavingsPlansOfferingRates$products` targets through
/// `SavingsPlanProductTypeList`, in declaration order.
const ACCEPTED_PRODUCTS: [&str; 14] = [
    "EC2",
    "Fargate",
    "Lambda",
    "SageMaker",
    "RDS",
    "DSQL",
    "DynamoDB",
    "ElastiCache",
    "DocDB",
    "Neptune",
    "Timestream",
    "Keyspaces",
    "DMS",
    "OpenSearch",
];

/// The longest value the offerings search's `serviceCodes` member admits.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanServiceCodeList")` — its
/// member carries `@length {min: 0, max: 255}`.
const MAX_SERVICE_CODE: usize = 255;

/// The clause a dimension's refusal states: the whole list the request sent, the
/// member path rooted at the request object the validator holding the dimensions
/// names, and the values that dimension accepts.
fn expected_clause(member: &str, sent: &[String], accepted: &[&str]) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at 'baseRequest.{member}' failed to \
         satisfy constraint: Member must satisfy enum value set: [{}]",
        sent.join(", "),
        accepted.join(", ")
    )
}

/// One refused request: why it is refused, the operation and member it is about, the
/// list it sends, and the value in that list the accepted set does not hold.
struct Row {
    case: &'static str,
    operation: &'static str,
    member: &'static str,
    sent: Vec<String>,
    rejected: String,
    accepted: &'static [&'static str],
}

/// Every way a dimension's value can fall outside the set it is held to.
///
/// The rows differ along what the rule generalises over: which dimension and which
/// operation the member belongs to, why the value is outside the set (unlisted,
/// mis-cased, punctuated, empty, over the length bound), where in the list the
/// offending entry sits, how long the list is, and how many of its entries offend.
fn refused_rows() -> Vec<Row> {
    let over_long = "Z".repeat(MAX_SERVICE_CODE + 1);
    let far_over = "Z".repeat(MAX_SERVICE_CODE * 2);
    vec![
        Row {
            case: "a service the rate catalog does not bill",
            operation: RATE_SEARCH,
            member: "serviceCodes",
            sent: vec!["AmazonS3".to_string()],
            rejected: "AmazonS3".to_string(),
            accepted: &ACCEPTED_SERVICES,
        },
        Row {
            case: "an unlisted service after a listed one",
            operation: RATE_SEARCH,
            member: "serviceCodes",
            sent: vec!["AmazonEC2".to_string(), "AmazonS3".to_string()],
            rejected: "AmazonS3".to_string(),
            accepted: &ACCEPTED_SERVICES,
        },
        Row {
            case: "a listed service spelled in the wrong case",
            operation: RATE_SEARCH,
            member: "serviceCodes",
            sent: vec!["amazonec2".to_string()],
            rejected: "amazonec2".to_string(),
            accepted: &ACCEPTED_SERVICES,
        },
        Row {
            case: "two unlisted services in one list",
            operation: RATE_SEARCH,
            member: "serviceCodes",
            sent: vec![
                "AmazonGlacier".to_string(),
                "AmazonEKS".to_string(),
                "AmazonS3".to_string(),
            ],
            rejected: "AmazonGlacier".to_string(),
            accepted: &ACCEPTED_SERVICES,
        },
        Row {
            case: "a product no savings plan prices",
            operation: RATE_SEARCH,
            member: "products",
            sent: vec!["ECS".to_string()],
            rejected: "ECS".to_string(),
            accepted: &ACCEPTED_PRODUCTS,
        },
        Row {
            case: "a listed product spelled in lower case",
            operation: RATE_SEARCH,
            member: "products",
            sent: vec!["lambda".to_string()],
            rejected: "lambda".to_string(),
            accepted: &ACCEPTED_PRODUCTS,
        },
        Row {
            case: "an unlisted product after a listed one",
            operation: RATE_SEARCH,
            member: "products",
            sent: vec!["EC2".to_string(), "ECS".to_string()],
            rejected: "ECS".to_string(),
            accepted: &ACCEPTED_PRODUCTS,
        },
        Row {
            case: "a service code one byte past the length bound",
            operation: OFFERING_SEARCH,
            member: "serviceCodes",
            sent: vec![over_long.clone()],
            rejected: over_long,
            accepted: &ACCEPTED_SERVICES,
        },
        Row {
            case: "a service code far past the length bound",
            operation: OFFERING_SEARCH,
            member: "serviceCodes",
            sent: vec![far_over.clone()],
            rejected: far_over,
            accepted: &ACCEPTED_SERVICES,
        },
        Row {
            case: "a service code carrying a space",
            operation: OFFERING_SEARCH,
            member: "serviceCodes",
            sent: vec!["Amazon EC".to_string()],
            rejected: "Amazon EC".to_string(),
            accepted: &ACCEPTED_SERVICES,
        },
        Row {
            case: "a service code carrying punctuation, after a well-formed one",
            operation: OFFERING_SEARCH,
            member: "serviceCodes",
            sent: vec!["AmazonSageMaker".to_string(), "Amazon-EC".to_string()],
            rejected: "Amazon-EC".to_string(),
            accepted: &ACCEPTED_SERVICES,
        },
        Row {
            case: "two ill-formed service codes in one list",
            operation: OFFERING_SEARCH,
            member: "serviceCodes",
            sent: vec![String::new(), "Amazon EC".to_string()],
            rejected: "Amazon EC".to_string(),
            accepted: &ACCEPTED_SERVICES,
        },
    ]
}

/// A value outside a dimension's set is refused with ONE clause stated at the member,
/// quoting the whole list the request sent and naming the values it accepts.
#[tokio::test]
async fn a_value_outside_a_dimensions_set_is_refused_at_the_member() {
    let emulator = Emulator::new();

    for row in refused_rows() {
        let Row {
            case,
            operation,
            member,
            sent,
            rejected,
            accepted,
        } = row;
        let request = json!({ member: sent.clone(), "maxResults": 5 });
        let answer = emulator.call(operation, request.clone()).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, "ValidationException"),
            "case {case:?} on {operation}: expected a 400 ValidationException, got {} {:?}",
            answer.status,
            answer.body
        );
        let message = text(&answer.body, "message");
        let expected = expected_clause(member, &sent, accepted);
        assert_eq!(
            message, expected,
            "case {case:?} on {operation}: expected {expected:?}, got {message:?}"
        );
        // The two halves the rule turns on, stated separately so a failure says which
        // one broke: the clause is about the MEMBER rather than about one entry's
        // position, and the set it advertises is guidance rather than an echo.
        assert!(
            !message.contains(&format!("{member}.1.member")),
            "case {case:?} on {operation}: expected the clause at the member, not at an \
             entry's position, got {message:?}"
        );
        assert!(
            !accepted.contains(&rejected.as_str()),
            "case {case:?} on {operation}: the accepted set must not name the rejected \
             value {rejected:?}, got {accepted:?}"
        );
        let mut unique: Vec<&str> = accepted.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(),
            accepted.len(),
            "case {case:?} on {operation}: the accepted set must name each value once, got \
             {accepted:?}"
        );
    }
}

/// The same dimensions from the INSIDE: every value the set holds is admitted, so the
/// rows above are refused for being outside the set and not for being filters at all.
///
/// The offerings search's `serviceCodes` is a string member rather than an enumerated
/// one, so a well-formed code the catalog does not report is admitted and simply
/// matches nothing — including one AT the published length bound, the row one byte past
/// which is refused above.
#[tokio::test]
async fn every_value_a_dimensions_set_holds_is_admitted() {
    let emulator = Emulator::new();

    for service in ACCEPTED_SERVICES {
        let answer = emulator
            .call(
                RATE_SEARCH,
                json!({ "serviceCodes": [service], "maxResults": 5 }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case serviceCodes [{service}]: expected 200, got {} {:?}",
            answer.status, answer.body
        );
    }

    for product in ACCEPTED_PRODUCTS {
        let answer = emulator
            .call(RATE_SEARCH, json!({ "products": [product], "maxResults": 5 }))
            .await;
        assert_eq!(
            answer.status, 200,
            "case products [{product}]: expected 200, got {} {:?}",
            answer.status, answer.body
        );
    }

    for (case, code) in [
        ("a service the catalog bills", "AmazonSageMaker".to_string()),
        ("one letter, the shortest the member admits", "a".to_string()),
        ("exactly the length bound", "Z".repeat(MAX_SERVICE_CODE)),
    ] {
        let answer = emulator
            .call(
                OFFERING_SEARCH,
                json!({ "serviceCodes": [code.clone()], "maxResults": 5 }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?} ({} bytes): expected 200, got {} {:?}",
            code.len(),
            answer.status,
            answer.body
        );
    }
}

/// A member that is NOT a catalog dimension is stated at the same root and quotes the
/// same whole list, but requires its ELEMENT SHAPE's declared set rather than the
/// catalog's value set.
///
/// The boundary of the rule, so the catalog's accepted-value sentence cannot quietly
/// spread to every list member: `usageTypes` sits on the same operation as `products`
/// and carries the same kind of element constraints, and its refusal advertises its
/// own constraints instead of a value set. The whole sentence for every such member is
/// asserted in [`crate::catalog_element_constraint_sets`].
#[tokio::test]
async fn a_member_that_is_not_a_dimension_requires_its_element_set() {
    let emulator = Emulator::new();
    let answer = emulator
        .call(
            RATE_SEARCH,
            json!({ "usageTypes": ["BoxUsage", "Example Usage@none"], "maxResults": 5 }),
        )
        .await;
    assert_eq!(
        (answer.status, answer.code.as_str()),
        (400, "ValidationException"),
        "usageTypes with a value its expression excludes: expected a 400 \
         ValidationException, got {} {:?}",
        answer.status,
        answer.body
    );
    let message = text(&answer.body, "message");
    assert!(
        message.contains("'baseRequest.usageTypes'"),
        "usageTypes with a value its expression excludes: expected the clause at the \
         member, got {message:?}"
    );
    assert!(
        message.contains("Member must satisfy constraint: ["),
        "usageTypes with a value its expression excludes: expected its element shape's \
         own set rather than a catalog value set, got {message:?}"
    );
    assert!(
        !message.contains("enum value set"),
        "usageTypes with a value its expression excludes: only a catalog dimension \
         advertises an accepted value set, got {message:?}"
    );
}

/// A dimension's value set is what the search FILTERS by, not only what it admits: a
/// value the set holds narrows the answer to the rows reporting it.
///
/// The round trip behind the refusal — a dimension nothing could be filtered by would
/// satisfy every assertion above by refusing everything.
#[tokio::test]
async fn an_admitted_dimension_value_filters_the_rates_it_names() {
    let emulator = Emulator::new();

    for (member, value) in [
        ("serviceCodes", "AWSLambda"),
        ("products", "Lambda"),
        ("products", "OpenSearch"),
    ] {
        let answer = emulator
            .call(RATE_SEARCH, json!({ member: [value], "maxResults": 50 }))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {member} [{value}]: expected 200, got {} {:?}",
            answer.status, answer.body
        );
        let rates = answer.list("searchResults");
        assert!(
            !rates.is_empty(),
            "case {member} [{value}]: the catalog prices this dimension value, so the \
             search must answer with rates, got {:?}",
            answer.body
        );
        let reported = if member == "serviceCodes" {
            "serviceCode"
        } else {
            "productType"
        };
        for rate in rates {
            assert_eq!(
                rate.get(reported).and_then(Value::as_str),
                Some(value),
                "case {member} [{value}]: every row must report it, got {rate:?}"
            );
        }
    }
}
