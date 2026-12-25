// SPDX-License-Identifier: CC0-1.0

//! A control's release instant and its deployable Regions are columns of its OWN row.
//!
//! The rule under test: `CreateTime` "notes the time when the control was released (start
//! of its life) as a governance capability in Amazon Web Services" and
//! `RegionConfiguration.DeployableRegions` carries the "Regions in which the control is
//! available to be deployed" — and the shape's own documentation stresses that the Regions
//! returned are the control's availability, unrelated to the Regions the caller governs
//! (`smithy_query(query="shape", shape="ControlSummary,RegionConfiguration",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
//! Both are therefore published facts OF THE CONTROL, held on that control's own catalog
//! row rather than resolved from anything the catalog shares between controls. Two
//! consequences, one test each:
//!
//! * Every read of one control reports the row's value, so the `ControlSummary`
//!   `ListControls` projects and the record `GetControl` answers with carry ONE instant for
//!   one ARN. The sibling suites read that agreement for the controls whose published text
//!   they record; the first test below reads it for EVERY control the catalog serves,
//!   because a column resolved from a shared value rather than from the row hides exactly
//!   there — the two reads agree with each other while both disagreeing with the catalog.
//! * Neither column is one value the whole catalog shares, and neither is computed from
//!   the other: the catalog serves more than one release instant and more than one
//!   availability, and controls that report the same availability can have been released
//!   on different instants.
//!
//! The second test pins the pair of columns on the rows whose published availability this
//! catalog records, including a control the catalog publishes in fewer Regions than the
//! partition and one it publishes partition-wide. The expected list is DERIVED from a
//! served value — the partition's Regions, read from the control the catalog publishes
//! partition-wide, less the Regions the catalog does not publish that control in — so the
//! assertion compares two served values rather than a list copied beside the one in the
//! crate's table.
//!
//! The harness (`Emulator`, `catalog_arn`, `drain`, `strings`) is the one
//! `control_catalog.rs` already drives the service through.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::control_catalog::{catalog_arn, drain, strings, Emulator};

/// Page sizes the listing is walked at: the service's own default, one control per page and
/// the modeled maximum of `MaxListControlsResults` (`@range 1..100`). A control's published
/// record cannot depend on the page it landed on.
const PAGE_SIZES: [Option<u32>; 3] = [None, Some(1), Some(100)];

/// The opaque identifier of a control the catalog publishes partition-wide availability
/// for: the control over EC2 instance detailed monitoring, whose implementing AWS Config
/// managed rule can evaluate an instance wherever the partition offers Amazon EC2. Its
/// served availability is what the rows below are read against.
const PARTITION_WIDE_CONTROL: &str = "27lgd3oknluio5kzcl324kr0d";

/// Both published columns of one control's catalog row.
///
/// Source: the Control Catalog's own published record for that control — the instant it
/// records as the control's release time (`CreateTime`, in seconds since the Unix epoch)
/// and the Regions it publishes the control as deployable in, stated here as the Regions of
/// the partition the catalog does NOT publish it in, so the expectation is read against the
/// partition's own Regions rather than restated as a second copy of the list.
struct PublishedRow {
    /// The opaque identifier the control's published ARN carries.
    identifier: &'static str,
    /// The instant the catalog publishes as the control's release time.
    release_time: i64,
    /// Regions of the partition the catalog publishes no deployment of this control in.
    not_published_in: &'static [&'static str],
}

