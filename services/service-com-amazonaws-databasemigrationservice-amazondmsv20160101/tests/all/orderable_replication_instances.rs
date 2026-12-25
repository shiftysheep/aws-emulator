// SPDX-License-Identifier: CC0-1.0

//! `DescribeOrderableReplicationInstances` over the real wire path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.DescribeOrderableReplicationInstances`).
//!
//! The rules under test:
//!
//! 1. The report publishes the catalog of replication instances that can be ORDERED: one
//!    entry per replication engine version this service offers, replication instance class
//!    it offers that version on and storage type, each carrying the storage the offer gives
//!    and the Availability Zones of the Region the request was signed for. A release status
//!    is published only for a version in Beta or test mode, so a generally available offer
//!    carries none.
//! 2. What the report publishes is orderable: every pair it lists is one
//!    `CreateReplicationInstance` accepts — with the storage the entry offers, read back off
//!    the created instance — and a value that names no replication instance class at all is
//!    refused.
//! 3. The Availability Zones an entry offers are the zones of the REQUEST's Region, read
//!    from the service that owns the account's network, so the same entry offers different
//!    zones in a different Region.
//! 4. `MaxRecords` windows the report and `Marker` resumes it: the pages of one walk are
//!    disjoint, in catalog order, and together are the whole catalog; the last page carries
//!    no marker; a `MaxRecords` outside the published range and a `Marker` this report did
//!    not hand out are refused.
//! 5. The report is a read: two calls answer the same thing, and asking what can be ordered
//!    leaves no replication instance on the account.
//!
//! The rows span what the rules generalise over: which engine version and class an entry
//! offers (every pair the catalog publishes, with the per-case assertions spanning the
//! burstable and the optimized families, the smallest and the largest size of a family, and
//! the oldest and the newest version), how much storage an order asks for (the entry's
//! minimum, its default and its maximum), which Region the request is signed for, how large
//! a page is asked for (the published minimum, a value in between, the published maximum
//! and none at all) and how a `MaxRecords` or a `Marker` falls outside what the report
//! accepts.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    orderable_replication_instance_classes, orderable_storage_allowance, DEFAULT_ENGINE_VERSION,
    ENGINE_VERSIONS, MAX_ORDERABLE_STORAGE, MAX_RECORDS_MAX, MAX_RECORDS_MIN,
    MIN_ORDERABLE_STORAGE, ORDERABLE_STORAGE_TYPES,
};

use crate::migration_task_slice::{error_code, text, Emulator, REGION};

/// The operation under test.
pub(crate) const OPERATION: &str = "DescribeOrderableReplicationInstances";

/// The error code a request this service refuses on a rule the model cannot express
/// carries.
const VALIDATION: &str = "ValidationException";

/// The error code DMS answers a parameter whose value it does not accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// A second Region, so an entry's zones can be read in two of them. Its zone letters are
/// the Region's own, so the two lists differ.
const OTHER_REGION: &str = "eu-west-1";

