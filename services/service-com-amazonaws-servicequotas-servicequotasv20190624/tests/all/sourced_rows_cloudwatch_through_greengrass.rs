// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows of `cloudwatch`, `comprehend`, `dynamodb`, `ebs`, `grafana` and
//! `greengrass` whose published facts the recorded listings of those `ServiceCode`s state,
//! over the wire.
//!
//! THE RULE: a `ServiceCode` answers `ListAWSDefaultServiceQuotas` with one row per quota it
//! publishes, each row carrying the facts published UNDER ITS OWN `QuotaCode` — `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric`, `QuotaContext` and
//! `Description` — so a code a service publishes resolves to a row rather than to nothing,
//! and no row borrows a neighbour's facts. Where a service words a whole CLASS of quotas
//! with one sentence (a per-operation throttle, an active-job count, a per-API rate, an
//! aggregated volume-type plane), every row of the class carries that sentence around its
//! OWN subject; where a service words each row for itself and the row's own sentence is not
//! available, the row publishes none rather than one authored here.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! six service codes; plain counts beside rates and beside sizes in gigabytes; values from
//! 1 to 100,000; adjustable rows beside rows published as hard limits; rows published over a
//! one-second window beside rows published over none; a row counted on a RESOURCE plane
//! beside account-plane rows; and sentences in three published forms beside rows whose text
//! no source available here states, which publish none, and rows whose sentence this catalog
//! renders from their own published name, which this suite pins every member of but that
//! one. Several rows are codes no replay key of this suite's issue cited (`grafana`
//! `L-5420120D` among them), so the rule is asserted past the rows that motivated it. The
//! `cognito-idp` rows of the same change — the two category rates and the corrected
//! `Value` of its resource-server plane — are pinned by
//! `cognito_user_pool_default_quotas.rs`, which owns that catalog's whole table, so one row
//! is pinned in one place.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! service code, which states which quota a `QuotaCode` publishes and the name, value, unit,
//! adjustability, window, metric and context it carries — which is where
//! `src/state/quota_rows/<service>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `Description` length asserted below.
//!
//! The harness (`client`, `emulator`, `default_quotas`) is the one `quota_workflow.rs` owns.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::quota_workflow::{client, default_quotas as defaults, emulator, Client};

/// The modelled maximum length of `ServiceQuota$Description` (`@length 0..350`).
const DESCRIPTION_MAX_LENGTH: usize = 350;

/// What a row's `Description` is pinned to.
enum Sentence {
    /// The row's own published text, which a source available here states verbatim.
    Published(String),
    /// The row publishes NO sentence: this catalog serves none it cannot cite.
    Absent,
    /// The row carries this catalog's own rendering of its published name, which is a
    /// choice of the catalog rather than a published fact — so this suite asserts nothing
    /// about the member and pins every other one.
    Unpinned,
}

/// One published default-quota row, with the members AWS publishes for it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: String,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// The published sentence, where a source available here states its text; a wrong
    /// assertion would be worse than no assertion.
    description: Sentence,
    /// `(PeriodValue, PeriodUnit)` of a quota published over a window.
    period: Option<(i32, &'static str)>,
    /// `(MetricName, Service, Resource, Type)` of the `AWS/Usage` series the quota's usage
    /// is published in, for a metered quota.
    metric: Option<(&'static str, &'static str, &'static str, &'static str)>,
    /// The `ContextScopeType` every record of a quota counted on a RESOURCE plane reports.
    context_scope_type: Option<&'static str>,
}

/// A countable, adjustable, per-Region row with no window, no usage series and no resource
/// plane: the shape most published quotas have, so only the rows that differ say so.
fn row(
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: impl Into<String>,
    value: f64,
) -> Row {
    Row {
        service_code,
        quota_code,
        quota_name: quota_name.into(),
        value,
        unit: "None",
        adjustable: true,
        description: Sentence::Absent,
        period: None,
        metric: None,
        context_scope_type: None,
    }
}

