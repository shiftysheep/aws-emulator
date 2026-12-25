// SPDX-License-Identifier: CC0-1.0

//! WHICH quota the notification, web-firewall and virtual-desktop catalogs publish under the
//! codes a recorded listing binds, and that every member of such a row is that one quota's.
//!
//! `QuotaCode` is the only stable key Service Quotas exposes — `GetAWSDefaultServiceQuota`,
//! `GetServiceQuota` and `RequestServiceQuotaIncrease` all take it — so a row is a claim about
//! the quota the service publishes UNDER THAT CODE. The rules asserted here:
//!
//! * every member of the row published under a code (`QuotaName`, `Description`, `Value`,
//!   `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric`) belongs to the SAME quota —
//!   the one the service publishes under that code — so no row mixes one quota's name with
//!   another's limit, window or usage series, and a row of the per-API request-rate class
//!   carries its window and its call-count series rather than dropping them;
//! * over EVERY row of these three catalogs rather than the pinned ones: a row metered by an
//!   API CALL COUNT names the same action in its name, its sentence and its usage series and is
//!   published over the one-second window, while a row metered by a plane's RESOURCE COUNT is
//!   published over the five-minute window those counts are reported on — so the measurement
//!   block of a row cannot belong to a quota of the other class;
//! * and a code a binding vacated goes on answering exactly one row, which is no longer the
//!   quota the binding took: a code that resolves to nothing makes a quota that exists in AWS
//!   look nonexistent, and a quota published twice makes one of the two a limit the account
//!   does not have.
//!
//! The pinned table spans what a binding can get wrong: the per-API rate class at three
//! different rates, a counted plane of the account metered over the five-minute window, a
//! bundle-capacity plane published at the zero a new account starts at, and the per-resource
//! regional planes of the web firewall, which carry no window and no usage series at all.
//!
//! The harness (`client`, `emulator`, `default_quotas`) is the one `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{client, default_quotas, emulator, Client};

/// The `ServiceCode`s this suite is about.
const SERVICE_CODES: &[&str] = &["sns", "wafv2", "workspaces"];

