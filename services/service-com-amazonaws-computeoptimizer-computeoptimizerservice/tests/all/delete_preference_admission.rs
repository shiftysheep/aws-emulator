// SPDX-License-Identifier: CC0-1.0

//! What `DeleteRecommendationPreferences` admits — its own request's rules, and NOT the rules
//! that bound what `PutRecommendationPreferences` may create.
//!
//! One rule, asserted over the whole cross product rather than the one pair a recording
//! happened to use: a deletion names preferences to CLEAR from the record the requested
//! (resourceType, scope) key addresses and stores nothing, so the restrictions on which
//! combinations may be CREATED — the resource types a preference may be set for, and the scope
//! levels an Auto Scaling group preference may be created at — do not gate it; a deletion
//! addressing a key this service holds nothing under clears nothing and is still answered HTTP
//! 200 with an empty body. What the deletion does judge is what its own model documents: a
//! well-formed `scope` (`Scope$value`), names drawn from `RecommendationPreferenceName`, and —
//! asserted in `tests/all/enrollment_and_preferences.rs` — an organization-level `scope` only
//! from a management account.
//!
//! The resource types each preference may be CREATED for are stated once, in the table
//! `tests/all/preference_resource_type_support.rs` keeps for the creation, so these rows cannot
//! drift from it on which creations are refused; what this suite adds is that the deletion of
//! the very same pairs is served.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    ORGANIZATION_SCOPE_VALUE, SCOPE_ACCOUNT_ID, SCOPE_ORGANIZATION, SCOPE_RESOURCE_ARN,
};

use crate::enrollment_and_preferences::reported_records;
use crate::harness::{
    auto_scaling_group_arn, call, emulator, error_code, get_preferences, management_account_emulator,
    opt_in, put_preference, scope_for, ACCOUNT, RESOURCE_TYPES,
};
use crate::preference_resource_type_support::members;

/// The `RecommendationPreferenceName` a deletion names the preference a request member carries
/// by — the model's own name for each preference (`RecommendationPreferenceName`:
/// EnhancedInfrastructureMetrics | ExternalMetricsPreference | InferredWorkloadTypes |
/// LookBackPeriodPreference | PreferredResources | UtilizationPreferences), paired with the
/// `PutRecommendationPreferences` member that states it.
fn preference_name_of(member: &str) -> &'static str {
    match member {
        "enhancedInfrastructureMetrics" => "EnhancedInfrastructureMetrics",
        "externalMetricsPreference" => "ExternalMetricsPreference",
        "inferredWorkloadTypes" => "InferredWorkloadTypes",
        "lookBackPeriod" => "LookBackPeriodPreference",
        "preferredResources" => "PreferredResources",
        "utilizationPreferences" => "UtilizationPreferences",
        other => panic!("{other:?} is not a preference member of this API"),
    }
}

/// Every restricted preference, named for every `ResourceType` the enum admits: the deletion is
/// served with 200 and an empty body on every pair — including the pairs the creation of the
/// same preference refuses, where there is simply nothing stored to clear.
#[tokio::test]
async fn a_deletion_is_served_whatever_resource_type_it_names_the_preference_for() {
    for (member, value, supported, _) in members() {
        let name = preference_name_of(member);
        for resource_type in RESOURCE_TYPES {
            let scope = scope_for(resource_type);
            let case = format!("{name} on {resource_type}");
            let creatable = supported.contains(resource_type);

            // A fresh emulator per row, so what a read reports is this row's own writes.
            let router = emulator();
            opt_in(&router).await;

            // Where the pair may be created, create it, so the deletion has a record to clear;
            // where it may not, the creation is refused and the store stays empty — which is
            // the half of this table the deletion must serve all the same.
            let mut written = json!({"resourceType": resource_type, "scope": scope});
            written[member] = value.clone();
            if creatable {
                put_preference(&router, &written).await;
                assert_eq!(
                    reported_records(&get_preferences(&router, resource_type, Some(&scope)).await),
                    1,
                    "case {case:?}: expected the record just created to be reported"
                );
            } else {
                let (put_status, put_body) =
                    call(&router, "PutRecommendationPreferences", written.clone()).await;
                assert_eq!(
                    put_status, 400,
                    "case {case:?}: the row's creation must be refused, got {put_status}: \
                     {put_body}"
                );
            }

            let asked = json!({
                "resourceType": resource_type,
                "scope": scope,
                "recommendationPreferenceNames": [name],
            });
            let (status, body) =
                call(&router, "DeleteRecommendationPreferences", asked.clone()).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {asked} to be served, got {status}: {body}"
            );
            assert_eq!(
                body,
                json!({}),
                "case {case:?}: DeleteRecommendationPreferences has an empty output, got {body}"
            );

            // Nothing is left under the addressed key either way: the record held only this
            // preference where one was created, and no record was there to begin with where the
            // creation was refused.
            let read = get_preferences(&router, resource_type, Some(&scope)).await;
            assert_eq!(
                reported_records(&read),
                0,
                "case {case:?}: the addressed key must hold no preference after the deletion, \
                 got {read}"
            );
        }
    }
}

