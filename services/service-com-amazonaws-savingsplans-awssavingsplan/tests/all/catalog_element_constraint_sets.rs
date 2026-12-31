// SPDX-License-Identifier: CC0-1.0

//! What a catalog search answers when one of its LIST MEMBERS carries a value its
//! element shape does not admit.
//!
//! The validator in front of the two catalog searches reports a constraint broken by a
//! list member's elements at the LIST MEMBER, not at the entry it found it on. The rule
//! asserted here, over every list member of both searches and every constraint class
//! their element shapes declare:
//!
//! * the refusal is ONE validation error stated at the member: `Value '[<the whole list
//!   the request sent>]' at 'baseRequest.<member>' failed to satisfy constraint: Member
//!   must satisfy constraint: [<the element shape's whole declared set>]`, with the
//!   value half dropped for a list the walk behind it holds no rendering of (a list of
//!   numbers, whose elements are not the caller's own bytes);
//! * the nested set is the element shape's WHOLE set, not the one constraint the value
//!   broke, so a usage type carrying an excluded character is answered with the
//!   member's length bounds beside its expression;
//! * one clause however many entries offend and however many of their shape's
//!   constraints they break, and wherever in the list they sit;
//! * nothing the element shape admits is refused: each member is asserted from the
//!   inside too, at the published length bound and with every value an enumerated
//!   element shape declares.
//!
//! The element sets are written out here from the model rather than read back out of
//! the emulator, each with the `smithy_query` call it came from, so a set that drifts
//! from the model fails here.
//!
//! Everything goes through the same `MultiServiceRouter` the emulator boots, reusing
//! the harness in [`crate::savings_plans_lifecycle`].

use serde_json::json;

use crate::savings_plans_lifecycle::{text, Emulator};

/// The rate search's own name.
const RATE_SEARCH: &str = "DescribeSavingsPlansOfferingRates";

/// The offerings search's own name.
const OFFERING_SEARCH: &str = "DescribeSavingsPlansOfferings";

/// The longest value the usage-type, operation and service-code members admit.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanRateUsageTypeList")` and its
/// siblings — each member carries `@length {min: 0, max: 255}`.
const MAX_ELEMENT: usize = 255;

/// The set a usage type is held to.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanRateUsageTypeList")` and
/// `shape="SavingsPlanUsageTypeList"` — both members carry `@length {min: 0, max: 255}`
/// and `@pattern ^[a-zA-Z0-9_ \/.:-]+$`.
const USAGE_TYPE_SET: &str = "[Member must have length less than or equal to 255, \
                              Member must have length greater than or equal to 0, \
                              Member must satisfy regular expression pattern: \
                              ^[a-zA-Z0-9_ \\/.:-]+$]";

/// The set a billing operation is held to.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanRateOperationList")` and
/// `shape="SavingsPlanOperationList"` — the same bounds as a usage type over an
/// expression that admits the empty value.
const OPERATION_SET: &str = "[Member must have length less than or equal to 255, \
                             Member must have length greater than or equal to 0, \
                             Member must satisfy regular expression pattern: \
                             ^[a-zA-Z0-9_ \\/.:-]*$]";

/// The set an offering description is held to.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanDescriptionsList")` — its
/// member carries `@pattern ^[a-zA-Z0-9_\- ]+$` and no length bound.
const DESCRIPTION_SET: &str =
    "[Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\- ]+$]";

/// The set an offering id is held to.
///
/// Source: `smithy_query(query="shape",shape="UUIDs")` — its member carries
/// `@pattern ^[a-f0-9]+(-[a-f0-9]+)*$`.
const OFFERING_ID_SET: &str =
    "[Member must satisfy regular expression pattern: ^[a-f0-9]+(-[a-f0-9]+)*$]";

/// The set a currency is held to, in the order the clause lists it.
///
/// Source: `smithy_query(query="shape",shape="CurrencyCode")` — the enum `CurrencyList`
/// targets, declared `CNY, USD, EUR` and listed the way the validator walks its own
/// table of the values.
const CURRENCY_SET: &str = "[Member must satisfy enum value set: [EUR, USD, CNY]]";

