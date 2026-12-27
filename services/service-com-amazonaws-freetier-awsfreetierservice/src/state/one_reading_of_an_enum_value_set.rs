// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of an enumerated type's value set this crate resolves a refusal's value
//! set through, driven over the wire.
//!
//! The rule: the values an enumerated type admits are read off the model-derived schemas
//! the framework's constraint walk checks against — once, through
//! [`crate::service::validation::declared_enum_values`], reached by every operation's own
//! re-check of a modelled enum ([`super::declared_enum_value_refusal`] and
//! [`super::declared_enum_element_refusal`]). So the two layers that can refuse a value
//! outside such a type — that walk, in front of every handler, and the handler's own
//! re-check — state ONE sentence for one violation, whatever the operation, the member or
//! the depth the member was reached at.
//!
//! What this pins is nothing a response shows today: a published order
//! ([`super::stated_enum_value_set`]) normalises the three sets this service publishes one
//! for by MEMBERSHIP, so the clause bytes are the same whichever reading of the model a
//! handler was handed. Holding the two readings to one is what keeps a value set this
//! service publishes no order for — or one whose published order is dropped — from being
//! listed in two orders for one violation.
//!
//! Grounding: the members that target an enumerated type, and the enums they target, come
//! from `smithy_query(query="operation",operation="GetAccountActivity,ListAccountActivities,UpgradeAccountPlan,GetFreeTierUsage")`
//! and `smithy_query(query="shape",shape="LanguageCode,ActivityStatus,AccountPlanType,Dimension,MatchOption")`;
//! the generated `ops::types::*_VALUES` constants carry the same five sets, and the rows
//! below are pinned against them by membership, so one reading can only reorder a set and
//! never change what it holds.

use ::serde_json::{json, Value};

use super::test_harness::{comparison, harness, one_activity_id, refusal_message};
use super::{declared_enum_element_refusal, declared_enum_value_refusal, listed_enum_value_set};
use crate::ops::types::{
    ACCOUNT_PLAN_TYPE_VALUES, ACTIVITY_STATUS_VALUES, DIMENSION_VALUES, LANGUAGE_CODE_VALUES,
    MATCH_OPTION_VALUES,
};

/// What a row submitted at the member under test: one value at a member that targets an
/// enumerated type itself, or the whole list at a member whose ELEMENTS target one.
#[derive(Debug)]
enum Submitted<'row> {
    Value(&'row str),
    Elements(&'row [&'row str]),
}

/// The message the HANDLER layer states for `submitted` at `member`, through the one
/// resolution of that member's value set every operation of this crate reaches it by.
fn stated_by_the_handler(member: &str, submitted: &Submitted<'_>) -> Option<String> {
    match submitted {
        Submitted::Value(value) => declared_enum_value_refusal(member, value),
        Submitted::Elements(elements) => {
            let owned: Vec<String> = elements.iter().map(|value| (*value).to_string()).collect();
            declared_enum_element_refusal(member, &owned)
        }
    }
}

