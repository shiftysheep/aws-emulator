// SPDX-License-Identifier: CC0-1.0

//! WHICH quota seven default-quota catalogs publish under the codes a recorded listing binds,
//! and that no row's members belong to a neighbouring quota.
//!
//! THE RULE: `QuotaCode` is the identity a client resolves a limit by — it is the only key
//! `GetAWSDefaultServiceQuota`, `GetServiceQuota`, `RequestServiceQuotaIncrease` and
//! `ListRequestedServiceQuotaChangeHistoryByQuota` take — so every member of the row published
//! under a code (`QuotaName`, `Description`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`,
//! `Period`, `UsageMetric`) is a member of the quota that code names, never of the quota
//! published beside it. A plane a sourced binding displaces answers the code that binding
//! vacated, or no code at all.
//!
//! The table spans what a shifted binding gets wrong rather than repeating one row: seven
//! catalogs; a measured size in BYTES and in MEGABYTES beside bare counts; a throughput plane
//! published at tens of thousands beside a ceiling of twelve and a half million and a rate of
//! one a second; the per-API call-count class over its one-second window; a counted plane
//! metered by a RESOURCE count over the five-minute window those counts are reported on; and
//! rows published with no window and no usage series at all. Each row is read through BOTH
//! listings and the code-keyed single read, because the code is what a client acts on.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `served_facts`) is the one `quota_workflow.rs` owns.

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, Client, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The `AWS/Usage` display names the metered rows below are published under.
const CLOUDTRAIL_USAGE_SERVICE: &str = "CloudTrail";
const WORKSPACES_USAGE_SERVICE: &str = "WorkSpaces";

/// Every service code this suite reads a catalog of.
const SERVICE_CODES: &[&str] = &[
    "cassandra",
    "cloudtrail",
    "codedeploy",
    "codepipeline",
    "sns",
    "wafv2",
    "workspaces",
];

