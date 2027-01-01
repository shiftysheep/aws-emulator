// SPDX-License-Identifier: CC0-1.0

//! The published default-quota catalogs of the marketplace, database, network, observability,
//! genomics, search, edge and appliance service codes the catalog had no partition for, over
//! the wire.
//!
//! THE RULE: for a `ServiceCode` AWS publishes default quotas for,
//! `ListAWSDefaultServiceQuotas` answers HTTP 200 with ONE row per quota code AWS publishes,
//! and each row carries the members published UNDER THAT CODE — the `QuotaName` AWS words it
//! with, its `Value`, its `Unit`, its `Adjustable` and `GlobalQuota` flags, the `Period` and
//! `UsageMetric` of a quota published as a rate or as a metered count, and a `QuotaArn` of the
//! form `arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>`. A 200 carrying an empty
//! `Quotas` list for a code whose quotas AWS publishes makes a whole service's limits
//! undiscoverable, which is the fault this suite exists to catch.
//!
//! The rows below span what the rule generalises over rather than one recorded response: ten
//! service codes, from a catalog of one row to one of ten; limits from 1 to 1 000 000 000;
//! rows published both ways round on `Adjustable`; a row measured in `Gigabytes` beside the
//! unitless counts; a per-API rate class carrying a one-second window and an `AWS/Usage` call
//! count, a metered count carrying the five-minute resource-count window, and rows publishing
//! neither window nor series; and planes counted per Region, per account, per resource, per DB
//! cluster, per monitor, per subnet of a monitor, per user-visible site and per device.
//!
//! SOURCE for every expectation: AWS's published default-quota data for each `ServiceCode`
//! (what `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports) as
//! the recorded listing of that code states it — which `QuotaCode` publishes which quota, the
//! name AWS words it with, its limit, its unit, its adjustability, and for a metered row the
//! window and the `AWS/Usage` dimensions it is measured by — which is where
//! `src/state/quota_rows/<code>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and the
//! `@length 0..350` bound asserted on a served sentence.
//!
//! A row whose published sentence no source available here states carries the sentence of its
//! own CLASS, which is this catalog's choice rather than a published fact, so this suite pins
//! the sentence only of the rows whose own text is sourced and bounds every other.
//!
//! The harness (`call_count`, `client`, `codes_publishing`, `default_quotas_by_code`,
//! `emulator`, `resource_count`, `DESCRIPTION_MAX_LENGTH`) is the one `quota_workflow.rs` owns,
//! so this suite keeps no second copy of it.

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, resource_count, Metric,
    DESCRIPTION_MAX_LENGTH,
};

/// One published row: the code it is published under, and the facts published under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// `(PeriodValue, PeriodUnit)` for a quota published over a window, `None` for a row that
    /// publishes none.
    period: Option<(i32, &'static str)>,
    /// The `AWS/Usage` series a measured row is metered by; `None` for a row the service
    /// publishes no usage series for.
    metric: Option<Metric>,
    /// The sentence AWS publishes under this code, where this suite's source states it.
    sentence: Option<&'static str>,
}

/// A countable, adjustable, per-Region row with no window, no usage series and no sourced
/// sentence: the shape most published quotas have.
const fn row(
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
) -> Row {
    Row {
        service_code,
        quota_code,
        quota_name,
        value,
        unit: "None",
        adjustable: true,
        period: None,
        metric: None,
        sentence: None,
    }
}

impl Row {
    /// AWS publishes this quota as NOT adjustable.
    const fn fixed(mut self) -> Self {
        self.adjustable = false;
        self
    }

    /// The `Unit` AWS reports for a MEASURED quota.
    const fn unit(mut self, unit: &'static str) -> Self {
        self.unit = unit;
        self
    }

    /// The one-second window and the call count of a quota published as a per-API request RATE.
    const fn rate(mut self, usage_service: &'static str, api: &'static str) -> Self {
        self.period = Some((1, "SECOND"));
        self.metric = Some(call_count(usage_service, api));
        self
    }

    /// The one-second window of a rate the service publishes NO usage series for.
    const fn unmetered_rate(mut self) -> Self {
        self.period = Some((1, "SECOND"));
        self
    }

