// SPDX-License-Identifier: CC0-1.0

//! The published default-quota catalogs of the licence, migration, messaging, database and
//! network service codes whose rows the catalog had no partition for, over the wire.
//!
//! THE RULE: for a `ServiceCode` AWS publishes default quotas for,
//! `ListAWSDefaultServiceQuotas` answers HTTP 200 with ONE row per quota code AWS publishes,
//! and each row carries the members published UNDER THAT CODE — the `QuotaName` AWS words it
//! with, its `Value`, its `Unit`, its `Adjustable` and `GlobalQuota` flags, the `Period` and
//! `UsageMetric` of a quota published as a rate, and a `QuotaArn` of the form
//! `arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>`. A 200 carrying an empty
//! `Quotas` list for a code whose quotas AWS publishes makes a whole service's limits
//! undiscoverable, which is the fault this suite exists to catch.
//!
//! The rows below span what the rule generalises over rather than one recorded response: ten
//! service codes, from a catalog of three rows to one of eight; limits from 1 to 2 000 000;
//! rows published both ways round on `Adjustable`; rows measured in `Gigabytes` and in
//! `Megabytes` beside the unitless counts; a rate class carrying a one-second window and an
//! `AWS/Usage` call count beside rows that publish neither, including two rates of one class
//! published at different allowances; and planes counted per Region, per account, per user,
//! per user group, per configuration, per broker, per policy, per rule group, per deployment,
//! per cluster, per subnet group, per data store, per workflow, per step group, per image set
//! and per import job.
//!
//! SOURCE for every expectation: AWS's published default-quota data for each `ServiceCode`
//! (what `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports)
//! as the recorded listing of that code states it — which `QuotaCode` publishes which quota,
//! the name AWS words it with, its limit, its unit, its adjustability, and for a rate row the
//! window and the `AWS/Usage` dimensions it is metered by — which is where
//! `src/state/quota_rows/<code>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and the
//! `@length 0..350` bound asserted on a served sentence.
//!
//! The harness (`call_count`, `client`, `codes_publishing`, `default_quotas_by_code`,
//! `emulator`, `DESCRIPTION_MAX_LENGTH`) is the one `quota_workflow.rs` owns, so this suite
//! keeps no second copy of it.

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, Metric,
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
    /// `(PeriodValue, PeriodUnit)` for a quota published as a RATE, `None` for a count.
    period: Option<(i32, &'static str)>,
    /// The API whose `AWS/Usage` call count meters a rate row, with the service's usage
    /// display name; `None` for a row the service publishes no usage series for.
    metric: Option<Metric>,
}