/// One pinned binding: the code, and the members of the quota published under it.
struct Bound {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// The sentence AWS publishes under the code, or `None` where the catalog takes the
    /// sentence from the row's own CLASS because no source available here states that code's:
    /// such a sentence is this catalog's choice rather than a published fact, so it is not
    /// pinned — only that the row carries one at all.
    description: Option<&'static str>,
    /// `(PeriodValue, PeriodUnit)`, for a quota published over a window.
    period: Option<(i32, &'static str)>,
    /// `(MetricName, MetricStatisticRecommendation, the usage `Type`, the `Resource` series)`,
    /// for a quota CloudWatch publishes usage for.
    metric: Option<(&'static str, &'static str, &'static str, &'static str)>,
}

/// The bindings this suite pins.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of each of these service codes,
/// which is the reference for which quota a code publishes and for the wording of each row; the
/// catalogs these are seeded from (`src/state/quota_rows/sns.rs`, `.../wafv2.rs`,
/// `.../workspaces.rs`) name the source of every member beside it.
const BOUND: &[Bound] = &[
    // The per-API rate class of the notification service, at the three rates these codes are
    // published at: the window, the call count and the sentence are the class's, the ACTION,
    // the rate and the adjustability are the code's.
    Bound {
        service_code: "sns",
        quota_code: "L-19F66BE5",
        quota_name: "ListPhoneNumbersOptedOut Transactions per Second",
        value: 10.0,
        unit: "None",
        adjustable: false,
        description: Some(
            "The maximum number of times the ListPhoneNumbersOptedOut action can be called per \
             second.",
        ),
        period: Some((1, "SECOND")),
        metric: Some(("CallCount", "Sum", "API", "ListPhoneNumbersOptedOut")),
    },
    Bound {
        service_code: "sns",
        quota_code: "L-01EACE54",
        quota_name: "CheckIfPhoneNumberIsOptedOut Transactions per Second",
        value: 50.0,
        unit: "None",
        adjustable: false,
        description: Some(
            "The maximum number of times the CheckIfPhoneNumberIsOptedOut action can be called \
             per second.",
        ),
        period: Some((1, "SECOND")),
        metric: Some(("CallCount", "Sum", "API", "CheckIfPhoneNumberIsOptedOut")),
    },
    Bound {
        service_code: "sns",
        quota_code: "L-F6A3071A",
        quota_name: "DeleteSMSSandboxPhoneNumber Transactions per Second",
        value: 1.0,
        unit: "None",
        adjustable: false,
        description: Some(
            "The maximum number of times the DeleteSMSSandboxPhoneNumber action can be called \
             per second.",
        ),
        period: Some((1, "SECOND")),
        metric: Some(("CallCount", "Sum", "API", "DeleteSMSSandboxPhoneNumber")),
    },
    // The web firewall's regional planes: counted on a resource rather than on the account, so
    // they carry no account-level usage series and no window, and the unit of a plane measured
    // in kilobytes is stated in the quota's own name rather than in `Unit`.
    Bound {
        service_code: "wafv2",
        quota_code: "L-0A8A309C",
        quota_name: "Maximum size in kilobytes of the custom response body content for a single \
                     custom response definition for regional",
        value: 4.0,
        unit: "None",
        adjustable: false,
        description: Some(
            "The maximum size in kilobytes of the custom response body content for a single \
             custom response definition for regional.",
        ),
        period: None,
        metric: None,
    },
    Bound {
        service_code: "wafv2",
        quota_code: "L-030B54CC",
        quota_name: "Maximum number of referenced statements per rule group or web ACL in WAF \
                     for regional",
        value: 50.0,
        unit: "None",
        adjustable: false,
        // The sentence AWS publishes under this code is not among the data available here, so
        // the catalog takes the one of the row's class and this suite pins every other member.
        description: None,
        period: None,
        metric: None,
    },
    // A FLOOR rather than a ceiling: the smallest request rate a rate-based rule may be defined
    // with, published as a quota of the same class.
    Bound {
        service_code: "wafv2",
        quota_code: "L-C928281E",
        quota_name: "Minimum request rate that can be defined for a rate-based rule for regional",
        value: 10.0,
        unit: "None",
        adjustable: false,
        description: Some(
            "The minimum request rate that can be defined for a rate-based rule for regional.",
        ),
        period: None,
        metric: None,
    },
    // The sentence AWS publishes for this plane reads `web AC` where the quota's own name reads
    // `web ACL`: a client that string-matches the published sentence matches AWS's text, so it
    // is served as published rather than copy-edited.
    Bound {
        service_code: "wafv2",
        quota_code: "L-6F32B880",
        quota_name: "Maximum combined size in kilobytes of all response body content for a \
                     single rule group or a single web ACL for regional",
        value: 50.0,
        unit: "None",
        adjustable: false,
        description: Some(
            "The maximum combined size in kilobytes of all response body content for a single \
             rule group or a single web AC for regional.",
        ),
        period: None,
        metric: None,
    },
    // The virtual-desktop planes of the account: counted planes, so each is metered by that
    // plane's own resource count over the five-minute window those counts are published on,
    // never by the call count of an API.
    Bound {
        service_code: "workspaces",
        quota_code: "L-D6CFBE96",
        quota_name: "WorkSpaces Pools",
        value: 10.0,
        unit: "None",
        adjustable: true,
        description: Some(
            "The maximum number of WorkSpaces Pools in this account in the current Region.",
        ),
        period: Some((5, "MINUTE")),
        metric: Some(("ResourceCount", "Maximum", "Resource", "WorkSpacesPool")),
    },
    Bound {
        service_code: "workspaces",
        quota_code: "L-0B7D5CA2",
        quota_name: "Graphics.g4dn 4xlarge streaming instances for WorkSpaces Pools",
        value: 0.0,
        unit: "None",
        adjustable: true,
        description: Some(
            "The maximum number of Graphics.g4dn 4xlarge streaming instances that can be used \
             for WorkSpaces Pools in this account in the current Region.",
        ),
        period: Some((5, "MINUTE")),
        metric: Some((
            "ResourceCount",
            "Maximum",
            "Resource",
            "GraphicsG4dn4xlargeStreamingInstancesForWorkSpacesPool",
        )),
    },
    Bound {
        service_code: "workspaces",
        quota_code: "L-18F1706C",
        quota_name: "Graphics.g6f.large WorkSpaces",
        value: 0.0,
        unit: "None",
        adjustable: true,
        description: Some(
            "The maximum number of Graphics.g6f.large WorkSpaces in this account in the current \
             Region.",
        ),
        period: Some((5, "MINUTE")),
        metric: Some((
            "ResourceCount",
            "Maximum",
            "Resource",
            "GraphicsG6fLargeWorkSpace",
        )),
    },
];

/// `(ServiceCode, the code a binding vacated, the quota that code no longer publishes)`: the
/// code goes on answering a row of its own, and the quota the binding took is published under
/// the code the recorded listing binds it to rather than under both.
const VACATED: &[(&str, &str, &str)] = &[
    ("sns", "L-9D5EC8F7", "ListPhoneNumbersOptedOut Transactions per Second"),
    ("sns", "L-6635B4C9", "CheckIfPhoneNumberIsOptedOut Transactions per Second"),
    ("sns", "L-21C7FFA6", "DeleteSMSSandboxPhoneNumber Transactions per Second"),
    ("workspaces", "L-18CE281C", "WorkSpaces Pools"),
];

/// The `AWS/Usage` display name each of these services publishes its usage under, which is the
/// `Service` dimension of every metered row of its catalog.
fn usage_service(service_code: &str) -> &'static str {
    match service_code {
        "sns" => "SNS",
        "wafv2" => "AWS WAF",
        "workspaces" => "WorkSpaces",
        other => panic!("case {other}: this suite covers {SERVICE_CODES:?}"),
    }
}