    /// The five-minute window the `AWS/Usage` resource counts are published over, and the
    /// series this plane's count is published under.
    const fn counted(mut self, usage_service: &'static str, series: &'static str) -> Self {
        self.period = Some((5, "MINUTE"));
        self.metric = Some(resource_count(usage_service, series));
        self
    }

    /// The sentence AWS publishes under this code.
    const fn describe(mut self, sentence: &'static str) -> Self {
        self.sentence = Some(sentence);
        self
    }

    /// The members this row expects, as a served record carries them.
    fn expected_facts(&self) -> Value {
        json!({
            "QuotaName": self.quota_name,
            "Value": self.value,
            "Unit": self.unit,
            "Adjustable": self.adjustable,
            "GlobalQuota": false,
            "Period": match self.period {
                Some((value, unit)) => json!({"PeriodValue": value, "PeriodUnit": unit}),
                None => Value::Null,
            },
            "UsageMetric": match &self.metric {
                Some(metric) => metric.published(),
                None => Value::Null,
            },
        })
    }
}

/// The same members, read off a served record.
fn served_facts(record: &Value) -> Value {
    json!({
        "QuotaName": record["QuotaName"],
        "Value": record["Value"],
        "Unit": record["Unit"],
        "Adjustable": record["Adjustable"],
        "GlobalQuota": record["GlobalQuota"],
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
    })
}

/// The `AWS/Usage` display names the metered rows of these catalogs are published under.
const NETWORK_MONITOR_USAGE: &str = "NetworkMonitor";
const OAM_USAGE: &str = "Observability Access Manager";
const CLOUDWATCH_USAGE: &str = "CloudWatch";
const OSM_USAGE: &str = "OpenSearch Memory";

/// The service codes this suite reads, each with the display name every row of it repeats.
const SERVICES: &[(&str, &str)] = &[
    ("marketplaceagreement", "AWS Marketplace Agreement Service"),
    ("neptune", "Amazon Neptune"),
    ("networkmonitor", "Amazon CloudWatch Network Monitor"),
    ("oam", "Amazon CloudWatch Observability Access Manager"),
    ("observabilityadmin", "Amazon CloudWatch Observability Admin"),
    ("omics", "AWS HealthOmics"),
    ("opensearch", "OpenSearch Application"),
    ("osm", "Amazon OpenSearch Memory"),
    ("outposts", "AWS Outposts"),
    ("panorama", "AWS Panorama"),
];

