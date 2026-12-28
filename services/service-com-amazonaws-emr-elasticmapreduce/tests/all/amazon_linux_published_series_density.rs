// SPDX-License-Identifier: CC0-1.0

//! Whether `DescribeReleaseLabel`'s `AvailableOSReleases` is DENSE — whether a run of
//! releases the Amazon Linux generation published reaches the caller in adjacent slots —
//! end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.DescribeReleaseLabel` and an `awsJson1_1` body — through
//! the harness `tests/all/supported_instance_types.rs` owns, and reads the answer through the
//! reader `tests/all/release_inventory_lookups.rs` owns, so this suite keeps no second copy
//! of either.
//!
//! THE RULE under test: `AvailableOSReleases` is "the list of available Amazon Linux release
//! versions for an Amazon EMR release"
//! (`DescribeReleaseLabelOutput$AvailableOSReleases` doc), so for a run of releases the
//! generation published one after another, the answer offers each of them once and in
//! ADJACENT slots: a release of the run that the answer leaves out does not merely go
//! missing, it moves every slot below it onto an older release than the one offered there,
//! so a client that walks the answer to a fixed offset pins an older Amazon Linux release
//! than the service offers.
//!
//! What this suite does NOT repeat: the newest-first ordering and the uniqueness of one
//! answer (`release_inventory_lookups.rs`), which generation each release belongs to
//! (`amazon_linux_release_generations.rs`), the absolute slot one published release lands in
//! (`amazon_linux_published_release_slots.rs`) and the coverage of a generation's history at
//! quarter granularity (`amazon_linux_catalog_stretches.rs`). What those cannot state is the
//! DISTANCE between two releases the generation published one after the other: this suite
//! asserts they are neighbours in the answer, which is what makes slot N the Nth-newest
//! offered release rather than merely "somewhere in the list".

use crate::amazon_linux_release_generations::AMAZON_LINUX_2_RELEASES;
use crate::release_inventory_lookups::os_releases;
use crate::step_and_cluster_read_projections::release_month;
use crate::supported_instance_types::Emr;

/// One row: a run of Amazon Linux releases the generation published one after another,
/// newest first, and an Amazon EMR release built on that generation.
struct PublishedRun {
    /// The Amazon EMR release whose answer is read.
    release: &'static str,
    /// Release-note labels of consecutive releases of the generation, newest first: the
    /// generation published no other release between two neighbours of this run.
    run: &'static [&'static str],
}

/// Runs of consecutively published Amazon Linux releases, one row each.
///
/// SOURCE: the release notes of each Amazon Linux generation, whose labels `OSRelease$Label`
/// documents the form of ("as shown in Amazon Linux 2 Release Notes. For example,
/// 2.0.20220218.1"), read for the generation the Amazon EMR Release Guide builds each Amazon
/// EMR release on — Amazon Linux 2 for the 5.30.0-through-6.x releases, Amazon Linux 2023 for
/// the 7.x series and later.
///
/// Rows differ along what the rule generalises over: the generation, the era within it (the
/// stretch of the generation's recent years and one of its earlier ones), the family the
/// Amazon EMR release is labelled by (the `emr-<major>.<minor>.<patch>` series, a pre-GA
/// label, the Spark family), the length of the run, and whether the run holds a day the
/// generation published TWICE, whose two revisions are two releases and so two slots.
const PUBLISHED_RUNS: &[PublishedRun] = &[
    // A long run of the generation's 2025 releases, including a day re-published as a
    // fourth revision.
    PublishedRun {
        release: "emr-6.15.0",
        run: &[
            "2.0.20250623.0",
            "2.0.20250610.0",
            "2.0.20250527.1",
            "2.0.20250512.0",
            "2.0.20250428.0",
            "2.0.20250414.0",
            "2.0.20250321.0",
            "2.0.20250305.0",
            "2.0.20250220.0",
            "2.0.20250201.0",
            "2.0.20250123.4",
            "2.0.20250116.0",
        ],
    },
    // A day the generation published twice: the revision that superseded the first build is
    // one release and the first build is the next, so they occupy two adjacent slots.
    PublishedRun {
        release: "emr-5.36.2",
        run: &["2.0.20241217.0", "2.0.20241113.1", "2.0.20241113.0"],
    },
    PublishedRun {
        release: "emr-5.30.0",
        run: &[
            "2.0.20240809.0",
            "2.0.20240730.0",
            "2.0.20240719.0",
            "2.0.20240709.1",
            "2.0.20240709.0",
        ],
    },
    // A pre-GA label names a release of the series, and so the same generation.
    PublishedRun {
        release: "emr-6.0.0-beta",
        run: &["2.0.20240620.0", "2.0.20240610.1", "2.0.20240529.0", "2.0.20240521.0"],
    },
    // An earlier stretch of the same generation, read the same way.
    PublishedRun {
        release: "emr-6.1.0",
        run: &["2.0.20230530.0", "2.0.20230515.0", "2.0.20230504.1", "2.0.20230418.0"],
    },
    // The other generation, whose runs are read off its own notes.
    PublishedRun {
        release: "emr-7.0.0",
        run: &["2023.5.20240916.0", "2023.5.20240903.0", "2023.5.20240819.0"],
    },
    // The Spark family carries a prefix of its own and is built on the generation its
    // version falls in.
    PublishedRun {
        release: "emr-spark-8.0.0",
        run: &["2023.3.20240219.0", "2023.3.20240205.1", "2023.3.20240122.0"],
    },
];