/// The table has to span the member classes a binding can get wrong, or the rows below prove
/// nothing about a row of another shape.
#[test]
fn the_pinned_table_spans_the_classes_a_binding_can_get_wrong() {
    let services: BTreeSet<&str> = BOUND.iter().map(|bound| bound.service_code).collect();
    let windows: BTreeSet<Option<&str>> = BOUND
        .iter()
        .map(|bound| bound.period.map(|(_, unit)| unit))
        .collect();
    let metrics: BTreeSet<Option<(&str, &str)>> = BOUND
        .iter()
        .map(|bound| bound.metric.map(|(name, _, usage_type, _)| (name, usage_type)))
        .collect();
    let values: BTreeSet<u64> = BOUND.iter().map(|bound| bound.value as u64).collect();
    assert_eq!(
        (
            services.len(),
            windows.len(),
            metrics.len(),
            values.len(),
            BOUND.iter().any(|bound| bound.adjustable),
            BOUND.iter().any(|bound| !bound.adjustable),
        ),
        (3, 3, 3, 5, true, true),
        "case table: expected all three catalogs {services:?}, three windows {windows:?}, three \
         metric shapes {metrics:?}, five limits {values:?} and both adjustabilities"
    );
}

/// RULE: every member of the row published under a code belongs to the quota the service
/// publishes under THAT code, read through the listing and through both single reads.
#[tokio::test]
async fn a_code_publishes_every_member_of_its_own_quota() {
    let engine = emulator();
    // Two Regions: a binding is a fact of the published catalog rather than of one Region's
    // view of it.
    for region in ["us-east-1", "eu-central-1"] {
        let caller = client(&engine, region);
        let mut listings: BTreeMap<&str, BTreeMap<String, Value>> = BTreeMap::new();
        for service_code in SERVICE_CODES {
            listings.insert(service_code, by_code(&caller, service_code).await);
        }

        for bound in BOUND {
            let case = format!("{region} {}/{}", bound.service_code, bound.quota_code);
            let pair = json!({
                "ServiceCode": bound.service_code,
                "QuotaCode": bound.quota_code,
            });
            let row = listings[bound.service_code]
                .get(bound.quota_code)
                .unwrap_or_else(|| panic!("case {case}: the listing must publish this code"));

            assert_eq!(
                (
                    row["QuotaName"].clone(),
                    row["Value"].clone(),
                    row["Unit"].clone(),
                    row["Adjustable"].clone(),
                    row["GlobalQuota"].clone(),
                ),
                (
                    json!(bound.quota_name),
                    json!(bound.value),
                    json!(bound.unit),
                    json!(bound.adjustable),
                    json!(false),
                ),
                "case {case}: expected the name, limit, unit and adjustability the service \
                 publishes under THIS code, got {row}"
            );
            match bound.description {
                Some(sentence) => assert_eq!(
                    row["Description"],
                    json!(sentence),
                    "case {case}: expected the sentence the service publishes under THIS code, \
                     got {row}"
                ),
                None => assert!(
                    row["Description"]
                        .as_str()
                        .is_some_and(|sentence| !sentence.is_empty()),
                    "case {case}: a quota AWS describes is published with a sentence, got {row}"
                ),
            }

            match bound.period {
                Some((value, unit)) => assert_eq!(
                    row["Period"],
                    json!({"PeriodValue": value, "PeriodUnit": unit}),
                    "case {case}: expected the window this quota is published over, got {row}"
                ),
                None => assert!(
                    row.get("Period").is_none_or(Value::is_null),
                    "case {case}: this quota is published over no window, got {row}"
                ),
            }

            match bound.metric {
                Some((metric_name, statistic, usage_type, series)) => assert_eq!(
                    row["UsageMetric"],
                    json!({
                        "MetricNamespace": "AWS/Usage",
                        "MetricName": metric_name,
                        "MetricStatisticRecommendation": statistic,
                        "MetricDimensions": {
                            "Service": usage_service(bound.service_code),
                            "Class": "None",
                            "Resource": series,
                            "Type": usage_type,
                        },
                    }),
                    "case {case}: expected the usage metric of THIS quota's plane, got {row}"
                ),
                None => assert!(
                    row.get("UsageMetric").is_none_or(Value::is_null),
                    "case {case}: this quota publishes no usage metric, got {row}"
                ),
            }

            // The default read resolves the same key to the same record, and the applied read
            // resolves that quota at its default.
            let default = caller.ok("GetAWSDefaultServiceQuota", pair.clone()).await["Quota"]
                .clone();
            assert_eq!(
                &default, row,
                "case {case}: the single default read must return the record the listing carries"
            );
            let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
            assert_eq!(
                (
                    applied["QuotaName"].clone(),
                    applied["Value"].clone(),
                    applied["Description"].clone(),
                ),
                (
                    json!(bound.quota_name),
                    json!(bound.value),
                    row["Description"].clone(),
                ),
                "case {case}: the applied read resolves the same quota at its default, got \
                 {applied}"
            );
        }
    }
}