/// An Auto Scaling group deletion is served at EVERY scope level a request can address — the
/// resource level where such a preference is created, and the account, organization and
/// account-default levels where none can be, because a deletion stores nothing and so is not
/// bound by the level a creation is.
#[tokio::test]
async fn an_auto_scaling_group_deletion_is_served_at_every_scope_level() {
    let group = auto_scaling_group_arn("batch-tier");
    // Every scope level a request can carry, from the model's `Scope$name`
    // (`ScopeName`: Organization | AccountId | ResourceArn), plus the account default a
    // request carrying no scope at all addresses. The organization level is served only to a
    // management account ("for management accounts of an organization only",
    // `DeleteRecommendationPreferencesRequest$scope`), which is the rule asserted in
    // `tests/all/enrollment_and_preferences.rs`, so that row drives one.
    let rows: Vec<(&str, Option<Value>, bool, bool)> = vec![
        (
            "the resource level",
            Some(json!({"name": SCOPE_RESOURCE_ARN, "value": group})),
            true,
            false,
        ),
        (
            "the account level",
            Some(json!({"name": SCOPE_ACCOUNT_ID, "value": ACCOUNT})),
            false,
            false,
        ),
        (
            "the organization level",
            Some(json!({"name": SCOPE_ORGANIZATION, "value": ORGANIZATION_SCOPE_VALUE})),
            false,
            true,
        ),
        ("no scope at all", None, false, false),
    ];
    for (case, scope, creatable, manages_an_organization) in rows {
        let router = if manages_an_organization {
            management_account_emulator().0
        } else {
            emulator()
        };
        opt_in(&router).await;

        // The level a group preference IS created at gets a record to clear; the others hold
        // none, which is exactly what the deletion must be served on.
        if creatable {
            put_preference(
                &router,
                &json!({
                    "resourceType": "AutoScalingGroup",
                    "scope": scope.clone().expect("the creatable row carries a scope"),
                    "enhancedInfrastructureMetrics": "Active",
                }),
            )
            .await;
        }

        let mut asked = json!({
            "resourceType": "AutoScalingGroup",
            "recommendationPreferenceNames": ["EnhancedInfrastructureMetrics"],
        });
        if let Some(scope) = &scope {
            asked["scope"] = scope.clone();
        }
        let (status, body) = call(&router, "DeleteRecommendationPreferences", asked.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {asked} to be served, got {status}: {body}"
        );
        assert_eq!(
            body,
            json!({}),
            "case {case:?}: DeleteRecommendationPreferences has an empty output, got {body}"
        );

        let read = get_preferences(&router, "AutoScalingGroup", scope.as_ref()).await;
        assert_eq!(
            reported_records(&read),
            0,
            "case {case:?}: the addressed key must hold no preference after the deletion, got \
             {read}"
        );
    }
}

