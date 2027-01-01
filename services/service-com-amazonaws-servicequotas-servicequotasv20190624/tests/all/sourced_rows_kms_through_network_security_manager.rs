// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows `kms`, `license-manager`, `logs`, `mgn`, `mq`, `neptune-graph`,
//! `network-firewall` and `network-security-manager` publish under codes this catalog answered
//! with nothing — or whose published sentence or adjustability it stated as its own — over the
//! wire.
//!
//! THE RULE: a `QuotaCode` is the identity a quota is published under, so the row
//! `ListAWSDefaultServiceQuotas` answers for a code carries the `QuotaName`, `Value`, `Unit`,
//! `Adjustable`, `GlobalQuota`, window, `AWS/Usage` series and `Description` AWS publishes UNDER
//! THAT CODE, never a neighbouring quota's and never a wording of this emulator's, and a code
//! AWS publishes answers a row at all. A published code that resolves to nothing makes a limit
//! a client cannot discover, so it reads that limit as nonexistent or unbounded; a row reporting
//! `Adjustable` the other way round tells a client it may request an increase on a quota AWS
//! fixes (or that it cannot on one AWS raises); and a re-worded sentence states a different
//! allowance from the one the service publishes — the Suricata rule length a client validates
//! against, or what a snapshot is counted per.
//!
//! The rows below span what the rule generalises over rather than one recorded response: eight
//! service codes; limits from 1 to 15 000; counted planes beside rates published over a
//! one-second window; rows metered by a call count, by a resource count and not at all; rows
//! published both ways round on `Adjustable`; planes measured in `Gigabytes`, `Megabytes` and
//! `Kilobytes` beside the unitless counts; and sentences in each service's own voice — one
//! naming the operation it throttles and the interval the rest of which is rejected, one worded
//! as a total rather than a maximum, one enumerating the resources a plane is counted per, one
//! naming the engine a limit does not apply to, and one with no closing stop at all. One class
//! rule is asserted over EVERY row of its class (the `kms` per-operation request rate) rather
//! than row by row, so it covers codes no report has cited.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each of
//! the eight service codes — AWS's published default-quota data for the code (what `aws
//! service-quotas list-aws-default-service-quotas --service-code <code>` reports) — for which
//! `QuotaCode` publishes which quota and for the name, limit, unit, adjustability, window, usage
//! series and sentence it states, which is where `src/state/quota_rows/<code>.rs` takes each row
//! from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for
//! the `@length 0..350` bound asserted on every served sentence. A row whose own sentence no
//! source available here states carries the wording of its CLASS, which is a choice of the
//! catalog rather than a published fact, so this suite pins every other member of such a row and
//! asserts only that bound on its text.
//!
//! The harness (`call_count`, `client`, `codes_publishing`, `default_quotas_by_code`,
//! `emulator`, `pinned_sentence`, `published_row`, `resource_count`, `served_facts`) is the one
//! `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The eight catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "kms",
    "license-manager",
    "logs",
    "mgn",
    "mq",
    "neptune-graph",
    "network-firewall",
    "network-security-manager",
];

/// The `AWS/Usage` display name AWS KMS's call counts are published under.
const KMS_USAGE: &str = "KMS";

/// The `AWS/Usage` display name Amazon CloudWatch Logs's call counts are published under.
const LOGS_USAGE: &str = "Logs";

/// The `AWS/Usage` display name Amazon Neptune Analytics' usage is published under.
const NEPTUNE_GRAPH_USAGE: &str = "NeptuneGraph";