/// The set a payment option is held to, in the order the clause lists it.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanPaymentOption")` — declared
/// `All Upfront, Partial Upfront, No Upfront`.
const PAYMENT_OPTION_SET: &str =
    "[Member must satisfy enum value set: [No Upfront, Partial Upfront, All Upfront]]";

/// The set a plan type is held to, in the order the clause lists it.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanType")` — declared `Compute,
/// EC2Instance, SageMaker, Database`.
const PLAN_TYPE_SET: &str =
    "[Member must satisfy enum value set: [EC2Instance, Compute, SageMaker, Database]]";

/// The set an offering duration is held to.
///
/// Source: `smithy_query(query="shape",shape="DurationsList")` — its member carries
/// `@range {min: 0}` and no maximum.
const DURATION_SET: &str = "[Member must have value greater than or equal to 0]";

/// The clause a list member's refusal states: the whole list the request sent, the
/// member path rooted at the request object the catalog validator names, and the
/// element shape's whole declared set.
fn expected_clause(member: &str, sent: &[&str], element_set: &str) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at 'baseRequest.{member}' failed to \
         satisfy constraint: Member must satisfy constraint: {element_set}",
        sent.join(", ")
    )
}

/// One refused request: why it is refused, the operation and member it is about, the
/// list it sends and the set that member's elements are held to.
struct Row {
    case: &'static str,
    operation: &'static str,
    member: &'static str,
    sent: Vec<String>,
    element_set: &'static str,
}

/// Every list member of the two searches that is not a catalog dimension, broken every
/// way its element shape can be broken.
///
/// The rows differ along what the rule generalises over: which search and which member
/// carries the list, which constraint class the element shape declares (length,
/// expression, enumerated set, numeric bound), how the value breaks it, where in the
/// list the offending entry sits, how long the list is and how many entries offend.
fn refused_rows() -> Vec<Row> {
    let over_long = "Z".repeat(MAX_ELEMENT + 1);
    vec![
        Row {
            case: "a usage type carrying a character its expression excludes",
            operation: RATE_SEARCH,
            member: "usageTypes",
            sent: vec!["Example Usage/NoUsage@none_1.0-x".to_string()],
            element_set: USAGE_TYPE_SET,
        },
        Row {
            case: "a usage type past the length bound",
            operation: RATE_SEARCH,
            member: "usageTypes",
            sent: vec![over_long.clone()],
            element_set: USAGE_TYPE_SET,
        },
        Row {
            case: "an offending usage type after a well-formed one",
            operation: RATE_SEARCH,
            member: "usageTypes",
            sent: vec!["BoxUsage".to_string(), "Example Usage@none".to_string()],
            element_set: USAGE_TYPE_SET,
        },
        Row {
            case: "two offending usage types in one list",
            operation: RATE_SEARCH,
            member: "usageTypes",
            sent: vec!["Usage@1".to_string(), "Usage#2".to_string()],
            element_set: USAGE_TYPE_SET,
        },
        Row {
            case: "an empty usage type, which its expression does not admit",
            operation: RATE_SEARCH,
            member: "usageTypes",
            sent: vec![String::new()],
            element_set: USAGE_TYPE_SET,
        },
        Row {
            case: "a usage type on the offerings search",
            operation: OFFERING_SEARCH,
            member: "usageTypes",
            sent: vec!["BoxUsage(Linux)".to_string()],
            element_set: USAGE_TYPE_SET,
        },
        Row {
            case: "a billing operation carrying an excluded character",
            operation: RATE_SEARCH,
            member: "operations",
            sent: vec!["RunInstances!".to_string()],
            element_set: OPERATION_SET,
        },
        Row {
            case: "a billing operation past the length bound on the offerings search",
            operation: OFFERING_SEARCH,
            member: "operations",
            sent: vec![over_long.clone()],
            element_set: OPERATION_SET,
        },
        Row {
            case: "a currency the service does not quote",
            operation: OFFERING_SEARCH,
            member: "currencies",
            sent: vec!["GBP".to_string()],
            element_set: CURRENCY_SET,
        },
        Row {
            case: "a quoted currency in the wrong case, after a quoted one",
            operation: OFFERING_SEARCH,
            member: "currencies",
            sent: vec!["USD".to_string(), "usd".to_string()],
            element_set: CURRENCY_SET,
        },
        Row {
            case: "a payment option the service does not offer",
            operation: OFFERING_SEARCH,
            member: "paymentOptions",
            sent: vec!["Half Upfront".to_string()],
            element_set: PAYMENT_OPTION_SET,
        },
        Row {
            case: "a payment option written without its space",
            operation: RATE_SEARCH,
            member: "savingsPlanPaymentOptions",
            sent: vec!["NoUpfront".to_string()],
            element_set: PAYMENT_OPTION_SET,
        },
        Row {
            case: "a description carrying a character its expression excludes",
            operation: OFFERING_SEARCH,
            member: "descriptions",
            sent: vec!["3 year No Upfront!".to_string()],
            element_set: DESCRIPTION_SET,
        },
        Row {
            case: "an empty description, which its expression does not admit",
            operation: OFFERING_SEARCH,
            member: "descriptions",
            sent: vec![String::new()],
            element_set: DESCRIPTION_SET,
        },
        Row {
            case: "a plan type no savings plan is of",
            operation: OFFERING_SEARCH,
            member: "planTypes",
            sent: vec!["Fargate".to_string()],
            element_set: PLAN_TYPE_SET,
        },
        Row {
            case: "a plan type in the wrong case on the rate search",
            operation: RATE_SEARCH,
            member: "savingsPlanTypes",
            sent: vec!["compute".to_string()],
            element_set: PLAN_TYPE_SET,
        },
        Row {
            case: "an offering id spelled in upper case",
            operation: OFFERING_SEARCH,
            member: "offeringIds",
            sent: vec!["1A2B3C4D".to_string()],
            element_set: OFFERING_ID_SET,
        },
        Row {
            case: "an offering id carrying a character outside hexadecimal",
            operation: RATE_SEARCH,
            member: "savingsPlanOfferingIds",
            sent: vec!["zzzzzzzz-1111".to_string()],
            element_set: OFFERING_ID_SET,
        },
    ]
}