/// The published sentence a row carries, for the rows whose text a source available here
/// states verbatim.
fn sentence(text: &str) -> Sentence {
    Sentence::Published(text.to_string())
}

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<Row> {
    let mut rows = vec![
        // cloudwatch — the ALERTS of one SPACE: a quota counted on the space rather than on
        // the account, so every record of it reports the space resource type beside the
        // `RESOURCE` scope. Its published sentence is not stated by any source available
        // here, so the catalog renders one from the row's own name and this suite pins every
        // other member instead.
        Row {
            context_scope_type: Some("AWS::CloudWatch::Space"),
            description: Sentence::Unpinned,
            ..row("cloudwatch", "L-1ACFCDBB", "Alerts per space", 500.0)
        },
        // The per-API rates of the same plane: a rate is published over the one second its
        // own name counts the requests in.
        Row {
            period: Some((1, "SECOND")),
            description: Sentence::Unpinned,
            ..row(
                "cloudwatch",
                "L-8D3A55F3",
                "Rate of UpdateOmniDashboard requests",
                5.0,
            )
        },
        Row {
            period: Some((1, "SECOND")),
            description: Sentence::Unpinned,
            ..row(
                "cloudwatch",
                "L-911ED6CB",
                "Rate of ListExperiments requests",
                20.0,
            )
        },
        // A CONCURRENCY of the same plane, published over no window at all: the queries the
        // account may have running at once.
        Row {
            description: Sentence::Unpinned,
            ..row(
                "cloudwatch",
                "L-B41DDB9A",
                "Concurrent SQL queries per account per region",
                400.0,
            )
        },
        // greengrass — a SIZE plane measured in gigabytes, a per-API rate published over the
        // comprehend — the ACTIVE-JOB counts of two asynchronous operations and one
        // per-operation THROTTLE, each carrying its class's sentence around its own
        // operation.
        Row {
            description: sentence(
                "The maximum number of active jobs for API StartEventsDetectionJob allowed per \
                 account, in the current Region",
            ),
            ..row(
                "comprehend",
                "L-471B41D6",
                "StartEventsDetectionJob max active jobs",
                10.0,
            )
        },
        Row {
            description: sentence(
                "The maximum number of active jobs for API StartDominantLanguageDetectionJob \
                 allowed per account, in the current Region",
            ),
            ..row(
                "comprehend",
                "L-7AC96081",
                "StartDominantLanguageDetectionJob max active jobs",
                10.0,
            )
        },
        Row {
            description: sentence(
                "The maximum number of StartSentimentDetectionJob requests allowed per account \
                 per second, in the current Region",
            ),
            ..row(
                "comprehend",
                "L-7B91C94D",
                "StartSentimentDetectionJob throttle limit in transactions per second",
                1.0,
            )
        },
        // dynamodb — the BULK-PUT planes: a count of the objects one call may carry, the
        // data one may carry on a performance tier (measured in gigabytes rather than
        // counted) and the calls that may run at once on the other tier. The sentence
        // published under each is not stated by any source available here, so the catalog
        // renders the row's own name in this service's voice and this suite pins every other
        // member instead.
        Row {
            description: Sentence::Unpinned,
            ..row(
                "dynamodb",
                "L-B0A68893",
                "Maximum number of objects per BulkPutItems operation",
                50_000.0,
            )
        },
        Row {
            unit: "Gigabytes",
            description: Sentence::Unpinned,
            ..row(
                "dynamodb",
                "L-B32F4AF0",
                "Maximum BulkPutItems data size (Standard performance tier)",
                100.0,
            )
        },
        Row {
            description: Sentence::Unpinned,
            ..row(
                "dynamodb",
                "L-FBBCE3E7",
                "Concurrent BulkPutItems operations (Accelerated performance tier)",
                5.0,
            )
        },
        // ebs — the aggregated planes of three volume types, each carrying the class's
        // sentence around the type its own name names and the quantity that plane is
        // counted in.
        Row {
            description: sentence(
                "The maximum aggregated number of IOPS that can be provisioned across \
                 Provisioned IOPS SSD (io2) multi-az-1 configuration volumes in this Region.",
            ),
            ..row(
                "ebs",
                "L-95BCD4B6",
                "IOPS for Provisioned IOPS SSD (io2) multi-az-1 configuration volumes",
                100_000.0,
            )
        },
        Row {
            description: sentence(
                "The maximum aggregated amount of storage, in TiB, that can be provisioned \
                 across General Purpose Adaptive SSD (gp3a) volumes in this Region.",
            ),
            ..row(
                "ebs",
                "L-ABC759C2",
                "Provisioned storage for General Purpose Adaptive SSD (gp3a) volumes, in TiB",
                50.0,
            )
        },
        Row {
            description: sentence(
                "The maximum aggregated number of IOPS that can be provisioned across \
                 Provisioned IOPS Adaptive SSD (io2a) volumes in this Region.",
            ),
            ..row(
                "ebs",
                "L-E75B9D67",
                "IOPS for Provisioned IOPS Adaptive SSD (io2a) volumes",
                100_000.0,
            )
        },
        // greengrass — a SIZE plane measured in gigabytes, a per-API rate published over the
        // one-second window and a VERSION count, all three published as hard limits, and
        // none of them described by a source available here.
        Row {
            unit: "Gigabytes",
            adjustable: false,
            ..row("greengrass", "L-1F85CE8B", "Total component artifact size", 2.0)
        },
        Row {
            adjustable: false,
            period: Some((1, "SECOND")),
            ..row(
                "greengrass",
                "L-7B8C20A0",
                "Rate of CreateComponentVersion requests",
                5.0,
            )
        },
        Row {
            adjustable: false,
            ..row("greengrass", "L-FC3754BD", "Versions per component", 5000.0)
        },
    ];
    rows.extend(grafana_rates());
    rows
}

