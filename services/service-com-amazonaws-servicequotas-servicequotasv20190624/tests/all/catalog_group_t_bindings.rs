// SPDX-License-Identifier: CC0-1.0

//! The row a default-quota catalog publishes under a `QuotaCode` is THAT code's own quota:
//! it carries the `QuotaName`, `Value`, `Unit`, `Adjustable`, `Period`, `UsageMetric` and
//! `Description` the service publishes under that code, and every code the service publishes
//! answers a row.
//!
//! The rule is a property of the catalog, not of one service code, so it is asserted here
//! over the eight catalogs this suite covers (`application-signals`, `cassandra`, `chime`,
//! `cloudtrail`, `codedeploy`, `codepipeline`, `monitoring` and `quicksight`):
//!
//! * BINDING — each pinned code reports its own quota's facts, through
//!   `ListAWSDefaultServiceQuotas` and through the single `GetAWSDefaultServiceQuota` read
//!   alike, at every endpoint the catalog is published at.
//! * IDENTITY — within one catalog a code carries ONE quota and a quota is published under
//!   ONE code, so a plane whose code a sourced binding took answers that code no longer: it
//!   moves to the code the service publishes it under, or (where no source states which code
//!   that is) is published under no row at all.
//! * ADJUSTABILITY — the flag is the client-visible consequence of the row, so an increase
//!   request is accepted for an adjustable row and refused for a row published as a hard
//!   limit.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! of the eight service codes, which states which quota each `QuotaCode` publishes and the
//! members published under it, as `src/state/quota_rows/<code>.rs` carries them. A published
//! member no source available here states is a choice of this catalog rather than a published
//! fact, so a row leaves it out of the pinning ([`Row::value`], [`Row::unit`] and
//! [`Row::description`] are `None` for such a member) and nothing is asserted about it.
//!
//! The table spans what the rule generalises over rather than one recording's row: eight
//! service codes; per-API request rates and per-API throttles beside counted planes, measured
//! sizes, character counts and a span in hours; `None` beside `Bytes`, `Kilobytes`,
//! `Megabytes`, `Gigabytes` and `Terabytes` units; adjustable rows beside hard limits; limits
//! from 1 to 396 000; the one-second window beside a one-MINUTE throttle window, a
//! FIVE-MINUTE resource-count window and rows with no window at all; rows metered by a
//! `CallCount`, by a `ResourceCount` and by nothing; and rows no issue reported wrong (the
//! table-level Keyspaces throughput, the `CreateTrail` throttle and the `GetMetricData` rate),
//! so the rule is asserted past the cited cases.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `call_count`, `resource_count`) is the one `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, resource_count, Client,
    Metric,
};

/// The eight catalogs this suite covers.
const SERVICE_CODES: &[&str] = &[
    "application-signals",
    "cassandra",
    "chime",
    "cloudtrail",
    "codedeploy",
    "codepipeline",
    "monitoring",
    "quicksight",
];

/// The `AWS/Usage` display names the metered rows of these catalogs are published under.
const APPLICATION_SIGNALS_USAGE: &str = "CloudWatch Application Signals";
const CLOUDTRAIL_USAGE: &str = "CloudTrail";
const CLOUDWATCH_USAGE: &str = "CloudWatch";

/// The sentence CloudTrail publishes on every row of its per-SECOND throttle class.
const CLOUDTRAIL_THROTTLE: &str =
    "The maximum number of operation requests you can make per second without being throttled.";

/// The same sentence over the one window CloudTrail publishes a throttle per MINUTE on.
const CLOUDTRAIL_MINUTE_THROTTLE: &str =
    "The maximum number of operation requests you can make per minute without being throttled.";

/// The sentence Amazon CloudWatch Application Signals words a per-API request-rate row with.
macro_rules! application_signals_rate {
    ($api:literal) => {
        concat!(
            "The maximum number of ",
            $api,
            " requests you can make per second in this Region."
        )
    };
}

/// The sentence Amazon CloudWatch words a per-API request-rate row with.
macro_rules! cloudwatch_rate {
    ($api:literal) => {
        concat!(
            "The maximum number of ",
            $api,
            " requests that you can make, per second, in this account in the current region."
        )
    };
}

