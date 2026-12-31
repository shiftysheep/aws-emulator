// SPDX-License-Identifier: CC0-1.0

//! The `ServiceCode`s AWS's Service Quotas inventory publishes that this catalog had no entry
//! for, and the default-quota rows ten of those catalogs publish under the `QuotaCode`s their
//! recorded listings bind, over the wire.
//!
//! THE RULE, in two halves, both about the ONE catalog `ListServices` enumerates and the quota
//! listings resolve:
//!
//! * every `ServiceCode` AWS's integrated-service inventory publishes is in that catalog under
//!   the display name the inventory registers for it, and answers
//!   `ListAWSDefaultServiceQuotas` with HTTP 200 and a `Quotas` list — empty for a code whose
//!   published rows no source available here states, because the code itself exists. A
//!   refusal is reserved for a code that names no AWS service at all, so "this catalog carries
//!   no rows for it" is never what makes the call fail;
//! * a `QuotaCode` is the identity a client resolves a limit by, so every member of the row
//!   published under a code — `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`,
//!   `Period` and `UsageMetric` — is the member the service publishes UNDER THAT CODE and
//!   never a neighbouring quota's, and a quota is published under one code only.
//!
//! The rows below span what the rule generalises over rather than one recorded response: ten
//! service codes; counted planes beside measured quotas in seconds and in gigabytes; rows with
//! no window beside a five-minute and a one-second one; a row metered by an API call count
//! beside one metered by a summed resource count beside rows metered by nothing; adjustable
//! rows beside a hard limit; limits from 1 to 50 000; and quota names worded as a sentence, in
//! title case and as a single word.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of these service
//! codes (what `aws service-quotas list-services` and `aws service-quotas
//! list-aws-default-service-quotas --service-code <code>` report) and the recorded responses of
//! those two listings for which code publishes which quota and for the name, limit, unit,
//! adjustability, window and metric it states — which is where `src/state.rs` and
//! `src/state/quota_rows/<code>.rs` take each entry from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on a served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `served_facts`, `call_count`, `summed_unclassed_resource_count`,
//! `service_inventory`) is the one `quota_workflow.rs` owns, so this suite keeps no second copy
//! of it.

use std::collections::BTreeSet;

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas, default_quotas_by_code, emulator,
    published_row, resource_count, served_facts, service_inventory, summed_resource_count,
    PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The ten catalogs whose rows this suite pins.
const SERVICE_CODES: &[&str] = &[
    "amplifygen3",
    "emr-serverless",
    "inspector2",
    "kinesisanalytics",
    "license-manager",
    "logs",
    "lookoutvision",
    "m2",
    "mediaconnect",
    "medialive",
];

/// The `AWS/Usage` DISPLAY names these services' usage is published under, which are the
/// `Service` dimension of every metered row of their catalogs.
const AMPLIFY_GEN3_USAGE: &str = "AmplifyGen3";
const EMR_SERVERLESS_USAGE: &str = "EMR Serverless";
const LOGS_USAGE: &str = "Logs";