/// The rows these catalogs publish under the codes a recorded listing binds.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` responses of the seven service codes
/// above, which state WHICH quota each code below names and the members it publishes for it.
/// A member no source states is left out of the pinned row (`Description` through
/// [`crate::quota_workflow::RowSentence::Unpublished`]), so nothing here asserts a text this
/// emulator worded itself.
fn bound_rows() -> Vec<PublishedRow> {
    vec![
        // cassandra — the ACCOUNT-level write throughput of PROVISIONED tables: its own name
        // states the capacity mode, its sentence the AGGREGATE capacity units allocated for
        // the account, and its limit is twice the table-level plane published beside it.
        published_row(
            "cassandra",
            "L-2C5B14BD",
            "Account-level write throughput quota (Provisioned mode)",
            80_000.0,
        )
        .describe(
            "The maximum number of aggregate write capacity units (WCUs) allocated for the \
             account per region; applicable only for tables in provisioned read/write capacity \
             mode. For more information, see \
             https://docs.aws.amazon.com/keyspaces/latest/devguide/quotas.html",
        ),
        // cassandra — a size measured in BYTES, published as fixed, whose sentence words the
        // plane as the COMPOUND partition key and names the metadata overhead of each column
        // INCLUDED IN it.
        published_row("cassandra", "L-324B5396", "Max partition key size", 2048.0)
            .unit("Bytes")
            .fixed()
            .describe(
                "The maximum size of the compound partition key. Up to 3 bytes of additional \
                 storage are added to the raw size of each column included in the partition key \
                 for metadata. For more information, see \
                 https://docs.aws.amazon.com/keyspaces/latest/devguide/quotas.html",
            ),
        // cassandra — a size in MEGABYTES whose sentence closes with the quotas-page reference
        // in the service's DETAIL voice rather than its more-information one.
        published_row(
            "cassandra",
            "L-5823D982",
            "Max static data per logical partition",
            1.0,
        )
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum aggregate size of static data in a logical partition. For details see \
             https://docs.aws.amazon.com/keyspaces/latest/devguide/quotas.html",
        ),
        // cassandra — a concurrency count whose sentence states the figure in itself, counts
        // the plane PER SUBSCRIBER and closes with no full stop.
        published_row(
            "cassandra",
            "L-F41E662B",
            "Max concurrent table restores using Point-in-time Recovery (PITR)",
            4.0,
        )
        .describe(
            "The maximum number of concurrent table restores using PITR per subscriber is 4",
        ),
        // cloudtrail — the per-API throttle class: the API the code names appears in the row's
        // name AND in the `Resource` dimension of its call count, over the one-second window.
        published_row(
            "cloudtrail",
            "L-7A3F9D4B",
            "Transactions per second (TPS) for the GetChannel API",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE_SERVICE, "GetChannel"))
        .describe(
            "The maximum number of operation requests you can make per second without being \
             throttled.",
        ),
        published_row(
            "cloudtrail",
            "L-AD66B35A",
            "Transactions per second (TPS) for the ListTags API",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE_SERVICE, "ListTags"))
        .describe(
            "The maximum number of operation requests you can make per second without being \
             throttled.",
        ),
        // The same class at the ONE transaction a second this service publishes its plane
        // WRITES at: the limit is the code's, not the class's.
        published_row(
            "cloudtrail",
            "L-8719FDD4",
            "Transactions per second (TPS) for the PutInsightSelectors API",
            1.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE_SERVICE, "PutInsightSelectors"))
        .describe(
            "The maximum number of operation requests you can make per second without being \
             throttled.",
        ),
        // cloudtrail — a COUNTED plane under a code the catalog used to serve an API throttle
        // under: a resource count over the five-minute window, never a call count over one
        // second, with the sentence that states which channels the quota takes in.
        published_row("cloudtrail", "L-422D51DD", "Channels", 25.0)
            .fixed()
            .period(5, "MINUTE")
            .metered(resource_count(CLOUDTRAIL_USAGE_SERVICE, "Channel"))
            .describe(
                "This quota applies to channels used for CloudTrail Lake integrations with \
                 event sources outside of AWS, and does not apply to service-linked channels.",
            ),
        // codedeploy — a SPAN published as a plain count, whose sentence sets the figure out
        // as the traffic-shift window plus an hour for each of two lifecycle hooks.
        published_row(
            "codedeploy",
            "L-604B54B8",
            "AWS Lambda deployment run in hours",
            50.0,
        )
        .fixed()
        .describe(
            "Maximum number of hours an AWS Lambda deployment can run (48 hours for the maximum \
             time between the first and last traffic shift plus one hour for each of two \
             possible lifecycle hooks)",
        ),
        // codedeploy — a count of a deployment group's Auto Scaling groups, named without the
        // `Amazon EC2` its sentence carries.
        published_row(
            "codedeploy",
            "L-6DACB4EE",
            "Auto Scaling groups in a deployment group",
            10.0,
        )
        .describe("Maximum number of Amazon EC2 Auto Scaling groups in a deployment group"),
        // codedeploy — the tags of a deployment group, a count of ten under a code the catalog
        // used to serve the Lambda-functions plane under.
        published_row("codedeploy", "L-826E27D8", "Tags in a deployment group", 10.0)
            .fixed()
            .describe("Maximum number of tags in a deployment group"),
        // codedeploy — the account's concurrent deployments, at the figure the listing states
        // for this code rather than the one the plane carried under the code it moved off.
        published_row(
            "codedeploy",
            "L-AB125F0B",
            "Concurrent deployments per account",
            1300.0,
        ),
        // codedeploy — the application plane of a Region, whose sentence opens with the
        // article and counts the plane as `with an AWS account in a single region`.
        published_row(
            "codedeploy",
            "L-3F19B6A5",
            "Applications associated per account per region",
            1000.0,
        )
        .describe(
            "The maximum number of applications associated with an AWS account in a single \
             region",
        ),
        // codepipeline — the AWS Lambda action timeout, the one row of its class AWS words
        // with no commas round the unit.
        published_row(
            "codepipeline",
            "L-912817AD",
            "AWS Lambda action timeout",
            24.0,
        )
        .describe("The length of time in hours before an AWS Lambda invoke action times out"),
        // The same class at three DAYS: a span published as a plain count, so the unit is in
        // the sentence rather than in `Unit`.
        published_row(
            "codepipeline",
            "L-447DD651",
            "AWS CloudFormation action timeout",
            3.0,
        )
        .describe(
            "The length of time, in days, before an AWS CloudFormation deployment action times \
             out",
        ),
        // codepipeline — the execution-history span, counted in previous MONTHS.
        published_row(
            "codepipeline",
            "L-31A751EC",
            "Total period for execution history",
            12.0,
        )
        .fixed()
        .describe(
            "The maximum number of previous months for which pipeline execution history \
             information can be viewed",
        ),
        // codepipeline — a length counted in characters, whose sentence states what is
        // ALLOWED IN the configuration key.
        published_row(
            "codepipeline",
            "L-182AE5D8",
            "Action configuration key length",
            50.0,
        )
        .fixed()
        .describe("The maximum number of characters allowed in an action configuration key"),
        published_row(
            "codepipeline",
            "L-6F95DA01",
            "Action configuration value length",
            1000.0,
        )
        .fixed()
        .describe("The maximum number of characters allowed in an action configuration value"),
        // sns — the per-API transaction-rate class, which names the action in the row's name,
        // its sentence and the `Resource` dimension of its call count.
        published_row(
            "sns",
            "L-21C7FFA6",
            "ListSubscriptions Transactions per Second",
            30.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count("SNS", "ListSubscriptions"))
        .describe(
            "The maximum number of times the ListSubscriptions action can be called per second.",
        ),
        // The same class under a code the catalog used to serve a COUNTED plane under: the
        // window and the call count are published rather than dropped.
        published_row(
            "sns",
            "L-A30AD1BE",
            "UntagResource Transactions per Second",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count("SNS", "UntagResource"))
        .describe(
            "The maximum number of times the UntagResource action can be called per second.",
        ),
        // sns — the subscriptions of ONE TOPIC: a counted plane of a topic, so it carries no
        // window and no account-level series, at the ceiling AWS publishes for it.
        published_row("sns", "L-A4340BCD", "Subscriptions per Topic", 12_500_000.0)
            .fixed()
            .describe(
                "The maximum number of subscriptions per topic, including confirmed and pending \
                 subscriptions.",
            ),
        // sns — a rate row whose limit is the code's own, twenty a second rather than thirty.
        published_row(
            "sns",
            "L-9A72FF33",
            "GetSMSAttributes Transactions per Second",
            20.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count("SNS", "GetSMSAttributes"))
        .describe(
            "The maximum number of times the GetSMSAttributes action can be called per second.",
        ),
        // wafv2 — the request rate one regional web ACL may inspect: the window is stated in
        // the quota's own name, so the row is published in `Unit` `None`.
        published_row(
            "wafv2",
            "L-A85235F6",
            "Maximum number of requests per second per web ACL for regional",
            100_000.0,
        )
        .describe("The maximum number of requests per second per web ACL for regional."),
        // wafv2 — a measured size whose unit is likewise in its name.
        published_row(
            "wafv2",
            "L-5E8DF1EF",
            "Maximum number of bytes in a string match (byte match) string in WAF for regional",
            200.0,
        )
        .fixed(),
        // wafv2 — a bare count of one custom RESPONSE definition's headers.
        published_row(
            "wafv2",
            "L-45C90A8A",
            "Maximum number of custom headers for a single custom response definition for \
             regional",
            10.0,
        )
        .fixed(),
        // wafv2 — a sentence that words its plane as the statements ALLOWED WITHIN a rule
        // group or web ACL rather than as a count PER one.
        published_row(
            "wafv2",
            "L-030B54CC",
            "Maximum number of referenced statements per rule group or web ACL in WAF for \
             regional",
            50.0,
        )
        .fixed()
        .describe(
            "The maximum number of referenced statements allowed within a rule group or web ACL \
             for regional.",
        ),
        // workspaces — the DIRECTORIES registered for use with the service: a counted plane of
        // the account, metered by that plane's resource count over the five-minute window.
        published_row("workspaces", "L-EEB759DE", "Directories", 50.0)
            .fixed()
            .period(5, "MINUTE")
            .metered(resource_count(WORKSPACES_USAGE_SERVICE, "Directory"))
            .describe(
                "The maximum number of directories that can be registered for use with Amazon \
                 WorkSpaces in this account in the current Region.",
            ),
        // workspaces — the account's WorkSpaces, the same class at the one a new account
        // starts with.
        published_row("workspaces", "L-34278094", "WorkSpaces", 1.0)
            .period(5, "MINUTE")
            .metered(resource_count(WORKSPACES_USAGE_SERVICE, "WorkSpace"))
            .describe("The maximum number of WorkSpaces in this account in the current Region."),
        // workspaces — a bundle plane whose usage series spells the bundle's size `large` in
        // the lower case CloudWatch publishes the dimension value under.
        published_row(
            "workspaces",
            "L-18F1706C",
            "Graphics.g6f.large WorkSpaces",
            0.0,
        )
        .period(5, "MINUTE")
        .metered(resource_count(
            WORKSPACES_USAGE_SERVICE,
            "GraphicsG6flargeWorkSpace",
        ))
        .describe(
            "The maximum number of Graphics.g6f.large WorkSpaces in this account in the current \
             Region.",
        ),
    ]
}

