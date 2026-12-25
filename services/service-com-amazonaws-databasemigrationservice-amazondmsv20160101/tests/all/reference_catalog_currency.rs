// SPDX-License-Identifier: CC0-1.0

//! What the two read-only DMS reference catalogs PUBLISH, over the real wire path (`POST /`
//! with `X-Amz-Target: AmazonDMSv20160101.<Operation>`): the release each endpoint-type pair
//! is dated at, and the replication instances a caller can order.
//!
//! The rules under test:
//!
//! 1. `DescribeEndpointTypes` dates every entry at the DMS replication engine release that
//!    entry's support arrived in, per (engine, DIRECTION) pair rather than per engine, and
//!    publishes no `ReplicationInstanceEngineMinimumVersion` at all for a pair DMS carried
//!    before it reported the member. A release it names is one a replication instance can
//!    still be ordered on, so a caller pinning its instance from this catalog never has to
//!    ask for a version this service does not offer.
//! 2. `DescribeOrderableReplicationInstances` publishes one entry per offered engine version,
//!    offered instance class and storage type. The offered classes are the sizes of the
//!    CURRENT class generations, minus the ones DMS has stopped offering: being a class a
//!    create ACCEPTS and being a class an order is OFFERED are two different things, so a
//!    class DMS accepts but no longer offers is published by no entry while still being
//!    orderable through a create.
//! 3. The storage an entry publishes as its `DefaultAllocatedStorage` is the storage a create
//!    of that class that asks for none allocates, and that allowance follows the class's
//!    family: a burstable class carries less of it than a compute- or memory-optimized one.
//!
//! The rows span what the rules generalise over: which engine and direction an entry is for
//! (dated pairs released across five DMS minor versions, both directions of an engine DMS
//! runs each way, and undated pairs), which class family and size an offer is for (the newest
//! memory-optimized generation in every size it is offered in, a burstable size still
//! offered, a burstable size no longer offered, and previous generations), which engine
//! version and storage type the offer carries, and which family the storage allowance follows.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    ENGINE_VERSIONS, ORDERABLE_STORAGE_TYPES,
};

use crate::migration_task_slice::{text, Emulator, REGION};
use crate::orderable_replication_instances::{number, offer, whole_catalog, zones_of};

/// The report the endpoint-type rules are read through.
const ENDPOINT_TYPES: &str = "DescribeEndpointTypes";

/// The sizes DMS offers the newest memory-optimized generation in, which is the family the
/// orderable report was filed about.
///
/// `ReplicationInstanceClass` is a plain string in the model (`@length` 0..30, no `@enum`),
/// so the sizes a family is offered in are recorded behaviour, published in the instance-class
/// table the member doc links ("Selecting the right DMS replication instance for your
/// migration"). This family is offered in the same sizes as the newest compute-optimized one.
const NEWEST_MEMORY_OPTIMIZED_SIZES: &[&str] = &[
    "large", "xlarge", "2xlarge", "4xlarge", "8xlarge", "12xlarge", "16xlarge", "24xlarge",
    "48xlarge",
];

/// The storage figures every offer of an optimized class publishes, in gigabytes:
/// `(MinAllocatedStorage, MaxAllocatedStorage, DefaultAllocatedStorage,
/// IncludedAllocatedStorage)`.
const OPTIMIZED_STORAGE: (i64, i64, i64, i64) = (5, 6144, 100, 100);

/// `version` as the triple a comparison reads it by, so `3.4.5` sorts before `3.5.4` rather
/// than after it the way text does.
fn release(version: &str) -> (u32, u32, u32) {
    let mut fields = version.split('.').map(|field| field.parse().unwrap_or(0));
    (
        fields.next().unwrap_or(0),
        fields.next().unwrap_or(0),
        fields.next().unwrap_or(0),
    )
}

/// The one entry `DescribeEndpointTypes` publishes for `engine_name` in `endpoint_type`, or
/// `None` when it publishes none.
async fn endpoint_type_entry(
    emulator: &Emulator,
    case: &str,
    engine_name: &str,
    endpoint_type: &str,
) -> Option<Value> {
    let response = emulator
        .ok(
            case,
            ENDPOINT_TYPES,
            &json!({
                "Filters": [
                    { "Name": "engine-name", "Values": [engine_name] },
                    { "Name": "endpoint-type", "Values": [endpoint_type] },
                ],
            }),
        )
        .await;
    response
        .pointer("/SupportedEndpointTypes")
        .and_then(Value::as_array)
        .and_then(|entries| entries.first())
        .cloned()
}

