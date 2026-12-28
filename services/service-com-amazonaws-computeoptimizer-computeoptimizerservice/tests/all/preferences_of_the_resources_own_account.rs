// SPDX-License-Identifier: CC0-1.0

//! WHOSE stored preferences a recommendation is generated under.
//!
//! The rule under test: the preferences a recommendation is generated under are the ones in
//! force for the resource it is about — resolved for the resource's own type and ARN and for
//! the account that OWNS it, which is the account the request names ("the ID of the Amazon
//! Web Services account for which to return recommendations", `accountIds`) and the account
//! every reader selects the analysed resources by. So a record scoped to one account's id
//! prices that account's resources and no other's, and the several readings of ONE resource's
//! analysis — the per-resource reader and the summary projected from the same sweep — resolve
//! that one question the same way, whichever account the request is about.
//!
//! The rows span the accounts a record's `AccountId` scope can name (the account the request
//! is about, another account of the same organization, and no record at all) and, for the Auto
//! Scaling group surface, which of the account's groups carry a stored preference at all (none,
//! one of them, every one) crossed with the accounts a request may be about.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what these tests prove is
//! what a client sees. The analysis is made due by moving the stored enrollment instant back a
//! span, so nothing here depends on how fast the host runs.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    RESOURCE_TYPE_AUTO_SCALING_GROUP, RESOURCE_TYPE_EBS_VOLUME, RESOURCE_TYPE_EC2_INSTANCE,
    SCOPE_ACCOUNT_ID,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    analysed_emulator, call, group_recommendations, make_analysis_due,
    management_account_emulator, narrowed_group_options, opt_in, preferred_resource_entry,
    put_preference, reported_group_options, store_for_each_group, ACCOUNT,
    ORGANIZATION_MEMBER_ACCOUNT,
};

/// One stored account-level `lookBackPeriod` record, and the period it leaves in force for the
/// resources of the account the request is about.
struct AccountScopeCase {
    /// What the row stores.
    case: &'static str,
    /// The account id the record's `AccountId` scope names, or `None` for a row that stores no
    /// record at all.
    scoped_to: Option<&'static str>,
    /// The `LookBackPeriodPreference` in force for the caller's own resources once the row's
    /// record is stored.
    effective: &'static str,
    /// The number of days that preference names, which a reader reports as the period analysed.
    days: f64,
}

/// The period a stored row asks for, and the one the service documents when no record sets it
/// ("when this preference isn't specified, we use the default value DAYS_14") — both values of
/// the model's own `LookBackPeriodPreference` enum. The day counts are the ones those values
/// name, written here rather than derived, so a row cannot borrow the arithmetic it checks.
const STORED_PERIOD: &str = "DAYS_93";
/// See [`STORED_PERIOD`].
const DEFAULT_PERIOD: &str = "DAYS_14";

/// The rows: a record naming the account the request is about, one naming another account of
/// the same organization, and no record at all.
const ACCOUNT_SCOPE_CASES: &[AccountScopeCase] = &[
    AccountScopeCase {
        case: "no record at all",
        scoped_to: None,
        effective: DEFAULT_PERIOD,
        days: 14.0,
    },
    AccountScopeCase {
        case: "a record scoped to the account the request is about",
        scoped_to: Some(ACCOUNT),
        effective: STORED_PERIOD,
        days: 93.0,
    },
    AccountScopeCase {
        case: "a record scoped to another account of the organization",
        scoped_to: Some(ORGANIZATION_MEMBER_ACCOUNT),
        effective: DEFAULT_PERIOD,
        days: 14.0,
    },
];

