// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the catalog publishes for the certificate, marketplace, migration,
//! database, observability, genomics, search and edge service codes, over the wire.
//!
//! THE RULE: `ListAWSDefaultServiceQuotas` answers, for a `ServiceCode` AWS publishes default
//! quotas for, ONE row per quota code that service publishes, and the row published under a code
//! carries the `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric`
//! and `Description` AWS publishes UNDER THAT CODE — never a neighbour's, never a value or a
//! sentence worded in this emulator. A code that resolves to nothing, or a row that publishes a
//! member of its own under something other than what AWS publishes there, makes a quota that
//! exists in AWS unreadable or misread, which is the fault this suite exists to catch.
//!
//! The rows below span what the rule generalises over rather than one recorded response: ten
//! service codes, including one whose catalog this emulator published no row for at all; rows
//! added to a catalog beside rows whose `Value`, `Period`, `UsageMetric` or `Description` the
//! catalog published differently; limits from 1 to 300; rows published both ways round on
//! `Adjustable`; per-API rates carrying a one-second window and an `AWS/Usage` call count, a
//! metered count carrying the five-minute resource-count window, and rows publishing neither
//! window nor series; and planes counted per account, per Region, per resource, per DB cluster,
//! per site and per assessment.
//!
//! SOURCE for every expectation: AWS's published default-quota data for each `ServiceCode`
//! (what `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports) as
//! the recorded listing of that code states it — which `QuotaCode` publishes which quota, the
//! name AWS words it with, its limit, its unit, its adjustability, the window and `AWS/Usage`
//! dimensions of a measured row, and the sentence published under a code — which is where
//! `src/state/quota_rows/<code>.rs` takes each row from, and AWS's published Neptune limits for
//! the one figure that recording does not state (the read replicas of a DB cluster).
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! A row whose own published sentence no source available here states carries the sentence of
//! its own CLASS, which is this catalog's choice rather than a published fact, so this suite
//! pins the sentence of the rows whose text is sourced and only bounds every other.
//!
//! The harness (`call_count`, `client`, `default_quotas`, `default_quotas_by_code`, `emulator`,
//! `pinned_sentence`, `published_row`, `resource_count`, `served_facts`,
//! `DESCRIPTION_MAX_LENGTH`) is the one `quota_workflow.rs` owns, so this suite keeps no second
//! copy of it.

use std::collections::BTreeSet;

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, default_quotas, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, ACM_USAGE_SERVICE,
    DESCRIPTION_MAX_LENGTH,
};

/// The `AWS/Usage` display names the metered rows below are published under.
const NETWORK_MONITOR_USAGE: &str = "NetworkMonitor";
const OAM_USAGE: &str = "Observability Access Manager";
const CLOUDWATCH_USAGE: &str = "CloudWatch";
const OSM_USAGE: &str = "OpenSearch Memory";

/// The service codes this suite reads.
const SERVICES: &[&str] = &[
    "acm",
    "marketplaceagreement",
    "migrationhubstrategy",
    "neptune",
    "networkmonitor",
    "oam",
    "observabilityadmin",
    "omics",
    "osm",
    "outposts",
];

/// The whole default-quota catalog of `migrationhubstrategy`, in the order the service
/// publishes it: a code AWS publishes quotas for answers rows rather than an empty list.
const MIGRATION_HUB_STRATEGY_CATALOG: &[&str] =
    &["L-649F667C", "L-A80C6746", "L-7571197D", "L-33C4B34A"];

