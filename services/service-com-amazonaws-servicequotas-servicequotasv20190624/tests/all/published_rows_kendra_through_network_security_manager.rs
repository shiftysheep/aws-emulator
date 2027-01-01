// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows `kendra`, `lex`, `license-manager`, `logs`, `mgn`, `mq`,
//! `neptune-graph`, `network-firewall` and `network-security-manager` publish under the codes
//! this catalog answered with nothing — or with a sentence of its own wording — over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers one row per quota code
//! AWS publishes for that service, and every member of that row is the one published UNDER THAT
//! CODE — `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, the window, the
//! `AWS/Usage` series the usage is read from and the `Description`, the last served as the
//! service words it, spacing and closing stop included. A published code that resolves to no row
//! makes a limit a client cannot discover, so it reads the limit as nonexistent or unbounded; a
//! row serving no sentence makes a quota AWS documents look undocumented; and a re-worded one
//! states a different allowance from the one the service publishes.
//!
//! The rows below span what the rule generalises over rather than one recorded response: nine
//! service codes; limits from 1 to 15 000; counted planes beside rates published over a
//! one-second window; rows metered by a call count, by a resource count and not at all; rows
//! published both ways round on `Adjustable`; a plane measured in `Megabytes` beside the
//! unitless counts; sentences in each service's own voice — a maximum with no closing stop, one
//! naming a throttled call, one naming an engine the limit does not apply to and one that is the
//! row's own `QuotaName`; and four CLASS rules asserted over every row of their class rather
//! than row by row (the `logs` burst plane, the `neptune-graph` per-API rate, the `mgn` wording
//! and the `mq` aggregate control-plane pair).
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each of
//! the nine service codes — AWS's published default-quota data for the code (what `aws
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

/// The nine catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "kendra",
    "lex",
    "license-manager",
    "logs",
    "mgn",
    "mq",
    "neptune-graph",
    "network-firewall",
    "network-security-manager",
];

/// The `AWS/Usage` display name Amazon CloudWatch Logs's call counts are published under.
const LOGS_USAGE: &str = "Logs";

/// The `AWS/Usage` display name Amazon Neptune Analytics' usage is published under.
const NEPTUNE_GRAPH_USAGE: &str = "NeptuneGraph";

