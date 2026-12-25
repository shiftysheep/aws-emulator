// SPDX-License-Identifier: CC0-1.0

//! The look-back period in force, resolved ONCE and reported by every surface that states one.
//!
//! The preferences in force for a resource are resolved in one place — for each preference, the
//! value the most specific stored record that sets it carries, over the scope levels that
//! preference's own documentation names, and the service's default where no record sets it — and
//! every surface that reports a look-back period reads THAT resolution rather than walking the
//! stored records itself. So one stored record is the period the per-resource readers report,
//! the period a summary aggregates its findings under, and the period
//! `GetEffectiveRecommendationPreferences` states, and no two of them can state a different
//! period for the same resource.
//!
//! Each case below is read through surfaces on both sides of that resolution: the Amazon EBS
//! volume reader and `GetRecommendationSummaries`, which report a period for a resource type no
//! `GetEffectiveRecommendationPreferences` call can even name (that operation takes an Amazon EC2
//! instance or Auto Scaling group ARN alone), beside the Amazon EC2 instance reader and
//! `GetEffectiveRecommendationPreferences` itself.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what these tests prove is
//! what a client sees — never what the state struct holds.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    RESOURCE_TYPE_EBS_VOLUME, RESOURCE_TYPE_EC2_INSTANCE, SCOPE_ACCOUNT_ID,
    SOURCE_TYPE_LAMBDA_FUNCTION, SOURCE_TYPE_LICENSE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    analysed_emulator, call, effective_for, emulator_with_engine, error_code, make_analysis_due,
    opt_in, put_preference, register_analysed_functions, summary_of, summary_set, ACCOUNT,
};

/// One stored `lookBackPeriod` record, and the period it puts in force.
struct Case {
    /// What the row is.
    case: &'static str,
    /// The `lookBackPeriod` the row stores, or `None` for a row that stores no record at all.
    stored: Option<&'static str>,
    /// Whether the record is written at the account-level `Scope` or at no scope.
    at_account_scope: bool,
    /// The `LookBackPeriodPreference` in force once the row's record is stored.
    effective: &'static str,
    /// The number of days that preference names, which every reader reports as the period
    /// analysed.
    days: f64,
}

/// The rows: every value of the model's `LookBackPeriodPreference` enum (`DAYS_14` | `DAYS_32` |
/// `DAYS_93`), written at each scope a record for these resource types may carry, plus the row
/// that stores nothing — for which the service's documented default, `DAYS_14`, is in force. The
/// day counts are the ones the enum values name, stated here rather than derived, so a row
/// cannot borrow the arithmetic it checks.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "no record at all",
            stored: None,
            at_account_scope: false,
            effective: "DAYS_14",
            days: 14.0,
        },
        Case {
            case: "a record at no scope naming the longest period",
            stored: Some("DAYS_93"),
            at_account_scope: false,
            effective: "DAYS_93",
            days: 93.0,
        },
        Case {
            case: "an account-level record naming the middle period",
            stored: Some("DAYS_32"),
            at_account_scope: true,
            effective: "DAYS_32",
            days: 32.0,
        },
        Case {
            case: "an account-level record naming the shortest period",
            stored: Some("DAYS_14"),
            at_account_scope: true,
            effective: "DAYS_14",
            days: 14.0,
        },
    ]
}

/// Call one operation, asserting it was served, and answer the body.
async fn served(router: &MultiServiceRouter, case: &str, operation: &str) -> Value {
    let (status, body) = call(router, operation, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {operation}, got {status}: {body}"
    );
    body
}

/// The recommendations a response carries under `member`, which must not be empty: a reader that
/// reported nothing would assert nothing about the period in force.
fn recommendations(case: &str, body: &Value, member: &str) -> Vec<Value> {
    let reported = body[member]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {member} must be a list, got {body}"));
    assert!(
        !reported.is_empty(),
        "case {case:?}: the account's analysis must hold a recommendation to read the period \
         off, got {body}"
    );
    reported
}

/// A number the wire carries, or `0` for one the protocol omitted because it equals the member's
/// modelled default.
fn number(reported: &Value, member: &str) -> f64 {
    reported[member].as_f64().unwrap_or(0.0)
}

