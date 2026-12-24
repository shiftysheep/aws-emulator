// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the families whose catalog rows this emulator had none
//! of — the sixth generation Intel memory optimized family with local NVMe devices and the general
//! purpose family with those devices on the newest AWS Graviton hardware — and for the members of a
//! type whose network sits on one card per processor socket, driven over the wire the service
//! speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML; README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! THE RULE: every hardware member `DescribeInstanceTypes` reports about an instance type is the
//! figure AWS PUBLISHES for that type, served from the catalog's stored row, and never a figure
//! computed from the size token in its name. Three readings of that rule are under test here:
//!
//! 1. Two families carved out of ONE host publish the same hardware at the same width — the EBS
//!    figures, the network column and the Gbps its card carries, the local devices, the queue
//!    counts of its adapter and the capability flags — while the members that follow from the name
//!    (the memory a family offers per vCPU) differ between them.
//! 2. A member of a network CARD is the figure that card carries, not the instance's total: a size
//!    whose published column is carried on one card per processor socket names the half of it one
//!    card is given, and the queues one card holds are the queues of the adapter that card IS.
//! 3. `VCpuInfo$ValidCores` carries the whole list of core counts the type is offered, one entry
//!    per count — the multiples of the group its hardware enables cores in, from twice a group up
//!    to the size's own count — rather than the single count its default would be.
//!
//! The rows of each table differ along what the rule generalises over: the width of the size (the
//! narrowest, the sizes that burst above the share they sustain, the first dedicated share, a
//! quarter, a third, half and the whole of a host, and the bare metal size of that width), whether
//! the host carries one network card or two, how many local devices a size holds and how big one
//! is, and whether its cores are handed out singly, in pairs or in groups of three. The figures are
//! the ones AWS states for each type on its family's instance-type specification page, in the
//! "Amazon EBS optimized instance types", "Instance volume limits", "IP addresses per network
//! interface per instance type", "Connection tracking timeouts" and "CPU cores and threads per CPU
//! core per instance type" tables.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, reported_network_cards,
    required_instance_type_member,
};

/// The Region every call here is signed for; an instance type is a fact of the catalog, the same in
/// each.
const REGION: &str = "us-west-2";

/// How close two published figures have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.001;

/// The body `DescribeInstanceTypes` answers for exactly one instance type.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// The members of one instance type that are facts of its HOST: two families carved out of one host
/// report the same value for each of them at the same width.
const HOST_MEMBER_PATHS: &[&[&str]] = &[
    &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
    &["ebsInfo", "ebsOptimizedInfo", "baselineIops"],
    &["ebsInfo", "ebsOptimizedInfo", "baselineThroughputInMBps"],
    &["ebsInfo", "ebsOptimizedInfo", "maximumBandwidthInMbps"],
    &["ebsInfo", "ebsOptimizedInfo", "maximumIops"],
    &["ebsInfo", "ebsOptimizedInfo", "maximumThroughputInMBps"],
    &["ebsInfo", "maximumEbsAttachments"],
    &["ebsInfo", "attachmentLimitType"],
    &["instanceStorageInfo", "totalSizeInGB"],
    &["instanceStorageInfo", "disks", "item", "count"],
    &["instanceStorageInfo", "disks", "item", "sizeInGB"],
    &["networkInfo", "networkPerformance"],
    &["networkInfo", "maximumNetworkInterfaces"],
    &["networkInfo", "ipv4AddressesPerInterface"],
    &["networkInfo", "ipv6AddressesPerInterface"],
    &["networkInfo", "enaSrdSupported"],
    &["networkInfo", "flexibleEnaQueuesSupport"],
    &[
        "networkInfo",
        "connectionTrackingConfiguration",
        "defaultTcpEstablishedTimeout",
    ],
    &["networkInfo", "networkCards", "item", "networkPerformance"],
    &[
        "networkInfo",
        "networkCards",
        "item",
        "baselineBandwidthInGbps",
    ],
    &["networkInfo", "networkCards", "item", "peakBandwidthInGbps"],
    &[
        "networkInfo",
        "networkCards",
        "item",
        "defaultEnaQueueCountPerInterface",
    ],
    &["networkInfo", "networkCards", "item", "maximumEnaQueueCount"],
    &[
        "networkInfo",
        "networkCards",
        "item",
        "maximumEnaQueueCountPerInterface",
    ],
    &[
        "networkInfo",
        "networkCards",
        "item",
        "additionalFlexibleNetworkInterfaces",
    ],
    &["processorInfo", "sustainedClockSpeedInGhz"],
    &["rebootMigrationSupport"],
    &["phcSupport"],
];