/// The per-resource readers whose resource type takes an account-level `lookBackPeriod` record
/// ("you can only set this preference for the Amazon EC2 instance, Auto Scaling group, Amazon
/// EBS volume, Amazon ECS service on Fargate, Amazon RDS DB instance, and Aurora DB cluster
/// storage resource types"), paired with the response member carrying what each reports and
/// with whether its recommendation states the preferences it was generated under — an Amazon
/// EBS volume recommendation's `EBSEffectiveRecommendationPreferences` carries no look-back
/// period, so that surface states the period in `lookBackPeriodInDays` alone.
const READERS: &[(&str, &str, &str, bool)] = &[
    (
        RESOURCE_TYPE_EC2_INSTANCE,
        "GetEC2InstanceRecommendations",
        "instanceRecommendations",
        true,
    ),
    (
        RESOURCE_TYPE_EBS_VOLUME,
        "GetEBSVolumeRecommendations",
        "volumeRecommendations",
        false,
    ),
];

/// A number the wire carries, or `0` for one the protocol omitted because it equals the
/// member's modelled default.
fn number(reported: &Value, member: &str) -> f64 {
    reported[member].as_f64().unwrap_or(0.0)
}

/// Read `operation`, asserting it was served, and answer the body.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> Value {
    let (status, body) = call(router, operation, request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {operation} {request}, got {status}: {body}"
    );
    body
}

/// An account-level record prices the resources of the account it NAMES: the period it puts in
/// force is reported for that account's resources, and a record naming another account of the
/// same organization leaves the service's default in force for them — whether the request names
/// the account it is about or leaves it to the caller's own.
#[tokio::test]
async fn an_account_level_record_prices_only_the_resources_of_the_account_it_names() {
    for row in ACCOUNT_SCOPE_CASES {
        // A fresh emulator per row: what a row reads is its own record. The organization is
        // recorded so the row naming another account names a real member account of it, which
        // is the only other account a request of this service may be about.
        let (router, engine) = management_account_emulator();
        opt_in(&router).await;
        make_analysis_due(&engine);

        for (resource_type, operation, member, states_preferences) in READERS {
            if let Some(account_id) = row.scoped_to {
                put_preference(
                    &router,
                    &json!({
                        "resourceType": resource_type,
                        "scope": {"name": SCOPE_ACCOUNT_ID, "value": account_id},
                        "lookBackPeriod": STORED_PERIOD,
                    }),
                )
                .await;
            }

            // Naming the account the request is about and naming none name the SAME account
            // here — "or the caller's own where it names none" — so both spellings of the
            // request must report the resources of that account under the same preferences.
            for asked in [json!({}), json!({"accountIds": [ACCOUNT]})] {
                let case = format!("{}: {operation} asked {asked}", row.case);
                let body = served(&router, &case, operation, asked.clone()).await;
                let reported = body[member].as_array().cloned().unwrap_or_default();
                assert!(
                    !reported.is_empty(),
                    "case {case:?}: the account's analysis must hold a recommendation to read \
                     the period in force off, got {body}"
                );
                for recommendation in reported {
                    let days = number(&recommendation, "lookBackPeriodInDays");
                    assert!(
                        (days - row.days).abs() < 0.01,
                        "case {case:?}: expected a {}-day window, got {days}: {recommendation}",
                        row.days
                    );
                    if *states_preferences {
                        assert_eq!(
                            recommendation["effectiveRecommendationPreferences"]
                                ["lookBackPeriod"],
                            json!(row.effective),
                            "case {case:?}: expected {} in force, got {recommendation}",
                            row.effective
                        );
                    }
                }
            }
        }
    }
}