/// The quota NAMES these catalogs publish under NO code: each is a plane a sourced binding
/// above displaced for which no code was vacated and no source available here states one.
/// Minting a code for one would publish a quota under an identity AWS never assigned it, and
/// leaving it under the code it moved off would answer two quotas with one code.
const UNPUBLISHED: &[(&str, &str)] = &[
    ("cassandra", "Account-level write throughput quota"),
    ("codedeploy", "On-premises instances registered in an AWS account"),
    ("codedeploy", "Amazon ECS services in a deployment group"),
    ("codedeploy", "Lambda functions in a deployment group"),
    ("codepipeline", "Total triggers per pipeline"),
    ("codepipeline", "Total variables per pipeline"),
    ("codepipeline", "Maximum timeout for custom actions"),
    ("sns", "GetDataProtectionPolicy Transactions per Second"),
    ("wafv2", "CAPTCHA immunity time"),
    ("wafv2", "Managed rule groups per web ACL"),
    ("wafv2", "Logging configurations per web ACL"),
    ("wafv2", "Token domains per web ACL"),
    ("workspaces", "Rate of ModifyWorkspaceProperties requests"),
    ("workspaces", "Rate of RebuildWorkspaces requests"),
];

/// The table has to span the classes a shifted binding gets wrong, or the rows prove nothing
/// about a row of another shape.
#[test]
fn the_pinned_table_spans_the_classes_a_binding_can_get_wrong() {
    let rows = bound_rows();
    let services: std::collections::BTreeSet<&str> =
        rows.iter().map(|row| row.service_code).collect();
    let units: std::collections::BTreeSet<&str> = rows.iter().map(|row| row.unit).collect();
    let windows: std::collections::BTreeSet<Option<&str>> = rows
        .iter()
        .map(|row| row.period.map(|(_, unit)| unit))
        .collect();
    let metrics: std::collections::BTreeSet<Option<&str>> = rows
        .iter()
        .map(|row| row.metric.as_ref().map(|metric| metric.metric_name))
        .collect();
    let limits: std::collections::BTreeSet<u64> = rows.iter().map(|row| row.value as u64).collect();
    assert_eq!(
        (
            services.len(),
            units.len(),
            windows.len(),
            metrics.len(),
            limits.len() >= 12,
            rows.iter().any(|row| row.adjustable),
            rows.iter().any(|row| !row.adjustable),
        ),
        (7, 3, 3, 3, true, true, true),
        "case table: expected all seven catalogs {services:?}, three units {units:?}, three \
         windows {windows:?}, three measurement classes {metrics:?} and both adjustabilities, \
         over at least twelve distinct limits {limits:?}"
    );
}