/// RULE, over EVERY row of these catalogs rather than the pinned ones: a row's measurement
/// block belongs to its own class — an API call count names the action the row's name and
/// sentence name and is published over the one-second window, a plane's resource count over the
/// five-minute window those counts are reported on.
#[tokio::test]
async fn every_row_carries_the_measurement_block_of_its_own_class() {
    let engine = emulator();
    let caller = client(&engine, "us-west-2");

    let mut call_counts = 0;
    let mut resource_counts = 0;
    for service_code in SERVICE_CODES {
        let listed = by_code(&caller, service_code).await;
        for (code, row) in &listed {
            let case = format!("{service_code}/{code}");
            let Some(metric) = row.get("UsageMetric").filter(|metric| !metric.is_null()) else {
                continue;
            };
            let dimensions = &metric["MetricDimensions"];
            assert_eq!(
                (
                    metric["MetricNamespace"].clone(),
                    dimensions["Service"].clone(),
                    dimensions["Class"].clone(),
                ),
                (
                    json!("AWS/Usage"),
                    json!(usage_service(service_code)),
                    json!("None"),
                ),
                "case {case}: a metered row names this service's own `AWS/Usage` series, got \
                 {row}"
            );

            match metric["MetricName"].as_str() {
                Some("CallCount") => {
                    call_counts += 1;
                    let action = dimensions["Resource"].as_str().unwrap_or_default();
                    let name = row["QuotaName"].as_str().unwrap_or_default();
                    let sentence = row["Description"].as_str().unwrap_or_default();
                    assert!(
                        !action.is_empty()
                            && name.contains(action)
                            && sentence.contains(action),
                        "case {case}: a call-count row names one action in its name, its \
                         sentence and its series, got {row}"
                    );
                    assert_eq!(
                        (
                            metric["MetricStatisticRecommendation"].clone(),
                            dimensions["Type"].clone(),
                            row["Period"].clone(),
                        ),
                        (
                            json!("Sum"),
                            json!("API"),
                            json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
                        ),
                        "case {case}: a call-count row is the calls added up over the one-second \
                         window, got {row}"
                    );
                }
                Some("ResourceCount")
                    if metric["MetricStatisticRecommendation"] == json!("Maximum") =>
                {
                    resource_counts += 1;
                    assert_eq!(
                        (dimensions["Type"].clone(), row["Period"].clone()),
                        (
                            json!("Resource"),
                            json!({"PeriodValue": 5, "PeriodUnit": "MINUTE"}),
                        ),
                        "case {case}: a counted plane is the largest count seen over the \
                         five-minute window, got {row}"
                    );
                }
                _ => {}
            }
        }
    }

    assert!(
        call_counts >= 10 && resource_counts >= 10,
        "expected the rule asserted over both measurement classes, got {call_counts} call-count \
         rows and {resource_counts} counted planes"
    );
}