/// The table this suite pins.
const ROWS: &[Row] = &[
    // marketplaceagreement — the agreement and free-trial planes of ONE resource, beside the
    // two proposal ceilings, which are a value rather than a count.
    row(
        "marketplaceagreement",
        "L-F1BF419D",
        "Active agreements per resource",
        100.0,
    )
    .describe(
        "The maximum number of active agreements that you can create per resource per account.",
    ),
    row(
        "marketplaceagreement",
        "L-A67D6489",
        "Agreement value for targeted proposal",
        1_000_000_000.0,
    )
    .describe(
        "The maximum agreement value (in USD) that you can specify for targeted proposal.",
    ),
    row(
        "marketplaceagreement",
        "L-C00A36D2",
        "Agreement value for general proposal",
        1_000_000.0,
    )
    .describe("The maximum agreement value (in USD) that you can specify for general proposal."),
    row(
        "marketplaceagreement",
        "L-1D52CF88",
        "Free trials per resource",
        1.0,
    )
    .fixed()
    .describe("The maximum number of free trials allowed per resource per account."),
    // neptune — the DB-instance, DB-cluster, reserved-instance and snapshot planes of the
    // account beside the endpoint plane of ONE DB cluster.
    row("neptune", "L-368A3E00", "DB instances", 40.0)
        .describe("The maximum number of DB instances."),
    row(
        "neptune",
        "L-A425F59F",
        "Cluster endpoints per DB cluster",
        5.0,
    ),
    row("neptune", "L-22818E49", "Reserved DB instances", 40.0),
    row("neptune", "L-6D17A5A2", "DB clusters", 40.0),
    row(
        "neptune",
        "L-D6543DBD",
        "DB cluster manuals snapshots",
        100.0,
    )
    .describe("The maximum number of DB cluster manual snapshots."),
    row("neptune", "L-463F8A01", "Event subscriptions", 20.0),
    row("neptune", "L-483F7912", "DB subnet groups", 50.0),
    row(
        "neptune",
        "L-584DADE7",
        "DB instance parameter groups",
        50.0,
    ),
    row("neptune", "L-A6A065D7", "Read replicas per cluster", 15.0).fixed(),
    row(
        "neptune",
        "L-BF10548E",
        "Cross-region snapshot copy requests",
        5.0,
    ),
    // networkmonitor — the two metered probe planes, counted over the resource-count window,
    // beside the monitor plane of the account, which publishes neither window nor series.
    row(
        "networkmonitor",
        "L-A8FA6DFE",
        "Number of probes per subnet for each monitor",
        4.0,
    )
    .counted(
        NETWORK_MONITOR_USAGE,
        "ActiveNetworkMonitorProbesPerSubnet",
    )
    .describe("The maximum number of probes that a subnet in a monitor can have."),
    row(
        "networkmonitor",
        "L-F192A8D6",
        "Number of probes per monitor",
        24.0,
    )
    .counted(NETWORK_MONITOR_USAGE, "ActiveNetworkMonitorProbes"),
    row(
        "networkmonitor",
        "L-A4298AB9",
        "Number of monitors per account per AWS region",
        100.0,
    )
    .counted(NETWORK_MONITOR_USAGE, "ActiveNetworkMonitors")
    .describe("The maximum number of monitors in an account in one AWS Region."),
    // oam — the per-API rate class, published as not adjustable, metered by each operation's
    // call count and described by the sentence this service words the class with.
    row("oam", "L-022081A8", "Rate of ListSinks requests", 10.0)
        .fixed()
        .rate(OAM_USAGE, "ListSinks")
        .describe(
            "Maximum number of ListSinks requests you can make per second, in this account in \
             the current region",
        ),
    row("oam", "L-0C9B84F1", "Rate of GetLink requests", 10.0)
        .fixed()
        .rate(OAM_USAGE, "GetLink")
        .describe(
            "Maximum number of GetLink requests you can make per second, in this account in the \
             current region",
        ),
    row("oam", "L-143B6A4E", "Rate of DeleteSink requests", 10.0)
        .fixed()
        .rate(OAM_USAGE, "DeleteSink")
        .describe(
            "Maximum number of DeleteSink requests you can make per second, in this account in \
             the current region",
        ),
    row("oam", "L-1DA9A53C", "Rate of DeleteLink requests", 10.0)
        .fixed()
        .rate(OAM_USAGE, "DeleteLink")
        .describe(
            "Maximum number of DeleteLink requests you can make per second, in this account in \
             the current region",
        ),
    row("oam", "L-AB9CB007", "Rate of UntagResource requests", 10.0)
        .fixed()
        .rate(OAM_USAGE, "UntagResource")
        .describe(
            "Maximum number of UntagResource requests you can make per second, in this account \
             in the current region",
        ),
    // observabilityadmin — the throttle class, named in transactions per second and measured
    // on CloudWatch's own series, including the one row published with no series at all,
    // beside the account's pipeline plane, which is a count rather than a rate.
    row(
        "observabilityadmin",
        "L-EAAAE20E",
        "GetThirdPartyTelemetryEnrichment throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .rate(CLOUDWATCH_USAGE, "GetThirdPartyTelemetryEnrichment")
    .describe(
        "The maximum number of GetThirdPartyTelemetryEnrichment calls per second per account \
         and per region",
    ),
    row(
        "observabilityadmin",
        "L-4E76C898",
        "ListConnectors throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .unmetered_rate()
    .describe("The maximum number of ListConnectors calls per second per account and per Region"),
    row(
        "observabilityadmin",
        "L-A819B6E7",
        "StopThirdPartyTelemetryEnrichment throttle limit in transactions per second",
        1.0,
    )
    .fixed()
    .rate(CLOUDWATCH_USAGE, "StopThirdPartyTelemetryEnrichment")
    .describe(
        "The maximum number of StopThirdPartyTelemetryEnrichment calls per second per account \
         and per region",
    ),
    row(
        "observabilityadmin",
        "L-FF88077F",
        "ListThirdPartyTelemetryEnrichments throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .rate(CLOUDWATCH_USAGE, "ListThirdPartyTelemetryEnrichments")
    .describe(
        "The maximum number of ListThirdPartyTelemetryEnrichments calls per second per account \
         and per region",
    ),
    row(
        "observabilityadmin",
        "L-928E7B34",
        "Pipelines with a CloudWatch Logs source",
        300.0,
    )
    .describe(
        "The maximum number of pipelines with a CloudWatch Logs source allowed per account per \
         Region",
    ),
    // omics — the workflow, storage and analytics planes, every row named for the plane of the
    // service it belongs to.
    row(
        "omics",
        "L-A30FD31B",
        "Workflows - Maximum concurrent active runs using static run storage",
        10.0,
    ),
    row(
        "omics",
        "L-911E26A1",
        "Storage - Maximum concurrent read set activation jobs",
        25.0,
    ),
    row(
        "omics",
        "L-C9679DBC",
        "Workflows - Maximum runs (active or inactive)",
        100_000.0,
    ),
    row("omics", "L-899DA104", "Analytics - Maximum variant stores", 10.0),
    row(
        "omics",
        "L-01A419C5",
        "Analytics - Maximum annotation stores",
        10.0,
    ),
    // opensearch — the APPLICATION plane of the region, the single row this code publishes.
    row(
        "opensearch",
        "L-B9142967",
        "OpenSearch Applications per region",
        30.0,
    )
    .describe("The maximum number of applications per account per region."),
    // osm — the per-API rate class of the memory plane, published as adjustable at two
    // different allowances.
    row("osm", "L-5D738FD4", "Rate of ListEvents requests", 50.0).rate(OSM_USAGE, "ListEvents"),
    row("osm", "L-7DEFFDDB", "Rate of GetEvent requests", 100.0).rate(OSM_USAGE, "GetEvent"),
    row("osm", "L-EED20E3E", "Rate of CreateSpace requests", 5.0).rate(OSM_USAGE, "CreateSpace"),
    row("osm", "L-A492174B", "Rate of BatchGetEvents requests", 50.0)
        .rate(OSM_USAGE, "BatchGetEvents"),
    row("osm", "L-5F3F994F", "Rate of ListMemories requests", 50.0)
        .rate(OSM_USAGE, "ListMemories"),
    // outposts — the site plane of the account and the Outpost plane of ONE site, each with the
    // whole sentence published under its own code.
    row("outposts", "L-3D389D34", "Outpost sites", 100.0).describe(
        "The maximum number of Outpost sites that you can create in this account in the current \
         region. An Outpost site is the customer-managed physical building where you power and \
         attach your Outpost equipment to the network.",
    ),
    row("outposts", "L-0B277C74", "Outposts per site", 10.0).describe(
        "The maximum number of Outposts that you can create per site. AWS Outposts includes \
         hardware and virtual resources known as Outposts. This quota limits your Outpost \
         virtual resources.",
    ),
    // panorama — the package, application and deployment planes, all published as fixed, with
    // the artifact SIZE measured in gigabytes.
    row("panorama", "L-060C17BA", "Node packages", 50.0).fixed(),
    row("panorama", "L-90577688", "Applications per device", 10.0).fixed(),
    row("panorama", "L-BB504503", "Package artifact size", 8.0)
        .unit("Gigabytes")
        .fixed(),
    row("panorama", "L-F66DA511", "Rate of deployments", 200.0).fixed(),
    // The rate of ONE control-plane API, published at one request a second — far below the
    // deployment plane's figure.
    row(
        "panorama",
        "L-02C701B0",
        "Rate of DescribePackage API requests",
        1.0,
    )
    .fixed(),
];

/// RULE: each of these codes answers the quota published UNDER IT, with every member AWS
/// publishes for it, through the listing and through the single default read alike, and under
/// one code of its service only.
#[tokio::test]
async fn each_code_answers_the_quota_published_under_it() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here are
    // the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let mut catalogs = std::collections::BTreeMap::new();
        for (service_code, _) in SERVICES {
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
                    "case {case}: a code this service publishes resolves to a row, got none among \
                     {:?}",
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
                "case {case}: the single default read returns the record the listing carries, got \
                 {single}"
            );
        }
    }
}

