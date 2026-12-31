// SPDX-License-Identifier: CC0-1.0

//! A default-quota row carries the quota published under ITS OWN `QuotaCode`, asserted over
//! the nine catalogs this group covers (`ebs`, `ecr`, `elasticfilesystem`,
//! `elasticloadbalancing`, `fms`, `fsx`, `kms`, `quicksight` and `rds`).
//!
//! THE RULE: for a given `ServiceCode`, `ListAWSDefaultServiceQuotas` serves the default
//! quotas that service publishes, each row keyed by its `QuotaCode` and carrying the
//! `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and
//! `Description` AWS publishes UNDER THAT CODE — never a neighbouring quota's — and a code
//! AWS publishes answers a row rather than nothing. So:
//!
//! * BINDING: each pinned code is published exactly once in its service's catalog and reports
//!   its own quota's facts, through the listing, through the single `GetAWSDefaultServiceQuota`
//!   read and through the applied plane alike.
//! * IDENTITY: one quota is published under one code, so a plane whose code a sourced binding
//!   took answers that code no longer — it is published under the code AWS publishes it under,
//!   or, where no source names one, under no row at all.
//!
//! SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of each of the nine service
//! codes, which states which quota a code publishes and the members it publishes under it, as
//! `src/state/quota_rows.rs` and `src/state/quota_rows/*.rs` carry them. Where that recording
//! states a quota but not one of its members, the row tables name beside the row the class the
//! member was taken from and this suite pins nothing about it
//! ([`RowSentence::Unpublished`] for such a sentence). No value here is a per-run one: a
//! published catalog row is the same for every caller and every Region.
//!
//! The table spans what the rule generalises over rather than repeating one recorded row: nine
//! services; per-API rates beside counted planes, capacity planes measured in TiB, GiB and
//! MBps, and retention limits counted in days; adjustable rows beside hard limits; limits from
//! 0 to 100 000; the one-second window a rate is published over beside the five-minute window
//! a resource count is published over, the one-hour window Amazon RDS publishes its counts
//! over and rows published over no window at all; rows metered by an `AWS/Usage` call count,
//! rows metered by a resource count and rows metered by nothing — including a call count
//! published under the display name of the API it meters rather than under the service's own,
//! because the series counts that API's whole usage rather than one operation's calls.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `served_facts`, `call_count`, `resource_count`) is the one
//! `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, Client, PublishedRow,
};

/// The nine catalogs this suite covers.
const SERVICE_CODES: &[&str] = &[
    "ebs",
    "ecr",
    "elasticfilesystem",
    "elasticloadbalancing",
    "fms",
    "fsx",
    "kms",
    "quicksight",
    "rds",
];

/// The `AWS/Usage` display name AWS KMS publishes its call counts under.
const KMS_USAGE_SERVICE: &str = "KMS";

/// The `AWS/Usage` display name Amazon ECR publishes its counts under.
const ECR_USAGE_SERVICE: &str = "ECR";

/// The `AWS/Usage` display name Elastic Load Balancing publishes its resource counts under.
const ELB_USAGE_SERVICE: &str = "Elastic Load Balancing";

/// The `AWS/Usage` display name Amazon RDS publishes its resource counts under.
const RDS_USAGE_SERVICE: &str = "RDS";

/// The `AWS/Usage` display name the RDS Data API's call counts are published under, which is
/// the Data API's own rather than the service's ([`RDS_USAGE_SERVICE`]).
const RDS_DATA_API_USAGE_SERVICE: &str = "RDS Data API";