/// A countable, adjustable, per-Region row with no window and no usage series: the shape most
/// published quotas have.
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

    /// The window and the call count of a quota published as a per-API request RATE.
    const fn rate(mut self, api: &'static str) -> Self {
        self.period = Some((1, "SECOND"));
        self.metric = Some(call_count("NeptuneGraph", api));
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

/// The service codes this suite reads, each with the display name every row of it repeats.
const SERVICES: &[(&str, &str)] = &[
    (
        "license-manager-user-subscriptions",
        "AWS License Manager User Subscriptions",
    ),
    ("medical-imaging", "AWS Health Imaging"),
    ("memorydb", "Amazon MemoryDB"),
    ("mgn", "Application Migration"),
    ("migrationhuborchestrator", "Migration Hub Orchestrator"),
    ("mq", "Amazon MQ"),
    ("neptune-graph", "Amazon Neptune Analytics"),
    ("network-firewall", "AWS Network Firewall"),
    ("network-security-manager", "AWS Network Security Manager"),
    ("networkinsights", "Network Insights"),
];

/// The table this suite pins.
const ROWS: &[Row] = &[
    // license-manager-user-subscriptions — the user-based subscription class, published once
    // per licensed product, beside the instance plane of ONE user.
    row(
        "license-manager-user-subscriptions",
        "L-79A245D6",
        "User-based subscriptions for Visual Studio Enterprise",
        30.0,
    ),
    row(
        "license-manager-user-subscriptions",
        "L-8BE7CFDB",
        "Instance associations per user",
        25.0,
    ),
    row(
        "license-manager-user-subscriptions",
        "L-FA5F53F9",
        "User-based subscriptions for Visual Studio Professional",
        50.0,
    ),
    row(
        "license-manager-user-subscriptions",
        "L-792C9CCF",
        "User-based subscriptions for Office Professional Plus",
        50.0,
    ),
    // medical-imaging — the metadata plane of one image set and the folder plane of one
    // import job, both published as fixed, the metadata SIZE of a copied image set measured
    // in megabytes, and the deletion concurrency of one data store.
    row(
        "medical-imaging",
        "L-3A735C4C",
        "Maximum number of instances in an image set for GetImageSetMetadata",
        6000.0,
    )
    .fixed(),
    row(
        "medical-imaging",
        "L-82EB2111",
        "Maximum number of nested folders in a DICOM import job",
        10_000.0,
    )
    .fixed(),
    row(
        "medical-imaging",
        "L-50CE6E80",
        "Maximum uncompressed size of ImageSetMetadata for a CopyImageSet source or \
         destination image set",
        1024.0,
    )
    .unit("Megabytes")
    .fixed(),
    row(
        "medical-imaging",
        "L-2020885D",
        "Maximum concurrent DeleteImageSet requests per data store",
        100.0,
    ),
    row(
        "medical-imaging",
        "L-685AAB3A",
        "Maximum number of files in a DICOM import job",
        10_000.0,
    ),
    // memorydb — the per-Region planes and the per-user-group plane, every one of them named
    // with the engine the quota belongs to.
    row("memorydb", "L-7BC2A09E", "Nodes per Region (MemoryDB)", 300.0),
    row(
        "memorydb",
        "L-9DDCFD10",
        "Users per User Group (MemoryDB)",
        100.0,
    ),
    row(
        "memorydb",
        "L-8B9CD3D0",
        "Subnet groups per Region (MemoryDB)",
        300.0,
    ),
    row(
        "memorydb",
        "L-4BFB02AA",
        "User Groups per Region (MemoryDB)",
        200.0,
    ),
    row(
        "memorydb",
        "L-A1C3C09E",
        "Nodes per cluster (Cluster mode enabled) (MemoryDB)",
        90.0,
    ),
    row(
        "memorydb",
        "L-63EE95F8",
        "Subnets per subnet group (MemoryDB)",
        20.0,
    ),
    row(
        "memorydb",
        "L-48695EA8",
        "Parameter groups per Region (MemoryDB)",
        300.0,
    ),
    // mgn — the application plane, published as fixed, beside the network-migration, rule,
    // wave and source-server planes.
    row("mgn", "L-D5507441", "Max active applications", 200.0).fixed(),
    row(
        "mgn",
        "L-D617A7E7",
        "Max network migration definitions per account per Region",
        5.0,
    ),
    row(
        "mgn",
        "L-866BF8B4",
        "Max NSX security policy rules per network migration definition",
        2500.0,
    ),
    row("mgn", "L-BB9C7114", "Max archived waves", 10_000.0).fixed(),
    row(
        "mgn",
        "L-967C958D",
        "Max Total Source Servers Per AWS Account",
        50_000.0,
    )
    .fixed(),
    row("mgn", "L-0E532B45", "Max actions per source server", 100.0).fixed(),
    row("mgn", "L-322CA331", "Max actions per template", 100.0).fixed(),
    row("mgn", "L-9FD6E875", "Max active waves", 200.0).fixed(),
    // migrationhuborchestrator — the whole catalog of that code: the two per-workflow planes
    // and the workflow plane itself.
    row(
        "migrationhuborchestrator",
        "L-71F71C2E",
        "Maximum steps per step group",
        15.0,
    ),
    row("migrationhuborchestrator", "L-9E55B371", "Maximum workflows", 50.0),
    row(
        "migrationhuborchestrator",
        "L-FD489B05",
        "Maximum step groups per workflow",
        15.0,
    ),
    // mq — the revision plane, published as fixed, the control plane's burst allowance, the
    // storage plane measured in gigabytes, and the security-group plane of one broker.
    row("mq", "L-5EF2BBC7", "Revisions per configuration", 300.0).fixed(),
    row("mq", "L-5775772E", "API burst limit", 100.0).fixed(),
    row(
        "mq",
        "L-B0F7ED94",
        "Storage capacity per larger broker",
        200.0,
    )
    .unit("Gigabytes")
    .fixed(),
    row("mq", "L-8113B3FA", "Security groups per broker", 5.0).fixed(),
    row("mq", "L-D9C3728B", "API rate limit", 15.0).fixed(),
    // neptune-graph — the per-API request-rate class, each row fixed over a one-second window
    // and metered by its own API's call count.
    row(
        "neptune-graph",
        "L-BAD55E25",
        "Rate of TagResource API requests",
        25.0,
    )
    .fixed()
    .rate("TagResource"),
    row(
        "neptune-graph",
        "L-F4990E36",
        "Rate of ListGraphSnapshots API requests",
        25.0,
    )
    .fixed()
    .rate("ListGraphSnapshots"),
    row(
        "neptune-graph",
        "L-ACC6671C",
        "Rate of CreateGraphSnapshot API requests",
        10.0,
    )
    .fixed()
    .rate("CreateGraphSnapshot"),
    row(
        "neptune-graph",
        "L-145FBBEC",
        "Rate of DeletePrivateGraphEndpoint API requests",
        25.0,
    )
    .fixed()
    .rate("DeletePrivateGraphEndpoint"),
    // network-firewall — the Suricata rules size, published as fixed and the largest limit
    // this suite pins, beside the inspection plane of one policy and the two sharing planes.
    row(
        "network-firewall",
        "L-9E55B2E0",
        "Suricata rules string size",
        2_000_000.0,
    )
    .fixed(),
    row(
        "network-firewall",
        "L-4F6C862E",
        "TLS inspection configurations per policy",
        1.0,
    )
    .fixed(),
    row(
        "network-firewall",
        "L-9B5B9EFB",
        "Number of policies that can use the same rule group",
        1000.0,
    )
    .fixed(),
    row(
        "network-firewall",
        "L-00042DEC",
        "Number of firewalls that can use the same policy",
        1000.0,
    )
    .fixed(),
    row("network-firewall", "L-DBC1A782", "Resource filters", 50.0),
    row("network-firewall", "L-801F8132", "TLS configurations", 20.0),
    // network-security-manager — the scope-expression depth, published as fixed, beside the
    // two per-deployment planes and the template plane of the account.
    row(
        "network-security-manager",
        "L-9E165C73",
        "Scope expression depth",
        2.0,
    )
    .fixed(),
    row(
        "network-security-manager",
        "L-52A995F6",
        "Policies per deployment",
        2.0,
    )
    .fixed(),
    row(
        "network-security-manager",
        "L-3B39598A",
        "Scopes per deployment",
        1.0,
    )
    .fixed(),
    row(
        "network-security-manager",
        "L-B9F0D15B",
        "Templates per account",
        100.0,
    )
    .fixed(),
    row(
        "network-security-manager",
        "L-8D39D572",
        "Deployments per account",
        100.0,
    )
    .fixed(),
    row(
        "network-security-manager",
        "L-948719E3",
        "Templates per AWS WAF policy",
        2.0,
    )
    .fixed(),
    // networkinsights — one code serving both analyzers, so every row names the analyzer the
    // plane belongs to.
    row(
        "networkinsights",
        "L-B393345A",
        "Reachability Analyzer concurrent Analyses",
        100.0,
    ),
    row(
        "networkinsights",
        "L-06B98CB1",
        "Network Access Analyzer Access Scope Analyses",
        10_000.0,
    ),
    row(
        "networkinsights",
        "L-72DF2E0E",
        "Network Access Analyzer Access Scopes",
        1000.0,
    ),
    row(
        "networkinsights",
        "L-51CB2D5B",
        "Reachability Analyzer Paths",
        1000.0,
    ),
    row(
        "networkinsights",
        "L-2AC9F231",
        "Network Access Analyzer Concurrent Access Scope Analyses",
        25.0,
    ),
    row(
        "networkinsights",
        "L-44B7545B",
        "Reachability Analyzer Analyses",
        10_000.0,
    ),
];

/// RULE: each of these codes answers the quota published UNDER IT, with every member AWS
/// publishes for it, through the listing and through the single default read alike, and under
/// one code of its service only.
#[tokio::test]
async fn each_code_answers_the_quota_published_under_it() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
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
                "case {case}: an AWS-default quota's ARN names the Region, the service code \
                 and the quota code, got {listed}"
            );

            // A sentence is pinned by the suite that owns the published text
            // (`published_sentences_license_manager_user_subscriptions_through_networkinsights.rs`);
            // here it is pinned only as one within the modelled bound.
            let served = listed["Description"].as_str().unwrap_or_default();
            assert!(
                served.chars().count() <= DESCRIPTION_MAX_LENGTH,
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

/// RULE: every row of these catalogs names its own service — the code it is published for and
/// the display name the inventory registers that code under — so a client reading a row knows
/// which service's limit it holds.
#[tokio::test]
async fn every_row_names_the_service_it_belongs_to() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    for (service_code, service_name) in SERVICES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        for (quota_code, quota) in &catalog {
            let case = format!("{service_code}/{quota_code}");
            assert_eq!(
                (quota["ServiceCode"].clone(), quota["ServiceName"].clone()),
                (json!(service_code), json!(service_name)),
                "case {case}: a row names its own service and the name it is registered \
                 under, got {quota}"
            );
        }
    }
}

/// RULE: a code belongs to ONE service code, so a quota code of one of these services
/// resolves nothing under another — a row keyed under the wrong service would answer a limit
/// for a service that does not publish it.
#[tokio::test]
async fn a_code_resolves_under_its_own_service_code_only() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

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
        units.len() == 3 && units.contains("Gigabytes") && units.contains("Megabytes"),
        "expected the measured rows beside the unitless counts, got {units:?}"
    );

    let metered = ROWS.iter().filter(|row| row.metric.is_some()).count();
    assert!(
        metered >= 3 && metered < ROWS.len(),
        "expected metered rate rows beside rows that publish no usage series, got {metered} of \
         {}",
        ROWS.len()
    );

    let limits: std::collections::BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 10 && limits.contains(&1) && limits.contains(&2_000_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );
}