/// Create a replication instance of `class` without naming any storage, and report the
/// storage it was allocated, read back through the implemented describe.
async fn storage_of_a_create_without_storage(
    emulator: &Emulator,
    case: &str,
    identifier: &str,
    class: &str,
) -> i64 {
    emulator
        .ok(
            case,
            "CreateReplicationInstance",
            &json!({
                "ReplicationInstanceIdentifier": identifier,
                "ReplicationInstanceClass": class,
            }),
        )
        .await;
    let described = emulator
        .ok(
            case,
            "DescribeReplicationInstances",
            &json!({
                "Filters": [{ "Name": "replication-instance-id", "Values": [identifier] }],
            }),
        )
        .await;
    let instance = described
        .pointer("/ReplicationInstances/0")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        text(&instance, "/ReplicationInstanceClass"),
        class,
        "case {case:?}: expected the created instance to carry the class it was ordered on, \
         got {described}"
    );
    number(&instance, "AllocatedStorage")
}

#[tokio::test]
async fn each_endpoint_type_is_dated_at_the_release_its_direction_arrived_in() {
    let emulator = Emulator::new();

    // Rule 1. The rows are (engine, direction, release), spanning the releases the catalog
    // dates its entries at (3.1.x through 3.5.x), both directions of engines DMS runs each
    // way, and the undated pairs it carried before it reported the member at all. The dated
    // values are the catalog's own, published per pair; the pairs include ones no step of the
    // recorded trace read.
    for (case, engine_name, endpoint_type, dated_at) in [
        (
            "a source released in 3.4.5",
            "azure-sql-managed-instance",
            "source",
            Some("3.4.5"),
        ),
        ("a target released in 3.4.4", "redis", "target", Some("3.4.4")),
        (
            "a source released in 3.4.6",
            "gcp-mysql",
            "source",
            Some("3.4.6"),
        ),
        (
            "a source released in 3.4.7",
            "db2-zos",
            "source",
            Some("3.4.7"),
        ),
        (
            "the source direction of an engine run both ways",
            "docdb",
            "source",
            Some("3.1.1"),
        ),
        (
            "the target direction of that same engine",
            "docdb",
            "target",
            Some("3.1.1"),
        ),
        (
            "a target released in 3.1.3",
            "kinesis",
            "target",
            Some("3.1.3"),
        ),
        (
            "a target released in 3.3.1",
            "kafka",
            "target",
            Some("3.3.1"),
        ),
        (
            "a target released in 3.5.1",
            "redshift-serverless",
            "target",
            Some("3.5.1"),
        ),
        ("an undated source", "mysql", "source", None),
        ("an undated target", "postgres", "target", None),
        ("an undated search target", "opensearch", "target", None),
    ] {
        let entry = endpoint_type_entry(&emulator, case, engine_name, endpoint_type)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the catalog to publish {engine_name} as a {endpoint_type}")
            });
        assert_eq!(
            entry
                .pointer("/ReplicationInstanceEngineMinimumVersion")
                .and_then(Value::as_str),
            dated_at,
            "case {case:?}: expected {engine_name}/{endpoint_type} to be dated {dated_at:?}, \
             got {entry}"
        );
    }

    // The same rule read over the WHOLE catalog: a release the report names is one a
    // replication instance can still be ordered on, so the oldest version this service offers
    // is new enough for every pair the catalog dates.
    let oldest = ENGINE_VERSIONS
        .last()
        .expect("the service offers an engine version")
        .version;
    let whole = emulator
        .ok("the whole catalog", ENDPOINT_TYPES, &json!({ "MaxRecords": 100 }))
        .await;
    let published = whole
        .pointer("/SupportedEndpointTypes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !published.is_empty(),
        "case \"the whole catalog\": expected the report to publish entries, got {whole}"
    );
    for entry in &published {
        let Some(dated_at) = entry
            .pointer("/ReplicationInstanceEngineMinimumVersion")
            .and_then(Value::as_str)
        else {
            continue;
        };
        assert!(
            release(dated_at) <= release(oldest),
            "case {:?}: expected the release the entry is dated at to be one a replication \
             instance can still be ordered on ({oldest} or earlier), got {dated_at}",
            text(entry, "/EngineName")
        );
    }
}