/// THE RULE: releases the generation published one after another are offered once each and
/// in adjacent slots, so walking the answer walks the generation's own series.
#[tokio::test]
async fn consecutively_published_releases_are_offered_in_adjacent_slots() {
    let emr = Emr::new();
    for PublishedRun { release, run } in PUBLISHED_RUNS {
        let offered = os_releases(&emr, release).await;
        let mut previous: Option<(&str, usize)> = None;
        for label in *run {
            let case = format!("{release}/{label}");
            let at_slot: Vec<usize> = offered
                .iter()
                .enumerate()
                .filter_map(|(slot, offered_label)| (offered_label == label).then_some(slot))
                .collect();
            assert_eq!(
                at_slot.len(),
                1,
                "case {case:?}: expected {label} offered exactly once among the {} offered \
                 releases, got it at {at_slot:?}",
                offered.len()
            );
            let slot = at_slot[0];
            if let Some((newer_label, newer_slot)) = previous {
                assert_eq!(
                    slot,
                    newer_slot + 1,
                    "case {case:?}: expected {label} in the slot right below {newer_label} \
                     (slot {}), got slot {slot} holding the run with {:?} between them",
                    newer_slot + 1,
                    &offered[newer_slot + 1..slot.max(newer_slot + 1)]
                );
            }
            previous = Some((label, slot));
        }
    }
}

/// THE RULE where a skipped stretch shows as a hole finer than a quarter: Amazon Linux 2
/// publishes a release every few weeks, so between the oldest and the newest release the
/// answer offers there is no two-month window of the generation's history without one.
///
/// Asserted for the Amazon Linux 2 generation, whose releases the runs above are mostly read
/// from; the sibling suite `amazon_linux_catalog_stretches.rs` makes the same claim at
/// quarter granularity over the releases of it, and this is the tighter form the issue's
/// stretch of absent releases needed.
#[tokio::test]
async fn no_two_month_window_of_the_amazon_linux_2_history_is_skipped() {
    let emr = Emr::new();
    for release in AMAZON_LINUX_2_RELEASES {
        let offered = os_releases(&emr, release).await;
        let (Some(newest), Some(oldest)) = (offered.first(), offered.last()) else {
            panic!("case {release:?}: expected the generation's releases, got {offered:?}");
        };
        assert!(
            release_month(release, newest) > release_month(release, oldest),
            "case {release:?}: expected a catalog spanning several months, got {offered:?}"
        );
        for neighbours in offered.windows(2) {
            let (newer, older) = (&neighbours[0], &neighbours[1]);
            let gap =
                i64::from(release_month(release, newer)) - i64::from(release_month(release, older));
            assert!(
                (0..=2).contains(&gap),
                "case {release:?}: expected the release below {newer:?} to be published no more \
                 than two months before it, got {older:?}, {gap} months away, in an answer of {} \
                 releases",
                offered.len()
            );
        }
    }
}
