// SPDX-License-Identifier: CC0-1.0

//! How a request-validation refusal of this service is WORDED: which member a clause names,
//! what it says about the value it refused, and in what order it lists an enumerated type's
//! admissible values.
//!
//! Four rules, each asserted over a table that spans its class rather than the one request a
//! recording happens to carry:
//!
//! 1. A clause states the member and the requirement and nothing the member HELD —
//!    `Value at '<member path>' failed to satisfy constraint: <requirement>`, with nothing
//!    between `Value` and `at` — whatever constraint class refused it and however long the
//!    value is. A member the request LEFT OUT keeps `Value null`, which states the absence.
//! 2. A `@pattern` requirement names the rule and not the expression.
//! 3. A constraint broken by one scalar ELEMENT of a list is stated at the LIST MEMBER, with
//!    no 1-based position and no `member` step, and with the element shape's whole requirement
//!    nested inside `Member must satisfy constraint: [ … ]` — so one list is ONE validation
//!    error however many of its elements broke the constraint.
//! 4. An enumerated type's admissible values are listed in the order the layer in front of this
//!    service walks its own table of them, which is neither the model's declaration order nor a
//!    sorted one — and the whole modelled set is listed, wherever the clause carries it.
//!
//! The harness (`router`, `call`, `is_error`, `caller_account`) is the lifecycle suite's, and
//! the message is read through the envelope suite's helper, so every suite drives the service
//! the same way.

use serde_json::{json, Value};

use service_com_amazonaws_budgets_awsbudgetservicegateway::ops::types::{
    BUDGET_TYPE_VALUES, COMPARISON_OPERATOR_VALUES, HEALTH_STATUS_REASON_VALUES,
    HEALTH_STATUS_VALUE_VALUES, MATCH_OPTION_VALUES, NOTIFICATION_TYPE_VALUES, TIME_UNIT_VALUES,
};

use super::budget_lifecycle::{caller_account, call, is_error, router};
use super::client_error_envelopes::message;

/// A budget that satisfies every modelled constraint, so a row can vary ONE thing and know
/// that is what was refused.
fn valid_budget() -> Value {
    json!({
        "BudgetName": "wording",
        "TimeUnit": "MONTHLY",
        "BudgetType": "COST",
        "BudgetLimit": {"Amount": "1", "Unit": "USD"}
    })
}

/// A budget as above, with `member` of its `FilterExpression` carrying `match_options`.
fn budget_filtered_on(member: &str, match_options: Value) -> Value {
    let mut budget = valid_budget();
    budget["FilterExpression"] = json!({
        member: {"Key": "team", "Values": ["core"], "MatchOptions": match_options}
    });
    budget
}

/// A budget as above, filtered on a tag whose `Key` is `key` — the one member a row varies.
fn budget_filtered_on_key(key: &str) -> Value {
    let mut budget = valid_budget();
    budget["FilterExpression"] = json!({
        "Tags": {"Key": key, "Values": ["core"], "MatchOptions": ["EQUALS"]}
    });
    budget
}

/// A budget as above, named `name` — the one member a row varies.
fn named_budget(name: &str) -> Value {
    let mut budget = valid_budget();
    budget["BudgetName"] = json!(name);
    budget
}

/// A notification that satisfies every modelled constraint, so a row can vary one member.
fn valid_notification() -> Value {
    json!({
        "NotificationType": "ACTUAL",
        "ComparisonOperator": "GREATER_THAN",
        "Threshold": 80.0
    })
}

/// One row of the enum table: the call, the member path the clause must name, the value the
/// request put there, and the type's admissible values as the model declares them.
struct OffEnum {
    case: &'static str,
    operation: &'static str,
    request: Value,
    path: &'static str,
    rejected: &'static str,
    /// The enumerated type's whole value set, taken from the model-derived catalog the
    /// scaffold generated into `src/ops/types/shared_types.rs` rather than re-typed here.
    catalog: &'static [&'static str],
}