/// A value an element shape does not admit is refused with ONE clause stated at the
/// list member, quoting the whole list and nesting that shape's whole set.
#[tokio::test]
async fn a_value_an_element_shape_excludes_is_refused_at_the_list_member() {
    let emulator = Emulator::new();

    for row in refused_rows() {
        let Row {
            case,
            operation,
            member,
            sent,
            element_set,
        } = row;
        let request = json!({ member: sent.clone(), "maxResults": 5 });
        let answer = emulator.call(operation, request).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, "ValidationException"),
            "case {case:?} on {operation}: expected a 400 ValidationException, got {} {:?}",
            answer.status,
            answer.body
        );
        let message = text(&answer.body, "message");
        let quoted: Vec<&str> = sent.iter().map(String::as_str).collect();
        let expected = expected_clause(member, &quoted, element_set);
        assert_eq!(
            message, expected,
            "case {case:?} on {operation}: expected {expected:?}, got {message:?}"
        );
        // The halves the rule turns on, stated separately so a failure says which one
        // broke: ONE error about the MEMBER rather than one per offending entry.
        assert!(
            message.starts_with("1 validation error detected:"),
            "case {case:?} on {operation}: expected one validation error, got {message:?}"
        );
        assert!(
            !message.contains(&format!("{member}.1.member")),
            "case {case:?} on {operation}: expected the clause at the member, not at an \
             entry's position, got {message:?}"
        );
    }
}