/// One published row: the code, and the facts the service publishes under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    /// The published `Value`, where a source available here states it; `None` for a row whose
    /// quota is sourced but whose limit is not.
    value: Option<f64>,
    /// The published `Unit`, where a source available here states it.
    unit: Option<&'static str>,
    adjustable: bool,
    /// The published `Description`, where a source available here states it; `None` for a row
    /// the catalog words in its service's own voice.
    description: Option<&'static str>,
    /// `(PeriodValue, PeriodUnit)`, for a row published over a window.
    period: Option<(i32, &'static str)>,
    /// The `AWS/Usage` series the row is metered by, where it publishes one.
    metric: Option<Metric>,
}

/// The rows this suite pins, service by service.
fn rows() -> Vec<Row> {
    vec![
        // application-signals — the per-API request-rate class: the row names the operation
        // it throttles, carries that operation's call-count series and the one-second window,
        // and publishes its own rate. Two of these rates are ten a second and one is five, so
        // no row's figure can be a class-wide default.
        Row {
            service_code: "application-signals",
            quota_code: "L-2C8EDAF0",
            quota_name: "Rate of PutGroupingConfiguration requests",
            value: Some(10.0),
            unit: Some("None"),
            adjustable: true,
            description: Some(application_signals_rate!("PutGroupingConfiguration")),
            period: Some((1, "SECOND")),
            metric: Some(call_count(
                APPLICATION_SIGNALS_USAGE,
                "PutGroupingConfiguration",
            )),
        },
        Row {
            service_code: "application-signals",
            quota_code: "L-CD5EC149",
            quota_name: "Rate of ListServiceOperations requests",
            value: Some(10.0),
            unit: Some("None"),
            adjustable: true,
            description: Some(application_signals_rate!("ListServiceOperations")),
            period: Some((1, "SECOND")),
            metric: Some(call_count(
                APPLICATION_SIGNALS_USAGE,
                "ListServiceOperations",
            )),
        },
        Row {
            service_code: "application-signals",
            quota_code: "L-7A9D456C",
            quota_name: "Rate of UntagResource requests",
            value: Some(5.0),
            unit: Some("None"),
            adjustable: true,
            description: Some(application_signals_rate!("UntagResource")),
            period: Some((1, "SECOND")),
            metric: Some(call_count(APPLICATION_SIGNALS_USAGE, "UntagResource")),
        },
        Row {
            service_code: "application-signals",
            quota_code: "L-C48E6360",
            quota_name: "Rate of BatchGetServiceLevelObjectiveBudgetReport requests",
            value: Some(10.0),
            unit: Some("None"),
            adjustable: true,
            description: Some(application_signals_rate!(
                "BatchGetServiceLevelObjectiveBudgetReport"
            )),
            period: Some((1, "SECOND")),
            metric: Some(call_count(
                APPLICATION_SIGNALS_USAGE,
                "BatchGetServiceLevelObjectiveBudgetReport",
            )),
        },
        // cassandra — a concurrency count, a source size in TERABYTES and a key size in
        // BYTES whose sentence carries the metadata-overhead clause and the service's
        // quotas-page reference, beside a THROUGHPUT row this issue never cited.
        Row {
            service_code: "cassandra",
            quota_code: "L-F41E662B",
            quota_name: "Max concurrent table restores using Point-in-time Recovery (PITR)",
            value: Some(4.0),
            unit: Some("None"),
            adjustable: true,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "cassandra",
            quota_code: "L-50DCCF0B",
            quota_name: "Max total import source size from Amazon S3",
            value: Some(15.0),
            unit: Some("Terabytes"),
            adjustable: true,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "cassandra",
            quota_code: "L-324B5396",
            quota_name: "Max partition key size",
            value: Some(2048.0),
            unit: Some("Bytes"),
            adjustable: false,
            description: Some(
                "The maximum size of the compound partition key. Up to 3 bytes of \
                 additional storage are added to the raw size of each column included in the \
                 partition key for \
                 metadata. For more information, see \
                 https://docs.aws.amazon.com/keyspaces/latest/devguide/quotas.html",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "cassandra",
            quota_code: "L-7F2EAE05",
            quota_name: "Max amount of data restored using add Region operations",
            value: Some(10.0),
            unit: Some("Terabytes"),
            adjustable: true,
            description: Some(
                "The maximum size of data that can be concurrently restored by add Region \
                 operations.",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "cassandra",
            quota_code: "L-17766544",
            quota_name: "Table-level read throughput quota",
            value: Some(40_000.0),
            unit: Some("None"),
            adjustable: true,
            description: Some(
                "The maximum read throughput (RCUs & RRUs per second) that can be allocated to \
                 a table in the region. For more information, see \
                 https://docs.aws.amazon.com/keyspaces/latest/devguide/quotas.html",
            ),
            period: None,
            metric: None,
        },
        // chime — the meetings plane's steady API RATE beside the BURST allowance of another
        // of its operations: two rows of two classes, each worded with its own class's
        // sentence, and the Voice Connectors of ONE group with the sentence AWS publishes.
        Row {
            service_code: "chime",
            quota_code: "L-48F4CA7A",
            quota_name: "Amazon Chime SDK meetings - DeleteMeeting API rate in requests per second",
            value: Some(10.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(
                "The maximum rate of DeleteMeeting requests that you can send in this account \
                 in the current Region.",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "chime",
            quota_code: "L-674630CB",
            quota_name: "Amazon Chime SDK meetings - UpdateAttendeeCapabilities API burst rate in \
                         requests per second",
            value: Some(20.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(
                "The maximum number of additional UpdateAttendeeCapabilities requests that you \
                 can send in one burst in this account in the current Region.",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "chime",
            quota_code: "L-FA2B043C",
            quota_name: "Amazon Chime SDK SIP trunking and voice - Voice Connectors per Voice \
                         Connector group",
            value: None,
            unit: Some("None"),
            adjustable: true,
            description: Some(
                "The maximum number of Voice Connectors you can have in any Voice Connector \
                 group",
            ),
            period: None,
            metric: None,
        },
        // cloudtrail — the per-API throttles, each naming its own API in its `QuotaName` AND
        // in its metric's `Resource` dimension, so a row bound to a neighbour's code would
        // disagree with the code twice over; the lowest per-second rate of the class; the one
        // throttle published per MINUTE; and a throttle this issue never cited.
        Row {
            service_code: "cloudtrail",
            quota_code: "L-6826A2E9",
            quota_name: "Transactions per second (TPS) for the LookupEvents API",
            value: Some(2.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(CLOUDTRAIL_THROTTLE),
            period: Some((1, "SECOND")),
            metric: Some(call_count(CLOUDTRAIL_USAGE, "LookupEvents")),
        },
        Row {
            service_code: "cloudtrail",
            quota_code: "L-E2417ECC",
            quota_name: "Transactions per second (TPS) for the GetInsightSelectors API",
            value: Some(10.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(CLOUDTRAIL_THROTTLE),
            period: Some((1, "SECOND")),
            metric: Some(call_count(CLOUDTRAIL_USAGE, "GetInsightSelectors")),
        },
        Row {
            service_code: "cloudtrail",
            quota_code: "L-AFFDFD7B",
            quota_name: "Transactions per second (TPS) for the ListImports API",
            value: Some(10.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(CLOUDTRAIL_THROTTLE),
            period: Some((1, "SECOND")),
            metric: Some(call_count(CLOUDTRAIL_USAGE, "ListImports")),
        },
        Row {
            service_code: "cloudtrail",
            quota_code: "L-CA6CC904",
            quota_name: "Transactions per minute (TPM) for the GenerateQuery API",
            value: Some(4.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(CLOUDTRAIL_MINUTE_THROTTLE),
            period: Some((1, "MINUTE")),
            metric: Some(call_count(CLOUDTRAIL_USAGE, "GenerateQuery")),
        },
        Row {
            service_code: "cloudtrail",
            quota_code: "L-C9DC023A",
            quota_name: "Transactions per second (TPS) for the CreateTrail API",
            value: Some(1.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(CLOUDTRAIL_THROTTLE),
            period: Some((1, "SECOND")),
            metric: Some(call_count(CLOUDTRAIL_USAGE, "CreateTrail")),
        },
        // codedeploy — the tag KEY and tag VALUE sizes, two character counts of one pair
        // published at different limits; a span counted in HOURS; and a count of one.
        Row {
            service_code: "codedeploy",
            quota_code: "L-B2AEFF5A",
            quota_name: "Size of tag value",
            value: Some(256.0),
            unit: Some("None"),
            adjustable: false,
            description: Some("Maximum number of characters in a tag value"),
            period: None,
            metric: None,
        },
        Row {
            service_code: "codedeploy",
            quota_code: "L-696A9A65",
            quota_name: "Size of tag key",
            value: Some(128.0),
            unit: Some("None"),
            adjustable: false,
            description: Some("Maximum number of characters in a tag key"),
            period: None,
            metric: None,
        },
        Row {
            service_code: "codedeploy",
            quota_code: "L-A58C473C",
            quota_name: "Hours between the completion of a deployment and the termination of \
                         the original instances during an EC2/On-Premises blue/green \
                         deployment",
            value: Some(48.0),
            unit: Some("None"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "codedeploy",
            quota_code: "L-0CB3C26F",
            quota_name: "Number of deployment groups that can be associated with an Amazon ECS \
                         service",
            value: Some(1.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(
                "Maximum number of deployment groups that can be associated with an Amazon ECS \
                 service",
            ),
            period: None,
            metric: None,
        },
        Row {
            service_code: "codedeploy",
            quota_code: "L-B0CB7B38",
            quota_name: "GitHub connection tokens per account",
            value: Some(25.0),
            unit: Some("None"),
            adjustable: false,
            description: Some("Maximum number of GitHub connection tokens for a single AWS \
                               account"),
            period: None,
            metric: None,
        },
        // codepipeline — three measured sizes of one service published in three different
        // UNITS at three different limits: the unit of measurement is a published fact of the
        // row, so a size served in a neighbour's unit states a limit the client cannot use.
        Row {
            service_code: "codepipeline",
            quota_code: "L-1E23CE75",
            quota_name: "Total AWS CodeCommit or GitHub source artifact size",
            value: Some(1.0),
            unit: Some("Gigabytes"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "codepipeline",
            quota_code: "L-DCBA35EE",
            quota_name: "Total image definitions JSON file size",
            value: Some(100.0),
            unit: Some("Kilobytes"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "codepipeline",
            quota_code: "L-F8F56C9F",
            quota_name: "Total JSON object size for Parameter Overrides",
            value: Some(1.0),
            unit: Some("Kilobytes"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
        // monitoring — two rate rows of the same plane at their own rates and their own
        // adjustability, the datapoint ceiling of one request, the alarm-mute-rule COUNT with
        // the five-minute window its counts are published over, and a rate this issue never
        // cited.
        Row {
            service_code: "monitoring",
            quota_code: "L-9FFA42D2",
            quota_name: "Rate of PutInsightRule requests",
            value: Some(5.0),
            unit: Some("None"),
            adjustable: false,
            description: Some(
                "The maximum number of PutInsightRule requests you can make, per second in \
                 this account.",
            ),
            period: Some((1, "SECOND")),
            metric: Some(call_count(CLOUDWATCH_USAGE, "PutInsightRule")),
        },
        Row {
            service_code: "monitoring",
            quota_code: "L-5E141212",
            quota_name: "Rate of GetMetricData requests",
            value: Some(500.0),
            unit: Some("None"),
            adjustable: true,
            description: Some(cloudwatch_rate!("GetMetricData")),
            period: Some((1, "SECOND")),
            metric: Some(call_count(CLOUDWATCH_USAGE, "GetMetricData")),
        },
        Row {
            service_code: "monitoring",
            quota_code: "L-A4883EA4",
            quota_name: "Rate of Metrics Insights usage in GetMetricData",
            value: Some(10.0),
            unit: Some("None"),
            adjustable: false,
            description: None,
            period: Some((1, "SECOND")),
            metric: None,
        },
        Row {
            service_code: "monitoring",
            quota_code: "L-C1B4557E",
            quota_name: "Rate of GetMetricData datapoints for metrics older than three hours",
            value: Some(396_000.0),
            unit: Some("None"),
            adjustable: false,
            description: None,
            period: Some((1, "SECOND")),
            metric: None,
        },
        Row {
            service_code: "monitoring",
            quota_code: "L-6411EBD9",
            quota_name: "Number of Alarm Mute Rules",
            value: Some(2000.0),
            unit: Some("None"),
            adjustable: false,
            description: None,
            period: Some((5, "MINUTE")),
            metric: Some(resource_count(CLOUDWATCH_USAGE, "AlarmMuteRule")),
        },
        // quicksight — a count of three, a count of five and a size measured in MEGABYTES,
        // each under its own code.
        Row {
            service_code: "quicksight",
            quota_code: "L-FF353768",
            quota_name: "Maximum active sessions per user",
            value: Some(3.0),
            unit: Some("None"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "quicksight",
            quota_code: "L-04458D9F",
            quota_name: "Maximum applicable groups per approval policy",
            value: Some(5.0),
            unit: Some("None"),
            adjustable: true,
            description: None,
            period: None,
            metric: None,
        },
        Row {
            service_code: "quicksight",
            quota_code: "L-F73CB479",
            quota_name: "Maximum skill size",
            value: Some(6.0),
            unit: Some("Megabytes"),
            adjustable: false,
            description: None,
            period: None,
            metric: None,
        },
    ]
}

/// The planes a sourced binding took to another code, with the code they left: the row a
/// client reads there is the quota the service publishes under it, never the displaced plane.
///
/// SOURCE: none for the displaced plane's own code — that is why it is published under no row
/// or under the code the binding vacated. What is asserted is that the code it LEFT no longer
/// answers it.
const DISPLACED: &[(&str, &str, &str)] = &[
    (
        "cassandra",
        "L-F41E662B",
        "Max number of simultaneous CQL connections",
    ),
    ("cassandra", "L-50DCCF0B", "Max static data per logical partition"),
    (
        "cloudtrail",
        "L-6826A2E9",
        "Concurrent queries",
    ),
    (
        "cloudtrail",
        "L-E2417ECC",
        "Transactions per second (TPS) for the StopImport API",
    ),
    ("codedeploy", "L-0CB3C26F", "Applications in an AWS account"),
    (
        "codedeploy",
        "L-B2AEFF5A",
        "Hours original instances are kept after a blue/green deployment",
    ),
    (
        "codepipeline",
        "L-1E23CE75",
        "Maximum size of a pipeline structure",
    ),
    ("codepipeline", "L-DCBA35EE", "Total action types"),
];

/// Every catalog this suite covers, each indexed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(*service_code, default_quotas_by_code(caller, service_code).await);
    }
    catalogs
}

/// The members of `record` a pinned row states a published value for, as one comparable value.
fn facts(record: &Value, row: &Row) -> Value {
    let mut facts = json!({
        "QuotaName": record["QuotaName"],
        "Adjustable": record["Adjustable"],
        "GlobalQuota": record["GlobalQuota"],
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
    });
    if row.unit.is_some() {
        facts["Unit"] = record["Unit"].clone();
    }
    if row.value.is_some() {
        facts["Value"] = record["Value"].clone();
    }
    if row.description.is_some() {
        facts["Description"] = record
            .get("Description")
            .cloned()
            .unwrap_or(Value::Null);
    }
    facts
}

/// What those members must read for `row`.
fn expected_facts(row: &Row) -> Value {
    let mut facts = json!({
        "QuotaName": row.quota_name,
        "Adjustable": row.adjustable,
        // Every quota of these catalogs is published per Region, never account-wide.
        "GlobalQuota": false,
        "Period": row.period.map_or(Value::Null, |(value, unit)| json!({
            "PeriodValue": value,
            "PeriodUnit": unit,
        })),
        "UsageMetric": row
            .metric
            .as_ref()
            .map_or(Value::Null, |metric| metric.published()),
    });
    if let Some(unit) = row.unit {
        facts["Unit"] = json!(unit);
    }
    if let Some(value) = row.value {
        facts["Value"] = json!(value);
    }
    if let Some(description) = row.description {
        facts["Description"] = json!(description);
    }
    facts
}

/// A code the service publishes resolves to its OWN quota's row, in the listing and in the
/// single read alike, at every endpoint the catalog is published at.
#[tokio::test]
async fn a_published_code_resolves_to_its_own_quota() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region and only the ARN's Region
    // segment may differ between them.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let catalogs = catalogs(&caller).await;

        for row in &rows() {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let wanted = expected_facts(row);

            let listed = catalogs[row.service_code].get(row.quota_code).unwrap_or_else(|| {
                panic!(
                    "case {case}: a code this service publishes resolves to a row, got none \
                     among {:?}",
                    catalogs[row.service_code].keys().collect::<Vec<_>>()
                )
            });
            assert_eq!(
                facts(listed, row),
                wanted,
                "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
            );
            assert_eq!(
                listed["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{}/{}",
                    row.service_code, row.quota_code
                )),
                "case {case}: an AWS default quota's ARN names the Region, the service code \
                 and the quota code, got {listed}"
            );

            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                facts(&single, row),
                wanted,
                "case {case} in GetAWSDefaultServiceQuota: expected {wanted}, got {single}"
            );
        }
    }
}

/// One code carries one quota and one quota is published under one code: a plane a sourced
/// binding moved answers its old code no longer, and no catalog publishes a name twice.
#[tokio::test]
async fn a_displaced_plane_leaves_the_code_it_moved_off() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");
    let catalogs = catalogs(&caller).await;

    for (service_code, quota_code, displaced) in DISPLACED {
        let case = format!("{service_code}/{quota_code}");
        let row = catalogs[service_code]
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the published catalog must carry this code"));
        assert_ne!(
            row["QuotaName"].as_str(),
            Some(*displaced),
            "case {case}: expected the quota this service publishes under this code rather \
             than the displaced {displaced:?}, got {row}"
        );
    }

    for service_code in SERVICE_CODES {
        for (code, quota) in &catalogs[service_code] {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            let carriers = codes_publishing(&catalogs[service_code], name);
            assert_eq!(
                carriers,
                vec![code],
                "case {service_code} {name:?}: one quota is published under one code, got \
                 {carriers:?}"
            );
        }
    }
}

/// `Adjustable` is the client-visible consequence of a row: an adjustable quota records an
/// increase for its own code, a row published as a hard limit refuses one.
#[tokio::test]
async fn adjustability_governs_whether_an_increase_is_accepted() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");
    let catalogs = catalogs(&caller).await;

    for row in &rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let served = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| panic!("case {case}: the published catalog must carry this code"));
        // Above the value in force, so the refusal under test is the adjustability one rather
        // than the "not above the value in force" one.
        let desired = served["Value"].as_f64().unwrap_or(1.0) * 2.0;
        let request = json!({
            "ServiceCode": row.service_code,
            "QuotaCode": row.quota_code,
            "DesiredValue": desired,
        });

        if row.adjustable {
            let recorded = caller.ok("RequestServiceQuotaIncrease", request).await
                ["RequestedQuota"]
                .clone();
            assert_eq!(
                (
                    recorded["QuotaCode"].clone(),
                    recorded["DesiredValue"].clone()
                ),
                (json!(row.quota_code), json!(desired)),
                "case {case}: an adjustable quota records the increase for its own code, got \
                 {recorded}"
            );
        } else {
            let (status, error) = caller.refused("RequestServiceQuotaIncrease", request).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota published as a hard limit refuses an increase"
            );
        }
    }
}

/// A guard on the TABLE rather than on the emulator: it must span the class the rule is
/// about, or the assertions over it would be one shape of row repeated. It fails only if a
/// later edit narrows the table.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();

    let services: BTreeSet<&str> = rows.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let units: BTreeSet<Option<&str>> = rows.iter().map(|row| row.unit).collect();
    assert!(
        units.len() >= 5,
        "expected the table to span the units a measured plane is published in, got {units:?}"
    );

    let windows: BTreeSet<Option<(i32, &str)>> = rows.iter().map(|row| row.period).collect();
    assert!(
        windows.len() >= 4,
        "expected the table to span the one-second window, the one-minute throttle window, \
         the five-minute count window and no window at all, got {windows:?}"
    );

    let statistics: BTreeSet<&str> = rows
        .iter()
        .filter_map(|row| row.metric.as_ref().map(|metric| metric.metric_name))
        .collect();
    assert!(
        statistics.contains("CallCount")
            && statistics.contains("ResourceCount")
            && rows.iter().any(|row| row.metric.is_none()),
        "expected the table to span the series a row is metered by, got {statistics:?}"
    );

    assert!(
        rows.iter().any(|row| row.adjustable) && rows.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let limits: BTreeSet<u64> = rows
        .iter()
        .filter_map(|row| row.value.map(|value| value as u64))
        .collect();
    assert!(
        limits.len() >= 10 && limits.contains(&1) && limits.contains(&396_000),
        "expected the table to span the magnitudes a published limit takes, got {limits:?}"
    );
}