/// Controls whose published release instant AND published availability this catalog
/// records, spanning what the rule generalises over: both implementing surfaces (an AWS
/// Config managed rule and a Security Hub control), availabilities of three different sizes
/// and memberships, and one control the catalog publishes partition-wide, whose row
/// excludes nothing — so no single Region inventory and no single instant satisfies the
/// table.
const PUBLISHED_ROWS: &[PublishedRow] = &[
    // The control over an Amazon Kinesis data stream's record-retention period, released
    // years after the body of Config-rule controls around it and published in neither the
    // newest Regions of the partition nor two of its opt-in Regions.
    PublishedRow {
        identifier: "45du52gha9l59sznumimptmcj",
        release_time: 1_713_916_800,
        not_published_in: &[
            "ap-east-2",
            "ap-southeast-5",
            "ap-southeast-6",
            "ap-southeast-7",
            "ca-west-1",
            "il-central-1",
            "mx-central-1",
        ],
    },
    // The control over Amazon Cognito user pool advanced security: a narrower availability
    // again, which leaves out Regions the row above carries and carries one it leaves out.
    PublishedRow {
        identifier: "1038h7d21e6g8i10g6v3xsssi",
        release_time: 1_715_212_800,
        not_published_in: &[
            "af-south-1",
            "ap-east-1",
            "ap-east-2",
            "ap-south-2",
            "ap-southeast-3",
            "ap-southeast-4",
            "ap-southeast-5",
            "ap-southeast-6",
            "ap-southeast-7",
            "ca-west-1",
            "eu-central-2",
            "eu-south-2",
            "me-central-1",
            "mx-central-1",
        ],
    },
    // The Security Hub-implemented control over an Amazon Redshift Serverless workgroup:
    // the most recently released of the rows, and a third distinct availability.
    PublishedRow {
        identifier: "1ks6hwrtiiia8t2djn1iys62x",
        release_time: 1_765_929_600,
        not_published_in: &[
            "af-south-1",
            "ap-east-2",
            "ap-northeast-3",
            "ap-south-2",
            "ap-southeast-4",
            "ap-southeast-5",
            "ap-southeast-6",
            "ap-southeast-7",
            "ca-west-1",
            "eu-south-1",
            "me-south-1",
            "mx-central-1",
        ],
    },
    // The partition-wide control itself, released decades of catalog releases before the
    // rows above: its availability excludes nothing, which is what makes the other rows'
    // exclusions a difference between controls rather than a property of the catalog.
    PublishedRow {
        identifier: PARTITION_WIDE_CONTROL,
        release_time: 1_479_772_800,
        not_published_in: &[],
    },
];

/// The whole-second instant a served control carries as its `CreateTime`.
fn release_instant(case: &str, control: &Value) -> i64 {
    let seconds = control["CreateTime"].as_f64().unwrap_or_else(|| {
        panic!(
            "case {case}: CreateTime must be a timestamp, got {:?}",
            control["CreateTime"]
        )
    });
    assert!(
        seconds > 0.0 && seconds.fract() == 0.0,
        "case {case}: CreateTime must be a whole-second instant after the epoch, got \
         {seconds}"
    );
    seconds as i64
}