/// `(instance type, the memory it offers in GiB, whether hibernation is offered on it)`.
///
/// `InstanceTypeInfo$HibernationSupported` is NOT a fact of the host, which is why it is absent
/// from [`HOST_MEMBER_PATHS`]: the published prerequisites bound the instance's RAM, so two
/// families carved out of ONE host answer it differently wherever their memory per vCPU puts them
/// on opposite sides of that bound — and identically wherever one size of each offers the SAME
/// memory. The rows below are both of those cases, in both families of the Ice Lake host with
/// local NVMe devices.
const HIBERNATION_ROWS: [(&str, i64, &str); 7] = [
    ("m6id.large", 8, "true"),
    ("r6id.large", 16, "true"),
    // The same memory in each family, and so the same answer: 128 GiB, under the published bound.
    ("m6id.8xlarge", 128, "true"),
    ("r6id.4xlarge", 128, "true"),
    // And past that bound, where the answer flips for both.
    ("m6id.12xlarge", 192, "false"),
    ("r6id.8xlarge", 256, "false"),
    ("r6id.metal", 1_024, "false"),
];

/// The MiB in one GiB, for reading a row's memory against the reported `MemoryInfo$SizeInMiB`.
const MIB_PER_GIB: f64 = 1_024.0;

/// The widths the Ice Lake host with local NVMe devices is offered at, as a size reads after the
/// family: the general purpose and the memory optimized family carved out of it are offered at
/// exactly these.
const ICE_LAKE_NVME_SIZES: &[&str] = &[
    "large", "xlarge", "2xlarge", "4xlarge", "8xlarge", "12xlarge", "16xlarge", "24xlarge",
    "32xlarge", "metal",
];

/// Rule 1: the memory optimized family with local NVMe devices reports the hardware of its Ice Lake
/// host — the figures its general purpose sibling publishes at the same width — while the memory it
/// offers per vCPU, which follows from the family letter, is twice that sibling's.
#[tokio::test]
async fn the_memory_family_with_local_devices_reads_its_hosts_published_row() {
    let (router, _engine) = super::ec2_query::emulator();

    for size in ICE_LAKE_NVME_SIZES {
        let case = format!("the {size} of the Ice Lake host with local NVMe devices");
        let case = case.as_str();
        let memory_optimized = format!("r6id.{size}");
        let general_purpose = format!("m6id.{size}");
        let served = described(case, &router, &memory_optimized).await;
        let sibling = described(case, &router, &general_purpose).await;
        for path in HOST_MEMBER_PATHS {
            let reported = reported_instance_type_member(case, &served, path);
            let published = reported_instance_type_member(case, &sibling, path);
            assert_eq!(
                reported, published,
                "case {case:?}: expected {memory_optimized} to report {path:?} as \
                 {general_purpose} does ({published:?}), got {reported:?}"
            );
        }
        for member in ["validCores", "validThreadsPerCore"] {
            let reported = reported_instance_type_list(case, &served, &["vCpuInfo", member]);
            let published = reported_instance_type_list(case, &sibling, &["vCpuInfo", member]);
            assert_eq!(
                reported, published,
                "case {case:?}: expected {memory_optimized} to publish {member} {published:?}, \
                 got {reported:?}"
            );
        }
        // The half of the row that is NOT the host's: a memory optimized size offers twice the
        // memory per vCPU of the general purpose size of the same width.
        let offered = instance_type_member_number(case, &served, &["memoryInfo", "sizeInMiB"]);
        let sibling_memory =
            instance_type_member_number(case, &sibling, &["memoryInfo", "sizeInMiB"]);
        assert!(
            (offered - sibling_memory * 2.0).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected {memory_optimized} to offer twice the memory of \
             {general_purpose} ({sibling_memory} MiB), got {offered}"
        );
    }
}