/// RULE: every member of the row published under a code belongs to the quota that code names,
/// read through both listings and the code-keyed single read.
#[tokio::test]
async fn a_code_publishes_every_member_of_its_own_quota() {
    let engine = emulator();

    for region in ["us-east-1", "eu-west-2"] {
        let caller = client(&engine, region);
        // One walk of each catalog per region: the rows below are read out of these maps
        // rather than relisting a service's whole catalog once per pinned row.
        let mut catalogs: std::collections::BTreeMap<&str, _> = std::collections::BTreeMap::new();
        for service_code in SERVICE_CODES {
            catalogs.insert(
                *service_code,
                default_quotas_by_code(&caller, service_code).await,
            );
        }
        for row in bound_rows() {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let defaults = &catalogs[row.service_code];
            let served = defaults
                .get(row.quota_code)
                .unwrap_or_else(|| panic!("case {case}: the catalog must publish this code"));
            assert_eq!(
                served_facts(served),
                row.expected_facts(),
                "case {case}: expected the members of the quota this code names, got {served}"
            );
            if let Some(sentence) = pinned_sentence(&row) {
                assert_eq!(
                    served["Description"].as_str(),
                    Some(sentence),
                    "case {case}: expected the sentence published under this code, got {served}"
                );
                assert!(
                    sentence.len() <= DESCRIPTION_MAX_LENGTH,
                    "case {case}: the modelled bound is {DESCRIPTION_MAX_LENGTH} characters, got \
                     {}",
                    sentence.len()
                );
            }

            let single = single_default(&caller, row.service_code, row.quota_code).await;
            assert_eq!(
                served_facts(&single),
                row.expected_facts(),
                "case {case} in GetAWSDefaultServiceQuota: expected the same quota, got {single}"
            );
            assert_eq!(
                single["Description"], served["Description"],
                "case {case}: the single read and the listing publish one sentence, got {single}"
            );

            let claimants = codes_publishing(defaults, row.quota_name);
            assert_eq!(
                claimants,
                vec![row.quota_code],
                "case {case}: exactly one code publishes {:?}, got {claimants:?}",
                row.quota_name
            );
        }
    }
}

