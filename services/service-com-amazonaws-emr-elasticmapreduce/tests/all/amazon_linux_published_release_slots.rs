// SPDX-License-Identifier: CC0-1.0

//! Where a published Amazon Linux release lands in `DescribeReleaseLabel`'s
//! `AvailableOSReleases`, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.DescribeReleaseLabel` and an `awsJson1_1` body — through
//! the harness `tests/all/supported_instance_types.rs` owns, reads the answer through the
//! reader `tests/all/release_inventory_lookups.rs` owns and reads the release off a label
//! through the parse `tests/all/step_and_cluster_read_projections.rs` owns, so this suite
//! keeps no second copy of any of them.
//!
//! THE RULE under test: `AvailableOSReleases` is "the list of available Amazon Linux release
//! versions for an Amazon EMR release"
//! (`DescribeReleaseLabelOutput$AvailableOSReleases` doc), so every release the Amazon Linux
//! generation that Amazon EMR release is built on has published is offered, ONCE, in the slot
//! its own build date gives it — the number of offered releases built later than it. A release
//! the generation published but the answer leaves out does not merely go missing: every slot
//! below it then names a release built earlier than the one the service reports there, so a
//! client that walks the answer to a fixed offset pins the wrong Amazon Linux release.
//!
//! What this suite does NOT repeat: the newest-first ordering and the uniqueness of one answer
//! (`release_inventory_lookups.rs`), which generation each release is built on
//! (`amazon_linux_release_generations.rs`) and the coverage of a generation's history
//! (`amazon_linux_catalog_stretches.rs`). What it adds is the SLOT: that a published release
//! is served where its build date puts it rather than merely somewhere in the list.

use crate::release_inventory_lookups::os_releases;
use crate::step_and_cluster_read_projections::release_date_and_revision;
use crate::supported_instance_types::Emr;

/// One row: an Amazon Linux release the generation an Amazon EMR release is built on has
/// published, and so one that release offers.
struct Published {
    /// The Amazon EMR release whose answer is read.
    release: &'static str,
    /// The release-note label of an Amazon Linux release its generation published.
    os_release: &'static str,
}

/// Published Amazon Linux releases, one row each.
///
/// SOURCE: the release notes of each Amazon Linux generation, whose labels `OSRelease$Label`
/// documents the form of ("as shown in Amazon Linux 2 Release Notes. For example,
/// 2.0.20220218.1"), read for the generation the Amazon EMR Release Guide builds each Amazon
/// EMR release on — Amazon Linux 2 for the 5.30.0-through-6.x releases, Amazon Linux 2023 for
/// the 7.x series.
///
/// Rows differ along what the rule generalises over: the generation, the era within it (the
/// release the member's doc names, the generation's current release and releases of the
/// stretches between them), the family the Amazon EMR release is labelled by (the
/// `emr-<major>.<minor>.<patch>` series, a pre-GA label, the Spark family) and whether the
/// label ends in the first revision of its build day.
const PUBLISHED: &[Published] = &[
    // The release the member's own doc names, the oldest the generation offers here.
    Published { release: "emr-6.15.0", os_release: "2.0.20220218.1" },
    // The generation's current release, the one a client reads off the top of the answer.
    Published { release: "emr-5.36.2", os_release: "2.0.20260629.0" },
    // Releases of the stretches between them, each of which has to sit below every release
    // built later than it and above every release built earlier.
    Published { release: "emr-6.1.0", os_release: "2.0.20250623.0" },
    Published { release: "emr-6.15.0", os_release: "2.0.20250428.0" },
    Published { release: "emr-6.0.0-beta", os_release: "2.0.20240124.0" },
    Published { release: "emr-5.30.0", os_release: "2.0.20230504.1" },
    // The other generation, read the same way.
    Published { release: "emr-7.0.0", os_release: "2023.4.20240429.0" },
    Published { release: "emr-7.9.0", os_release: "2023.12.20261117.0" },
    Published { release: "emr-spark-8.0.0", os_release: "2023.2.20231230.1" },
];

/// THE RULE: a release its generation published is offered once, in the slot its own build
/// date gives it.
#[tokio::test]
async fn a_published_release_is_offered_in_the_slot_its_build_date_gives_it() {
    let emr = Emr::new();
    for Published { release, os_release } in PUBLISHED {
        let case = format!("{release}/{os_release}");
        let offered = os_releases(&emr, release).await;
        let at_slot: Vec<usize> = offered
            .iter()
            .enumerate()
            .filter_map(|(slot, label)| (label == os_release).then_some(slot))
            .collect();
        assert_eq!(
            at_slot.len(),
            1,
            "case {case:?}: expected {os_release} offered exactly once among the {} offered \
             releases, got it at {at_slot:?}",
            offered.len()
        );

        // The slot a release sits in is the number of offered releases built later than it:
        // that is what makes the answer's offsets the generation's own order rather than the
        // order a table happens to be written in.
        let published = release_date_and_revision(&case, os_release);
        let newer = offered
            .iter()
            .filter(|label| release_date_and_revision(&case, label) > published)
            .count();
        assert_eq!(
            at_slot.first().copied(),
            Some(newer),
            "case {case:?}: expected {os_release} at slot {newer}, the number of offered \
             releases built later than it, got {at_slot:?} in {offered:?}"
        );
    }
}
