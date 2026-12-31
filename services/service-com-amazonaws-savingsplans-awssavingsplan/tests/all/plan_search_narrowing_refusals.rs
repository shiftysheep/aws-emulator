// SPDX-License-Identifier: CC0-1.0

//! What the two PLAN searches answer when they are handed a name they cannot narrow
//! by: their own prose, not the constraint clause the framework would state.
//!
//! `DescribeSavingsPlans` and `DescribeSavingsPlanRates` resolve the attribute a
//! `filters[].name` — and, for the plan search, a `states[]` entry — names against what
//! they can narrow by, and a name that does not resolve is refused by that resolution.
//! The rule asserted here, over every way a name can fail to resolve:
//!
//! * the refusal is one SENTENCE: no `N validation error(s) detected` count, no request
//!   path and no `failed to satisfy constraint` clause, so a client matching on the
//!   service's own message recognises it;
//! * the plan search names the operation, quotes the submitted name and advertises the
//!   attributes it narrows by; the plan-rate search states the bare `Invalid filter
//!   name <name>` and advertises nothing;
//! * the quoted name is the one the REQUEST sent, whatever is wrong with it and
//!   wherever in the list it sits;
//! * nothing either search can narrow by is refused: both are asserted from the inside
//!   too, over every name the model declares.
//!
//! Everything goes through the same `MultiServiceRouter` the emulator boots, reusing
//! the harness in [`crate::savings_plans_lifecycle`].

use serde_json::json;

use crate::savings_plans_lifecycle::{text, Emulator};

/// The plan search's own name, the operation that advertises what it narrows by.
const PLAN_SEARCH: &str = "DescribeSavingsPlans";

/// The plan-rate search's own name, the operation that advertises nothing.
const RATE_SEARCH: &str = "DescribeSavingsPlanRates";

/// A plan id the store holds no plan for: the plan-rate search resolves its filters
/// before it looks the plan up, and an id that prices nothing is an empty result set
/// rather than a missing resource, so one id serves every row below.
const SOME_PLAN_ID: &str = "11111111-2222-3333-4444-555555555555";

/// The plan attributes `DescribeSavingsPlans` advertises, in the order it lists them.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlansFilterName")` — the enum
/// `SavingsPlanFilter$name` targets, in declaration order, less `instance-family`,
/// which names the same attribute as `ec2-instance-family`.
const ADVERTISED_FILTERS: [&str; 9] = [
    "region",
    "ec2-instance-family",
    "commitment",
    "upfront",
    "term",
    "savings-plan-type",
    "payment-option",
    "start",
    "end",
];

/// The filter names `SavingsPlanFilter$name` admits — the advertised attributes plus
/// the one alias.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlansFilterName")`.
const ADMITTED_FILTERS: [&str; 10] = [
    "region",
    "ec2-instance-family",
    "commitment",
    "upfront",
    "term",
    "savings-plan-type",
    "payment-option",
    "start",
    "end",
    "instance-family",
];

/// The plan states `DescribeSavingsPlans` advertises, in the order it lists them.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanState")` — every value the
/// enum declares, listed the way a table of them keyed on each state's own text is
/// walked rather than in declaration order.
const ADVERTISED_STATES: [&str; 8] = [
    "queued",
    "queued-deleted",
    "active",
    "payment-failed",
    "payment-pending",
    "retired",
    "returned",
    "pending-return",
];

/// The filter names `SavingsPlanRateFilter$name` admits.
///
/// Source: `smithy_query(query="shape",shape="SavingsPlanRateFilterName")`.
const ADMITTED_RATE_FILTERS: [&str; 8] = [
    "region",
    "instanceType",
    "productDescription",
    "tenancy",
    "productType",
    "serviceCode",
    "usageType",
    "operation",
];

/// The sentence the plan search states for a value it cannot narrow by.
fn unsupported(noun: &str, value: &str, advertised: &[&str]) -> String {
    format!(
        "Validation error detected when calling the {PLAN_SEARCH} operation: Unsupported \
         {noun} '{value}' used. Allowed {noun}s: [{}]",
        advertised.join(", ")
    )
}

/// One refused request: why it is refused, the request it sends and the whole message
/// expected back.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: serde_json::Value,
    expected: String,
}

/// A filter list naming `name` at `position` (1-based), padded with resolvable filters
/// so a row can put the offending name anywhere in the list.
fn filters(position: usize, name: &str) -> serde_json::Value {
    let mut filters = Vec::new();
    for index in 1..position {
        let resolvable = ADVERTISED_FILTERS[index % ADVERTISED_FILTERS.len()];
        filters.push(json!({ "name": resolvable, "values": ["x"] }));
    }
    filters.push(json!({ "name": name, "values": ["x"] }));
    serde_json::Value::Array(filters)
}