/// One published row of a family, read as figures rather than as a comparison: the EBS ladder, the
/// network column and the Gbps figure one card carries, so no pair of siblings can agree on a wrong
/// figure.
struct PublishedRow {
    /// `r6id.large` and the like.
    instance_type: &'static str,
    /// `(sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `NetworkInfo$NetworkPerformance`.
    performance: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps` of one card.
    card: (f64, f64),
}

/// The published rows of the Ice Lake memory optimized family with local devices: the narrowest
/// size, two of the sizes that burst above the share they sustain, the first size whose share is
/// dedicated, a middle rung, the widest virtualized size and the bare metal one.
const ICE_LAKE_NVME_MEMORY_ROWS: [PublishedRow; 7] = [
    PublishedRow {
        instance_type: "r6id.large",
        ebs: (650.0, 3_600.0, 10_000.0, 40_000.0),
        performance: "Up to 12.5 Gigabit",
        card: (0.781, 12.5),
    },
    PublishedRow {
        instance_type: "r6id.2xlarge",
        ebs: (2_500.0, 12_000.0, 10_000.0, 40_000.0),
        performance: "Up to 12.5 Gigabit",
        card: (3.125, 12.5),
    },
    PublishedRow {
        instance_type: "r6id.4xlarge",
        ebs: (5_000.0, 20_000.0, 10_000.0, 40_000.0),
        performance: "Up to 12.5 Gigabit",
        card: (6.25, 12.5),
    },
    PublishedRow {
        instance_type: "r6id.8xlarge",
        ebs: (10_000.0, 40_000.0, 10_000.0, 40_000.0),
        performance: "12.5 Gigabit",
        card: (12.5, 12.5),
    },
    PublishedRow {
        instance_type: "r6id.12xlarge",
        ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
        performance: "18.75 Gigabit",
        card: (18.75, 18.75),
    },
    PublishedRow {
        instance_type: "r6id.32xlarge",
        ebs: (40_000.0, 160_000.0, 40_000.0, 160_000.0),
        performance: "50 Gigabit",
        card: (50.0, 50.0),
    },
    PublishedRow {
        instance_type: "r6id.metal",
        ebs: (40_000.0, 160_000.0, 40_000.0, 160_000.0),
        performance: "50 Gigabit",
        card: (50.0, 50.0),
    },
];

/// The published rows of the newest AWS Graviton general purpose family with local devices: the
/// narrowest size, the width whose IOPS are the floor of the table, the first dedicated share, a
/// quarter of the host, the whole of it and the bare metal size of that width.
const GRAVITON_STORAGE_GENERAL_PURPOSE_ROWS: [PublishedRow; 6] = [
    PublishedRow {
        instance_type: "m9gd.medium",
        ebs: (380.0, 2_500.0, 12_000.0, 48_000.0),
        performance: "Up to 15 Gigabit",
        card: (0.55, 15.0),
    },
    PublishedRow {
        instance_type: "m9gd.xlarge",
        ebs: (1_500.0, 6_000.0, 12_000.0, 48_000.0),
        performance: "Up to 15 Gigabit",
        card: (2.1, 15.0),
    },
    PublishedRow {
        instance_type: "m9gd.8xlarge",
        ebs: (12_000.0, 48_000.0, 12_000.0, 48_000.0),
        performance: "17 Gigabit",
        card: (17.0, 17.0),
    },
    PublishedRow {
        instance_type: "m9gd.12xlarge",
        ebs: (18_000.0, 72_000.0, 18_000.0, 72_000.0),
        performance: "25 Gigabit",
        card: (25.0, 25.0),
    },
    PublishedRow {
        instance_type: "m9gd.48xlarge",
        ebs: (72_000.0, 288_000.0, 72_000.0, 288_000.0),
        performance: "100 Gigabit",
        card: (100.0, 100.0),
    },
    PublishedRow {
        instance_type: "m9gd.metal-48xl",
        ebs: (72_000.0, 288_000.0, 72_000.0, 288_000.0),
        performance: "100 Gigabit",
        card: (100.0, 100.0),
    },
];

/// Rule 1, read as figures: the EBS ladder, the network column and the figures one card carries are
/// the published ones of the type, and the two readings of one published bandwidth — the column's
/// text and the card's Gbps — agree.
#[tokio::test]
async fn published_rows_are_the_figures_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in ICE_LAKE_NVME_MEMORY_ROWS
        .into_iter()
        .chain(GRAVITON_STORAGE_GENERAL_PURPOSE_ROWS)
    {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        let reported =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, row.performance,
            "case {case:?}: expected networkPerformance {:?}, got {reported:?}",
            row.performance
        );
        let (baseline, peak) = row.card;
        for (member, expected) in [
            ("baselineBandwidthInGbps", baseline),
            ("peakBandwidthInGbps", peak),
        ] {
            let reported = instance_type_member_number(
                case,
                &body,
                &["networkInfo", "networkCards", "item", member],
            );
            assert!(
                (reported - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected the card's {member} {expected}, got {reported}"
            );
        }
    }
}

/// The published local store of one instance type: how many devices it carries and how big each one
/// is, which multiply to the total it reports. The counts and the sizes do not follow one ratio —
/// a quarter of the Graviton host carries three 950 GB devices while a third of it carries one whole
/// 3,800 GB one.
const INSTANCE_STORE_ROWS: [(&str, i64, i64); 8] = [
    ("r6id.large", 1, 118),
    ("r6id.2xlarge", 1, 474),
    ("r6id.12xlarge", 2, 1_425),
    ("r6id.24xlarge", 4, 1_425),
    ("m9gd.medium", 1, 59),
    ("m9gd.12xlarge", 3, 950),
    ("m9gd.16xlarge", 1, 3_800),
    ("m9gd.metal-48xl", 3, 3_800),
];

/// Rule 1, for the local store: its geometry — the device count and the size of one device — is
/// published per type, so a total is not split into equal parts of a size the derivation picks.
#[tokio::test]
async fn published_instance_store_rows_are_the_devices_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, devices, gb_each) in INSTANCE_STORE_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        for (path, expected) in [
            (
                vec!["instanceStorageInfo", "disks", "item", "count"],
                devices,
            ),
            (
                vec!["instanceStorageInfo", "disks", "item", "sizeInGB"],
                gb_each,
            ),
            (
                vec!["instanceStorageInfo", "totalSizeInGB"],
                devices * gb_each,
            ),
        ] {
            let reported = instance_type_member_number(case, &body, &path) as i64;
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {} {expected}, got {reported}",
                path.join("/")
            );
        }
    }
}

/// The published capability row of one instance type: whether hibernation is offered on it, whether
/// its adapter's ENA Express transport and queue count are, whether an instance of it is migrated on
/// a user-initiated reboot, and the idle timeout its connection tracking applies to an established
/// TCP connection.
const CAPABILITY_ROWS: [(&str, &str, &str, &str, &str, i64); 7] = [
    // `(instance type, hibernationSupported, enaSrdSupported, flexibleEnaQueuesSupport,
    // rebootMigrationSupport, defaultTcpEstablishedTimeout)`.
    // A size of a supported family under the published memory cutoff: hibernation is offered on
    // it, which the local devices the family's `d` names do not take away.
    (
        "r6id.large",
        "true",
        "false",
        "supported",
        "unsupported",
        432_000,
    ),
    // The widest size still under that cutoff, at 128 GiB.
    (
        "r6id.4xlarge",
        "true",
        "false",
        "supported",
        "unsupported",
        432_000,
    ),
    // The size that carries the family's whole dedicated network share, from which ENA Express is
    // offered — and the first whose memory is past the hibernation cutoff.
    (
        "r6id.8xlarge",
        "false",
        "true",
        "supported",
        "unsupported",
        432_000,
    ),
    // A bare metal guest drives the adapter itself: it carries that transport, while the number of
    // its queues is not the hypervisor's to change — and hibernation, which the hypervisor writes
    // the instance's memory out for, is not offered on it.
    (
        "r6id.metal",
        "false",
        "true",
        "unsupported",
        "unsupported",
        432_000,
    ),
    // A size of a supported family whose memory is under the published cutoff: hibernation is
    // offered on it, which the local devices its `d` names do not take away.
    (
        "m9gd.medium",
        "true",
        "false",
        "supported",
        "unsupported",
        350,
    ),
    (
        "m9gd.12xlarge",
        "false",
        "true",
        "supported",
        "unsupported",
        350,
    ),
    (
        "m9gd.metal-48xl",
        "false",
        "true",
        "supported",
        "unsupported",
        350,
    ),
];

/// Rule 1, for the capability flags: each is the published answer for the type, so two families of
/// one hardware generation answer differently — the timeout of one is not the other's — while two
/// families of ONE host answer a flag the published prerequisites decide (hibernation under the
/// memory cutoff) the same way at the same width.
#[tokio::test]
async fn published_capability_rows_are_the_features_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, hibernation, ena_srd, flexible_queues, reboot_migration, timeout) in
        CAPABILITY_ROWS
    {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        for (path, expected) in [
            (vec!["hibernationSupported"], hibernation),
            (vec!["networkInfo", "enaSrdSupported"], ena_srd),
            (
                vec!["networkInfo", "flexibleEnaQueuesSupport"],
                flexible_queues,
            ),
            (vec!["rebootMigrationSupport"], reboot_migration),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {} {expected:?}, got {reported:?}",
                path.join("/")
            );
        }
        let reported = instance_type_member_number(
            case,
            &body,
            &[
                "networkInfo",
                "connectionTrackingConfiguration",
                "defaultTcpEstablishedTimeout",
            ],
        ) as i64;
        assert_eq!(
            reported, timeout,
            "case {case:?}: expected defaultTcpEstablishedTimeout {timeout}, got {reported}"
        );
    }
}