/// A numeric element bound is reported the same way: at the member, with the bound the
/// model declares.
///
/// Its own test because the list a clause would quote is a list of NUMBERS: a number is
/// not the caller's own bytes, so the walk behind a clause's value half records none,
/// and the clause states the member and its requirement with no value — the valueless
/// form every collection clause with nothing to quote takes. The value half here is
/// UNRECORDED rather than recorded-absent: no fixture drives a numeric list member, so
/// what is pinned is the shared builder's form for a clause with nothing to quote.
#[tokio::test]
async fn a_numeric_element_outside_its_bound_is_refused_at_the_list_member() {
    let emulator = Emulator::new();

    for (case, sent) in [
        ("one duration below the bound", json!([-1])),
        (
            "a duration below the bound after one on it",
            json!([0, -94_608_000]),
        ),
    ] {
        let answer = emulator
            .call(
                OFFERING_SEARCH,
                json!({ "durations": sent, "maxResults": 5 }),
            )
            .await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {} {:?}",
            answer.status,
            answer.body
        );
        let message = text(&answer.body, "message");
        let expected = format!(
            "1 validation error detected: Value at 'baseRequest.durations' failed to \
             satisfy constraint: Member must satisfy constraint: {DURATION_SET}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// The same members from the INSIDE: every value their element shapes admit is accepted
/// and simply narrows the search, so the rows above are refused for being outside those
/// shapes and not for being list members at all.
#[tokio::test]
async fn every_value_an_element_shape_admits_is_accepted() {
    let emulator = Emulator::new();

    // Every value each enumerated element shape declares, and a value of each
    // expression-constrained member including one AT the published length bound.
    let admitted: [(&str, &str, Vec<String>); 10] = [
        (
            "currencies",
            OFFERING_SEARCH,
            vec!["CNY".to_string(), "USD".to_string(), "EUR".to_string()],
        ),
        (
            "paymentOptions",
            OFFERING_SEARCH,
            vec![
                "All Upfront".to_string(),
                "Partial Upfront".to_string(),
                "No Upfront".to_string(),
            ],
        ),
        (
            "savingsPlanPaymentOptions",
            RATE_SEARCH,
            vec!["No Upfront".to_string()],
        ),
        (
            "planTypes",
            OFFERING_SEARCH,
            vec![
                "Compute".to_string(),
                "EC2Instance".to_string(),
                "SageMaker".to_string(),
                "Database".to_string(),
            ],
        ),
        (
            "savingsPlanTypes",
            RATE_SEARCH,
            vec!["Compute".to_string()],
        ),
        (
            "usageTypes",
            RATE_SEARCH,
            vec!["BoxUsage:c5.large".to_string(), "Z".repeat(MAX_ELEMENT)],
        ),
        (
            "usageTypes",
            OFFERING_SEARCH,
            vec!["ComputeSP:c5.large".to_string()],
        ),
        (
            "operations",
            RATE_SEARCH,
            vec![String::new(), "RunInstances".to_string()],
        ),
        (
            "descriptions",
            OFFERING_SEARCH,
            vec!["3 year No Upfront Compute".to_string()],
        ),
        (
            "offeringIds",
            OFFERING_SEARCH,
            vec!["0123abcd-4567-89ef".to_string()],
        ),
    ];

    for (member, operation, values) in admitted {
        let answer = emulator
            .call(
                operation,
                json!({ member: values.clone(), "maxResults": 5 }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {member} {values:?} on {operation}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
    }
}

/// The boundary: a member INSIDE a structure element of the same searches is not
/// collapsed onto the list — it keeps the per-entry clause this service states, rooted
/// at the request object.
///
/// So the collapse cannot quietly spread to every path that carries a position.
#[tokio::test]
async fn a_member_inside_a_structure_element_keeps_its_per_entry_clause() {
    let emulator = Emulator::new();
    let answer = emulator
        .call(
            RATE_SEARCH,
            json!({
                "filters": [{ "name": "notAFilter", "values": ["x"] }],
                "maxResults": 5,
            }),
        )
        .await;
    assert_eq!(
        (answer.status, answer.code.as_str()),
        (400, "ValidationException"),
        "a filter name the model does not declare: expected a 400 ValidationException, \
         got {} {:?}",
        answer.status,
        answer.body
    );
    let message = text(&answer.body, "message");
    assert!(
        message.contains("'originalRequest.filters.1.member.name'"),
        "a filter name the model does not declare: expected the clause at the member \
         inside the element, got {message:?}"
    );
    assert!(
        !message.contains("baseRequest"),
        "a filter name the model does not declare: only a list ELEMENT's constraint is \
         stated at the catalog root, got {message:?}"
    );
}