/// RULE: a code a binding vacated goes on answering exactly one row, which is not the quota the
/// binding took, and that quota is published under exactly one code of its catalog.
#[tokio::test]
async fn a_vacated_code_answers_a_row_that_is_not_the_quota_the_binding_took() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    for service_code in SERVICE_CODES {
        let listed = by_code(&caller, service_code).await;

        // Within one catalog a quota is published under one code only.
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for (code, row) in &listed {
            let name = row["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {row}"
            );
            assert!(
                names.insert(name),
                "case {service_code}/{code}: a quota is published under one code only, got \
                 {name:?} twice"
            );
        }

        for (_, quota_code, taken) in VACATED
            .iter()
            .filter(|(code, _, _)| code == service_code)
        {
            let case = format!("{service_code}/{quota_code}");
            let row = listed
                .get(*quota_code)
                .unwrap_or_else(|| panic!("case {case}: this code must still answer a row"));
            assert_ne!(
                row["QuotaName"],
                json!(taken),
                "case {case}: the quota a binding took is published under its own code only, \
                 got {row}"
            );
            // And the code still resolves through the single default read.
            let resolved = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": service_code, "QuotaCode": quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                resolved["QuotaCode"],
                json!(quota_code),
                "case {case}: a published code resolves to its own row, got {resolved}"
            );
        }
    }
}

/// Every default row of one catalog, keyed by its `QuotaCode`.
async fn by_code(caller: &Client, service_code: &str) -> BTreeMap<String, Value> {
    default_quotas(caller, service_code)
        .await
        .into_iter()
        .filter_map(|quota| Some((quota["QuotaCode"].as_str()?.to_string(), quota)))
        .collect()
}