/// The `(ServiceCode, ServiceName)` pairs AWS's integrated-service inventory publishes that
/// this catalog is asserted to enumerate, every one of them a code whose
/// `ListAWSDefaultServiceQuotas` call must be ANSWERED rather than refused.
///
/// SOURCE: the recorded `ListServices` response, which reports each of these codes under
/// exactly this display name. They span the shapes a registered code takes: a code carrying a
/// digit, single-word codes, and codes with one and with two hyphens.
const INVENTORY_CODES: &[(&str, &str)] = &[
    ("amplifygen3", "AWS Amplify Gen3"),
    ("assurance", "AWS Assurance"),
    ("cloudwatchprofiles", "Amazon CloudWatch Profiles"),
    ("end-user-messaging", "AWS End User Messaging"),
    ("network-security-manager", "AWS Network Security Manager"),
    ("osm", "Amazon OpenSearch Memory"),
    // A code whose published rows this catalog does not carry yet, so the rule below is
    // asserted over both sides: an inventoried code answers its listing whether or not the
    // catalog holds rows for it.
    ("snow-device-management", "AWS Snow Device Management"),
];

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // amplifygen3 — two MEASURED quotas, in the two units this service publishes them in:
        // the timeout of one hosting-compute invocation in seconds, published as a HARD limit,
        // and the account's source upload storage in gigabytes over the five-minute window
        // that row is published over, metered by the resource count of that storage.
        published_row(
            "amplifygen3",
            "L-2C5A1F23",
            "Max timeout per hosting compute function invocation",
            60.0,
        )
        .unit("Seconds")
        .fixed(),
        published_row(
            "amplifygen3",
            "L-886D63B5",
            "Max total source upload storage per account",
            50.0,
        )
        .unit("Gigabytes")
        .period(5, "MINUTE")
        .metered(resource_count(
            AMPLIFY_GEN3_USAGE,
            "TotalSourceUploadStorageGB",
        )),
        // emr-serverless — the account's concurrency plane, metered by a resource count this
        // service publishes SUMMED rather than taken at its largest, beside the FLEX plane at
        // the same limit, metered by the flex series of the same shape.
        published_row(
            "emr-serverless",
            "L-D05C8A75",
            "Max concurrent vCPUs per account",
            16.0,
        )
        .metered(summed_resource_count(EMR_SERVERLESS_USAGE, "vCPU")),
        published_row(
            "emr-serverless",
            "L-1F2073CE",
            "Max concurrent flex vCPUs per account",
            16.0,
        )
        .metered(summed_resource_count(EMR_SERVERLESS_USAGE, "vCPUFlex")),
        // inspector2 — a plane AWS publishes as NOT adjustable, beside the hard timeout of
        // amplifygen3 above.
        published_row("inspector2", "L-3CFEE10A", "Number of Suppression Rules", 500.0).fixed(),
        // kinesisanalytics — a counted plane of the account beside three capacity planes, two
        // of them named for the runtime they belong to.
        published_row("kinesisanalytics", "L-3729A2EF", "Application count", 100.0),
        published_row(
            "kinesisanalytics",
            "L-59171AE6",
            "Input Parallelism in input streams for SQL applications",
            64.0,
        )
        .fixed(),
        published_row(
            "kinesisanalytics",
            "L-90BEDB9D",
            "SQL Kinesis Processing Units (KPUs)",
            8.0,
        ),
        published_row(
            "kinesisanalytics",
            "L-3A88E041",
            "Apache Flink Kinesis Processing Units (KPUs)",
            64.0,
        ),
        // license-manager — the largest limit of this set, counted per ORGANISATION, beside
        // two planes counted for the account and for one ruleset.
        published_row(
            "license-manager",
            "L-30F617EC",
            "Number of instances aggregated per license asset group per organization",
            50_000.0,
        ),
        published_row("license-manager", "L-CDB75D7A", "License configurations", 25.0),
        published_row(
            "license-manager",
            "L-A6872F54",
            "Rules per custom license asset ruleset",
            5.0,
        )
        .fixed(),
        // logs — the two planes of this service's API throttles: a BURST allowance, which
        // publishes no window and no series, and a SUSTAINED rate over one second metered by
        // that operation's own call count.
        published_row(
            "logs",
            "L-FB8CE9B0",
            "PutBearerTokenAuthentication throttle limit in transactions per second in a burst",
            10.0,
        )
        .fixed(),
        published_row(
            "logs",
            "L-9D43025B",
            "DescribeSubscriptionFilters throttle limit in transactions per second",
            5.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(LOGS_USAGE, "DescribeSubscriptionFilters")),
        // lookoutvision — a counted plane of the account beside a per-second request rate.
        published_row("lookoutvision", "L-64685F61", "Maximum number of projects", 100.0),
        published_row(
            "lookoutvision",
            "L-9A58AC7A",
            "Maximum number of DetectAnomalies API requests per second",
            10.0,
        )
        .period(1, "SECOND"),
        // m2 — the smallest limit of this set, counted on ONE environment, beside two planes
        // this service words in title case.
        published_row(
            "m2",
            "L-5D943D0B",
            "Max number of EFS filesystems per environment",
            1.0,
        ),
        published_row(
            "m2",
            "L-24ACBEAE",
            "Max Instances Per High Availability Environment",
            12.0,
        ),
        published_row("m2", "L-00464274", "Max Applications Per AWS Account", 20.0),
        // mediaconnect — a one-word plane of the account beside two planes this service names
        // as a single concatenated word apiece.
        published_row("mediaconnect", "L-A99016A8", "Flows", 20.0),
        published_row("mediaconnect", "L-6C50CD26", "RouterNetworkInterfaces", 10.0),
        published_row(
            "mediaconnect",
            "L-1D9B2049",
            "StandardTypeDestinationEndpoints",
            1000.0,
        ),
        // medialive — the channels of the account beside the two template planes of its
        // monitoring surface.
        published_row("medialive", "L-D1AFAF75", "Channels", 5.0),
        published_row("medialive", "L-9E4BC4C0", "CloudWatch Alarm Templates", 200.0),
        published_row(
            "medialive",
            "L-019F695A",
            "EventBridge Rule Template Groups",
            20.0,
        ),
    ]
}

/// The rows of one service code, in the order the table states them.
fn rows_of(service_code: &str) -> Vec<PublishedRow> {
    rows()
        .into_iter()
        .filter(|row| row.service_code == service_code)
        .collect()
}

