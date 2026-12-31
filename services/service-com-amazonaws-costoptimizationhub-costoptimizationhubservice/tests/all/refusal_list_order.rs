// SPDX-License-Identifier: CC0-1.0

//! The ORDER the two lists of a refusal carry: the accepted values a refused
//! enum member advertises, and the `fields` entries of a request that is invalid
//! in more than one member.
//!
//! The rules under test, neither of which the model states — `ValidationException`
//! declares no ordering for `fields` and an enum's members carry no ordering
//! trait (`smithy_query(query="shape", shape="ValidationException")`), so both
//! are the SERVICE's own:
//!
//! 1. the accepted value set is listed in the order the front door's own hash
//!    table of those values is walked, which is a property of the ENUM and not
//!    of the model's declaration order — the same for every member targeting it,
//!    whatever operation is refused, whether the member is judged by the
//!    constraint walk or by a handler, and whether the violation is on the
//!    member or on an element of it;
//! 2. the `fields` entries come out in the order a TABLE of the members they
//!    name is walked — ascending bucket of the shared sixteen-bucket table keyed
//!    on the reported member name, a shared bucket keeping the order the walk
//!    reached them — and not in the order the model declares those members.
//!
//! Each is asserted over a table: rule 1 over every enum of this model a refusal
//! is recorded for, plus one the issue cited no refusal of at all and two the
//! derivation leaves in declaration order, reached through five operations and
//! from both the walk and a handler; rule 2 over requests with two and three
//! invalid members, at the top level of a request and inside a nested structure.

use serde_json::{json, Value};

use crate::cost_optimization_hub::{call, error_code, fields, router, FIELD_VALIDATION_FAILED};

/// The clause a member outside an enum's value set states, with the values in
/// the order the answer must list them.
fn enum_clause(values: &[&str]) -> String {
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}

/// The same clause as a violation found on an ELEMENT of the member states it:
/// bracketed, because the member reported is the one holding the element.
fn element_enum_clause(values: &[&str]) -> String {
    format!("Member must satisfy constraint: [{}]", enum_clause(values))
}

/// One row of the value-set table: the case, the operation, the request, the
/// member the entry names and the clause it must state.
type ValueSetCase<'a> = (&'a str, &'a str, Value, &'a str, String);

/// A valid `timePeriod` for the efficiency-metrics read, whose other required
/// member is the one under test: the period is not what these cases are about,
/// and a period the operation cannot read would be refused for its own reason.
fn time_period() -> Value {
    json!({"start": "2026-01-01", "end": "2026-02-01"})
}

/// A refused enum member advertises its accepted values in the order this
/// service lists that enum.
#[tokio::test]
async fn an_enum_member_advertises_its_values_in_this_services_order() {
    let router = router();

    let cases: Vec<ValueSetCase> = vec![
        (
            // `GranularityType`, which the model declares as [Daily, Monthly].
            "the granularity of a time-series read",
            "ListEfficiencyMetrics",
            json!({"granularity": "Hourly", "timePeriod": time_period()}),
            "granularity",
            enum_clause(&["Monthly", "Daily"]),
        ),
        (
            // Same enum, a value the issue did not cite, and sorting after both
            // accepted values rather than between them.
            "a granularity past both accepted values",
            "ListEfficiencyMetrics",
            json!({"granularity": "Yearly", "timePeriod": time_period()}),
            "granularity",
            enum_clause(&["Monthly", "Daily"]),
        ),
        (
            // `Order`, declared as [Asc, Desc], reached through a member of a
            // nested structure.
            "the sort order of a time-series read",
            "ListEfficiencyMetrics",
            json!({
                "granularity": "Monthly",
                "timePeriod": time_period(),
                "orderBy": {"dimension": "SavingsPercentage", "order": "Descending"},
            }),
            "order",
            enum_clause(&["Desc", "Asc"]),
        ),
        (
            // `PaymentOption`, declared as [AllUpfront, PartialUpfront,
            // NoUpfront], on a write.
            "the payment option of the commitment preference",
            "UpdatePreferences",
            json!({"preferredCommitment": {"paymentOption": "Monthly"}}),
            "paymentOption",
            enum_clause(&["NoUpfront", "PartialUpfront", "AllUpfront"]),
        ),
        (
            // `Term`: the derivation leaves this one in declaration order, so
            // the layer that re-orders the others leaves this one alone — which
            // is what AWS is recorded doing.
            "the term of the commitment preference",
            "UpdatePreferences",
            json!({"preferredCommitment": {"term": "FiveYears"}}),
            "term",
            enum_clause(&["OneYear", "ThreeYears"]),
        ),
        (
            // `ImplementationEffort`, declared as [VeryLow, Low, Medium, High,
            // VeryHigh], on an ELEMENT of a list nested in a filter.
            "an implementation effort of a summary filter",
            "ListRecommendationSummaries",
            json!({
                "groupBy": "ActionType",
                "filter": {"implementationEfforts": ["Gigantic"]},
            }),
            "implementationEfforts",
            element_enum_clause(&["High", "Low", "Medium", "VeryHigh", "VeryLow"]),
        ),
        (
            // The same enum through another operation, which is what makes the
            // order a property of the ENUM rather than of one refusal.
            "an implementation effort of a recommendations filter",
            "ListRecommendations",
            json!({"filter": {"implementationEfforts": ["Enormous", "Tiny"]}}),
            "implementationEfforts",
            element_enum_clause(&["High", "Low", "Medium", "VeryHigh", "VeryLow"]),
        ),
        (
            // `ActionType`, an enum no refusal of this service is recorded for:
            // its listing follows from the same derivation over its declared
            // values ([Rightsize, Stop, Upgrade, PurchaseSavingsPlans,
            // PurchaseReservedInstances, MigrateToGraviton, Delete, ScaleIn]),
            // so it needs no recording of its own.
            "an action type of a recommendations filter",
            "ListRecommendations",
            json!({"filter": {"actionTypes": ["Terminate"]}}),
            "actionTypes",
            element_enum_clause(&[
                "Stop",
                "Delete",
                "ScaleIn",
                "MigrateToGraviton",
                "PurchaseSavingsPlans",
                "PurchaseReservedInstances",
                "Upgrade",
                "Rightsize",
            ]),
        ),
        (
            // `MemberAccountDiscountVisibility`, which the derivation leaves in
            // declaration order — the order AWS is recorded listing it in.
            "the member-account discount visibility",
            "UpdatePreferences",
            json!({"memberAccountDiscountVisibility": "Everyone"}),
            "memberAccountDiscountVisibility",
            enum_clause(&["All", "None"]),
        ),
        (
            // The value set a HANDLER judges `status` against, which is the
            // service's wire set and wider than the published enum: it reaches
            // the same renderer, and the derivation leaves it in the order the
            // handler holds it.
            "the enrollment status, judged by the handler",
            "UpdateEnrollmentStatus",
            json!({"status": "Enabled"}),
            "status",
            enum_clause(&["Active", "Inactive", "Failed"]),
        ),
    ];

    for (case, operation, request, member, clause) in &cases {
        let (status, payload) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        let code = error_code(&payload);
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected a ValidationException, got {code:?} in {payload}"
        );
        let reason = payload["reason"].as_str().unwrap_or_default();
        assert_eq!(
            reason, FIELD_VALIDATION_FAILED,
            "case {case:?}: expected reason {FIELD_VALIDATION_FAILED:?}, got {reason:?} in {payload}"
        );
        let answered = fields(&payload);
        assert_eq!(
            answered,
            vec![((*member).to_string(), clause.clone())],
            "case {case:?}: expected one entry for {member:?} stating {clause:?}, got {answered:?}"
        );
    }
}