/// The Amazon Managed Grafana per-API rates this suite pins: this service publishes them as
/// hard limits, over the one-second window, with the sentence it words a rate with around
/// the operation each row's own name names.
fn grafana_rates() -> Vec<Row> {
    [
        ("L-0F096599", "UpdateWorkspace", 10.0),
        ("L-5420120D", "UpdatePermissions", 1.0),
        ("L-B3CBC037", "DescribeWorkspaceAuthentication", 1.0),
        ("L-C1661D81", "DescribeWorkspace", 5.0),
    ]
    .into_iter()
    .map(|(code, api, per_second)| Row {
        adjustable: false,
        description: Sentence::Published(format!(
            "The maximum number of {api} requests that you can make, per second, in this \
             account in the current region."
        )),
        period: Some((1, "SECOND")),
        ..row("grafana", code, format!("Rate of {api} requests"), per_second)
    })
    .collect()
}

/// The service codes these rows belong to, each read once.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, Vec<Value>> {
    let mut catalogs = BTreeMap::new();
    for row in rows() {
        if !catalogs.contains_key(row.service_code) {
            let listed = defaults(caller, row.service_code).await;
            assert!(
                !listed.is_empty(),
                "case {}: the service publishes a default-quota catalog, got none",
                row.service_code
            );
            catalogs.insert(row.service_code, listed);
        }
    }
    catalogs
}