/// Every way a name can fail to resolve, on both searches.
///
/// The rows differ along what the rule generalises over: which search and which member
/// carries the name, why it does not resolve (unknown attribute, the sibling search's
/// spelling, the wrong case, the wrong separator, padded, empty), where in the list it
/// sits, and how long the list is.
fn refused_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a filter naming an attribute the plan search does not narrow by",
            operation: PLAN_SEARCH,
            request: json!({ "filters": filters(1, "instance-type") }),
            expected: unsupported("filter", "instance-type", &ADVERTISED_FILTERS),
        },
        Row {
            case: "a plan filter spelled the way the rate search spells its own",
            operation: PLAN_SEARCH,
            request: json!({ "filters": filters(1, "instanceType") }),
            expected: unsupported("filter", "instanceType", &ADVERTISED_FILTERS),
        },
        Row {
            case: "an advertised filter in the wrong case",
            operation: PLAN_SEARCH,
            request: json!({ "filters": filters(1, "Region") }),
            expected: unsupported("filter", "Region", &ADVERTISED_FILTERS),
        },
        Row {
            case: "an advertised filter written with underscores",
            operation: PLAN_SEARCH,
            request: json!({ "filters": filters(1, "savings_plan_type") }),
            expected: unsupported("filter", "savings_plan_type", &ADVERTISED_FILTERS),
        },
        Row {
            case: "an advertised filter padded with a space",
            operation: PLAN_SEARCH,
            request: json!({ "filters": filters(1, "region ") }),
            expected: unsupported("filter", "region ", &ADVERTISED_FILTERS),
        },
        Row {
            case: "an empty filter name",
            operation: PLAN_SEARCH,
            request: json!({ "filters": filters(1, "") }),
            expected: unsupported("filter", "", &ADVERTISED_FILTERS),
        },
        Row {
            case: "an unresolvable filter third in a list of resolvable ones",
            operation: PLAN_SEARCH,
            request: json!({ "filters": filters(3, "tenancy") }),
            expected: unsupported("filter", "tenancy", &ADVERTISED_FILTERS),
        },
        Row {
            case: "a state no plan is ever in",
            operation: PLAN_SEARCH,
            request: json!({ "states": ["expired"] }),
            expected: unsupported("state", "expired", &ADVERTISED_STATES),
        },
        Row {
            case: "an advertised state in the wrong case",
            operation: PLAN_SEARCH,
            request: json!({ "states": ["ACTIVE"] }),
            expected: unsupported("state", "ACTIVE", &ADVERTISED_STATES),
        },
        Row {
            case: "an advertised state written with underscores",
            operation: PLAN_SEARCH,
            request: json!({ "states": ["payment_pending"] }),
            expected: unsupported("state", "payment_pending", &ADVERTISED_STATES),
        },
        Row {
            case: "an unknown state after two advertised ones",
            operation: PLAN_SEARCH,
            request: json!({ "states": ["active", "queued", "cancelled"] }),
            expected: unsupported("state", "cancelled", &ADVERTISED_STATES),
        },
        Row {
            case: "a rate filter naming a dimension the rate card is not keyed by",
            operation: RATE_SEARCH,
            request: json!({ "savingsPlanId": SOME_PLAN_ID, "filters": filters(1, "instanceFamily") }),
            expected: "Invalid filter name instanceFamily".to_string(),
        },
        Row {
            case: "a rate filter spelled the way the plan search spells its own",
            operation: RATE_SEARCH,
            request: json!({ "savingsPlanId": SOME_PLAN_ID, "filters": filters(1, "ec2-instance-family") }),
            expected: "Invalid filter name ec2-instance-family".to_string(),
        },
        Row {
            case: "an admitted rate filter in the wrong case",
            operation: RATE_SEARCH,
            request: json!({ "savingsPlanId": SOME_PLAN_ID, "filters": filters(1, "InstanceType") }),
            expected: "Invalid filter name InstanceType".to_string(),
        },
        Row {
            case: "an empty rate filter name",
            operation: RATE_SEARCH,
            request: json!({ "savingsPlanId": SOME_PLAN_ID, "filters": filters(1, "") }),
            expected: "Invalid filter name ".to_string(),
        },
        Row {
            case: "an unresolvable rate filter second in the list",
            operation: RATE_SEARCH,
            request: json!({
                "savingsPlanId": SOME_PLAN_ID,
                "filters": [
                    { "name": "region", "values": ["us-east-1"] },
                    { "name": "platform", "values": ["Linux/UNIX"] },
                ],
            }),
            expected: "Invalid filter name platform".to_string(),
        },
    ]
}