/// The rows this suite pins, one block per service code.
const ROWS: &[PublishedRow] = &[
    // kms — the `DeleteAlias` rate, one of the per-operation rate class: the one-second
    // window, that operation's call count and the sentence KMS publishes for the class with
    // the operation named in it. Beside it the rate SHARED across every request that uses an
    // RSA key for a cryptographic operation, which is published over the same window but with
    // no operation's call count, because it throttles no single operation.
    published_row("kms", "L-1F75ADD1", "DeleteAlias request rate", 15.0)
        .period(1, "SECOND")
        .metered(call_count(KMS_USAGE_SERVICE, "DeleteAlias"))
        .describe(
            "Maximum DeleteAlias requests per second. When you reach this quota, KMS rejects \
             requests for this operation for the remainder of the interval.",
        ),
    published_row(
        "kms",
        "L-2AC98190",
        "Cryptographic operations (RSA) request rate",
        1000.0,
    )
    .period(1, "SECOND")
    .metered(call_count(KMS_USAGE_SERVICE, "CryptographicOperationsRsa")),
    // ebs — the provisioned-storage plane of one volume type, which names the TiB it is
    // counted in in its own name; the IOPS a type's volumes may be MODIFIED to; and the
    // fast-snapshot-restore plane of the Region, a count with no window.
    published_row(
        "ebs",
        "L-82ACEF56",
        "Storage for Throughput Optimized HDD (st1) volumes, in TiB",
        50.0,
    )
    .describe(
        "The maximum aggregated amount of storage, in TiB, that can be provisioned across \
         Throughput Optimized HDD (st1) volumes in this Region.",
    ),
    published_row(
        "ebs",
        "L-35B31D98",
        "IOPS modifications for Provisioned IOPS SSD (io2) volumes",
        100_000.0,
    )
    .describe(
        "The maximum aggregated number of IOPS that can be requested in volume modifications \
         across Provisioned IOPS SSD (io2) volumes in this Region.",
    ),
    published_row("ebs", "L-631ECBD3", "Fast snapshot restore", 5.0),
    // ecr — the REPOSITORY plane of the account, metered by that plane's resource count over
    // the five-minute window those counts are published over; the unique DESTINATIONS a
    // replication configuration replicates to, which is a different quota from the rules
    // themselves; and the RULE plane of one lifecycle policy.
    published_row("ecr", "L-CFEB8E8D", "Registered repositories", 100_000.0)
        .period(5, "MINUTE")
        .metered(resource_count(ECR_USAGE_SERVICE, "RepositoryCount"))
        .describe(
            "The maximum number of repositories that you can create in this account in the \
             current Region.",
        ),
    published_row(
        "ecr",
        "L-24725E9A",
        "Unique destinations across all rules in a replication configuration",
        25.0,
    )
    .fixed(),
    published_row("ecr", "L-8BE1781E", "Rules per lifecycle policy", 50.0).fixed(),
    // elasticfilesystem — the FILE LOCKS a file system may hold at once and the mount targets
    // of ONE Availability Zone, both published as hard limits.
    published_row("elasticfilesystem", "L-509A1582", "EFS file locks", 512.0).fixed(),
    published_row(
        "elasticfilesystem",
        "L-6D380DD0",
        "Mount targets per Availability Zone",
        1.0,
    )
    .fixed(),
    // elasticloadbalancing — the RESERVED capacity of the Region for Gateway Load Balancers,
    // published with nothing reserved; the RESERVED capacity of ONE Application Load Balancer,
    // whose sentence spells the capacity units out in the PLURAL where the quota's own name
    // parenthesises the singular; the per-Region Network Load Balancer plane, metered by that
    // plane's resource count and published over no window; and the sentence of the reserved
    // capacity of one Gateway Load Balancer per availability zone, in the same plural form.
    published_row(
        "elasticloadbalancing",
        "L-7A15E3C5",
        "Reserved Gateway Load Balancer Capacity Units (LCU) per Region",
        0.0,
    ),
    published_row(
        "elasticloadbalancing",
        "L-0BB7B635",
        "Reserved Application Load Balancer Capacity Units (LCU) per Application Load Balancer",
        15_000.0,
    ),
    published_row(
        "elasticloadbalancing",
        "L-69A177A2",
        "Network Load Balancers per Region",
        50.0,
    )
    .metered(resource_count(
        ELB_USAGE_SERVICE,
        "NetworkLoadBalancersPerRegion",
    )),
    published_row(
        "elasticloadbalancing",
        "L-9E6F9012",
        "Reserved Gateway Load Balancer Capacity Units (LCU) per Gateway Load Balancer, per \
         availability zone",
        45_000.0,
    )
    .describe(
        "The maximum number of Reserved Gateway Load Balancer Capacity Units (LCUs) per \
         Gateway Load Balancer, per availability zone",
    ),
    // fms — the ADMINS one organization may have, and the sentence published for the
    // custom-managed application lists a content-audit policy may use for rules that allow all
    // traffic, which this service publishes with two spaces where the word `custom` would
    // stand.
    published_row(
        "fms",
        "L-74591874",
        "Admins per organization in Firewall Manager",
        10.0,
    )
    .fixed(),
    published_row(
        "fms",
        "L-3DCEAE01",
        "Custom managed application lists for rules that allow all traffic",
        1.0,
    )
    .describe(
        "The maximum number of  managed application lists for rules that allow all traffic in \
         a Firewall Manager content audit security group policy.",
    ),
    // fsx — the THROUGHPUT capacity of one Lustre deployment, in the MBps its sentence names,
    // and the STORAGE CAPACITY of another, in the GiB its sentence names.
    published_row(
        "fsx",
        "L-0CD18A5D",
        "Lustre Persistent Intelligent-Tiering throughput capacity",
        100_000.0,
    ),
    published_row(
        "fsx",
        "L-C8640C82",
        "Lustre Persistent_1 storage capacity",
        100_800.0,
    ),
    // quicksight — the DAYS an in-folder conversation's history is retained for, a hard
    // limit, and the RESOURCES one chat agent may reach, with the sentence the recording
    // states under its code.
    published_row(
        "quicksight",
        "L-CD5C557E",
        "In-folder conversation history retention in days",
        750.0,
    )
    .fixed(),
    published_row(
        "quicksight",
        "L-9715A85D",
        "Maximum number of resources per chat agent",
        20.0,
    )
    .fixed()
    .describe("The maximum number of resources that can be associated with a chat agent."),
    // rds — the IAM-ROLE plane of ONE DB INSTANCE, metered by its own series over the one-hour
    // window this service publishes its counts over; the per-second REQUEST plane of the
    // Aurora Serverless v1 Data API, a hard limit over a one-second window metered by the Data
    // API's own call count; and the INTEGRATION plane of the account, with the sentence the
    // recording states for it.
    published_row("rds", "L-DD2301CA", "IAM roles per DB instance", 5.0)
        .period(1, "HOUR")
        .metered(resource_count(RDS_USAGE_SERVICE, "DBInstanceRoles")),
    published_row("rds", "L-ECDFB241", "Data API requests per second", 1000.0)
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(RDS_DATA_API_USAGE_SERVICE, "All"))
        .describe(
            "The maximum number of requests to the Data API per second allowed for this \
             account in the current AWS Region. This quota only applies to Amazon Aurora \
             Serverless v1 clusters.",
        ),
    // The DB SHARD GROUP plane of the account: a count published over the FIVE-MINUTE window
    // this service publishes it on, metered by the resource count of the series the shard
    // groups are counted as, with the sentence the recording states under the code.
    published_row("rds", "L-75AC651F", "DB shard groups", 5.0)
        .period(5, "MINUTE")
        .metered(resource_count(RDS_USAGE_SERVICE, "DBShardGroup"))
        .describe(
            "The maximum number of DB shard groups for Aurora Limitless Database in this \
             account in the current Region",
        ),
    published_row("rds", "L-CB9BE6F8", "Integrations", 100.0)
        .fixed()
        .period(1, "HOUR")
        .metered(resource_count(RDS_USAGE_SERVICE, "Integrations"))
        .describe(
            "The maximum number of integrations allowed in this account in the current AWS \
             Region",
        ),
];