/// The groups of the account `body` reports a recommendation for, keyed by ARN, with the saving
/// the top-ranked option of each offers and the finding the analysis reached for it.
fn reported_groups(case: &str, body: &Value) -> BTreeMap<String, (String, f64)> {
    body["autoScalingGroupRecommendations"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: autoScalingGroupRecommendations must be a list, got {body}")
        })
        .iter()
        .map(|recommendation| {
            let arn = recommendation["autoScalingGroupArn"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let finding = recommendation["finding"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let top = recommendation["recommendationOptions"]
                .as_array()
                .and_then(|options| options.iter().find(|option| option["rank"] == json!(1)))
                .cloned()
                .unwrap_or(Value::Null);
            let saving = number(&top["savingsOpportunity"]["estimatedMonthlySavings"], "value");
            (arn, (finding, saving))
        })
        .collect()
}

/// The Auto Scaling group summary of an answer, or `None` for an answer carrying none — an
/// account that owns no group has nothing to summarise.
fn group_summary<'a>(body: &'a Value, case: &str) -> Option<&'a Value> {
    body["recommendationSummaries"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: recommendationSummaries must be a list, got {body}")
        })
        .iter()
        .find(|entry| {
            entry["recommendationResourceType"] == json!(RESOURCE_TYPE_AUTO_SCALING_GROUP)
        })
}

/// How many groups a summary counts at each finding, under the finding spelling the
/// per-resource reader uses: the roll-up names the `Finding` vocabulary in upper snake case
/// (`NOT_OPTIMIZED`) while a recommendation names the modelled enum value (`NotOptimized`) —
/// the same classification, named as each surface names it.
fn counted_findings(summary: &Value) -> BTreeMap<String, f64> {
    let mut counts: BTreeMap<String, f64> = BTreeMap::new();
    for finding in summary["summaries"].as_array().cloned().unwrap_or_default() {
        let name = finding["name"].as_str().unwrap_or_default().to_string();
        let spelled = name.replace('_', "").to_lowercase();
        let counted = number(&finding, "value");
        if counted > 0.0 {
            *counts.entry(spelled).or_default() += counted;
        }
    }
    counts
}