/// A deletion that names preferences the addressed record does not carry takes away only the
/// ones it does: a request naming a preference stored under the key and one the resource type
/// cannot even be given leaves the record without the first and is still served.
#[tokio::test]
async fn a_deletion_clears_the_preferences_the_record_holds_and_is_served_for_the_rest() {
    // `EcsService` carries a look-back period but no external metrics preference, so one
    // request can name a preference of this resource type and one that is none of its
    // ([`members`] states which preference applies to which resource type).
    let resource_type = "EcsService";
    let scope = scope_for(resource_type);
    let held = "LookBackPeriodPreference";
    let not_creatable = "ExternalMetricsPreference";

    for (case, names) in [
        ("the uncreatable name last", json!([held, not_creatable])),
        ("the uncreatable name first", json!([not_creatable, held])),
    ] {
        let router = emulator();
        opt_in(&router).await;
        put_preference(
            &router,
            &json!({
                "resourceType": resource_type,
                "scope": scope,
                "lookBackPeriod": "DAYS_93",
            }),
        )
        .await;

        let asked = json!({
            "resourceType": resource_type,
            "scope": scope,
            "recommendationPreferenceNames": names,
        });
        let (status, body) = call(&router, "DeleteRecommendationPreferences", asked.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {asked} to be served, got {status}: {body}"
        );
        assert_eq!(
            body,
            json!({}),
            "case {case:?}: DeleteRecommendationPreferences has an empty output, got {body}"
        );

        let read = get_preferences(&router, resource_type, Some(&scope)).await;
        assert_eq!(
            reported_records(&read),
            0,
            "case {case:?}: the record held only the named look-back period, so it must be gone, \
             got {read}"
        );
    }
}

/// What the deletion DOES judge: its own request. A `scope` that breaks the model's `Scope`
/// rules, and a name outside the `RecommendationPreferenceName` vocabulary, are refused with
/// `InvalidParameterValueException` (HTTP 400) and nothing on the record is cleared — so
/// serving the rows above is not the handler having stopped validating.
#[tokio::test]
async fn a_deletion_still_refuses_what_its_own_request_rules_forbid() {
    let resource_type = "Ec2Instance";
    let scope = scope_for(resource_type);
    let rows: Vec<(&str, Value)> = vec![
        (
            "a scope name with no value",
            json!({
                "resourceType": resource_type,
                "scope": {"name": SCOPE_ACCOUNT_ID},
                "recommendationPreferenceNames": ["LookBackPeriodPreference"],
            }),
        ),
        (
            "an account scope whose value is no account id",
            json!({
                "resourceType": resource_type,
                "scope": {"name": SCOPE_ACCOUNT_ID, "value": "not-an-account"},
                "recommendationPreferenceNames": ["LookBackPeriodPreference"],
            }),
        ),
        (
            "a resource scope whose value is no supported ARN",
            json!({
                "resourceType": resource_type,
                "scope": {"name": SCOPE_RESOURCE_ARN, "value": "arn:aws:s3:::a-bucket"},
                "recommendationPreferenceNames": ["LookBackPeriodPreference"],
            }),
        ),
        (
            "a name outside the preference vocabulary",
            json!({
                "resourceType": resource_type,
                "scope": scope,
                "recommendationPreferenceNames": ["SavingsEstimationMode"],
            }),
        ),
    ];
    for (case, asked) in rows {
        let router = emulator();
        opt_in(&router).await;
        put_preference(
            &router,
            &json!({
                "resourceType": resource_type,
                "scope": scope,
                "lookBackPeriod": "DAYS_93",
            }),
        )
        .await;

        let (status, body) = call(&router, "DeleteRecommendationPreferences", asked.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {asked} to be refused, got {status}: {body}"
        );
        assert!(
            error_code(&body).contains("InvalidParameterValueException"),
            "case {case:?}: expected InvalidParameterValueException, got {body}"
        );

        // A refused deletion clears nothing.
        let read = get_preferences(&router, resource_type, Some(&scope)).await;
        assert_eq!(
            read["recommendationPreferencesDetails"][0]["lookBackPeriod"],
            json!("DAYS_93"),
            "case {case:?}: a refused deletion clears nothing, got {read}"
        );
    }
}