/// The planes a sourced binding above DISPLACED and for which no source available here names
/// a code: published under NO row, rather than under a neighbouring quota's code or under a
/// code minted for them here.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of each service code states the
/// quota published under every code this catalog had served these planes from, while naming no
/// code for the planes themselves.
const UNCITED: &[(&str, &str)] = &[
    ("ebs", "Rate of DeleteVolume requests"),
    ("ebs", "Rate of DescribeVolumesModifications requests"),
    ("ecr", "Repository policy length"),
    ("ecr", "Rate of BatchDeleteImage requests"),
    ("elasticfilesystem", "Rate of CreateAccessPoint requests"),
    ("elasticfilesystem", "Rate of CreateFileSystem requests"),
    ("elasticfilesystem", "Rate of PutLifecycleConfiguration requests"),
    ("elasticloadbalancing", "Security groups per load balancer"),
    ("elasticloadbalancing", "Listeners per Gateway Load Balancer"),
    ("fms", "Rate of GetPolicy requests"),
    ("fms", "Rate of AssociateThirdPartyFirewall requests"),
    ("fsx", "Lustre total storage capacity"),
    ("fsx", "OpenZFS snapshots per volume"),
    ("fsx", "Rate of CreateFileSystem requests"),
];

/// Every catalog this suite walks, each keyed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(caller, service_code).await,
        );
    }
    catalogs
}