/// RULE: the value set a refusal names is resolved from ONE reading of the model for every
/// member of this service that targets an enumerated type — so a set is found at all (a
/// handler resolving none would state no clause), it holds exactly the values the model
/// declares for that type, and the clause the handler layer states names that set.
///
/// The rows are every such member of this service's operations, at a member targeting the
/// type itself and at a list member whose elements target it, each paired with the enum it
/// targets; the two members a filter reaches are asserted at the root and nested, which is
/// what resolution by member path generalises over.
#[test]
fn every_member_targeting_an_enumerated_type_resolves_one_value_set() {
    // (the member path a clause names, the enumerated type it targets, the values the
    // model declares for that type as the generated constant holds them, whether the
    // member's ELEMENTS target the type rather than the member itself).
    let rows: [(&str, &str, &[&str], bool); 7] = [
        ("languageCode", "LanguageCode", LANGUAGE_CODE_VALUES, false),
        (
            "accountPlanType",
            "AccountPlanType",
            ACCOUNT_PLAN_TYPE_VALUES,
            false,
        ),
        ("filter.dimensions.key", "Dimension", DIMENSION_VALUES, false),
        (
            "filter.and.1.member.or.1.member.dimensions.key",
            "Dimension",
            DIMENSION_VALUES,
            false,
        ),
        (
            "filterActivityStatuses",
            "ActivityStatus",
            ACTIVITY_STATUS_VALUES,
            true,
        ),
        (
            "filter.dimensions.matchOptions",
            "MatchOption",
            MATCH_OPTION_VALUES,
            true,
        ),
        (
            "filter.not.dimensions.matchOptions",
            "MatchOption",
            MATCH_OPTION_VALUES,
            true,
        ),
    ];

    for (member, enumerated, declared, elements_target_it) in rows {
        let resolved = crate::service::validation::declared_enum_values(member)
            .unwrap_or_else(|| {
                panic!(
                    "case {member} ({enumerated}): one reading of the model must resolve this \
                     member's value set, got none"
                )
            })
            .to_vec();
        let mut sorted_resolved = resolved.clone();
        sorted_resolved.sort_unstable();
        let mut sorted_declared = declared.to_vec();
        sorted_declared.sort_unstable();
        assert_eq!(
            sorted_resolved, sorted_declared,
            "case {member} ({enumerated}): the one reading must hold exactly the values the \
             model declares, got {resolved:?} against {declared:?}"
        );

        // Every value the type admits is admitted by the handler-side check, and one it
        // does not is refused with a clause naming the resolved set — a member whose set
        // resolved to nothing would refuse neither.
        for admitted in declared {
            let submitted = if elements_target_it {
                Submitted::Elements(std::slice::from_ref(admitted))
            } else {
                Submitted::Value(admitted)
            };
            let stated = stated_by_the_handler(member, &submitted);
            assert!(
                stated.is_none(),
                "case {member} {submitted:?}: a value the model declares must not be refused, \
                 got {stated:?}"
            );
        }

        let outside = format!("{enumerated}_NOT_A_DECLARED_VALUE");
        let probe = [outside.as_str()];
        let submitted = if elements_target_it {
            Submitted::Elements(&probe)
        } else {
            Submitted::Value(&outside)
        };
        let stated = stated_by_the_handler(member, &submitted);
        let named = format!("enum value set: [{}]", listed_enum_value_set(&resolved));
        assert!(
            stated
                .as_deref()
                .is_some_and(|message| message.contains(&named)),
            "case {member} {submitted:?}: the refusal must name the resolved set \
             ({named:?}), got {stated:?}"
        );
    }
}

/// RULE, over the wire: for a value outside an enumerated type, the sentence the handler
/// layer states is the sentence the boundary walk states — the same envelope, member path,
/// submitted value and value set — for every operation of this service that re-checks a
/// modelled enum.
///
/// The rows span the operations carrying such a member (all four), the kind of member (one
/// targeting the type and one whose elements do), how the submitted value misses the set
/// (an unknown word, wrong case, the empty string), and the depth the member was reached
/// at (the root of a filter and two levels into it).
#[tokio::test]
async fn a_handler_states_the_clause_the_boundary_states_for_every_enum_member() {
    let router = harness().0;
    let activity_id = one_activity_id(&router).await;

    let statuses = ["COMPLETED", "Expiring"];
    let options = ["gold", ""];
    // (the operation, the request it was sent as, the member path a clause names, what was
    // submitted at that member).
    let rows: [(&str, Value, &str, Submitted); 7] = [
        (
            "GetAccountActivity",
            json!({"activityId": activity_id, "languageCode": "xx-XX"}),
            "languageCode",
            Submitted::Value("xx-XX"),
        ),
        (
            "ListAccountActivities",
            json!({"maxResults": 1, "languageCode": "EN-US"}),
            "languageCode",
            Submitted::Value("EN-US"),
        ),
        (
            "ListAccountActivities",
            json!({"filterActivityStatuses": statuses}),
            "filterActivityStatuses",
            Submitted::Elements(&statuses),
        ),
        (
            "UpgradeAccountPlan",
            json!({"accountPlanType": ""}),
            "accountPlanType",
            Submitted::Value(""),
        ),
        (
            "GetFreeTierUsage",
            json!({
                "maxResults": 10,
                "filter": comparison("SERVICE_NAME", &["AWSLambda"], &["EQUALS"]),
            }),
            "filter.dimensions.key",
            Submitted::Value("SERVICE_NAME"),
        ),
        (
            "GetFreeTierUsage",
            json!({
                "maxResults": 10,
                "filter": {"And": [{"Or": [comparison("service", &["AWSLambda"], &["EQUALS"])]}]},
            }),
            "filter.and.1.member.or.1.member.dimensions.key",
            Submitted::Value("service"),
        ),
        (
            "GetFreeTierUsage",
            json!({
                "maxResults": 10,
                "filter": {"Not": comparison("SERVICE", &["AWSLambda"], &options)},
            }),
            "filter.not.dimensions.matchOptions",
            Submitted::Elements(&options),
        ),
    ];

    for (operation, body, member, submitted) in rows {
        let case = format!("{operation} {member} {submitted:?}");
        let over_the_wire = refusal_message(&router, &case, operation, &body).await;
        let stated = stated_by_the_handler(member, &submitted);
        assert_eq!(
            stated.as_deref(),
            Some(over_the_wire.as_str()),
            "case {case}: the handler layer must state the clause the boundary states \
             ({over_the_wire:?}), got {stated:?}"
        );
    }
}