/// A name a plan search cannot narrow by is refused in that search's own words.
#[tokio::test]
async fn a_name_a_plan_search_cannot_narrow_by_is_refused_in_its_own_words() {
    let emulator = Emulator::new();

    for row in refused_rows() {
        let Row {
            case,
            operation,
            request,
            expected,
        } = row;
        let answer = emulator.call(operation, request).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, "ValidationException"),
            "case {case:?} on {operation}: expected a 400 ValidationException, got {} {:?}",
            answer.status,
            answer.body
        );
        let message = text(&answer.body, "message");
        assert_eq!(
            message, expected,
            "case {case:?} on {operation}: expected {expected:?}, got {message:?}"
        );
        // The three halves of a constraint clause these refusals do NOT state, each
        // asserted on its own so a failure says which one came back.
        for absent in [
            "validation error detected",
            "originalRequest",
            "failed to satisfy constraint",
        ] {
            assert!(
                !message.contains(absent),
                "case {case:?} on {operation}: a search's own refusal states no {absent:?}, \
                 got {message:?}"
            );
        }
    }
}

/// The plan search advertises the ATTRIBUTES it narrows by: the list the message
/// carries is exactly the advertised set, naming neither the rejected value nor the
/// alias that spells one of those attributes a second way.
#[tokio::test]
async fn the_plan_search_advertises_each_attribute_once() {
    let emulator = Emulator::new();
    let answer = emulator
        .call(PLAN_SEARCH, json!({ "filters": filters(1, "instance-type") }))
        .await;
    let message = text(&answer.body, "message");
    let listed: Vec<&str> = message
        .split_once("Allowed filters: [")
        .and_then(|(_, tail)| tail.strip_suffix(']'))
        .map(|set| set.split(", ").collect())
        .unwrap_or_default();
    assert_eq!(
        listed,
        ADVERTISED_FILTERS.to_vec(),
        "the advertised list names each attribute once, by the spelling the rest of the \
         API uses, got {message:?}"
    );
    assert!(
        !listed.contains(&"instance-type"),
        "the advertised list is guidance rather than an echo, got {message:?}"
    );

    let answer = emulator
        .call(PLAN_SEARCH, json!({ "states": ["expired"] }))
        .await;
    let message = text(&answer.body, "message");
    let listed: Vec<&str> = message
        .split_once("Allowed states: [")
        .and_then(|(_, tail)| tail.strip_suffix(']'))
        .map(|set| set.split(", ").collect())
        .unwrap_or_default();
    assert_eq!(
        listed,
        ADVERTISED_STATES.to_vec(),
        "the advertised state set names every state the model declares, once each, got \
         {message:?}"
    );
}

/// The same two searches from the INSIDE: every name the model admits is narrowed by
/// rather than refused, so the rows above are refused for not resolving and not for
/// being filters at all.
///
/// Every value of each enum is driven, including the alias the plan search does not
/// advertise and every plan state.
#[tokio::test]
async fn every_name_the_model_admits_is_narrowed_by() {
    let emulator = Emulator::new();

    for name in ADMITTED_FILTERS {
        let answer = emulator
            .call(
                PLAN_SEARCH,
                json!({ "filters": [{ "name": name, "values": ["x"] }] }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case filter {name:?}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
    }

    for state in ADVERTISED_STATES {
        let answer = emulator
            .call(PLAN_SEARCH, json!({ "states": [state] }))
            .await;
        assert_eq!(
            answer.status, 200,
            "case state {state:?}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
    }

    for name in ADMITTED_RATE_FILTERS {
        let answer = emulator
            .call(
                RATE_SEARCH,
                json!({
                    "savingsPlanId": SOME_PLAN_ID,
                    "filters": [{ "name": name, "values": ["x"] }],
                }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case rate filter {name:?}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
    }
}

/// The boundary: a member of the SAME requests that is not a name either search
/// resolves keeps the constraint clause this service states for it, rooted at the
/// request object.
///
/// So the searches' own wording cannot quietly answer every refusal of theirs.
#[tokio::test]
async fn another_member_of_the_same_request_keeps_its_constraint_clause() {
    let emulator = Emulator::new();

    for (case, operation, request, path) in [
        (
            "a page cursor outside its expression",
            PLAN_SEARCH,
            json!({ "nextToken": "not a token" }),
            "originalRequest.nextToken",
        ),
        (
            "a page size past its range",
            PLAN_SEARCH,
            json!({ "maxResults": 100_000 }),
            "originalRequest.maxResults",
        ),
        (
            "a page size past its range on the rate search",
            RATE_SEARCH,
            json!({ "savingsPlanId": SOME_PLAN_ID, "maxResults": 100_000 }),
            "originalRequest.maxResults",
        ),
    ] {
        let answer = emulator.call(operation, request).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {} {:?}",
            answer.status,
            answer.body
        );
        let message = text(&answer.body, "message");
        assert!(
            message.contains(&format!("'{path}'")) && message.contains("validation error"),
            "case {case:?}: expected the constraint clause at {path:?}, got {message:?}"
        );
    }
}