/// One row of the field-order table: the case, the operation, the request, and
/// the members the answer must name, in order.
type FieldOrderCase<'a> = (&'a str, &'a str, Value, Vec<&'a str>);

/// A request invalid in more than one member names them in the order the table
/// of reported members is walked, not in the order the model declares them.
#[tokio::test]
async fn the_field_list_is_ordered_by_the_member_table_and_not_by_the_walk() {
    let router = router();

    let cases: Vec<FieldOrderCase> = vec![
        (
            // `PreferredCommitment` declares term, then paymentOption, and the
            // table puts paymentOption (bucket 8) ahead of term (bucket 10).
            "two members of a nested structure",
            "UpdatePreferences",
            json!({"preferredCommitment": {"term": "FiveYears", "paymentOption": "Monthly"}}),
            vec!["paymentOption", "term"],
        ),
        (
            // `UpdatePreferencesRequest` declares savingsEstimationMode (bucket
            // 12), then memberAccountDiscountVisibility (bucket 8).
            "two members of the request itself",
            "UpdatePreferences",
            json!({"savingsEstimationMode": "Nope", "memberAccountDiscountVisibility": "Everyone"}),
            vec!["memberAccountDiscountVisibility", "savingsEstimationMode"],
        ),
        (
            // Two constraint classes, and a pair the table leaves in the order
            // the walk reached them: accountId (bucket 1) is declared before
            // maxResults (bucket 6), so this row distinguishes the table's order
            // from a plain reversal of the walk's.
            "two members failing two different constraint classes",
            "ListEnrollmentStatuses",
            json!({"accountId": "12345", "maxResults": 101}),
            vec!["accountId", "maxResults"],
        ),
        (
            // `Filter` declares implementationEfforts (bucket 14), accountIds
            // (bucket 6), then regions (bucket 5), so three invalid members come
            // out in none of the model's order, its reverse or alphabetically.
            "three members of a nested structure",
            "ListRecommendations",
            json!({
                "filter": {
                    "implementationEfforts": ["Gigantic"],
                    "accountIds": ["12345"],
                    "regions": [],
                },
            }),
            vec!["regions", "accountIds", "implementationEfforts"],
        ),
        (
            // One invalid member is still one entry, whatever the rule does to
            // the order of several.
            "one member alone",
            "ListRecommendations",
            json!({"filter": {"accountIds": ["12345"]}}),
            vec!["accountIds"],
        ),
    ];

    for (case, operation, request, expected) in &cases {
        let (status, payload) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        let named: Vec<String> = fields(&payload)
            .into_iter()
            .map(|(field_name, _)| field_name)
            .collect();
        let wanted: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            named, wanted,
            "case {case:?}: expected the field list {wanted:?}, got {named:?} in {payload}"
        );
    }
}