/// The table this suite pins.
const ROWS: &[PublishedRow] = &[
    // acm — the ACME surface's per-operation rates: the two served for a public CA name that CA
    // in the row's own name and in its sentence, while the account listing carries the rate the
    // reads of an ACME endpoint are published at.
    published_row(
        "acm",
        "L-8976373F",
        "Rate of NewAccount requests (Public CA)",
        20.0,
    )
    .period(1, "SECOND")
    .metered(call_count(ACM_USAGE_SERVICE, "NewAccount")),
    published_row(
        "acm",
        "L-25850AC5",
        "Rate of GetDirectory requests (Public CA)",
        25.0,
    )
    .period(1, "SECOND")
    .metered(call_count(ACM_USAGE_SERVICE, "GetDirectory")),
    published_row(
        "acm",
        "L-84FDD27E",
        "Rate of ListAcmeAccounts API requests",
        30.0,
    )
    .period(1, "SECOND")
    .metered(call_count(ACM_USAGE_SERVICE, "ListAcmeAccounts")),
    // marketplaceagreement — the two proposal CEILINGS, which are a value in US dollars rather
    // than a count, and the per-resource free-trial plane, whose sentence words the plane as
    // ALLOWED there rather than as created there.
    published_row(
        "marketplaceagreement",
        "L-A67D6489",
        "Agreement value for targeted proposal",
        1_000_000_000.0,
    )
    .describe("The maximum agreement value (in USD) that you can specify for targeted proposal."),
    published_row(
        "marketplaceagreement",
        "L-C00A36D2",
        "Agreement value for general proposal",
        1_000_000.0,
    )
    .describe("The maximum agreement value (in USD) that you can specify for general proposal."),
    published_row(
        "marketplaceagreement",
        "L-1D52CF88",
        "Free trials per resource",
        1.0,
    )
    .fixed()
    .describe("The maximum number of free trials allowed per resource per account."),
    // migrationhubstrategy — the whole catalog of a code this emulator published no row for:
    // the servers of one assessment, the assessments of the account both ways round, and the
    // imports in flight.
    published_row(
        "migrationhubstrategy",
        "L-649F667C",
        "Maximum Server per Assessment",
        300.0,
    ),
    published_row(
        "migrationhubstrategy",
        "L-A80C6746",
        "Active Assessment Maximum",
        1.0,
    ),
    published_row(
        "migrationhubstrategy",
        "L-7571197D",
        "Assessment Maximum",
        50.0,
    ),
    published_row(
        "migrationhubstrategy",
        "L-33C4B34A",
        "Active Import Maximum",
        5.0,
    ),
    // neptune — the planes the catalog published no row for, beside the manual-snapshot row
    // whose own sentence words the plane in the singular while its name words it in AWS's own
    // plural.
    published_row("neptune", "L-463F8A01", "Event subscriptions", 20.0),
    published_row("neptune", "L-483F7912", "DB subnet groups", 50.0),
    published_row(
        "neptune",
        "L-584DADE7",
        "DB instance parameter groups",
        50.0,
    ),
    published_row("neptune", "L-A6A065D7", "Read replicas per cluster", 15.0).fixed(),
    published_row(
        "neptune",
        "L-BF10548E",
        "Cross-region snapshot copy requests",
        5.0,
    ),
    published_row(
        "neptune",
        "L-D6543DBD",
        "DB cluster manuals snapshots",
        100.0,
    )
    .describe("The maximum number of DB cluster manual snapshots."),
    // networkmonitor — the MONITOR plane of the account, measured over the resource-count
    // window on its own `AWS/Usage` series.
    published_row(
        "networkmonitor",
        "L-A4298AB9",
        "Number of monitors per account per AWS region",
        100.0,
    )
    .period(5, "MINUTE")
    .metered(resource_count(NETWORK_MONITOR_USAGE, "ActiveNetworkMonitors"))
    .describe("The maximum number of monitors in an account in one AWS Region."),
    // oam — the per-API rate class, published as not adjustable, metered by each operation's
    // call count and described by the sentence this service words the class with.
    published_row("oam", "L-0C9B84F1", "Rate of GetLink requests", 10.0)
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(OAM_USAGE, "GetLink"))
        .describe(
            "Maximum number of GetLink requests you can make per second, in this account in the \
             current region",
        ),
    published_row("oam", "L-AB9CB007", "Rate of UntagResource requests", 10.0)
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(OAM_USAGE, "UntagResource"))
        .describe(
            "Maximum number of UntagResource requests you can make per second, in this account \
             in the current region",
        ),
    published_row("oam", "L-143B6A4E", "Rate of DeleteSink requests", 10.0)
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(OAM_USAGE, "DeleteSink"))
        .describe(
            "Maximum number of DeleteSink requests you can make per second, in this account in \
             the current region",
        ),
    // observabilityadmin — the throttle class, including the row published at a rate of its own
    // and the account's PIPELINE plane, which is a count rather than a rate.
    published_row(
        "observabilityadmin",
        "L-A819B6E7",
        "StopThirdPartyTelemetryEnrichment throttle limit in transactions per second",
        1.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(
        CLOUDWATCH_USAGE,
        "StopThirdPartyTelemetryEnrichment",
    ))
    .describe(
        "The maximum number of StopThirdPartyTelemetryEnrichment calls per second per account \
         and per region",
    ),
    published_row(
        "observabilityadmin",
        "L-FF88077F",
        "ListThirdPartyTelemetryEnrichments throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(
        CLOUDWATCH_USAGE,
        "ListThirdPartyTelemetryEnrichments",
    ))
    .describe(
        "The maximum number of ListThirdPartyTelemetryEnrichments calls per second per account \
         and per region",
    ),
    published_row(
        "observabilityadmin",
        "L-EAAAE20E",
        "GetThirdPartyTelemetryEnrichment throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(CLOUDWATCH_USAGE, "GetThirdPartyTelemetryEnrichment"))
    .describe(
        "The maximum number of GetThirdPartyTelemetryEnrichment calls per second per account \
         and per region",
    ),
    published_row(
        "observabilityadmin",
        "L-928E7B34",
        "Pipelines with a CloudWatch Logs source",
        300.0,
    ),
    // omics — the ANALYTICS plane's annotation stores, counted at the same limit as the variant
    // stores beside them.
    published_row(
        "omics",
        "L-01A419C5",
        "Analytics - Maximum annotation stores",
        10.0,
    ),
    // osm — the memory plane's per-API rates, including the SPACE create published at the
    // tightest rate of that catalog.
    published_row("osm", "L-EED20E3E", "Rate of CreateSpace requests", 5.0)
        .period(1, "SECOND")
        .metered(call_count(OSM_USAGE, "CreateSpace")),
    published_row("osm", "L-A492174B", "Rate of BatchGetEvents requests", 50.0)
        .period(1, "SECOND")
        .metered(call_count(OSM_USAGE, "BatchGetEvents")),
    published_row("osm", "L-5F3F994F", "Rate of ListMemories requests", 50.0)
        .period(1, "SECOND")
        .metered(call_count(OSM_USAGE, "ListMemories")),
    // outposts — the site plane of the account and the Outpost plane of ONE site, each with the
    // whole sentence published under its own code.
    published_row("outposts", "L-3D389D34", "Outpost sites", 100.0).describe(
        "The maximum number of Outpost sites that you can create in this account in the current \
         region. An Outpost site is the customer-managed physical building where you power and \
         attach your Outpost equipment to the network.",
    ),
    published_row("outposts", "L-0B277C74", "Outposts per site", 10.0).describe(
        "The maximum number of Outposts that you can create per site. AWS Outposts includes \
         hardware and virtual resources known as Outposts. This quota limits your Outpost \
         virtual resources.",
    ),
];