/// The table spans the classes the rule generalises over, so a row cannot be dropped from
/// it without the suite saying so.
#[test]
fn the_table_spans_the_published_row_classes() {
    let table = rows();
    let services: Vec<&str> = {
        let mut seen: Vec<&str> = table.iter().map(|row| row.service_code).collect();
        seen.sort_unstable();
        seen.dedup();
        seen
    };
    let units: Vec<&str> = {
        let mut seen: Vec<&str> = table.iter().map(|row| row.unit).collect();
        seen.sort_unstable();
        seen.dedup();
        seen
    };

    assert!(
        services.len() >= 6
            && units.len() >= 2
            && table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table
                .iter()
                .any(|row| matches!(row.description, Sentence::Published(_)))
            && table
                .iter()
                .any(|row| matches!(row.description, Sentence::Absent))
            && table
                .iter()
                .any(|row| matches!(row.description, Sentence::Unpinned))
            && table.iter().any(|row| row.unit == "Gigabytes")
            && table.iter().any(|row| row.period == Some((1, "SECOND")))
            && table.iter().any(|row| row.period.is_none())
            && table.iter().any(|row| row.context_scope_type.is_some())
            && table.iter().any(|row| row.value >= 50_000.0)
            && table.iter().any(|row| row.value <= 1.0),
        "case table: expected the table to span the row classes, got {} services and {} units \
         over {} rows",
        services.len(),
        units.len(),
        table.len()
    );
}

/// RULE: the row served under a code carries that quota's own published facts, identically
/// through the single read and through the listing.
#[tokio::test]
async fn a_code_is_served_with_the_facts_aws_publishes_under_it() {
    let engine = emulator();
    let region = "us-west-2";
    let caller = client(&engine, region);
    let catalogs = catalogs(&caller).await;

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let quota = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();

        assert_eq!(
            (
                quota["ServiceCode"].as_str(),
                quota["QuotaCode"].as_str(),
                quota["QuotaName"].as_str(),
                quota["Value"].as_f64(),
                quota["Unit"].as_str(),
                quota["Adjustable"].as_bool(),
                quota["GlobalQuota"].as_bool(),
            ),
            (
                Some(row.service_code),
                Some(row.quota_code),
                Some(row.quota_name.as_str()),
                Some(row.value),
                Some(row.unit),
                Some(row.adjustable),
                Some(false),
            ),
            "case {case}: expected the facts published under this code, got {quota}"
        );
        assert_eq!(
            quota["QuotaArn"],
            json!(format!(
                "arn:aws:servicequotas:{region}::{}/{}",
                row.service_code, row.quota_code
            )),
            "case {case}: a default quota's ARN names the Region and no account, got {quota}"
        );
        match &row.description {
            Sentence::Published(description) => {
                assert_eq!(
                    quota["Description"],
                    json!(description),
                    "case {case}: a description is the quota's own published text, serialized \
                     on the row, got {quota}"
                );
                assert!(
                    (1..=DESCRIPTION_MAX_LENGTH).contains(&description.chars().count()),
                    "case {case}: a published sentence sits within the modelled length, got \
                     {description:?}"
                );
            }
            Sentence::Absent => assert!(
                quota.get("Description").is_none_or(Value::is_null),
                "case {case}: a row whose published text no source states carries none, got \
                 {quota}"
            ),
            // A sentence this catalog renders rather than cites is asserted by nothing here.
            Sentence::Unpinned => {}
        }
        match row.period {
            Some((value, unit)) => assert_eq!(
                quota["Period"],
                json!({"PeriodValue": value, "PeriodUnit": unit}),
                "case {case}: expected the window AWS publishes the quota over, got {quota}"
            ),
            None => assert!(
                quota.get("Period").is_none_or(Value::is_null),
                "case {case}: a quota AWS publishes no window for reports none, got {quota}"
            ),
        }
        match row.metric {
            Some((metric_name, service, resource, usage_type)) => assert_eq!(
                (
                    quota["UsageMetric"]["MetricNamespace"].as_str(),
                    quota["UsageMetric"]["MetricName"].as_str(),
                    quota["UsageMetric"]["MetricDimensions"]["Service"].as_str(),
                    quota["UsageMetric"]["MetricDimensions"]["Resource"].as_str(),
                    quota["UsageMetric"]["MetricDimensions"]["Type"].as_str(),
                ),
                (
                    Some("AWS/Usage"),
                    Some(metric_name),
                    Some(service),
                    Some(resource),
                    Some(usage_type),
                ),
                "case {case}: expected the series the quota's usage is published in, got {quota}"
            ),
            None => assert!(
                quota.get("UsageMetric").is_none_or(Value::is_null),
                "case {case}: a quota CloudWatch publishes no usage for reports no metric, got \
                 {quota}"
            ),
        }
        match row.context_scope_type {
            Some(scope_type) => assert_eq!(
                (
                    quota["QuotaContext"]["ContextScope"].as_str(),
                    quota["QuotaContext"]["ContextScopeType"].as_str(),
                ),
                (Some("RESOURCE"), Some(scope_type)),
                "case {case}: a quota counted on a resource plane names that plane on every \
                 record of it, got {quota}"
            ),
            None => assert!(
                quota.get("QuotaContext").is_none_or(Value::is_null),
                "case {case}: a quota managed for the account reports no context, got {quota}"
            ),
        }

        // The listing carries exactly the record the single read returned.
        let listed = &catalogs[row.service_code];
        assert!(
            listed.contains(&quota),
            "case {case}: the listing must carry the record the single read returned, got \
             {listed:?}"
        );
    }
}