#[tokio::test]
async fn the_orderable_report_offers_every_size_of_the_newest_memory_optimized_generation() {
    let (emulator, ec2, _iam) = Emulator::with_network();
    let zones = zones_of(&ec2, REGION).await;
    let catalog = whole_catalog(&emulator, REGION, None).await;
    let offers: BTreeSet<(String, String, String)> = catalog.iter().map(offer).collect();

    // Rule 2 for the family the report was filed about: every size it is offered in is
    // published on every offered engine version and storage type, carrying the storage figures
    // an optimized class is offered with, the Region's zones and no release status.
    for size in NEWEST_MEMORY_OPTIMIZED_SIZES {
        let class = format!("dms.r7i.{size}");
        for version in ENGINE_VERSIONS {
            for storage_type in ORDERABLE_STORAGE_TYPES {
                let case = format!("{class} on {} with {storage_type}", version.version);
                let wanted = (
                    version.version.to_string(),
                    class.clone(),
                    (*storage_type).to_string(),
                );
                assert!(
                    offers.contains(&wanted),
                    "case {case:?}: expected the report to offer it, got {} entries without it",
                    catalog.len()
                );
                let entry = catalog
                    .iter()
                    .find(|entry| offer(entry) == wanted)
                    .unwrap_or_else(|| panic!("case {case:?}: expected the entry to be readable"));
                assert_eq!(
                    (
                        number(entry, "MinAllocatedStorage"),
                        number(entry, "MaxAllocatedStorage"),
                        number(entry, "DefaultAllocatedStorage"),
                        number(entry, "IncludedAllocatedStorage"),
                        entry.get("ReleaseStatus").cloned(),
                        entry.pointer("/AvailabilityZones").cloned(),
                    ),
                    (
                        OPTIMIZED_STORAGE.0,
                        OPTIMIZED_STORAGE.1,
                        OPTIMIZED_STORAGE.2,
                        OPTIMIZED_STORAGE.3,
                        None,
                        Some(json!(zones)),
                    ),
                    "case {case:?}: expected the storage an optimized offer carries, the \
                     Region's zones and no release status, got {entry}"
                );
            }
        }
    }

    // The other half of rule 2: what the report publishes is what can be ORDERED, and a class
    // DMS accepts but no longer offers is published by no entry while a create still takes
    // it. The rows span the ends of the offered family, a burstable size still offered and the
    // burstable size that is no longer offered.
    for (index, (case, class, offered)) in [
        ("the smallest size of the newest generation", "dms.r7i.large", true),
        ("the largest size of the newest generation", "dms.r7i.48xlarge", true),
        ("a burstable size still offered", "dms.t3.small", true),
        ("a burstable size no longer offered", "dms.t3.micro", false),
    ]
    .into_iter()
    .enumerate()
    {
        let published: Vec<String> = catalog
            .iter()
            .map(|entry| text(entry, "/ReplicationInstanceClass"))
            .filter(|reported| reported == class)
            .collect();
        assert_eq!(
            !published.is_empty(),
            offered,
            "case {case:?}: expected {class} to be published: {offered}, got {} entries",
            published.len()
        );
        if offered {
            // One entry per offered engine version and storage type, and no more.
            assert_eq!(
                published.len(),
                ENGINE_VERSIONS.len() * ORDERABLE_STORAGE_TYPES.len(),
                "case {case:?}: expected one entry per offered version and storage type, got {}",
                published.len()
            );
        }

        // Accepted either way: the class is one a create resolves, read back off the instance
        // it ordered.
        let identifier = format!("catalog-currency-{index}");
        let storage = storage_of_a_create_without_storage(&emulator, case, &identifier, class).await;
        assert!(
            storage > 0,
            "case {case:?}: expected the ordered instance to carry storage, got {storage}"
        );
    }
}

#[tokio::test]
async fn the_storage_a_create_allocates_is_the_allowance_its_class_family_publishes() {
    let (emulator, _ec2, _iam) = Emulator::with_network();
    let catalog = whole_catalog(&emulator, REGION, None).await;

    // Rule 3. The rows span the families the allowance follows — burstable against
    // compute- and memory-optimized — and both a class the report offers and one it no longer
    // offers. 50 GB for a burstable class and 100 GB for an optimized one are the allowances
    // the catalog publishes as `IncludedAllocatedStorage`.
    for (index, (case, class, allowance)) in [
        ("a burstable class", "dms.t3.small", 50),
        ("a burstable class no longer offered", "dms.t3.micro", 50),
        ("a compute-optimized class", "dms.c5.large", 100),
        ("the newest compute-optimized class", "dms.c7i.48xlarge", 100),
        ("a memory-optimized class", "dms.r5.2xlarge", 100),
        ("the newest memory-optimized class", "dms.r7i.24xlarge", 100),
    ]
    .into_iter()
    .enumerate()
    {
        // What the catalog publishes for the class, where it publishes the class at all.
        for entry in catalog
            .iter()
            .filter(|entry| text(entry, "/ReplicationInstanceClass") == class)
        {
            assert_eq!(
                (
                    number(entry, "DefaultAllocatedStorage"),
                    number(entry, "IncludedAllocatedStorage"),
                ),
                (allowance, allowance),
                "case {case:?}: expected the entry to publish the allowance of its family, \
                 got {entry}"
            );
        }

        // What a create that asks for no storage allocates: the same figure, so the catalog
        // and the create cannot disagree about what ordering an instance without asking for
        // storage gives.
        let identifier = format!("allowance-{index}");
        let allocated =
            storage_of_a_create_without_storage(&emulator, case, &identifier, class).await;
        assert_eq!(
            allocated, allowance,
            "case {case:?}: expected a create without storage to allocate the allowance its \
             family publishes, got {allocated}"
        );
    }
}