/// RULE: a row publishes the sentence AWS publishes under its own code, and every sentence the
/// catalog serves fits the modelled bound.
///
/// Only the rows whose own text this suite's source states are pinned: a row whose sentence is
/// taken from its class is this catalog's choice rather than a published fact, so it is bounded
/// here and not pinned.
#[tokio::test]
async fn a_row_publishes_the_sentence_its_code_carries() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    let mut pinned = 0_usize;
    for (service_code, _) in SERVICES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        for (quota_code, quota) in &catalog {
            let case = format!("{service_code}/{quota_code}");
            let served = quota["Description"].as_str();
            assert!(
                served.unwrap_or_default().chars().count() <= DESCRIPTION_MAX_LENGTH,
                "case {case}: a published sentence fits the modelled bound, got {} characters",
                served.unwrap_or_default().chars().count()
            );

            if let Some(expected) = ROWS
                .iter()
                .find(|row| {
                    row.service_code == *service_code && row.quota_code == quota_code.as_str()
                })
                .and_then(|row| row.sentence)
            {
                assert_eq!(
                    served,
                    Some(expected),
                    "case {case}: expected the sentence published under this code, got {served:?}"
                );
                pinned += 1;
            }
        }
    }

    assert_eq!(
        pinned,
        ROWS.iter().filter(|row| row.sentence.is_some()).count(),
        "expected every pinned sentence to be served"
    );
}