/// Every pinned code publishes the quota its OWN code carries — name, limit, unit,
/// adjustability, window, series and sentence — through the listing, the single default read
/// and the applied plane alike.
#[tokio::test]
async fn a_row_carries_the_quota_published_under_its_own_code() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalogs = catalogs(&caller).await;

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the code to be published, got the codes {:?}",
                    catalogs[row.service_code].keys().collect::<Vec<_>>()
                )
            });
        let read = caller.ok("GetAWSDefaultServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            &read, listed,
            "case {case}: the listing carries the record the single read returns, got {read} \
             and {listed}"
        );
        assert_eq!(
            served_facts(&read),
            row.expected_facts(),
            "case {case}: expected the members published under this code, got {read}"
        );
        if let Some(sentence) = pinned_sentence(row) {
            assert_eq!(
                read["Description"],
                json!(sentence),
                "case {case}: expected the sentence published under this code, got {read}"
            );
        }

        // The applied plane resolves the same quota under the same code, and with nothing
        // applied over it reports the published default and the published sentence.
        let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
        assert_eq!(
            (
                applied["QuotaName"].clone(),
                applied["Value"].clone(),
                applied["Description"].clone(),
            ),
            (
                json!(row.quota_name),
                json!(row.value),
                read["Description"].clone(),
            ),
            "case {case}: the applied read resolves the same quota at its default, got {applied}"
        );
    }
}

/// One quota is published under ONE code: a pinned row is the only holder of its quota, and a
/// plane a sourced binding displaced, for which no source names a code, is published under no
/// row at all.
#[tokio::test]
async fn a_displaced_plane_answers_the_code_it_left_no_longer() {
    let engine = emulator();
    let caller = client(&engine, "us-east-2");
    let catalogs = catalogs(&caller).await;

    for (service_code, displaced) in UNCITED {
        let holders = codes_publishing(&catalogs[*service_code], displaced);
        assert!(
            holders.is_empty(),
            "case {service_code} {displaced:?}: a plane with no code of its own is published \
             under no row, got {holders:?}"
        );
    }

    for row in ROWS {
        let holders = codes_publishing(&catalogs[row.service_code], row.quota_name);
        assert_eq!(
            holders,
            vec![row.quota_code],
            "case {} {:?}: expected the quota under exactly its own code, got {holders:?}",
            row.service_code,
            row.quota_name
        );
    }

    // Over the WHOLE catalog of each covered service, not only the rows pinned above: a
    // `QuotaName` names one quota, so no row borrows a neighbour's identity.
    for service_code in SERVICE_CODES {
        let mut by_name: BTreeMap<&str, &str> = BTreeMap::new();
        for (code, quota) in &catalogs[service_code] {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            if let Some(held) = by_name.insert(name, code) {
                panic!(
                    "case {service_code} {name:?}: one quota is published under one code, got \
                     both {held} and {code}"
                );
            }
        }
    }
}

/// A guard on the TABLE above rather than on the emulator: the rows must span the class the
/// rule generalises over, or the assertions are one recorded row shape repeated.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let windows: BTreeSet<Option<(i64, &str)>> = ROWS.iter().map(|row| row.period).collect();
    assert!(
        windows.len() >= 4,
        "expected the table to span the windows a row is published over, got {windows:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );
    assert!(
        ROWS.iter().any(|row| row
            .metric
            .as_ref()
            .is_some_and(|metric| metric.metric_name == "CallCount"))
            && ROWS.iter().any(|row| row
                .metric
                .as_ref()
                .is_some_and(|metric| metric.metric_name == "ResourceCount"))
            && ROWS.iter().any(|row| row.metric.is_none()),
        "expected the table to span the metric shapes a row publishes"
    );
    // The Data API rate row is metered under the DATA API's own `AWS/Usage` display name
    // rather than under its service's, so the table spans a row whose series names something
    // other than the service the quota is published under.
    assert!(
        ROWS.iter().any(|row| row.metric.as_ref().is_some_and(|metric| {
            metric.usage_service == RDS_DATA_API_USAGE_SERVICE
        })),
        "expected the table to span a row metered under its own display name"
    );
    assert!(
        ROWS.iter().any(|row| pinned_sentence(row).is_some())
            && ROWS.iter().any(|row| pinned_sentence(row).is_none()),
        "expected the table to span both sentence provenances"
    );

    let values: BTreeSet<String> = ROWS.iter().map(|row| row.value.to_string()).collect();
    assert!(
        values.len() >= 10,
        "expected the table to span the limits a row is published at, got {values:?}"
    );
}