/// ONE group's analysis, read through both readings of it — the recommendation reader and the
/// summary projected from the same sweep — is generated under the preferences in force for THAT
/// group: a record stored for one group prices that group alone, the summary counts and totals
/// exactly what the reader reports for the same groups, and a request about an account that owns
/// no group is answered with no group by either.
#[tokio::test]
async fn both_readings_of_a_group_resolve_its_preferences_for_the_account_that_owns_it() {
    // The oracle: what the reader offers with nothing stored at all.
    let baseline_router = analysed_emulator().await;
    let baseline_body = group_recommendations(&baseline_router, "the baseline").await;
    let baseline = reported_group_options("the baseline", &baseline_body);
    assert!(
        baseline.len() > 1,
        "the account must own more than one analysed group, or a preference stored for one of \
         them proves nothing, got {baseline:?}"
    );
    // The groups, the one whose recommendation a stored preference can narrow FIRST, so the row
    // that stores a preference for one group stores it where it changes that group's options.
    let narrowable: Vec<String> = baseline
        .iter()
        .filter(|(_, options)| !options.is_empty())
        .map(|(arn, _)| arn.clone())
        .collect();
    let arns: Vec<String> = narrowable
        .iter()
        .cloned()
        .chain(
            baseline
                .keys()
                .filter(|arn| !narrowable.contains(arn))
                .cloned(),
        )
        .collect();
    // One exact instance type the analysis offers that first group, taken from the baseline
    // rather than written down, so the stored preference narrows something whatever the
    // analysis holds.
    let excluded_type = narrowable
        .first()
        .and_then(|arn| baseline[arn].iter().flatten().next())
        .cloned()
        .unwrap_or_else(|| {
            panic!("the analysis must offer a group a configuration, got {baseline:?}")
        });
    // What the same preference leaves of every group's options, by the rule computed from the
    // written lists rather than read out of the emulator.
    let narrowed = narrowed_group_options(&baseline, &[], &[excluded_type.as_str()]);
    let written = preferred_resource_entry(&[], &[excluded_type.as_str()])
        .expect("an exclude list naming an instance type is a preference");

    // (case, how many of the account's groups carry the stored preference)
    let rows: [(&str, usize); 3] = [
        ("no group carries a preference", 0),
        ("one group carries a preference", 1),
        ("every group carries a preference", usize::MAX),
    ];
    let mut saw_narrowed = false;
    for (case, stored_for) in rows {
        // A fresh emulator per row, with the organization recorded so the row can also ask
        // about a member account of it.
        let (router, engine) = management_account_emulator();
        opt_in(&router).await;
        make_analysis_due(&engine);
        let stored: Vec<String> = arns.iter().take(stored_for).cloned().collect();
        if !stored.is_empty() {
            store_for_each_group(&router, &stored, &written).await;
        }

        // Each group under the preferences in force FOR IT: the narrowed options for a group
        // the preference was stored for, and the baseline options for every other group of the
        // same account.
        let expected: BTreeMap<String, Vec<Vec<String>>> = arns
            .iter()
            .map(|arn| {
                let options = if stored.contains(arn) {
                    narrowed[arn].clone()
                } else {
                    baseline[arn].clone()
                };
                (arn.clone(), options)
            })
            .collect();
        let body = group_recommendations(&router, case).await;
        let offered = reported_group_options(case, &body);
        assert_eq!(
            offered, expected,
            "case {case:?}: expected each group offered the options its own preferences admit, \
             {expected:?}, got {offered:?}"
        );
        saw_narrowed |= offered
            .iter()
            .any(|(arn, options)| options.len() < baseline[arn].len());

        // The summary of the same groups: it counts every group the reader reports, at the
        // finding the reader reports for it, and totals the saving of each group's top-ranked
        // option — which it cannot do unless it resolved the same preferences for each group.
        let read = reported_groups(case, &body);
        let mut expected_counts: BTreeMap<String, f64> = BTreeMap::new();
        let mut expected_savings = 0.0;
        for (finding, saving) in read.values() {
            *expected_counts
                .entry(finding.to_lowercase())
                .or_default() += 1.0;
            expected_savings += saving;
        }
        for asked in [json!({}), json!({"accountIds": [ACCOUNT]})] {
            let case = format!("{case}: the summary asked {asked}");
            let summaries = served(&router, &case, "GetRecommendationSummaries", asked).await;
            let summary = group_summary(&summaries, &case).unwrap_or_else(|| {
                panic!("case {case:?}: the account owns groups, so a summary of them is reported, got {summaries}")
            });
            let counted = counted_findings(summary);
            assert_eq!(
                counted, expected_counts,
                "case {case:?}: expected the summary to count the groups the reader reports, \
                 {expected_counts:?}, got {counted:?}: {summary}"
            );
            let totalled = number(&summary["savingsOpportunity"]["estimatedMonthlySavings"], "value");
            assert!(
                (totalled - expected_savings).abs() < 0.01,
                "case {case:?}: expected the summary to total the top-ranked option of each \
                 group ({expected_savings}), got {totalled}: {summary}"
            );
        }

        // The other account a request may be about owns no group here, so neither reading
        // reports one for it: the records this account stored price its own groups only.
        let case = format!("{case}: asked about the member account");
        let asked = json!({"accountIds": [ORGANIZATION_MEMBER_ACCOUNT]});
        let member_body = served(
            &router,
            &case,
            "GetAutoScalingGroupRecommendations",
            asked.clone(),
        )
        .await;
        assert!(
            reported_groups(&case, &member_body).is_empty(),
            "case {case:?}: that account owns no analysed group, so the reader reports none, \
             got {member_body}"
        );
        let member_summaries = served(&router, &case, "GetRecommendationSummaries", asked).await;
        let member_counted = group_summary(&member_summaries, &case)
            .map(counted_findings)
            .unwrap_or_default();
        assert!(
            member_counted.is_empty(),
            "case {case:?}: the summary of that account counts no group either, got \
             {member_counted:?}: {member_summaries}"
        );
    }

    assert!(
        saw_narrowed,
        "the table must hold a row whose stored preference narrows a group's options, or it \
         proves nothing about which groups it prices"
    );
}