/// The rows this suite pins.
const ROWS: &[PublishedRow] = &[
    // kendra — the featured-results sets of an index, the query capacity units of the account,
    // the file size one ingested file may have (measured in megabytes) and the string list size
    // of an ingestion attribute, beside the two rows whose own sentence the recorded listing
    // states: the sort configurations of a query, worded with NO closing stop, and the data
    // sources of a developer-edition index, a hard limit of that edition.
    published_row("kendra", "L-22D37218", "Featured results sets per index", 50.0),
    published_row("kendra", "L-332A3A1A", "Query capacity units", 100.0),
    published_row("kendra", "L-C108EA1B", "File size", 50.0).unit("Megabytes"),
    published_row(
        "kendra",
        "L-5D790B76",
        "Ingestion attributes string list size",
        10.0,
    ),
    published_row("kendra", "L-543AB3EE", "Sort configurations", 3.0)
        .describe("The maximum number of sort configurations"),
    published_row("kendra", "L-7BC65C3F", "Data sources (developer edition)", 5.0)
        .fixed()
        .describe("The maximum number of data sources per developer edition index."),
    // lex — the characters one custom slot type value may carry, a hard limit of the bot
    // definition, beside the total sample-utterance characters of a bot locale, whose published
    // sentence states what the budget may be USED for and names every part it spans.
    published_row(
        "lex",
        "L-9E828085",
        "Characters per custom slot type value (V2)",
        500.0,
    )
    .fixed(),
    published_row(
        "lex",
        "L-606F3490",
        "Total characters in sample utterances per bot locale (V2)",
        200_000.0,
    )
    .fixed()
    .describe(
        "The maximum number of characters that you can use per locale per bot for all intent \
         and slot sample utterances in this account in the current Region.",
    ),
    // license-manager — the rulesets of one asset group (a hard limit) and the license
    // configuration associations of one resource, beside the two account planes: the accounts
    // of an organization, the largest limit this catalog publishes, and the daily updates of a
    // report generator, both of which AWS publishes as hard limits.
    published_row(
        "license-manager",
        "L-60C1FE55",
        "License asset rulesets per asset group",
        5.0,
    )
    .fixed(),
    published_row(
        "license-manager",
        "L-0B08C8C5",
        "License configuration associations per resource",
        10.0,
    ),
    published_row(
        "license-manager",
        "L-FD8F1E79",
        "Number of accounts per organization for License Manager",
        15_000.0,
    )
    .fixed(),
    published_row(
        "license-manager",
        "L-908B54DF",
        "Number of updates for a report generator per day",
        25.0,
    )
    .fixed(),
    // logs — two SUSTAINED throttle rates, each over the one-second window and metered by its
    // own operation's call count, beside two BURST planes, which publish no window and no series
    // at all and which this service publishes at two different allowances.
    published_row(
        "logs",
        "L-0397E41F",
        "PutRetentionPolicy throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(LOGS_USAGE, "PutRetentionPolicy")),
    published_row(
        "logs",
        "L-1CD226BD",
        "TestMetricFilter throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(LOGS_USAGE, "TestMetricFilter")),
    published_row(
        "logs",
        "L-F28F0852",
        "CancelImportTask throttle limit in transactions per second in a burst",
        1.0,
    )
    .fixed(),
    published_row(
        "logs",
        "L-035ED7CA",
        "DisassociateSourceFromS3TableIntegration throttle limit in transactions per second in \
         a burst",
        10.0,
    )
    .fixed(),
    // mgn — the active source servers of the account, the one plane of that catalog AWS
    // publishes as adjustable, beside the source servers of an application, the gateway policy
    // rules of a network migration definition, the applications of a wave and the target file
    // systems of the account.
    published_row("mgn", "L-9A599620", "Max Active Source Servers", 150.0),
    published_row("mgn", "L-90A3F9F5", "Max source servers per application", 200.0).fixed(),
    published_row(
        "mgn",
        "L-13A5D930",
        "Max NSX gateway policy rules per network migration definition",
        2500.0,
    ),
    published_row("mgn", "L-CBE9E36A", "Max applications per wave", 1000.0).fixed(),
    published_row("mgn", "L-DC1BBA2A", "Max target FSx file systems per account", 5.0),
    // mq — the aggregate control-plane RATE, whose published sentence calls out the broker
    // messaging APIs the limit does not apply to, beside the wire-level connections of a larger
    // broker, the tags of one broker and the destinations a RabbitMQ broker is monitored on.
    published_row("mq", "L-D9C3728B", "API rate limit", 15.0)
        .fixed()
        .describe(
            "The API rate limit, aggregated per AWS account, across all Amazon MQ APIs to \
             maintain service bandwidth. This doesn't apply to ActiveMQ or RabbitMQ broker \
             messaging APIs. For example, Amazon MQ doesn't throttle the sending or receiving \
             of messages.",
        ),
    published_row("mq", "L-42B434B7", "Wire-level connections per larger broker", 2000.0),
    published_row("mq", "L-014B4583", "Tags per broker", 50.0).fixed(),
    published_row(
        "mq",
        "L-2945EBE1",
        "Destinations monitored in CloudWatch (RabbitMQ)",
        500.0,
    )
    .fixed(),
    // neptune-graph — two rows of the per-API rate class, published at the two allowances that
    // catalog states, beside the provisioned memory of one graph: the plane of that catalog
    // that is no rate at all, so it publishes no window and is metered by a RESOURCE count.
    published_row(
        "neptune-graph",
        "L-1A4D313F",
        "Rate of CreateGraph API requests",
        10.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(NEPTUNE_GRAPH_USAGE, "CreateGraph")),
    published_row(
        "neptune-graph",
        "L-CCA6A9D0",
        "Rate of CancelImportTask API requests",
        25.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(NEPTUNE_GRAPH_USAGE, "CancelImportTask")),
    published_row(
        "neptune-graph",
        "L-145975CA",
        "Maximum provisioned memory for each graph",
        1024.0,
    )
    .metered(resource_count(NEPTUNE_GRAPH_USAGE, "MaxProvisionedMemory")),
    // network-firewall — the two per-account-per-Region planes, each with the sentence the
    // recorded listing states under its code, beside the endpoint associations of an
    // Availability Zone of a firewall, the character length of a Suricata rule and the policies
    // that may share one TLS inspection configuration.
    published_row("network-firewall", "L-DBC1A782", "Resource filters", 50.0)
        .describe("The maximum number of resource filters per account per Region."),
    published_row("network-firewall", "L-801F8132", "TLS configurations", 20.0)
        .describe("The maximum number of TLS configurations per account per Region."),
    published_row(
        "network-firewall",
        "L-5BF9763F",
        "VPC endpoint associations per Availability Zone per Firewall",
        50.0,
    )
    .fixed(),
    published_row(
        "network-firewall",
        "L-A364946C",
        "Suricata rule character length",
        8192.0,
    )
    .fixed(),
    published_row(
        "network-firewall",
        "L-4BA822BD",
        "Number of policies using a TLS inspection configuration",
        1000.0,
    )
    .fixed(),
    // network-security-manager — the policy plane of the account, the administrator priority
    // levels and the snapshots of one resource, all published as hard limits, as every plane of
    // that catalog is.
    published_row(
        "network-security-manager",
        "L-1561EEAA",
        "Policies per account",
        100.0,
    )
    .fixed(),
    published_row(
        "network-security-manager",
        "L-1BA37BE6",
        "Administrator priority levels",
        10.0,
    )
    .fixed(),
    published_row(
        "network-security-manager",
        "L-65C82484",
        "Snapshots per resource",
        10.0,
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

/// RULE over a CLASS rather than a row: every BURST row of the `logs` catalog bounds the calls
/// of its OWN operation that may arrive at once — a hard limit with no window and no usage
/// series at all, named and described for that operation — so a client reading one is never
/// paced by a neighbouring call's allowance or told a burst is a sustained rate.
#[tokio::test]
async fn every_logs_burst_row_bounds_its_own_operation_with_no_window() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");
    let catalog = default_quotas_by_code(&caller, "logs").await;

    let mut asserted = 0_usize;
    for (quota_code, quota) in &catalog {
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        let Some(operation) =
            name.strip_suffix(" throttle limit in transactions per second in a burst")
        else {
            continue;
        };
        let case = format!("logs/{quota_code} {operation} burst");
        let served = quota["Description"].as_str().unwrap_or_default();
        assert!(
            [hyphenated(operation), operation.to_string()]
                .iter()
                .any(|call| served
                    == format!(
                        "The maximum number of {call} calls per second per account/per region in \
                         a burst"
                    )),
            "case {case}: a burst row describes its own operation's calls, got {served:?}"
        );
        assert_eq!(
            (
                quota["Adjustable"].clone(),
                quota["Period"].clone(),
                quota["UsageMetric"].clone(),
            ),
            (json!(false), json!(null), json!(null)),
            "case {case}: a burst is a hard allowance with no window and no series, got {quota}"
        );
        asserted += 1;
    }
    assert!(
        asserted >= 4,
        "expected every burst row of this catalog, got {asserted} rows"
    );
}

/// An operation name hyphenated the way the `logs` throttle sentences word a call: the name
/// with a hyphen before each word, in lower case. The rule
/// `src/state/quota_rows/logs.rs::hyphenated` implements, restated here so the suite fails if
/// the implementation drifts from it.
fn hyphenated(api_name: &str) -> String {
    let mut hyphenated = String::with_capacity(api_name.len() + 4);
    for (index, letter) in api_name.char_indices() {
        if index > 0 && letter.is_ascii_uppercase() {
            hyphenated.push('-');
        }
        hyphenated.extend(letter.to_lowercase());
    }
    hyphenated
}

/// RULE over a CLASS rather than a row: every per-API rate row of the `neptune-graph` catalog is
/// published as a hard limit over the ONE-SECOND window, metered by its own operation's
/// `AWS/Usage` call count and described by the operation it throttles — so no row of the class
/// paces a client against another operation's calls.
#[tokio::test]
async fn every_neptune_graph_rate_row_throttles_its_own_operation() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalog = default_quotas_by_code(&caller, "neptune-graph").await;

    let mut asserted = 0_usize;
    for (quota_code, quota) in &catalog {
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        let Some(operation) = name
            .strip_prefix("Rate of ")
            .and_then(|rest| rest.strip_suffix(" API requests"))
        else {
            continue;
        };
        let case = format!("neptune-graph/{quota_code} {operation}");
        assert_eq!(
            (
                quota["Adjustable"].clone(),
                quota["Period"].clone(),
                quota["UsageMetric"].clone(),
                quota["Description"].clone(),
            ),
            (
                json!(false),
                json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
                json!({
                    "MetricNamespace": "AWS/Usage",
                    "MetricName": "CallCount",
                    "MetricStatisticRecommendation": "Sum",
                    "MetricDimensions": {
                        "Service": NEPTUNE_GRAPH_USAGE,
                        "Class": "None",
                        "Resource": operation,
                        "Type": "API",
                    },
                }),
                json!(format!(
                    "The maximum number of {operation} requests that you can make per second in \
                     current region."
                )),
            ),
            "case {case}: a rate row is published over the one-second window, metered by its own \
             call count and described for its own operation, got {quota}"
        );
        asserted += 1;
    }
    assert!(
        asserted >= 6,
        "expected the whole rate class of this catalog, got {asserted} rows"
    );
}

/// RULE over a CLASS rather than a row: `mgn` documents a quota with the plane's own name, so
/// every row of that catalog serves its `QuotaName` as its `Description` — a row wording its
/// sentence any other way would read as a different quota to a client that renders the catalog.
#[tokio::test]
async fn every_mgn_row_is_documented_by_its_own_name() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");
    let catalog = default_quotas_by_code(&caller, "mgn").await;

    assert!(
        catalog.len() >= 13,
        "expected the whole published catalog of this code, got {} rows",
        catalog.len()
    );
    for (quota_code, quota) in &catalog {
        let case = format!("mgn/{quota_code}");
        assert_eq!(
            quota["Description"],
            quota["QuotaName"],
            "case {case}: this service documents a quota with its own name, got {quota}"
        );
    }
}

/// The two planes `mq` publishes for its AGGREGATE control plane: `(QuotaCode, the plane its
/// sentence opens with, the limit)`.
const MQ_AGGREGATE_PLANES: &[(&str, &str, f64)] = &[
    ("L-5775772E", "API burst limit", 100.0),
    ("L-D9C3728B", "API rate limit", 15.0),
];

/// RULE over a CLASS rather than a row: the aggregate control-plane allowances of `mq` are one
/// sentence with the plane swapped — each opens with its own plane, states that the allowance is
/// aggregated across every Amazon MQ API, and calls out that it does not apply to broker
/// messaging APIs. A row serving no such sentence would leave a client throttling its message
/// traffic against a control-plane limit.
#[tokio::test]
async fn the_aggregate_control_plane_class_states_what_it_does_not_bound() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");
    let catalog = default_quotas_by_code(&caller, "mq").await;

    for (quota_code, plane, limit) in MQ_AGGREGATE_PLANES {
        let case = format!("mq/{quota_code} {plane}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this plane"));
        assert_eq!(
            (
                quota["Description"].clone(),
                quota["Value"].clone(),
                quota["Adjustable"].clone(),
            ),
            (
                json!(format!(
                    "The {plane}, aggregated per AWS account, across all Amazon MQ APIs to \
                     maintain service bandwidth. This doesn't apply to ActiveMQ or RabbitMQ \
                     broker messaging APIs. For example, Amazon MQ doesn't throttle the sending \
                     or receiving of messages."
                )),
                json!(limit),
                json!(false),
            ),
            "case {case}: expected this class's sentence for the plane and a hard limit, got \
             {quota}"
        );
    }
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
        units.len() == 2 && units.contains("Megabytes"),
        "expected a measured row beside the unitless counts, got {units:?}"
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
        cited >= 5 && cited < ROWS.len(),
        "expected rows whose own sentence is sourced beside rows worded from their class, got \
         {cited} of {}",
        ROWS.len()
    );
}