/// RULE: each of these codes answers the quota published UNDER IT, with every member AWS
/// publishes for it, through the listing and through the single default read alike.
#[tokio::test]
async fn each_code_answers_the_row_published_under_it() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here are
    // the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let mut catalogs = std::collections::BTreeMap::new();
        for service_code in SERVICES {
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
#[tokio::test]
async fn a_row_publishes_the_sentence_its_code_carries() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    let mut pinned = 0_usize;
    for service_code in SERVICES {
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
                .and_then(pinned_sentence)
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
        ROWS.iter().filter_map(pinned_sentence).count(),
        "expected every pinned sentence to be served"
    );
}

/// RULE: a `ServiceCode` AWS publishes default quotas for answers them, so a code the inventory
/// registers never answers an empty `Quotas` list — and the service whose whole catalog this
/// suite sources answers exactly the rows it publishes, in the order it publishes them.
#[tokio::test]
async fn a_registered_code_publishes_the_catalog_aws_publishes_for_it() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    for service_code in SERVICES {
        let listed = default_quotas(&caller, service_code).await;
        assert!(
            !listed.is_empty(),
            "case {service_code}: a code AWS publishes quotas for answers rows, got an empty \
             listing"
        );
    }

    let codes: Vec<String> = default_quotas(&caller, "migrationhubstrategy")
        .await
        .iter()
        .map(|quota| quota["QuotaCode"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        codes, MIGRATION_HUB_STRATEGY_CATALOG,
        "case migrationhubstrategy: expected the whole published catalog in listing order, got \
         {codes:?}"
    );
}

/// RULE: a quota belongs to ONE service code, so a code of one of these services resolves
/// nothing under another.
#[tokio::test]
async fn a_code_resolves_under_its_own_service_code_only() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    let mut catalogs = std::collections::BTreeMap::new();
    for service_code in SERVICES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(&caller, service_code).await,
        );
    }

    for row in ROWS {
        for other in SERVICES.iter().filter(|code| **code != row.service_code) {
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
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let windows: BTreeSet<&str> = ROWS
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

    let limits: BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 10 && limits.contains(&1) && limits.contains(&300),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );

    let sentences = ROWS.iter().filter_map(pinned_sentence).count();
    assert!(
        sentences >= 10 && sentences < ROWS.len(),
        "expected sourced sentences beside the rows whose text no source states, got {sentences}"
    );
}
