// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows and published sentences the catalog serves for the certificate,
//! migration, database, observability, payment and private-CA service codes, over the wire.
//!
//! THE RULE: the catalog `ListAWSDefaultServiceQuotas` serves for a `ServiceCode` is the catalog
//! AWS publishes for that code — row for row and member for member. A code AWS publishes a quota
//! under answers a row, and the row answered under a code carries the `QuotaName`, `Value`,
//! `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `Description` AWS publishes
//! UNDER THAT CODE, in full and word for word: never a neighbour's, never a sentence cut short or
//! recased, never a member dropped. A code that resolves to nothing makes a quota that exists in
//! AWS look nonexistent, an absent `Description` makes a quota AWS describes look undescribed,
//! and a sentence restated here makes a client that diffs the published catalog against AWS see a
//! change AWS never made — which is the fault this suite exists to catch.
//!
//! The rows below span what the rule generalises over rather than one recorded response: eight
//! service codes, two of them catalogs this emulator published no row at all for; rows whose
//! whole sentence is published beside rows whose sentence no source states; sentences that close
//! with a stop and sentences that do not; the same class's sentence published with the Region in
//! both the cases AWS words it in; limits from 1 to 2000; rows published both ways round on
//! `Adjustable`; per-API rates carrying a one-second window and an `AWS/Usage` call count, a
//! metered count carrying the five-minute resource-count window and a series scoped to ONE
//! resource, and rows publishing neither window nor series; and planes counted per account, per
//! Region, per ACME endpoint, per site, per assessment and per resource.
//!
//! SOURCE for every expectation: AWS's published default-quota data for each `ServiceCode` (what
//! `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports) as the
//! recorded listing of that code states it — which `QuotaCode` publishes which quota, the name
//! AWS words it with, its limit, its unit, its adjustability, the window and `AWS/Usage`
//! dimensions of a measured row, and the sentence published under a code — which is where
//! `src/state/quota_rows/<code>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! A row whose own published sentence no source available here states carries the sentence of its
//! own CLASS or none at all, which is this catalog's choice rather than a published fact, so this
//! suite pins the sentence of the rows whose text is sourced and only bounds every other.
//!
//! The harness (`call_count`, `client`, `default_quotas`, `default_quotas_by_code`, `emulator`,
//! `pinned_sentence`, `published_row`, `resource_count`, `served_facts`,
//! `DESCRIPTION_MAX_LENGTH`) is the one `quota_workflow.rs` owns, so this suite keeps no second
//! copy of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, default_quotas, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, ACM_USAGE_SERVICE,
    DESCRIPTION_MAX_LENGTH,
};

/// The `AWS/Usage` display names the metered rows below are published under.
const OAM_USAGE: &str = "Observability Access Manager";
const CLOUDWATCH_USAGE: &str = "CloudWatch";
const PAYMENT_CRYPTOGRAPHY_USAGE: &str = "AWS Payment Cryptography";

/// The ACME endpoint a per-endpoint plane's count is scoped to, as the `ResourceId` dimension of
/// that plane's series names it.
const ACME_ENDPOINT_RESOURCE_ID: &str = "acme-endpoint/{endpointId}";

/// The service codes this suite reads.
const SERVICES: &[&str] = &[
    "acm",
    "migrationhubstrategy",
    "neptune",
    "oam",
    "observabilityadmin",
    "outposts",
    "payment-cryptography",
    "pca-connector-ad",
];