/// The entries one call reports.
pub(crate) fn entries(response: &Value) -> Vec<Value> {
    response
        .pointer("/OrderableReplicationInstances")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The integer at `member` of `entry`, or a value no storage figure takes so a missing
/// member fails the case it is asserted in.
pub(crate) fn number(entry: &Value, member: &str) -> i64 {
    entry.get(member).and_then(Value::as_i64).unwrap_or(-1)
}

/// The `(EngineVersion, ReplicationInstanceClass)` pair an entry offers.
pub(crate) fn pair(entry: &Value) -> (String, String) {
    (
        text(entry, "/EngineVersion"),
        text(entry, "/ReplicationInstanceClass"),
    )
}

/// The `(EngineVersion, ReplicationInstanceClass, StorageType)` offer an entry publishes.
pub(crate) fn offer(entry: &Value) -> (String, String, String) {
    let (version, class) = pair(entry);
    (version, class, text(entry, "/StorageType"))
}

/// Every entry of the whole catalog, in the order the report serves it, walked page by
/// page with `max_records` (or the report's own default when `None`).
pub(crate) async fn whole_catalog(
    emulator: &Emulator,
    region: &str,
    max_records: Option<i32>,
) -> Vec<Value> {
    let case = format!("walk {region} with MaxRecords {max_records:?}");
    let mut collected: Vec<Value> = Vec::new();
    let mut marker: Option<String> = None;
    // A guard, not a page budget: the catalog is finite, so a walk that does not end has
    // handed out a marker that does not advance.
    for _ in 0..1_000 {
        let mut body = json!({});
        if let Some(size) = max_records {
            body["MaxRecords"] = json!(size);
        }
        if let Some(resume) = &marker {
            body["Marker"] = json!(resume);
        }
        let response = emulator.ok_in_region(&case, region, OPERATION, &body).await;
        let page = entries(&response);
        assert!(
            !page.is_empty(),
            "case {case:?}: expected every page of the catalog to carry entries, got \
             {response}"
        );
        let page_len = page.len();
        if let Some(size) = max_records {
            assert!(
                i32::try_from(page_len).unwrap_or(i32::MAX) <= size,
                "case {case:?}: expected at most {size} entries on a page, got {page_len}"
            );
        }
        collected.extend(page);
        marker = response
            .pointer("/Marker")
            .and_then(Value::as_str)
            .map(str::to_string);
        match &marker {
            // Every page but the last is FULL: a marker is handed out only because there
            // are more entries than the window held.
            Some(_) => {
                if let Some(size) = max_records {
                    assert_eq!(
                        i32::try_from(page_len).unwrap_or(i32::MAX),
                        size,
                        "case {case:?}: expected a page followed by a marker to be full"
                    );
                }
            }
            None => return collected,
        }
    }
    panic!("case {case:?}: the walk never reached a page without a marker");
}

/// The Region's Availability Zones, read from the service that owns them.
pub(crate) async fn zones_of(ec2: &::aws_sdk_ec2::Client, region: &str) -> Vec<String> {
    ec2.describe_availability_zones()
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: EC2 must report {region}'s zones: {error:?}"))
        .availability_zones()
        .iter()
        .filter_map(|zone| zone.zone_name().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn the_report_publishes_every_offered_version_and_class_with_that_classs_storage() {
    let (emulator, ec2, _iam) = Emulator::with_network();
    let zones = zones_of(&ec2, REGION).await;
    let catalog = whole_catalog(&emulator, REGION, Some(MAX_RECORDS_MAX)).await;

    // Rule 1: one entry per offered version, class and storage type, and nothing else.
    let reported: BTreeSet<(String, String, String)> = catalog.iter().map(offer).collect();
    let expected: BTreeSet<(String, String, String)> = ENGINE_VERSIONS
        .iter()
        .flat_map(|version| {
            orderable_replication_instance_classes()
                .into_iter()
                .flat_map(move |class| {
                    ORDERABLE_STORAGE_TYPES.iter().map(move |storage_type| {
                        (
                            version.version.to_string(),
                            class.clone(),
                            (*storage_type).to_string(),
                        )
                    })
                })
        })
        .collect();
    assert_eq!(
        reported, expected,
        "case \"the whole catalog\": expected one entry per offered version, class and \
         storage type, got {} entries",
        catalog.len()
    );
    assert_eq!(
        catalog.len(),
        expected.len(),
        "case \"the whole catalog\": expected no entry to be served twice, got {} for {} \
         pairs",
        catalog.len(),
        expected.len()
    );

    // The storage an entry offers, over rows spanning what the rule varies by: the
    // burstable families and the optimized ones, the smallest and the largest size a
    // family is offered in, and the oldest and the newest version offered. None of these
    // pairs is the one the report was filed about.
    let oldest = ENGINE_VERSIONS
        .last()
        .expect("the service offers an engine version");
    for (case, version, class, storage_type) in [
        (
            "the smallest burstable class offered, oldest version",
            oldest.version,
            "dms.t3.small",
            "gp2",
        ),
        (
            "the largest burstable class, newest version",
            DEFAULT_ENGINE_VERSION,
            "dms.t3.large",
            "gp3",
        ),
        (
            "a compute-optimized class",
            DEFAULT_ENGINE_VERSION,
            "dms.c5.9xlarge",
            "gp2",
        ),
        (
            "the largest compute-optimized class",
            oldest.version,
            "dms.c5.24xlarge",
            "gp3",
        ),
        (
            "a memory-optimized class",
            DEFAULT_ENGINE_VERSION,
            "dms.r5.2xlarge",
            "gp2",
        ),
    ] {
        let entry = catalog
            .iter()
            .find(|entry| {
                offer(entry)
                    == (
                        version.to_string(),
                        class.to_string(),
                        storage_type.to_string(),
                    )
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the catalog to offer {class} on {version} with \
                     {storage_type}"
                )
            });
        assert_eq!(
            (
                number(entry, "MinAllocatedStorage"),
                number(entry, "MaxAllocatedStorage"),
                number(entry, "DefaultAllocatedStorage"),
                number(entry, "IncludedAllocatedStorage"),
                entry.get("ReleaseStatus").cloned(),
            ),
            (
                i64::from(MIN_ORDERABLE_STORAGE),
                i64::from(MAX_ORDERABLE_STORAGE),
                i64::from(orderable_storage_allowance(class)),
                i64::from(orderable_storage_allowance(class)),
                None,
            ),
            "case {case:?}: expected the storage this offer carries and no release status, \
             got {entry}"
        );
        assert_eq!(
            entry.pointer("/AvailabilityZones"),
            Some(&json!(zones)),
            "case {case:?}: expected the Region's zones on the entry, got {entry}"
        );
    }
}

#[tokio::test]
async fn every_published_entry_is_orderable_and_an_unpublished_class_is_not() {
    let (emulator, _ec2, _iam) = Emulator::with_network();
    let catalog = whole_catalog(&emulator, REGION, None).await;

    // Rule 2: an entry is an offer, so a create of that pair is accepted and the instance
    // reports back what it was ordered with. The rows span the families, the ends of the
    // offered storage range and the offered versions.
    let oldest = ENGINE_VERSIONS
        .last()
        .expect("the service offers an engine version");
    for (index, (case, version, class, storage)) in [
        (
            "the entry's minimum storage",
            oldest.version,
            "dms.t3.small",
            Some(MIN_ORDERABLE_STORAGE),
        ),
        (
            "the entry's maximum storage",
            DEFAULT_ENGINE_VERSION,
            "dms.r5.4xlarge",
            Some(MAX_ORDERABLE_STORAGE),
        ),
        (
            "storage the order does not ask for",
            DEFAULT_ENGINE_VERSION,
            "dms.c5.large",
            None,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let entry = catalog
            .iter()
            .find(|entry| pair(entry) == (version.to_string(), class.to_string()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the catalog to offer {class} on {version}")
            });
        let identifier = format!("orderable-{index}");
        let mut body = json!({
            "ReplicationInstanceIdentifier": identifier,
            "ReplicationInstanceClass": class,
            "EngineVersion": version,
        });
        if let Some(storage) = storage {
            body["AllocatedStorage"] = json!(storage);
        }
        emulator.ok(case, "CreateReplicationInstance", &body).await;

        // Read back through the implemented describe: the order is backed by a record
        // carrying the class, the version and the storage the entry offered.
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
        // Storage the order did not ask for is the entry's own
        // `DefaultAllocatedStorage`, so the catalog and the create agree.
        let expected_storage = storage.map_or_else(
            || number(entry, "DefaultAllocatedStorage"),
            i64::from,
        );
        assert_eq!(
            (
                text(&instance, "/ReplicationInstanceClass"),
                text(&instance, "/EngineVersion"),
                number(&instance, "AllocatedStorage"),
            ),
            (class.to_string(), version.to_string(), expected_storage),
            "case {case:?}: expected the ordered instance to carry what the entry offered, \
             got {described}"
        );
    }

    // The other half of rule 2: a value that names no replication instance class at all
    // cannot be ordered. The rows span how a value misses the class catalog — a family DMS
    // does not run, a size a family in it is not offered in, a class of another service, and
    // text that is not written as a class at all.
    let published: BTreeSet<String> = catalog
        .iter()
        .map(|entry| text(entry, "/ReplicationInstanceClass"))
        .collect();
    for (case, class) in [
        ("a family the catalog does not publish", "dms.t4g.medium"),
        ("a size the family is not offered in", "dms.c4.48xlarge"),
        ("another service's instance class", "db.t3.medium"),
        ("text that is not a class at all", "large"),
    ] {
        assert!(
            !published.contains(class),
            "case {case:?}: expected the report not to publish {class}"
        );
        let (status, response) = emulator
            .call(
                "CreateReplicationInstance",
                &json!({
                    "ReplicationInstanceIdentifier": "unpublished-class",
                    "ReplicationInstanceClass": class,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidParameterValueException"),
            "case {case:?}: expected an unpublished class to be refused, got {status} \
             {response}"
        );
    }
}

#[tokio::test]
async fn every_family_the_report_offers_is_published_in_full_and_can_be_ordered() {
    let (emulator, _ec2, _iam) = Emulator::with_network();
    let catalog = whole_catalog(&emulator, REGION, None).await;
    let offers: BTreeSet<(String, String, String)> = catalog.iter().map(offer).collect();

    // Rule 1, read family by family: a family the report offers is offered in every size the
    // class catalog holds for it bar the ones DMS has stopped offering, on every version and
    // storage type, and a family it no longer offers appears in no size at all. The rows span
    // the generations and the sizes: the smallest and the largest size of each offered
    // family, a mid-range size, a size of a current family that is no longer offered, and the
    // same sizes of previous-generation families.
    for (case, class, offered) in [
        ("the smallest burstable size offered", "dms.t3.small", true),
        // A class of a current family DMS has stopped offering: accepted for an instance,
        // published by no entry of this report.
        ("a burstable size no longer offered", "dms.t3.micro", false),
        ("a compute-optimized size", "dms.c5.4xlarge", true),
        ("the largest compute-optimized size", "dms.c6i.32xlarge", true),
        ("the smallest size of the newest family", "dms.c7i.large", true),
        ("a mid-range size of the newest family", "dms.c7i.8xlarge", true),
        ("the largest size of the newest family", "dms.c7i.48xlarge", true),
        ("a memory-optimized size", "dms.r6i.24xlarge", true),
        (
            "the smallest size of the newest memory-optimized family",
            "dms.r7i.large",
            true,
        ),
        (
            "the largest size of the newest memory-optimized family",
            "dms.r7i.48xlarge",
            true,
        ),
        ("a previous-generation burstable size", "dms.t2.medium", false),
        ("a previous-generation compute-optimized size", "dms.c4.large", false),
        ("a previous-generation memory-optimized size", "dms.r4.8xlarge", false),
        ("a size no family is offered in", "dms.c7i.96xlarge", false),
    ] {
        for version in ENGINE_VERSIONS {
            for storage_type in ORDERABLE_STORAGE_TYPES {
                let wanted = (
                    version.version.to_string(),
                    class.to_string(),
                    (*storage_type).to_string(),
                );
                assert_eq!(
                    offers.contains(&wanted),
                    offered,
                    "case {case:?}: expected {class} on {} with {storage_type} to be offered: \
                     {offered}, got the opposite",
                    version.version
                );
            }
        }
    }

    // The other half of rule 2 for a family the catalog gained: an offer of it is orderable,
    // and the instance it orders is backed by a record carrying that class.
    let identifier = "orderable-newest-family";
    let class = "dms.c7i.8xlarge";
    emulator
        .ok(
            "the newest family",
            "CreateReplicationInstance",
            &json!({
                "ReplicationInstanceIdentifier": identifier,
                "ReplicationInstanceClass": class,
                "EngineVersion": DEFAULT_ENGINE_VERSION,
            }),
        )
        .await;
    let described = emulator
        .ok(
            "the newest family",
            "DescribeReplicationInstances",
            &json!({
                "Filters": [{ "Name": "replication-instance-id", "Values": [identifier] }],
            }),
        )
        .await;
    assert_eq!(
        (
            text(&described, "/ReplicationInstances/0/ReplicationInstanceClass"),
            text(&described, "/ReplicationInstances/0/EngineVersion"),
        ),
        (class.to_string(), DEFAULT_ENGINE_VERSION.to_string()),
        "case \"the newest family\": expected the ordered instance to carry the class the \
         report offered, got {described}"
    );
}

#[tokio::test]
async fn an_entry_offers_the_zones_of_the_region_the_request_was_signed_for() {
    let (emulator, ec2, _iam) = Emulator::with_network();

    // Rule 3: the zones follow the request's Region, as EC2 reports them there.
    for (case, region, client) in [
        ("the Region every other case signs for", REGION, ec2.clone()),
        ("a second Region", OTHER_REGION, emulator.ec2_in(OTHER_REGION)),
    ] {
        let expected = zones_of(&client, region).await;
        assert!(
            !expected.is_empty(),
            "setup: expected {region} to publish zones, got {expected:?}"
        );
        let response = emulator
            .ok_in_region(case, region, OPERATION, &json!({}))
            .await;
        for entry in entries(&response) {
            assert_eq!(
                entry.pointer("/AvailabilityZones"),
                Some(&json!(expected)),
                "case {case:?}: expected every entry to offer {region}'s zones, got {entry}"
            );
        }
    }

    // The two Regions' zone lists differ, so the assertion above is about the request's
    // Region rather than about one list both share.
    let here = zones_of(&ec2, REGION).await;
    let there = zones_of(&emulator.ec2_in(OTHER_REGION), OTHER_REGION).await;
    assert_ne!(
        here, there,
        "setup: expected {REGION} and {OTHER_REGION} to publish different zones"
    );
}

#[tokio::test]
async fn max_records_windows_the_catalog_and_a_marker_resumes_it() {
    let (emulator, _ec2, _iam) = Emulator::with_network();

    // Rule 4: whatever window a walk uses, it serves the same catalog in the same order.
    // The rows span the published range's ends, a size in between and no size at all.
    let whole = whole_catalog(&emulator, REGION, None).await;
    for (case, size) in [
        ("the published minimum page", Some(MAX_RECORDS_MIN)),
        ("a page in between", Some(50)),
        ("the published maximum page", Some(MAX_RECORDS_MAX)),
    ] {
        let walked = whole_catalog(&emulator, REGION, size).await;
        assert_eq!(
            walked, whole,
            "case {case:?}: expected the same catalog in the same order, got {} entries",
            walked.len()
        );
    }

    // A single page is the catalog's first `MaxRecords` entries, and the marker it hands
    // out resumes at the entry right after them.
    let first = emulator
        .ok(
            "one page",
            OPERATION,
            &json!({ "MaxRecords": MAX_RECORDS_MIN }),
        )
        .await;
    let page = entries(&first);
    let size = usize::try_from(MAX_RECORDS_MIN).expect("the minimum page size is positive");
    assert_eq!(
        page,
        whole[..size].to_vec(),
        "case \"one page\": expected the catalog's first {size} entries, got {} ",
        page.len()
    );
    let marker = text(&first, "/Marker");
    let resumed = emulator
        .ok(
            "the page after it",
            OPERATION,
            &json!({ "MaxRecords": MAX_RECORDS_MIN, "Marker": marker }),
        )
        .await;
    assert_eq!(
        entries(&resumed),
        whole[size..size * 2].to_vec(),
        "case \"the page after it\": expected the marker to resume right after the first \
         page, got {resumed}"
    );
}

#[tokio::test]
async fn a_max_records_or_marker_the_report_does_not_accept_is_refused() {
    let (emulator, _ec2, _iam) = Emulator::with_network();

    // Rule 4's refusals: `MaxRecords` outside "Minimum 20, maximum 100". The rows span
    // each published bound and one past it, zero and a negative.
    for (case, requested) in [
        ("one below the minimum", MAX_RECORDS_MIN - 1),
        ("one above the maximum", MAX_RECORDS_MAX + 1),
        ("no records at all", 0),
        ("a negative count", -1),
        ("far above the maximum", 1_000),
    ] {
        let (status, response) = emulator
            .call(OPERATION, &json!({ "MaxRecords": requested }))
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                format!(
                    "Invalid value for max records. Must be between \
                     {MAX_RECORDS_MIN} and {MAX_RECORDS_MAX}"
                )
            ),
            "case {case:?}: expected {requested} to be refused, got {status} {response}"
        );
    }

    // Each published bound itself is accepted, so the refusals above are about the values
    // outside the range rather than about naming `MaxRecords` at all. A window wider than
    // the catalog is answered with the whole catalog.
    let whole = whole_catalog(&emulator, REGION, None).await;
    for bound in [MAX_RECORDS_MIN, MAX_RECORDS_MAX] {
        let response = emulator
            .ok("a published bound", OPERATION, &json!({ "MaxRecords": bound }))
            .await;
        let expected = usize::try_from(bound).unwrap_or(usize::MAX).min(whole.len());
        assert_eq!(
            entries(&response).len(),
            expected,
            "case \"a published bound\": expected {expected} entries on the first page for a \
             window of {bound}, got {response}"
        );
    }

    // A `Marker` this report did not hand out resumes nothing: the rows span text that is
    // not one of its tokens at all and a well-formed token that names no entry.
    for (case, marker, message) in [
        (
            "text that is not a token",
            "page-two".to_string(),
            "Marker was not produced by a previous response",
        ),
        (
            "a token naming no entry",
            hex::encode("9.9.9|dms.t3.medium|gp2"),
            "Marker resumes at a resource that is no longer described",
        ),
    ] {
        let (status, response) = emulator
            .call(OPERATION, &json!({ "Marker": marker }))
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (400, VALIDATION.to_string(), message.to_string()),
            "case {case:?}: expected the marker to be refused, got {status} {response}"
        );
    }
}

#[tokio::test]
async fn asking_what_can_be_ordered_changes_nothing() {
    let (emulator, _ec2, _iam) = Emulator::with_network();

    // Rule 5: a second reading answers the same thing, and the account holds no instance
    // because of the reading.
    let first = emulator.ok("a first reading", OPERATION, &json!({})).await;
    let again = emulator.ok("a second reading", OPERATION, &json!({})).await;
    assert_eq!(
        first, again,
        "case \"a second reading\": expected the catalog to read the same twice"
    );

    let described = emulator
        .ok("a second reading", "DescribeReplicationInstances", &json!({}))
        .await;
    assert_eq!(
        described.pointer("/ReplicationInstances"),
        Some(&json!([])),
        "case \"a second reading\": expected the account to hold no replication instance, \
         got {described}"
    );
}