/// Rule 1, for the ONE member of these families that the host does not decide: hibernation follows
/// the published prerequisites' bound on the instance's own RAM, so two sizes offering the same
/// memory answer the same whichever family they belong to, and a size past that bound answers
/// `false` in either.
#[tokio::test]
async fn hibernation_follows_the_memory_the_type_offers() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, memory_gib, hibernation) in HIBERNATION_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported = instance_type_member_number(case, &body, &["memoryInfo", "sizeInMiB"]);
        let expected = memory_gib as f64 * MIB_PER_GIB;
        assert!(
            (reported - expected).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected the row's {memory_gib} GiB ({expected} MiB) of memory, got \
             {reported}"
        );
        let reported = required_instance_type_member(case, &body, &["hibernationSupported"]);
        assert_eq!(
            reported, hibernation,
            "case {case:?}: expected hibernationSupported {hibernation:?} for a type offering \
             {memory_gib} GiB, got {reported:?}"
        );
    }
}

/// Rule 1, for a member AWS publishes for one family and not another: the newest Graviton host's
/// bandwidth can be weighted towards its network or its EBS at every width, while the Ice Lake
/// family whose split is fixed publishes no weighting at all.
#[tokio::test]
async fn bandwidth_weightings_are_served_only_where_the_type_publishes_them() {
    let (router, _engine) = super::ec2_query::emulator();

    for instance_type in ["m9gd.medium", "m9gd.12xlarge", "m9gd.metal-48xl"] {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported =
            reported_instance_type_list(case, &body, &["networkInfo", "bandwidthWeightings"]);
        assert_eq!(
            reported,
            vec![
                "default".to_string(),
                "ebs-1".to_string(),
                "vpc-1".to_string()
            ],
            "case {case:?}: expected the published weightings, got {reported:?}"
        );
    }
    for instance_type in ["r6id.large", "r6id.32xlarge", "r6id.metal"] {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported =
            reported_instance_type_member(case, &body, &["networkInfo", "bandwidthWeightings"]);
        assert!(
            reported.is_none(),
            "case {case:?}: a type whose bandwidth split is fixed publishes no weighting, got \
             {reported:?}"
        );
    }
}