/// The rows this suite pins.
const ROWS: &[PublishedRow] = &[
    // kms — three rows of the per-operation request-rate class: the primary-region update and
    // the grant retirement at the two allowances that catalog states, beside the key disable.
    // Each is a rate, so it is published over the one-second window and metered by its own
    // operation's call count, and its sentence names the operation it throttles and the
    // interval the rest of which is rejected.
    published_row("kms", "L-F83AC7F7", "UpdatePrimaryRegion request rate", 5.0)
        .period(1, "SECOND")
        .metered(call_count(KMS_USAGE, "UpdatePrimaryRegion"))
        .describe(
            "Maximum UpdatePrimaryRegion requests per second. When you reach this quota, KMS \
             rejects requests for this operation for the remainder of the interval.",
        ),
    published_row("kms", "L-74021A59", "RetireGrant request rate", 50.0)
        .period(1, "SECOND")
        .metered(call_count(KMS_USAGE, "RetireGrant"))
        .describe(
            "Maximum RetireGrant requests per second. When you reach this quota, KMS rejects \
             requests for this operation for the remainder of the interval.",
        ),
    published_row("kms", "L-6B8C93BD", "DisableKey request rate", 5.0)
        .period(1, "SECOND")
        .metered(call_count(KMS_USAGE, "DisableKey"))
        .describe(
            "Maximum DisableKey requests per second. When you reach this quota, KMS rejects \
             requests for this operation for the remainder of the interval.",
        ),
    // license-manager — the four planes whose published sentence this catalog stated in a
    // voice of its own: the rulesets ATTACHED to one asset group, the configurations
    // ASSOCIATED with one resource, and the two planes AWS publishes as hard limits (the
    // accounts of an organization, the largest limit of this catalog, and a report
    // generator's daily updates) — beside two rows it published nothing for.
    published_row(
        "license-manager",
        "L-60C1FE55",
        "License asset rulesets per asset group",
        5.0,
    )
    .fixed()
    .describe(
        "Total number of license asset rulesets that can attached to a license asset group.",
    ),
    published_row(
        "license-manager",
        "L-0B08C8C5",
        "License configuration associations per resource",
        10.0,
    )
    .describe("Number of license configurations that can be associated with a resource."),
    published_row(
        "license-manager",
        "L-FD8F1E79",
        "Number of accounts per organization for License Manager",
        15_000.0,
    )
    .fixed()
    .describe(
        "The maximum number of accounts within your organization that License Manager can \
         support.",
    ),
    published_row(
        "license-manager",
        "L-908B54DF",
        "Number of updates for a report generator per day",
        25.0,
    )
    .fixed()
    .describe("The maximum number of updates per day for a given report generator."),
    published_row(
        "license-manager",
        "L-6FD36464",
        "License conversion tasks per resource per day",
        5.0,
    ),
    published_row(
        "license-manager",
        "L-D92A2CE4",
        "Total number counted entitlements per license",
        25.0,
    ),
    // logs — the sustained throttle of one more operation, over the one-second window and
    // metered by that call's own count, beside the three planes of this catalog that throttle
    // nothing: the batch and event SIZES a log-event write is bounded by, measured in
    // megabytes and in kilobytes, and the Live Tail sessions that may run at once.
    published_row(
        "logs",
        "L-EEEC3365",
        "UntagLogGroup throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(LOGS_USAGE, "UntagLogGroup"))
    .describe("The maximum number of untag-log-group calls per second per account/per region"),
    published_row("logs", "L-29A639F6", "Batch size", 1.0)
        .fixed()
        .unit("Megabytes"),
    published_row("logs", "L-91470774", "Event size", 1024.0)
        .fixed()
        .unit("Kilobytes"),
    published_row("logs", "L-D6990B80", "Live Tail concurrent sessions limit", 15.0).fixed(),
    // mgn — the archived-application plane and the four JOB planes, each of which this service
    // documents with the plane's own name (asserted over the whole catalog by the suite that
    // owns that class rule).
    published_row("mgn", "L-391504A2", "Max archived applications", 10_000.0).fixed(),
    published_row("mgn", "L-4FF77426", "Max Source Servers in all Jobs", 200.0).fixed(),
    published_row("mgn", "L-F1FD732F", "Max Source Servers in a single Job", 200.0).fixed(),
    published_row("mgn", "L-615F978B", "Max concurrent Jobs per Source Server", 1.0).fixed(),
    published_row("mgn", "L-FE2EBE17", "Concurrent jobs in progress", 20.0).fixed(),
    // mq — the connection plane of a larger broker, whose published sentence names the broker
    // instance types by SIZE CLASS and the engine the limit does not apply to, and the
    // monitored destinations, whose sentence names what a destination is on that engine,
    // beside the three per-broker-size planes this catalog published nothing for: two measured
    // in gigabytes and the smaller broker's connections.
    published_row("mq", "L-42B434B7", "Wire-level connections per larger broker", 2000.0)
        .describe(
            "The maximum number of wire-level connections per larger broker (mq.*.*large \
             instance type brokers). This does not apply to RabbitMQ brokers.",
        ),
    published_row(
        "mq",
        "L-2945EBE1",
        "Destinations monitored in CloudWatch (RabbitMQ)",
        500.0,
    )
    .fixed()
    .describe("The maximum number of destinations (RabbitMQ queues) monitored in CloudWatch."),
    published_row("mq", "L-2757006A", "Storage capacity per smaller broker", 20.0)
        .fixed()
        .unit("Gigabytes"),
    published_row(
        "mq",
        "L-9A922C52",
        "Temporary storage capacity per larger broker",
        50.0,
    )
    .fixed()
    .unit("Gigabytes"),
    published_row("mq", "L-A5C214C9", "Wire-level connections per smaller broker", 300.0).fixed(),
    // neptune-graph — the provisioned memory of one graph, whose published sentence states the
    // memory a graph may be CREATED WITH in the current Region and closes with no stop at all,
    // and which is metered by a RESOURCE count over no window, beside three rows of the
    // per-API rate class, one of which AWS names without the `API` word its siblings carry.
    published_row(
        "neptune-graph",
        "L-145975CA",
        "Maximum provisioned memory for each graph",
        1024.0,
    )
    .metered(resource_count(NEPTUNE_GRAPH_USAGE, "MaxProvisionedMemory"))
    .describe("The maximum provisioned memory each graph can be created with in current region"),
    published_row(
        "neptune-graph",
        "L-E50E3387",
        "Rate of UpdateGraph API requests",
        25.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(NEPTUNE_GRAPH_USAGE, "UpdateGraph"))
    .describe(
        "The maximum number of UpdateGraph requests that you can make per second in current \
         region.",
    ),
    published_row(
        "neptune-graph",
        "L-A53FC974",
        "Rate of GetGraphSnapshot API requests",
        25.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(NEPTUNE_GRAPH_USAGE, "GetGraphSnapshot")),
    published_row(
        "neptune-graph",
        "L-8DE01AD2",
        "Rate of ListTagsForResource requests",
        25.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(NEPTUNE_GRAPH_USAGE, "ListTagsForResource"))
    .describe(
        "The maximum number of ListTagsForResource requests that you can make per second in \
         current region.",
    ),
    // network-firewall — the endpoint associations of a firewall, whose sentence states its
    // two parents the other way round from the row's own name, and the Suricata rule length,
    // whose sentence states what ELSE counts toward the limit, beside the two account planes
    // and the CA certificates of one TLS configuration this catalog published nothing for.
    published_row(
        "network-firewall",
        "L-5BF9763F",
        "VPC endpoint associations per Availability Zone per Firewall",
        50.0,
    )
    .fixed()
    .describe(
        "The maximum number of VPC endpoint associations for a firewall per Availability Zone.",
    ),
    published_row(
        "network-firewall",
        "L-A364946C",
        "Suricata rule character length",
        8192.0,
    )
    .fixed()
    .describe(
        "The maximum character length of a Suricata rule. Each variable value in the rule \
         counts toward this limit.",
    ),
    published_row("network-firewall", "L-56D4232F", "Container associations", 100.0)
        .describe("The maximum number of container associations per account per Region."),
    published_row("network-firewall", "L-EAE8E19E", "Stateless rulegroups", 50.0),
    published_row(
        "network-firewall",
        "L-52ACCE4C",
        "CA certificates per TLS configuration",
        1.0,
    )
    .fixed(),
    // network-security-manager — the administrator priority levels, worded by what they are
    // ASSIGNED TO, and the snapshots, whose sentence ENUMERATES what a snapshot is counted per
    // and scopes the count to the current Region, beside the three composition planes this
    // catalog published nothing for. Every plane of this catalog is a hard limit.
    published_row(
        "network-security-manager",
        "L-1BA37BE6",
        "Administrator priority levels",
        10.0,
    )
    .fixed()
    .describe("The number of priority levels that you can assign to administrator accounts."),
    published_row(
        "network-security-manager",
        "L-65C82484",
        "Snapshots per resource",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of snapshots that you can save for each rule, template, policy, \
         scope, or deployment in this account in the current Region.",
    ),
    published_row(
        "network-security-manager",
        "L-19B95F4A",
        "Rules and templates combined per AWS WAF policy",
        100.0,
    )
    .fixed(),
    published_row(
        "network-security-manager",
        "L-83C7F613",
        "Rules per template",
        50.0,
    )
    .fixed(),
    published_row(
        "network-security-manager",
        "L-0074E90A",
        "Scope expression breadth",
        20.0,
    )
    .fixed(),
];

/// RULE: each of these codes answers the quota published UNDER IT, with every member AWS
/// publishes for it and the sentence published under it letter for letter, through the listing
/// and through the single default read alike, and under one code of its service only.
#[tokio::test]
async fn every_row_answers_the_members_published_under_its_code() {
    let engine = emulator();

    // Two Regions, because these are facts of the published catalog rather than of one
    // Region's view of it.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let mut catalogs = BTreeMap::new();
        for service_code in SERVICE_CODES {
            catalogs.insert(
                *service_code,
                default_quotas_by_code(&caller, service_code).await,
            );
        }

        for row in ROWS {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let catalog = &catalogs[row.service_code];
            let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                panic!(
                    "case {case}: a code this service publishes resolves to a row, got none \
                     among {:?}",
                    catalog.keys().collect::<Vec<_>>()
                )
            });

            let wanted = row.expected_facts();
            assert_eq!(
                served_facts(listed),
                wanted,
                "case {case}: expected {wanted}, got {listed}"
            );
            assert_eq!(
                listed["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{}/{}",
                    row.service_code, row.quota_code
                )),
                "case {case}: an AWS-default quota's ARN names the Region, the service code and \
                 the quota code, got {listed}"
            );

            // A sentence a source available here states is pinned verbatim, spacing and closing
            // stop included; one the catalog words from the row's class is pinned only to the
            // modelled bound, because its text is a choice of the catalog.
            let served = listed["Description"].as_str().unwrap_or_default();
            if let Some(sentence) = pinned_sentence(row) {
                assert_eq!(
                    served, sentence,
                    "case {case}: expected the text published under this code {sentence:?}, got \
                     {listed}"
                );
            }
            assert!(
                (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                "case {case}: a published sentence fits the modelled bound, got {} characters",
                served.chars().count()
            );

            // The quota is published under this one code of its service...
            let carriers = codes_publishing(catalog, row.quota_name);
            assert_eq!(
                carriers,
                vec![&row.quota_code.to_string()],
                "case {case}: a quota is published under one code only, got {carriers:?}"
            );

            // ...and the single default read answers the record the listing carries.
            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                &single, listed,
                "case {case}: the single default read returns the record the listing carries, \
                 got {single}"
            );
        }
    }
}