/// RULES 1 and 4: a value outside an enumerated type is refused with the value slot EMPTY, and
/// the
/// clause lists the whole type.
///
/// The rows differ along the depth the member sits at (an operation input's own member, a
/// member of the structure it nests, a member of a structure nested two deep), the operation
/// that answers (three of them), and the enumerated type (six of them).
#[tokio::test]
async fn a_value_outside_an_enumerated_type_is_refused_without_being_echoed() {
    let router = router();
    let account_id = caller_account();

    let mut off_type = valid_budget();
    off_type["BudgetType"] = json!("SPEND");
    let mut off_unit = valid_budget();
    off_unit["TimeUnit"] = json!("HOURLY");
    let mut off_unit_on_update = valid_budget();
    off_unit_on_update["TimeUnit"] = json!("HOURLY");
    let mut off_reason = valid_budget();
    off_reason["HealthStatus"] = json!({"Status": "HEALTHY", "StatusReason": "NOT_A_REASON"});
    let mut off_status = valid_budget();
    off_status["HealthStatus"] = json!({"Status": "SICK"});
    let mut off_notification_type = valid_notification();
    off_notification_type["NotificationType"] = json!("PROJECTED");
    let mut off_operator = valid_notification();
    off_operator["ComparisonOperator"] = json!("ABOVE");

    let rows = vec![
        OffEnum {
            case: "the budget type a create names",
            operation: "CreateBudget",
            request: json!({"AccountId": &account_id, "Budget": off_type}),
            path: "budget.budgetType",
            rejected: "SPEND",
            catalog: BUDGET_TYPE_VALUES,
        },
        OffEnum {
            case: "the time unit a create names",
            operation: "CreateBudget",
            request: json!({"AccountId": &account_id, "Budget": off_unit}),
            path: "budget.timeUnit",
            rejected: "HOURLY",
            catalog: TIME_UNIT_VALUES,
        },
        OffEnum {
            case: "the same member reached through the update path",
            operation: "UpdateBudget",
            request: json!({"AccountId": &account_id, "NewBudget": off_unit_on_update}),
            path: "newBudget.timeUnit",
            rejected: "HOURLY",
            catalog: TIME_UNIT_VALUES,
        },
        OffEnum {
            case: "the health-status reason, two structures deep",
            operation: "UpdateBudget",
            request: json!({"AccountId": &account_id, "NewBudget": off_reason}),
            path: "newBudget.healthStatus.statusReason",
            rejected: "NOT_A_REASON",
            catalog: HEALTH_STATUS_REASON_VALUES,
        },
        OffEnum {
            case: "the health status beside it",
            operation: "UpdateBudget",
            request: json!({"AccountId": &account_id, "NewBudget": off_status}),
            path: "newBudget.healthStatus.status",
            rejected: "SICK",
            catalog: HEALTH_STATUS_VALUE_VALUES,
        },
        OffEnum {
            case: "the notification type a notification write names",
            operation: "CreateNotification",
            request: json!({
                "AccountId": &account_id,
                "BudgetName": "wording",
                "Notification": off_notification_type,
                "Subscribers": [{"SubscriptionType": "EMAIL", "Address": "ops@example.com"}]
            }),
            path: "notification.notificationType",
            rejected: "PROJECTED",
            catalog: NOTIFICATION_TYPE_VALUES,
        },
        OffEnum {
            case: "the comparison operator beside it",
            operation: "CreateNotification",
            request: json!({
                "AccountId": &account_id,
                "BudgetName": "wording",
                "Notification": off_operator,
                "Subscribers": [{"SubscriptionType": "EMAIL", "Address": "ops@example.com"}]
            }),
            path: "notification.comparisonOperator",
            rejected: "ABOVE",
            catalog: COMPARISON_OPERATOR_VALUES,
        },
    ];

    for row in rows {
        let OffEnum {
            case,
            operation,
            request,
            path,
            rejected,
            catalog,
        } = row;
        let text = refusal_message(&router, case, operation, &request).await;
        let opening = format!(
            "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
             Member must satisfy enum value set: ["
        );
        assert!(
            text.starts_with(&opening),
            "case {case:?}: expected the message to open {opening:?}, got {text:?}"
        );
        assert!(
            !text.contains(rejected),
            "case {case:?}: expected the refused value {rejected:?} to be withheld, got {text:?}"
        );
        let mut listed = listed_values(&text);
        listed.sort_unstable();
        let mut declared: Vec<&str> = catalog.to_vec();
        declared.sort_unstable();
        assert_eq!(
            listed, declared,
            "case {case:?}: expected the clause to list {declared:?}, got {listed:?}"
        );
    }
}

/// The `MatchOption` values as the layer in front of this service lists them, which is the
/// order the table it holds the admissible values in is walked rather than the order the model
/// declares them in. Recorded behaviour (corpus `simparity-wire-aws-v1`, fixture
/// `budgets-create-budget-tag-filter-match-option-enum`, step `task#1`); that the list holds
/// exactly the modelled set is asserted below rather than assumed.
const LISTED_MATCH_OPTIONS: &str = "CASE_INSENSITIVE, CASE_SENSITIVE, ENDS_WITH, \
                                    GREATER_THAN_OR_EQUAL, STARTS_WITH, ABSENT, CONTAINS, EQUALS";

/// One row of the element table: the call and the collection member the one clause names.
struct OffElement {
    case: &'static str,
    operation: &'static str,
    request: Value,
    collection: &'static str,
}

/// RULE 3: a constraint broken by a list's elements is ONE validation error, stated at the list
/// member with the element shape's requirement nested inside the wrapper.
///
/// The rows differ along the POSITION the offending element sat at (first, second), how MANY of
/// the elements were offending (one, two), the structure the list is declared on (a tag filter,
/// a cost-category filter) and the operation that answers (create, update) — none of which may
/// reach the message.
#[tokio::test]
async fn a_constraint_a_lists_elements_broke_is_stated_at_the_list_member() {
    let router = router();
    let account_id = caller_account();

    let rows = vec![
        OffElement {
            case: "one offending element, second in the list",
            operation: "CreateBudget",
            request: json!({
                "AccountId": &account_id,
                "Budget": budget_filtered_on("Tags", json!(["EQUALS", "MATCHES"]))
            }),
            collection: "budget.filterExpression.tags.matchOptions",
        },
        OffElement {
            case: "one offending element, first in the list",
            operation: "CreateBudget",
            request: json!({
                "AccountId": &account_id,
                "Budget": budget_filtered_on("Tags", json!(["MATCHES"]))
            }),
            collection: "budget.filterExpression.tags.matchOptions",
        },
        OffElement {
            case: "two offending elements of one list",
            operation: "CreateBudget",
            request: json!({
                "AccountId": &account_id,
                "Budget": budget_filtered_on("Tags", json!(["MATCHES", "NEAR", "EQUALS"]))
            }),
            collection: "budget.filterExpression.tags.matchOptions",
        },
        OffElement {
            case: "the same list on a cost-category filter",
            operation: "CreateBudget",
            request: json!({
                "AccountId": &account_id,
                "Budget": budget_filtered_on("CostCategories", json!(["EQUALS", "MATCHES"]))
            }),
            collection: "budget.filterExpression.costCategories.matchOptions",
        },
        OffElement {
            case: "the same list reached through the update path",
            operation: "UpdateBudget",
            request: json!({
                "AccountId": &account_id,
                "NewBudget": budget_filtered_on("Tags", json!(["EQUALS", "MATCHES"]))
            }),
            collection: "newBudget.filterExpression.tags.matchOptions",
        },
    ];

    for row in rows {
        let OffElement {
            case,
            operation,
            request,
            collection,
        } = row;
        let text = refusal_message(&router, case, operation, &request).await;
        let expected = format!(
            "1 validation error detected: Value at '{collection}' failed to satisfy constraint: \
             Member must satisfy constraint: [Member must satisfy enum value set: \
             [{LISTED_MATCH_OPTIONS}]]"
        );
        assert_eq!(
            text, expected,
            "case {case:?}: expected {expected:?}, got {text:?}"
        );
    }

    // The nested set is the modelled one, whatever order it is listed in: a value the model
    // admits may not go missing from the clause a caller reads to pick a usable one.
    let mut listed: Vec<&str> = LISTED_MATCH_OPTIONS.split(", ").collect();
    listed.sort_unstable();
    let mut declared: Vec<&str> = MATCH_OPTION_VALUES.to_vec();
    declared.sort_unstable();
    assert_eq!(
        listed, declared,
        "expected the nested set to be the modelled one, got {listed:?} against {declared:?}"
    );
}

/// RULE 1 for a COLLECTION: its own `@length` clause states no value either — neither the list
/// the
/// caller sent nor a count of its elements.
///
/// The rows differ along the bound that was broken (a maximum, a minimum) and the collection
/// that broke it, both read off the model
/// (`smithy_query(query="shape",shape="Metrics")`: `@length(0, 1)`;
/// `smithy_query(query="shape",shape="SpendAttributions")`: `@length(1, 1)`).
#[tokio::test]
async fn a_collections_own_length_refusal_states_no_value() {
    let router = router();
    let account_id = caller_account();

    let mut over_metrics = valid_budget();
    over_metrics["Metrics"] = json!(["BlendedCost", "UnblendedCost"]);
    let mut over_attributions = valid_budget();
    over_attributions["SpendAttributions"] = json!(["IAM_PRINCIPAL", "IDENTITY_CENTER_USER"]);

    for (case, request, clause) in [
        (
            "two metrics where the model admits one",
            json!({"AccountId": &account_id, "Budget": over_metrics}),
            "Value at 'budget.metrics' failed to satisfy constraint: Member must have length \
             less than or equal to 1",
        ),
        (
            "two spend attributions where the model admits one",
            json!({"AccountId": &account_id, "Budget": over_attributions}),
            "Value at 'budget.spendAttributions' failed to satisfy constraint: Member must have \
             length less than or equal to 1",
        ),
    ] {
        let text = refusal_message(&router, case, "CreateBudget", &request).await;
        let expected = format!("1 validation error detected: {clause}");
        assert_eq!(
            text, expected,
            "case {case:?}: expected {expected:?}, got {text:?}"
        );
    }
}

/// How many bytes of a refused value the framework's own clause states in full
/// (`MAX_ECHOED_VALUE` in `aws_smithy_schema_server::constraints`, which is private): a longer
/// value reaches this service's wording ALREADY shortened to a prefix and a byte count.
/// Restated here because a test drives that boundary from outside and the constant is not
/// reachable from one.
const FRAMEWORK_ECHO_CEILING: usize = 256;

/// RULES 1 and 2 over the whole constraint surface: whatever refused a value, the clause names
/// the member and the requirement and nothing the member held — and a `@pattern` requirement
/// names the rule without the expression.
///
/// The rows differ along the constraint class that refused the value (a `@pattern`, each end of
/// a `@length`), the LENGTH of the value (empty, short, one past what the framework's own clause
/// would state in full, and far past it — so neither the subject nor the requirement follows
/// from how long the value is), the depth the member sits at and the operation that answers.
#[tokio::test]
async fn every_class_states_the_member_and_the_requirement_alone() {
    let router = router();
    let account_id = caller_account();

    // `TagValues$Key`: @length(0, 1024) with a `@pattern` every value satisfies
    // (`smithy_query(query="shape",shape="TagValues")`), so a key one character past the
    // maximum breaks exactly one constraint.
    let over_key = "k".repeat(1025);
    // `BudgetName`: @length(1, 100), so a name of exactly the framework's echo ceiling and one
    // of a byte more both break the maximum while bracketing it.
    let stated_name = "n".repeat(FRAMEWORK_ECHO_CEILING);
    let shortened_name = "n".repeat(FRAMEWORK_ECHO_CEILING + 1);

    for (case, operation, request, clause) in [
        (
            "an account id outside its pattern, whose expression stays unstated",
            "CreateBudget",
            json!({"AccountId": "abcdefghijkl", "Budget": valid_budget()}),
            "Value at 'accountId' failed to satisfy constraint: Member must satisfy regular \
             expression pattern"
                .to_string(),
        ),
        (
            "an empty spend unit, under its length minimum",
            "CreateBudget",
            json!({
                "AccountId": &account_id,
                "Budget": {
                    "BudgetName": "wording",
                    "TimeUnit": "MONTHLY",
                    "BudgetType": "COST",
                    "BudgetLimit": {"Amount": "1", "Unit": ""}
                }
            }),
            "Value at 'budget.budgetLimit.unit' failed to satisfy constraint: Member must have \
             length greater than or equal to 1"
                .to_string(),
        ),
        (
            "a tag key far past its maximum and past what a clause would echo",
            "CreateBudget",
            json!({"AccountId": &account_id, "Budget": budget_filtered_on_key(&over_key)}),
            "Value at 'budget.filterExpression.tags.key' failed to satisfy constraint: Member \
             must have length less than or equal to 1024"
                .to_string(),
        ),
        (
            "a budget name of exactly the bytes the framework would echo in full",
            "CreateBudget",
            json!({"AccountId": &account_id, "Budget": named_budget(&stated_name)}),
            "Value at 'budget.budgetName' failed to satisfy constraint: Member must have length \
             less than or equal to 100"
                .to_string(),
        ),
        (
            "the same name one byte longer",
            "CreateBudget",
            json!({"AccountId": &account_id, "Budget": named_budget(&shortened_name)}),
            "Value at 'budget.budgetName' failed to satisfy constraint: Member must have length \
             less than or equal to 100"
                .to_string(),
        ),
        (
            "the same bound reached through the update path",
            "UpdateBudget",
            json!({"AccountId": &account_id, "NewBudget": named_budget(&shortened_name)}),
            "Value at 'newBudget.budgetName' failed to satisfy constraint: Member must have \
             length less than or equal to 100"
                .to_string(),
        ),
    ] {
        let text = refusal_message(&router, case, operation, &request).await;
        let expected = format!("1 validation error detected: {clause}");
        assert_eq!(
            text, expected,
            "case {case:?}: expected {expected:?}, got {text:?}"
        );
    }
}

/// CONTROL: a member the request LEFT OUT is stated with the framework's `Value null`, which
/// states the absence rather than a withheld value — so rule 1 is not read as "every clause
/// opens `Value at`".
///
/// The rows differ along the member that was absent and the operation that answers.
#[tokio::test]
async fn an_absent_required_member_is_stated_as_null() {
    let router = router();
    let account_id = caller_account();

    for (case, operation, request, path) in [
        (
            "the account id a create takes",
            "CreateBudget",
            json!({"Budget": valid_budget()}),
            "accountId",
        ),
        (
            "the budget an update takes",
            "UpdateBudget",
            json!({"AccountId": &account_id}),
            "newBudget",
        ),
    ] {
        let text = refusal_message(&router, case, operation, &request).await;
        let expected = format!(
            "1 validation error detected: Value null at '{path}' failed to satisfy constraint: \
             Member must not be null"
        );
        assert_eq!(
            text, expected,
            "case {case:?}: expected {expected:?}, got {text:?}"
        );
    }
}

/// RULE 5: where ONE member broke its `@pattern` and another of its requirements, the
/// expression clause is stated first and the other requirement behind it, inside the one
/// counted envelope.
///
/// The rows differ along the other requirement the value broke (a `@length` floor, a `@length`
/// ceiling), the member it sat at and the depth of that member.
#[tokio::test]
async fn a_members_expression_clause_is_stated_before_its_other_requirements() {
    let router = router();
    let account_id = caller_account();

    // `Spend$Amount`: @length(1, 2147483647) and @pattern `^([0-9]*\.)?[0-9]+$`
    // (`smithy_query(query="shape",shape="Spend")`), so an empty amount breaks the floor and
    // the expression at once.
    let mut empty_amount = valid_budget();
    empty_amount["BudgetLimit"] = json!({"Amount": "", "Unit": "USD"});

    for (case, request, member, other) in [
        (
            "an empty spend amount, under the floor and outside the expression",
            json!({"AccountId": &account_id, "Budget": empty_amount}),
            "budget.budgetLimit.amount",
            "Member must have length greater than or equal to 1",
        ),
        (
            // `AccountId`: @length(12, 12) and @pattern `^\d{12}$`, so thirteen letters break
            // the ceiling and the expression at once.
            "an account id past the ceiling and outside the expression",
            json!({"AccountId": "abcdefghijklm", "Budget": valid_budget()}),
            "accountId",
            "Member must have length less than or equal to 12",
        ),
    ] {
        let text = refusal_message(&router, case, "CreateBudget", &request).await;
        let expected = format!(
            "2 validation errors detected: Value at '{member}' failed to satisfy constraint: \
             Member must satisfy regular expression pattern; Value at '{member}' failed to \
             satisfy constraint: {other}"
        );
        assert_eq!(
            text, expected,
            "case {case:?}: expected {expected:?}, got {text:?}"
        );
    }
}

/// Call `operation` with `request`, assert it was refused at request validation, and return the
/// message that refusal carried.
async fn refusal_message(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> String {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to answer 400, got {status} {body}"
    );
    assert!(
        is_error(&body, "ValidationException"),
        "case {case:?}: expected ValidationException, got {body}"
    );
    message(&body)
}

/// The values listed inside the ONE `Member must satisfy enum value set: [ … ]` of `text`.
fn listed_values(text: &str) -> Vec<&str> {
    let opening = "Member must satisfy enum value set: [";
    let (_, rest) = text
        .split_once(opening)
        .unwrap_or_else(|| panic!("expected an enum value set in {text:?}"));
    let (listed, _) = rest
        .split_once(']')
        .unwrap_or_else(|| panic!("expected the value set to be closed in {text:?}"));
    listed.split(", ").collect()
}