/// Rule 1, for the narrowest row of a ladder: the floor AWS publishes for it rather than the share
/// one vCPU holds of its host, which is 625 Mbps on the Graviton4 network optimized host.
#[tokio::test]
async fn the_narrowest_row_is_the_published_floor_of_its_table() {
    let (router, _engine) = super::ec2_query::emulator();

    let case = "the narrowest size of the Graviton4 network optimized host";
    let body = described(case, &router, "m8gn.medium").await;
    assert_published_ebs(case, &body, (760.0, 2_500.0, 10_000.0, 40_000.0));
}

/// One size whose network sits on more than one card, and the single-card size that is given the
/// same share of its host.
struct TwoCardRow {
    /// The size that holds a whole host, carrying one card per processor socket.
    instance_type: &'static str,
    /// `NetworkInfo$NetworkPerformance`: what the INSTANCE is given, on its cards together.
    instance_performance: &'static str,
    /// `NetworkCardInfo$NetworkPerformance`: what ONE of those cards carries.
    card_performance: &'static str,
    /// That same figure in Gbps, which each card reports as the bandwidth it sustains and reaches.
    card_gbps: f64,
    /// `NetworkCardInfo$MaximumEnaQueueCount`: the queues the adapter one card IS holds.
    card_queues: &'static str,
    /// The single-card size of the same family that is given one card's worth of the host.
    half_host: &'static str,
}