/// The table this suite pins.
const ROWS: &[PublishedRow] = &[
    // acm — the EXTERNAL ACCOUNT BINDINGS of one ACME endpoint: a counted plane, so it carries
    // the five-minute resource-count window and a series scoped to the endpoint it is counted
    // for, and its sentence names the plane with the abbreviation AWS publishes beside it.
    published_row(
        "acm",
        "L-E9B74925",
        "External account bindings per ACME endpoint",
        1000.0,
    )
    .period(5, "MINUTE")
    .metered(
        resource_count(ACM_USAGE_SERVICE, "ExternalAccountBindingsPerAcmeEndpoint")
            .scoped_to(ACME_ENDPOINT_RESOURCE_ID),
    )
    .describe("The maximum number of external account bindings (EABs) per ACME endpoint."),
    // migrationhubstrategy — the whole catalog, every row with the sentence published under its
    // own code: the servers of one assessment, the assessments of the AWS account, and the
    // assessments and import tasks that may be ACTIVE at once. None of the four closes with a
    // stop.
    published_row(
        "migrationhubstrategy",
        "L-649F667C",
        "Maximum Server per Assessment",
        300.0,
    )
    .describe("The maximum number of servers per assessment"),
    published_row(
        "migrationhubstrategy",
        "L-A80C6746",
        "Active Assessment Maximum",
        1.0,
    )
    .describe("The maximum number of concurrent active assessments"),
    published_row(
        "migrationhubstrategy",
        "L-7571197D",
        "Assessment Maximum",
        50.0,
    )
    .describe("The maximum number of assessments per AWS account"),
    published_row(
        "migrationhubstrategy",
        "L-33C4B34A",
        "Active Import Maximum",
        5.0,
    )
    .describe("The maximum number of concurrent active import tasks"),
    // neptune — the three planes the catalog published no row for: the cluster parameter groups
    // and the tags of one resource, and the cluster ROLES, whose name AWS capitalises the
    // resources it counts in.
    published_row("neptune", "L-5BB9A916", "DB cluster parameter groups", 50.0),
    published_row("neptune", "L-9AEE2A70", "DB cluster Roles", 5.0),
    published_row("neptune", "L-B3AC6773", "Tags per resource", 50.0),
    // oam — the LISTING of the links attached to a sink, a row of the per-API rate class this
    // service publishes as not adjustable, metered by that operation's call count and described
    // by the sentence the class is worded with.
    published_row("oam", "L-7EEA7BFD", "Rate of ListAttachedLinks requests", 10.0)
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(OAM_USAGE, "ListAttachedLinks"))
        .describe(
            "Maximum number of ListAttachedLinks requests you can make per second, in this \
             account in the current region",
        ),
    // observabilityadmin — the account's PIPELINE plane, a count rather than a rate, beside two
    // rows of the throttle class whose sentences word the Region in the two cases this service
    // publishes it in: capitalised on the connector listing, in lower case on the enrichment
    // read.
    published_row(
        "observabilityadmin",
        "L-928E7B34",
        "Pipelines with a CloudWatch Logs source",
        300.0,
    )
    .describe(
        "The maximum number of pipelines with a CloudWatch Logs source allowed per account per \
         Region",
    ),
    published_row(
        "observabilityadmin",
        "L-4E76C898",
        "ListConnectors throttle limit in transactions per second",
        5.0,
    )
    .fixed()
    .period(1, "SECOND")
    .describe("The maximum number of ListConnectors calls per second per account and per Region"),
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
    // outposts — the site plane of the account and the Outpost plane of ONE site, each with the
    // WHOLE sentence published under its own code: the plane, and the sentence this service
    // closes it with.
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
    // payment-cryptography — a catalog this emulator served no row for: the COMBINED symmetric
    // and asymmetric data-plane rates, each metered by its own plane's call-count series rather
    // than by one operation's, beside the key and alias planes counted at one allowance.
    published_row(
        "payment-cryptography",
        "L-B90266F0",
        "Combined rate of data plane requests (symmetric)",
        500.0,
    )
    .period(1, "SECOND")
    .metered(call_count(
        PAYMENT_CRYPTOGRAPHY_USAGE,
        "CryptographicOperationsSymmetric",
    )),
    published_row(
        "payment-cryptography",
        "L-BBE04029",
        "Combined rate of data plane requests (asymmetric)",
        20.0,
    )
    .period(1, "SECOND")
    .metered(call_count(
        PAYMENT_CRYPTOGRAPHY_USAGE,
        "CryptographicOperationsAsymmetric",
    )),
    published_row("payment-cryptography", "L-23280857", "Keys", 2000.0).describe(
        "The maximum number of keys you can have in this account in the current Region, \
         excluding deleted keys.",
    ),
    published_row("payment-cryptography", "L-10DEBB19", "Aliases", 2000.0).describe(
        "The maximum number of aliases you can have in this account in the current Region.",
    ),
    // pca-connector-ad — the second catalog this emulator served no row for: per-API rates
    // published over a one-second window with no usage series at all, each described by the
    // sentence this connector words its whole rate class with.
    published_row(
        "pca-connector-ad",
        "L-046630BB",
        "Rate of GetTemplate requests",
        50.0,
    )
    .period(1, "SECOND")
    .describe(
        "The maximum number of GetTemplate requests that you can perform in this account in the \
         current region per second.",
    ),
    published_row(
        "pca-connector-ad",
        "L-64E52FB9",
        "Rate of UntagResource requests",
        50.0,
    )
    .period(1, "SECOND")
    .describe(
        "The maximum number of UntagResource requests that you can perform in this account in \
         the current region per second.",
    ),
    published_row(
        "pca-connector-ad",
        "L-EE597D84",
        "Rate of ListTagsForResource requests",
        50.0,
    )
    .period(1, "SECOND")
    .describe(
        "The maximum number of ListTagsForResource requests that you can perform in this account \
         in the current region per second.",
    ),
    published_row(
        "pca-connector-ad",
        "L-F6A7C5A2",
        "Rate of GetConnector requests",
        50.0,
    )
    .period(1, "SECOND")
    .describe(
        "The maximum number of GetConnector requests that you can perform in this account in the \
         current region per second.",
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
        let mut catalogs = BTreeMap::new();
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

/// RULE: a row publishes the WHOLE sentence AWS publishes under its own code, word for word and
/// case for case, and every sentence the catalog serves fits the modelled bound.
#[tokio::test]
async fn a_row_publishes_the_whole_sentence_its_code_carries() {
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
/// registers never answers an empty `Quotas` list.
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
}

/// RULE: a quota belongs to ONE service code, so a code of one of these services resolves
/// nothing under another.
#[tokio::test]
async fn a_code_resolves_under_its_own_service_code_only() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    let mut catalogs = BTreeMap::new();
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
        metered >= 3 && metered < ROWS.len(),
        "expected metered rows beside rows that publish no usage series, got {metered} of {}",
        ROWS.len()
    );

    let limits: BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 8 && limits.contains(&1) && limits.contains(&2000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );

    let sentences: Vec<&str> = ROWS.iter().filter_map(pinned_sentence).collect();
    assert!(
        sentences.len() >= 10 && sentences.len() < ROWS.len(),
        "expected sourced sentences beside the rows whose text no source states, got {}",
        sentences.len()
    );
    // The class whose sentence this service publishes in both cases of the Region, and the
    // sentences that close with a stop beside the ones that do not: a sentence is pinned as
    // published rather than normalised here.
    assert!(
        sentences
            .iter()
            .any(|sentence| sentence.ends_with("per account and per Region"))
            && sentences
                .iter()
                .any(|sentence| sentence.ends_with("per account and per region")),
        "expected the Region worded in both published cases, got {sentences:?}"
    );
    assert!(
        sentences.iter().any(|sentence| sentence.ends_with('.'))
            && sentences.iter().any(|sentence| !sentence.ends_with('.')),
        "expected sentences closed with a stop beside sentences published without one"
    );
    // A sentence AWS publishes as more than one sentence is published in full: the shortest
    // pinned text here is one clause, the longest several.
    assert!(
        sentences
            .iter()
            .any(|sentence| sentence.matches(". ").count() >= 2),
        "expected a pinned sentence that AWS publishes as several, got {sentences:?}"
    );
}