/// RULE: a quota one of these services publishes answers its OWN code, carrying that quota's
/// published facts — through the listing, through the single default read and through the
/// applied read alike — and it is published under that one code only.
#[tokio::test]
async fn every_sourced_binding_answers_its_own_code() {
    let engine = emulator();

    // Two Regions, because a binding is a fact of the published catalog rather than of one
    // Region's view of it.
    for region in ["us-west-2", "ap-northeast-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows_of(service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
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
                    "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
                );

                // No source available here states the sentence these services publish under
                // their codes, so nothing about the text is pinned beyond the modelled bound a
                // served one has to fit.
                let served = listed["Description"].as_str().unwrap_or_default();
                assert!(
                    served.chars().count() <= DESCRIPTION_MAX_LENGTH,
                    "case {case}: a published sentence fits the modelled bound, got {} \
                     characters",
                    served.chars().count()
                );

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

                let pair = json!({"ServiceCode": service_code, "QuotaCode": row.quota_code});
                let single = caller
                    .ok("GetAWSDefaultServiceQuota", pair.clone())
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );

                // The APPLIED read resolves the same quota at the same default: the value in
                // force for a code with no increase behind it is that code's published default.
                let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
                assert_eq!(
                    (
                        applied["QuotaCode"].clone(),
                        applied["QuotaName"].clone(),
                        applied["Value"].clone(),
                        applied["Unit"].clone(),
                    ),
                    (
                        json!(row.quota_code),
                        json!(row.quota_name),
                        json!(row.value),
                        json!(row.unit),
                    ),
                    "case {case}: the applied read resolves the same quota at its published \
                     default, got {applied}"
                );
            }
        }
    }
}

/// RULE: a `ServiceCode` AWS's inventory publishes is enumerated under its registered display
/// name and ANSWERS the default-quota listing with HTTP 200 and a `Quotas` list — whether or
/// not this catalog carries rows for it.
#[tokio::test]
async fn an_inventoried_code_is_enumerated_and_answers_its_listing() {
    let engine = emulator();

    for region in ["eu-west-1", "us-east-1"] {
        let caller = client(&engine, region);
        let inventory = service_inventory(&caller).await;

        let mut with_rows = 0_usize;
        let mut without_rows = 0_usize;
        for (service_code, service_name) in INVENTORY_CODES {
            let case = format!("{region} {service_code}");
            let registered = inventory
                .iter()
                .find(|service| service["ServiceCode"] == json!(service_code))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: the inventory a client discovers codes from must enumerate \
                         it, got {} entries",
                        inventory.len()
                    )
                });
            assert_eq!(
                registered["ServiceName"],
                json!(service_name),
                "case {case}: expected the display name the inventory registers for this code, \
                 got {registered}"
            );

            for operation in ["ListAWSDefaultServiceQuotas", "ListServiceQuotas"] {
                let (status, body) = caller
                    .call(operation, &json!({"ServiceCode": service_code}))
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case}: {operation} must answer a code the inventory publishes, got \
                     HTTP {status} with {body}"
                );
                let quotas = body["Quotas"].as_array().unwrap_or_else(|| {
                    panic!("case {case}: {operation} must carry a Quotas list, got {body}")
                });
                if operation == "ListAWSDefaultServiceQuotas" {
                    if quotas.is_empty() {
                        without_rows += 1;
                    } else {
                        with_rows += 1;
                    }
                }
            }

            // Every row the listing serves names this code and the registered display name.
            let served = default_quotas(&caller, service_code).await;
            for quota in &served {
                assert_eq!(
                    (quota["ServiceCode"].clone(), quota["ServiceName"].clone()),
                    (json!(service_code), json!(service_name)),
                    "case {case}: every row names its own service, got {quota}"
                );
            }
        }

        // Both sides of the rule are exercised: a newly catalogued code whose published rows
        // this catalog carries, and codes whose rows it does not yet carry.
        assert!(
            with_rows >= 1 && without_rows >= 1,
            "case {region}: the table must span inventoried codes with and without published \
             rows, got {with_rows} and {without_rows}"
        );
    }
}

/// The pinned table spans the class it asserts rather than one recorded row: all ten catalogs,
/// both adjustabilities, three units, three window shapes, metered beside unmetered rows, and
/// limits across five orders of magnitude.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();
    let services: BTreeSet<&str> = rows.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let units: BTreeSet<&str> = rows.iter().map(|row| row.unit).collect();
    let windows: BTreeSet<Option<(i64, &str)>> = rows.iter().map(|row| row.period).collect();
    let limits: BTreeSet<u64> = rows.iter().map(|row| row.value as u64).collect();
    assert!(
        units.len() == 3
            && windows.len() == 3
            && rows.iter().any(|row| row.adjustable)
            && rows.iter().any(|row| !row.adjustable)
            && rows.iter().any(|row| row.metric.is_some())
            && rows.iter().any(|row| row.metric.is_none())
            && limits.len() >= 8
            && limits.contains(&1)
            && limits.contains(&50_000),
        "expected the table to span the units {units:?}, the windows {windows:?}, both \
         adjustabilities, metered and unmetered rows and the limits {limits:?} these catalogs \
         publish"
    );
}