/// RULE: a code a service publishes resolves to ONE row of that service's catalog — so each
/// of these codes is listed exactly once, and no two rows of a catalog share a `QuotaName`
/// (a name appearing twice would mean one row publishes another quota's identity).
#[tokio::test]
async fn a_published_code_resolves_to_one_row_of_its_catalog() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalogs = catalogs(&caller).await;

    for (service_code, listed) in &catalogs {
        let mut by_name: BTreeMap<&str, &str> = BTreeMap::new();
        for quota in listed {
            let name = quota["QuotaName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {service_code}: a row without a name: {quota}"));
            let code = quota["QuotaCode"]
                .as_str()
                .unwrap_or_else(|| panic!("case {service_code}: a row without a code: {quota}"));
            if let Some(first) = by_name.insert(name, code) {
                panic!(
                    "case {service_code}/{code}: a published name belongs to one quota, got \
                     {name:?} under {code} and under {first}"
                );
            }
        }
    }

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let matching = catalogs[row.service_code]
            .iter()
            .filter(|quota| quota["QuotaCode"] == json!(row.quota_code))
            .count();
        assert_eq!(
            matching, 1,
            "case {case}: expected the published code to resolve to exactly one row, got \
             {matching}"
        );
    }
}

/// RULE: `Adjustable` is backed by the write path — a quota published as a hard limit
/// refuses an increase request, an adjustable one takes it, at a value above the one in
/// force.
#[tokio::test]
async fn adjustability_decides_whether_an_increase_is_accepted() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let desired = row.value * 2.0;
        let body = json!({
            "ServiceCode": row.service_code,
            "QuotaCode": row.quota_code,
            "DesiredValue": desired,
        });

        if row.adjustable && row.context_scope_type.is_none() {
            let accepted = caller.ok("RequestServiceQuotaIncrease", body).await;
            let requested = &accepted["RequestedQuota"];
            assert_eq!(
                (
                    requested["QuotaCode"].as_str(),
                    requested["DesiredValue"].as_f64(),
                ),
                (Some(row.quota_code), Some(desired)),
                "case {case}: an adjustable quota takes the increase it published room for, got \
                 {accepted}"
            );
            continue;
        }
        if row.adjustable {
            // A quota counted on a resource plane is pinned by `resource_quota_context.rs`
            // for the levels an increase may be asked for at; the account-plane write path
            // is not this row's rule.
            continue;
        }

        let (status, error) = caller.refused("RequestServiceQuotaIncrease", body).await;
        assert_eq!(
            (status, error.as_str()),
            (400, "IllegalArgumentException"),
            "case {case}: a quota AWS publishes as not adjustable refuses an increase"
        );
    }
}