/// The two-card sizes of the Xeon 6 memory optimized hosts: the block storage optimized family's
/// whole-host size carries 400 Gigabit on two cards, the network optimized one's carries 600.
const TWO_CARD_ROWS: [TwoCardRow; 2] = [
    TwoCardRow {
        instance_type: "r8idb.96xlarge",
        instance_performance: "400 Gigabit",
        card_performance: "200 Gigabit",
        card_gbps: 200.0,
        card_queues: "768",
        half_host: "r8idb.48xlarge",
    },
    TwoCardRow {
        instance_type: "r8idn.96xlarge",
        instance_performance: "600 Gigabit",
        card_performance: "300 Gigabit",
        card_gbps: 300.0,
        card_queues: "768",
        half_host: "r8idn.48xlarge",
    },
];

/// Rule 2: EACH card of a type whose network sits on one card per processor socket reports what that
/// card carries — half the instance's published column, and the queues of the adapter the card is —
/// while the instance's own column still names the whole figure. The single-card size that holds
/// half the same host is given exactly one card's worth, so the per-card figures are not a function
/// of the instance's size either.
#[tokio::test]
async fn a_card_reports_the_figures_that_card_carries() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in TWO_CARD_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        let reported =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, row.instance_performance,
            "case {case:?}: expected the instance's networkPerformance {:?}, got {reported:?}",
            row.instance_performance
        );
        let cards = reported_network_cards(case, &body);
        assert_eq!(
            cards.len(),
            2,
            "case {case:?}: expected one card per processor socket, got {cards:?}"
        );
        for card in &cards {
            for (member, expected) in [
                ("networkPerformance", row.card_performance),
                ("maximumEnaQueueCount", row.card_queues),
            ] {
                let reported = card.get(member).map(String::as_str);
                assert_eq!(
                    reported,
                    Some(expected),
                    "case {case:?}: expected each card to report {member} {expected:?}, got \
                     {reported:?}"
                );
            }
            for member in ["baselineBandwidthInGbps", "peakBandwidthInGbps"] {
                let reported: f64 = card
                    .get(member)
                    .unwrap_or_else(|| panic!("case {case:?}: no {member} on {card:?}"))
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: {member} must be a number"));
                assert!(
                    (reported - row.card_gbps).abs() < FIGURE_TOLERANCE,
                    "case {case:?}: expected each card's {member} {}, got {reported}",
                    row.card_gbps
                );
            }
        }
        // The size that holds HALF the same host carries one card of exactly those figures.
        let case = row.half_host;
        let half = described(case, &router, row.half_host).await;
        for (member, expected) in [
            ("networkPerformance", row.card_performance),
            ("maximumEnaQueueCount", row.card_queues),
        ] {
            let reported = required_instance_type_member(
                case,
                &half,
                &["networkInfo", "networkCards", "item", member],
            );
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the single card to report {member} {expected:?}, got \
                 {reported:?}"
            );
        }
    }
}