/// RULE: every row of these catalogs names its own service — the code it is published for and
/// the display name the inventory registers that code under — so a client reading a row knows
/// which service's limit it holds.
#[tokio::test]
async fn every_row_names_the_service_it_belongs_to() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    for (service_code, service_name) in SERVICES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        assert!(
            !catalog.is_empty(),
            "case {service_code}: a code AWS publishes quotas for answers rows, got an empty \
             listing"
        );
        for (quota_code, quota) in &catalog {
            let case = format!("{service_code}/{quota_code}");
            assert_eq!(
                (quota["ServiceCode"].clone(), quota["ServiceName"].clone()),
                (json!(service_code), json!(service_name)),
                "case {case}: a row names its own service and the name it is registered under, \
                 got {quota}"
            );
        }
    }
}

/// RULE: a code belongs to ONE service code, so a quota code of one of these services resolves
/// nothing under another — a row keyed under the wrong service would answer a limit for a
/// service that does not publish it.
#[tokio::test]
async fn a_code_resolves_under_its_own_service_code_only() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    let mut catalogs = std::collections::BTreeMap::new();
    for (service_code, _) in SERVICES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(&caller, service_code).await,
        );
    }

    for row in ROWS {
        for (other, _) in SERVICES.iter().filter(|(code, _)| *code != row.service_code) {
            let case = format!("{other}/{}", row.quota_code);
            assert!(
                !catalogs[*other].contains_key(row.quota_code),
                "case {case}: a quota belongs to one service code, got it published here too"
            );
        }
    }
}

/// The pinned table spans what the rule generalises over rather than one recorded row.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: std::collections::BTreeSet<&str> =
        ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let units: std::collections::BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    assert!(
        units.len() == 2 && units.contains("Gigabytes"),
        "expected a measured row beside the unitless counts, got {units:?}"
    );

    let windows: std::collections::BTreeSet<&str> = ROWS
        .iter()
        .filter_map(|row| row.period.map(|(_, unit)| unit))
        .collect();
    assert!(
        windows.contains("SECOND") && windows.contains("MINUTE"),
        "expected both published windows beside the rows that publish none, got {windows:?}"
    );
    assert!(
        ROWS.iter().any(|row| row.period.is_none()),
        "expected rows publishing no window at all"
    );

    let metered = ROWS.iter().filter(|row| row.metric.is_some()).count();
    assert!(
        metered >= 8 && metered < ROWS.len(),
        "expected metered rows beside rows that publish no usage series, got {metered} of {}",
        ROWS.len()
    );

    let limits: std::collections::BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 10 && limits.contains(&1) && limits.contains(&1_000_000_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );
}