/// Every surface that reports a look-back period reports the one the single resolution resolves
/// for the resource, whichever record supplies it.
#[tokio::test]
async fn every_look_back_reader_reports_the_period_the_one_resolution_resolves() {
    for row in cases() {
        let case = row.case;
        // A fresh emulator per row: what a row asserts is its own record, not the last one's.
        let router = analysed_emulator().await;
        if let Some(period) = row.stored {
            for resource_type in [RESOURCE_TYPE_EBS_VOLUME, RESOURCE_TYPE_EC2_INSTANCE] {
                let mut request = json!({"resourceType": resource_type, "lookBackPeriod": period});
                if row.at_account_scope {
                    request["scope"] = json!({"name": SCOPE_ACCOUNT_ID, "value": ACCOUNT});
                }
                put_preference(&router, &request).await;
            }
        }

        // The Amazon EBS volume reader: a resource type whose preferences no
        // `GetEffectiveRecommendationPreferences` call can ask about.
        let volumes = served(&router, case, "GetEBSVolumeRecommendations").await;
        let volume_recommendations = recommendations(case, &volumes, "volumeRecommendations");
        for recommendation in &volume_recommendations {
            let reported = number(recommendation, "lookBackPeriodInDays");
            assert_eq!(
                reported, row.days,
                "case {case:?}: expected the volume analysed over {} days, got {reported}: \
                 {recommendation}",
                row.days
            );
        }

        // The summary of the same volumes, aggregated under the same period: every finding it
        // counts is counted exactly as often as the reader reports it, which it cannot be if
        // the two resolved different periods for one volume.
        let summaries = summary_set(&router, case, json!({})).await;
        let volume_summary = summary_of(case, &summaries, RESOURCE_TYPE_EBS_VOLUME);
        for entry in volume_summary["summaries"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let finding = entry["name"].clone();
            let counted = number(&entry, "value");
            let read_back = volume_recommendations
                .iter()
                .filter(|recommendation| recommendation["finding"] == finding)
                .count() as f64;
            assert_eq!(
                counted, read_back,
                "case {case:?}: the summary counts {finding} for as many volumes as the reader \
                 reports it for, expected {read_back}, got {counted}: {volume_summary}"
            );
        }

        // The Amazon EC2 instance reader and `GetEffectiveRecommendationPreferences`, which
        // state the preferences in force for one instance: the same resolution, so the period
        // the reader analysed is the period a read of that instance reports.
        let instances = served(&router, case, "GetEC2InstanceRecommendations").await;
        for recommendation in recommendations(case, &instances, "instanceRecommendations") {
            let reported = number(&recommendation, "lookBackPeriodInDays");
            assert_eq!(
                reported, row.days,
                "case {case:?}: expected the instance analysed over {} days, got {reported}: \
                 {recommendation}",
                row.days
            );
            let arn = recommendation["instanceArn"].as_str().unwrap_or_default();
            let effective = effective_for(&router, arn).await;
            assert_eq!(
                effective["lookBackPeriod"],
                json!(row.effective),
                "case {case:?}: expected {arn} to report the period its recommendation was \
                 generated under, got {effective}"
            );
        }
    }
}

/// A reader of a resource type no `lookBackPeriod` record can be stored for reports the service
/// default through the same resolution — and a record stored for ANOTHER resource type moves the
/// period for that type alone.
///
/// "You can only set this preference for the Amazon EC2 instance, Auto Scaling group, Amazon EBS
/// volume, Amazon ECS service on Fargate, Amazon RDS DB instance, and Aurora DB cluster storage
/// resource types" (`PutRecommendationPreferences$lookBackPeriod`), so no record of the function
/// or license resource types can exist to move theirs.
#[tokio::test]
async fn a_type_no_look_back_record_can_be_stored_for_reports_the_service_default() {
    let (router, engine) = emulator_with_engine();
    register_analysed_functions(&router, &engine).await;
    opt_in(&router).await;
    make_analysis_due(&engine);

    for resource_type in [SOURCE_TYPE_LAMBDA_FUNCTION, SOURCE_TYPE_LICENSE] {
        let request = json!({"resourceType": resource_type, "lookBackPeriod": "DAYS_93"});
        let (status, body) = call(&router, "PutRecommendationPreferences", request.clone()).await;
        assert_eq!(
            status, 400,
            "case {resource_type:?}: this resource type carries no lookBackPeriod preference, so \
             {request} is refused, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {resource_type:?}: expected InvalidParameterValueException, got {body}"
        );
    }

    // The one record that IS accepted: the account's Amazon EBS volumes.
    put_preference(
        &router,
        &json!({"resourceType": RESOURCE_TYPE_EBS_VOLUME, "lookBackPeriod": "DAYS_93"}),
    )
    .await;

    for (case, operation, member, days) in [
        (
            "the volumes the record applies to",
            "GetEBSVolumeRecommendations",
            "volumeRecommendations",
            93.0,
        ),
        (
            "the functions it does not",
            "GetLambdaFunctionRecommendations",
            "lambdaFunctionRecommendations",
            14.0,
        ),
        (
            "the licenses it does not",
            "GetLicenseRecommendations",
            "licenseRecommendations",
            14.0,
        ),
    ] {
        let body = served(&router, case, operation).await;
        for recommendation in recommendations(case, &body, member) {
            // The volume surface spells the member `lookBackPeriodInDays`; the function and
            // license surfaces spell it `lookbackPeriodInDays` (the model's own member names).
            let reported = number(&recommendation, "lookBackPeriodInDays")
                + number(&recommendation, "lookbackPeriodInDays");
            assert_eq!(
                reported, days,
                "case {case:?}: expected {days} days analysed, got {reported}: {recommendation}"
            );
        }
    }
}