/// The core counts the widest sizes of the Xeon 6 memory optimized hosts publish: a size that holds
/// half a host takes its cores in that hardware's groups of three and one that holds the whole of it
/// in groups of six, from twice a group up to the size's own count.
const CORE_GROUP_ROWS: [(&str, i64, i64); 4] = [
    // `(instance type, the group its cores are enabled in, the size's own cores)`.
    ("r8idb.48xlarge", 3, 96),
    ("r8idb.96xlarge", 6, 192),
    ("r8idn.48xlarge", 3, 96),
    ("r8idn.96xlarge", 6, 192),
];

/// Rule 3: `VCpuInfo$ValidCores` is the whole published list of counts, one entry per count, rather
/// than the single count the size runs with — a client offering CPU options reads a list.
#[tokio::test]
async fn valid_cores_is_the_whole_published_list_of_counts() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, group, cores) in CORE_GROUP_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = (2..=cores / group)
            .map(|groups| (groups * group).to_string())
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected validCores {expected:?}, got {reported:?}"
        );
        let default_cores =
            instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]) as i64;
        assert_eq!(
            default_cores, cores,
            "case {case:?}: expected the size to run with {cores} cores, got {default_cores}"
        );
    }

    // A width of the same hosts whose cores are handed out in PAIRS from two pairs up, and two
    // widths of the Ice Lake host — one whose cores are handed out in pairs from one pair, and one
    // narrow enough to hold a single core: the same member, three other published ladders.
    let ladders: [(&str, &[i64]); 3] = [
        ("r8idn.24xlarge", &[4, 6, 8, 10, 12, 14, 16, 18, 20]),
        ("r6id.2xlarge", &[2, 4]),
        ("r6id.large", &[1]),
    ];
    for (instance_type, leading) in ladders {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = leading.iter().map(i64::to_string).collect();
        assert!(
            reported.starts_with(&expected),
            "case {case:?}: expected validCores to start {expected:?}, got {reported:?}"
        );
        let default_cores =
            instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]) as i64;
        assert_eq!(
            reported.last().map(String::as_str),
            Some(default_cores.to_string().as_str()),
            "case {case:?}: the published counts end at the size's own {default_cores}, got \
             {reported:?}"
        );
    }
}