/// RULE: a plane a sourced binding displaced for which no code was vacated is published under
/// no row, and within a catalog one quota answers exactly one code.
#[tokio::test]
async fn a_displaced_plane_is_published_under_no_code() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    for service_code in SERVICE_CODES {
        let defaults = default_quotas_by_code(&caller, service_code).await;

        for (_, quota_name) in UNPUBLISHED
            .iter()
            .filter(|(service, _)| service == service_code)
        {
            let carrying = codes_publishing(&defaults, quota_name);
            assert!(
                carrying.is_empty(),
                "case {service_code} {quota_name:?}: a plane with no code of its own is \
                 published under no row, got it under {carrying:?}"
            );
        }

        let mut by_name: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
        for (code, quota) in &defaults {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            if let Some(held) = by_name.insert(name, code) {
                panic!(
                    "case {service_code} {name:?}: one quota answers one code, got both {held} \
                     and {code}"
                );
            }
        }
    }
}

/// RULE, over EVERY row of these catalogs rather than the pinned ones: a row metered by an API
/// CALL COUNT names the same action in its usage series as in its name and is published over
/// the one-second window, while a row metered by a plane's RESOURCE COUNT is published over the
/// five-minute window those counts are reported on — so a row's measurement block cannot belong
/// to a quota of the other class.
#[tokio::test]
async fn a_measurement_block_belongs_to_its_own_rows_class() {
    let engine = emulator();
    let caller = client(&engine, "sa-east-1");

    for service_code in SERVICE_CODES {
        for (code, quota) in default_quotas_by_code(&caller, service_code).await {
            let case = format!("{service_code}/{code}");
            let Some(metric) = quota.get("UsageMetric") else {
                continue;
            };
            let metric_name = metric["MetricName"].as_str().unwrap_or_default();
            let dimensions = &metric["MetricDimensions"];
            let window = (
                quota["Period"]["PeriodValue"].as_i64(),
                quota["Period"]["PeriodUnit"].as_str(),
            );
            match metric_name {
                "CallCount" => {
                    let api = dimensions["Resource"].as_str().unwrap_or_default();
                    let name = quota["QuotaName"].as_str().unwrap_or_default();
                    assert!(
                        name.contains(api),
                        "case {case}: a call-count row names the action its series counts, got \
                         {quota}"
                    );
                    assert_eq!(
                        (
                            dimensions["Type"].as_str(),
                            metric["MetricStatisticRecommendation"].as_str()
                        ),
                        (Some("API"), Some("Sum")),
                        "case {case}: a call count is summed over the API usage type, got {quota}"
                    );
                    // A row of this class states its own window in its own name: a
                    // `per Second`/`per second (TPS)` row is published over the one-second
                    // window, and the one row of these catalogs AWS publishes per MINUTE says
                    // so in its name too. So the expectation is READ OFF THE NAME rather than
                    // accepting either window.
                    let expected_window = if name.to_lowercase().contains("per minute") {
                        (Some(1), Some("MINUTE"))
                    } else {
                        (Some(1), Some("SECOND"))
                    };
                    assert_eq!(
                        window, expected_window,
                        "case {case}: a call-count row is published over the window its own name \
                         states, got {quota}"
                    );
                }
                "ResourceCount" => {
                    assert_eq!(
                        dimensions["Type"].as_str(),
                        Some("Resource"),
                        "case {case}: a resource count is published under the Resource usage \
                         type, got {quota}"
                    );
                    // A count read at its MAXIMUM is what is in use, published over the
                    // five-minute window those counts are reported on; one SUMMED over the
                    // window is a RATE of resources — the messages an account publishes a
                    // second — so it carries the one-second window of the rate class instead.
                    let expected_window =
                        if metric["MetricStatisticRecommendation"].as_str() == Some("Sum") {
                            (Some(1), Some("SECOND"))
                        } else {
                            (Some(5), Some("MINUTE"))
                        };
                    assert_eq!(
                        window, expected_window,
                        "case {case}: expected the window this count's statistic is published \
                         over, got {quota}"
                    );
                }
                _ => {}
            }
        }
    }
}

/// `GetAWSDefaultServiceQuota` for one code, as a served record.
async fn single_default(caller: &Client, service_code: &str, quota_code: &str) -> Value {
    caller
        .ok(
            "GetAWSDefaultServiceQuota",
            json!({"ServiceCode": service_code, "QuotaCode": quota_code}),
        )
        .await["Quota"]
        .clone()
}