/// RULE over a CLASS rather than a row, so it holds for codes no report has cited: every
/// per-operation request-rate row of the `kms` catalog bounds the requests of ITS OWN operation
/// — over the one-second window, metered by that operation's `AWS/Usage` call count and
/// described by the sentence this service publishes for the class with that operation named in
/// it — so a client pacing one call is never paced by a neighbouring call's allowance.
#[tokio::test]
async fn every_kms_request_rate_row_throttles_its_own_operation() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");
    let catalog = default_quotas_by_code(&caller, "kms").await;

    let mut asserted = 0_usize;
    for (quota_code, quota) in &catalog {
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        // The SHARED rates of this catalog parenthesise the key kind or key spec they are
        // shared across rather than naming one operation, so they are a class of their own.
        let Some(operation) = name
            .strip_suffix(" request rate")
            .filter(|operation| !operation.contains(['(', ' ']))
        else {
            continue;
        };
        let case = format!("kms/{quota_code} {operation}");
        assert_eq!(
            (
                quota["Period"].clone(),
                quota["UsageMetric"].clone(),
                quota["Description"].clone(),
            ),
            (
                json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
                json!({
                    "MetricNamespace": "AWS/Usage",
                    "MetricName": "CallCount",
                    "MetricStatisticRecommendation": "Sum",
                    "MetricDimensions": {
                        "Service": KMS_USAGE,
                        "Class": "None",
                        "Resource": operation,
                        "Type": "API",
                    },
                }),
                json!(format!(
                    "Maximum {operation} requests per second. When you reach this quota, KMS \
                     rejects requests for this operation for the remainder of the interval."
                )),
            ),
            "case {case}: a rate row is published over the one-second window, metered by its own \
             call count and described for its own operation, got {quota}"
        );
        asserted += 1;
    }
    assert!(
        asserted >= 20,
        "expected the whole per-operation rate class of this catalog, got {asserted} rows"
    );
}

/// The pinned table spans what the rule generalises over rather than one recorded row.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );
    assert!(
        ROWS.iter().any(|row| row.period.is_some())
            && ROWS
                .iter()
                .any(|row| row.period.is_none() && row.metric.is_some())
            && ROWS
                .iter()
                .any(|row| row.period.is_none() && row.metric.is_none()),
        "expected a row published over a window, a metered row with none, and a row with neither"
    );

    let units: BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    assert!(
        units.len() == 4
            && units.contains("Gigabytes")
            && units.contains("Megabytes")
            && units.contains("Kilobytes"),
        "expected the measured rows beside the unitless counts, got {units:?}"
    );

    let limits: BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 12 && limits.contains(&1) && limits.contains(&15_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );

    let cited = ROWS
        .iter()
        .filter(|row| pinned_sentence(row).is_some())
        .count();
    assert!(
        cited >= 14 && cited < ROWS.len(),
        "expected rows whose own sentence is sourced beside rows worded from their class, got \
         {cited} of {}",
        ROWS.len()
    );
}