/// The Regions a control reports as deployable, read from the service.
async fn deployable_regions(emulator: &Emulator, arn: &str) -> Vec<String> {
    let control = emulator
        .ok("/get-control", &format!(r#"{{"ControlArn":"{arn}"}}"#))
        .await;
    strings(&control["RegionConfiguration"], "DeployableRegions")
}

/// The served listing, indexed by the ARN each `ControlSummary` carries.
async fn listing_by_arn(emulator: &Emulator, page_size: Option<u32>) -> BTreeMap<String, Value> {
    drain(emulator, "/list-controls", "Controls", page_size, "{}")
        .await
        .into_iter()
        .map(|control| {
            let arn = control["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {control:?}: a control carries its ARN"))
                .to_string();
            (arn, control)
        })
        .collect()
}

/// One ARN carries one release instant in both reads, and neither published column is a
/// value the whole catalog shares.
#[tokio::test]
async fn one_control_arn_carries_one_release_instant_in_both_reads() {
    let emulator = Emulator::new();
    let controls = listing_by_arn(&emulator, None).await;
    assert!(
        controls.len() >= 2,
        "case catalog: the catalog must publish controls for the rule to have rows, got {}",
        controls.len()
    );

    let mut instants: BTreeSet<i64> = BTreeSet::new();
    let mut released_with: BTreeMap<Vec<String>, BTreeSet<i64>> = BTreeMap::new();

    for (arn, summary) in &controls {
        let case = arn;
        let projected = release_instant(case, summary);
        let record = emulator
            .ok("/get-control", &format!(r#"{{"ControlArn":"{arn}"}}"#))
            .await;
        assert_eq!(
            release_instant(case, &record),
            projected,
            "case {case}: both reads project one catalog row, so GetControl must report the \
             release instant the listing carries ({projected}), got {:?}",
            record["CreateTime"]
        );

        instants.insert(projected);
        let regions = strings(&record["RegionConfiguration"], "DeployableRegions");
        if !regions.is_empty() {
            released_with.entry(regions).or_default().insert(projected);
        }
    }

    assert!(
        instants.len() >= 2,
        "case catalog: a control is dated with its own release instant, so the catalog must \
         serve more than one, saw {instants:?}"
    );
    assert!(
        released_with.len() >= 2,
        "case catalog: a control's availability is its own, so the catalog must serve more \
         than one deployable-Region set, saw {} of them",
        released_with.len()
    );
    assert!(
        released_with.values().any(|shared| shared.len() >= 2),
        "case catalog: the two columns are independent published facts, so controls that \
         report one availability must be able to carry different release instants, saw \
         {released_with:?}"
    );
}

/// A control whose published record this catalog holds both columns of is served with THAT
/// instant and THOSE Regions, by `ListControls` at any page size and by `GetControl`.
#[tokio::test]
async fn a_control_is_served_with_its_rows_release_instant_and_availability() {
    let emulator = Emulator::new();

    let partition = deployable_regions(&emulator, &catalog_arn(PARTITION_WIDE_CONTROL)).await;
    assert!(
        partition.len() > 1,
        "case partition: the control the catalog publishes partition-wide must report the \
         partition's Regions, got {partition:?}"
    );

    // The rows differ in both columns, which is the difference the rule is about: a table
    // whose rows shared an instant or an availability could be satisfied by one value.
    let distinct_instants: BTreeSet<i64> =
        PUBLISHED_ROWS.iter().map(|row| row.release_time).collect();
    assert_eq!(
        distinct_instants.len(),
        PUBLISHED_ROWS.len(),
        "case table: each row must record its own release instant, saw {distinct_instants:?}"
    );

    for page_size in PAGE_SIZES {
        let indexed = listing_by_arn(&emulator, page_size).await;

        for row in PUBLISHED_ROWS {
            let arn = catalog_arn(row.identifier);
            let case = format!("{} maxResults={page_size:?}", row.identifier);

            let summary = indexed
                .get(&arn)
                .unwrap_or_else(|| panic!("case {case}: the catalog must publish {arn}"));
            assert_eq!(
                release_instant(&case, summary),
                row.release_time,
                "case {case}: expected the control's published release instant {}, got {:?}",
                row.release_time,
                summary["CreateTime"]
            );

            let record = emulator
                .ok("/get-control", &format!(r#"{{"ControlArn":"{arn}"}}"#))
                .await;
            assert_eq!(
                release_instant(&case, &record),
                row.release_time,
                "case {case}: GetControl must report the same published release instant, got \
                 {:?}",
                record["CreateTime"]
            );

            // Every Region the row excludes is a Region of the partition, so the row states
            // a difference between this control and a partition-wide one.
            for region in row.not_published_in {
                assert!(
                    partition.iter().any(|served| served == region),
                    "case {case}: {region} must be a Region of the partition the catalog \
                     publishes controls in, got {partition:?}"
                );
            }
            let expected: Vec<String> = partition
                .iter()
                .filter(|region| !row.not_published_in.contains(&region.as_str()))
                .cloned()
                .collect();
            let served = strings(&record["RegionConfiguration"], "DeployableRegions");
            assert_eq!(
                served, expected,
                "case {case}: expected the Regions the catalog publishes this control as \
                 deployable in, got {served:?}"
            );
        }
    }
}
