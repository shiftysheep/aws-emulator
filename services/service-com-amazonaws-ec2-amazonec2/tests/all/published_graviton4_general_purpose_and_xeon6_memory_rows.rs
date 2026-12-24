// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the eighth generation families whose hardware sits
//! beside their plain siblings' — the AWS Graviton4 general purpose ones with local NVMe devices
//! and with the network adapter, and the Intel Xeon 6 memory optimized ones that carry local NVMe
//! devices beside block storage optimized or network optimized hardware — driven over the wire the
//! service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML;
//! README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE: every member `DescribeInstanceTypes` reports about an instance type is the figure AWS
//! PUBLISHES for that type, served from the catalog's stored row, and is never computed from the
//! generation or the size suffix of its NAME. So two types of one size on hosts built for
//! different work disagree on their EBS allocation, the limit and kind of their volume
//! attachments, their network column and the figures one of their cards carries, the queues their
//! adapters hand an interface, the addresses an interface holds, the geometry of their local
//! store, the timeout their connection tracking applies and the host features they are offered —
//! and a member AWS reports for one of them and not the other (a bandwidth weighting a launch may
//! ask for) is absent exactly where AWS leaves it absent.
//!
//! The tables below span what the rule generalises over: four families on two hardware
//! generations, each read at several widths of its host (the narrowest size, the first size with a
//! dedicated share, a middle rung, the widest virtualized size and a bare metal one), and the
//! members a client sizes its volumes, its networking and its local storage from. Most rows name
//! sizes no report of this defect cited. The figures are the ones AWS states for each type on its
//! family's instance-type specification page, in the "Amazon EBS optimized instance types",
//! "Instance volume limits", "IP addresses per network interface per instance type", "Connection
//! tracking timeouts" and "CPU cores and threads per CPU core per instance type" tables.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, required_instance_type_member,
};

/// The Region every call here is signed for; an instance type is a fact of the catalog, the same
/// in each.
const REGION: &str = "us-east-1";

/// The body `DescribeInstanceTypes` answers for exactly one instance type.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// The published EBS row of one instance type: the four figures of its row of "Amazon EBS
/// optimized instance types", how many volumes it holds attached, and whether that limit is the
/// volumes' own.
struct EbsRow {
    /// `m8gd.8xlarge` and the like.
    instance_type: &'static str,
    /// `(sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments`.
    attachments: i64,
    /// `EbsInfo$AttachmentLimitType`.
    limit_type: &'static str,
}

/// The published EBS rows: the Graviton4 general purpose host at 312.5 Mbps per vCPU, the network
/// optimized variant of that host at twice the figure, the Xeon 6 block storage optimized host
/// whose narrow sizes burst to 25,000 Mbps, and the network optimized Xeon 6 host on the plain
/// ladder of its generation.
const EBS_ROWS: [EbsRow; 12] = [
    EbsRow {
        instance_type: "m8gd.medium",
        ebs: (315.0, 2_500.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "m8gd.8xlarge",
        ebs: (10_000.0, 40_000.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "m8gd.16xlarge",
        ebs: (20_000.0, 80_000.0, 20_000.0, 80_000.0),
        attachments: 48,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "m8gd.metal-48xl",
        ebs: (40_000.0, 240_000.0, 40_000.0, 240_000.0),
        attachments: 79,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "m8gn.medium",
        // The narrowest row of the family's table, which is the floor AWS publishes rather than
        // the 625 Mbps a single vCPU's share of the host would come to.
        ebs: (760.0, 2_500.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "m8gn.16xlarge",
        ebs: (40_000.0, 160_000.0, 40_000.0, 160_000.0),
        attachments: 48,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "m8gn.48xlarge",
        ebs: (120_000.0, 480_000.0, 120_000.0, 480_000.0),
        attachments: 128,
        limit_type: "dedicated",
    },
    // A sustained figure that carries a FRACTION of an Mbps: the integer member reports the whole
    // Mbps AWS publishes (1,563) and the MB/s one the megabytes of that figure.
    EbsRow {
        instance_type: "r8idb.large",
        ebs: (1_563.0, 7_500.0, 25_000.0, 120_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "r8idb.16xlarge",
        ebs: (50_000.0, 240_000.0, 50_000.0, 240_000.0),
        attachments: 48,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "r8idb.96xlarge",
        ebs: (300_000.0, 1_440_000.0, 300_000.0, 1_440_000.0),
        attachments: 128,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "r8idn.8xlarge",
        ebs: (10_000.0, 40_000.0, 10_000.0, 40_000.0),
        attachments: 32,
        limit_type: "dedicated",
    },
    EbsRow {
        instance_type: "r8idn.96xlarge",
        ebs: (120_000.0, 480_000.0, 120_000.0, 480_000.0),
        attachments: 128,
        limit_type: "dedicated",
    },
];

/// Rule: the EBS performance, the volume limit and the kind of that limit are the published facts
/// of the type — a size whose volumes are attached to EBS hardware of its own reports the
/// `dedicated` kind and the figure of its own row, not what a shared Nitro pool would leave it.
#[tokio::test]
async fn published_ebs_rows_are_the_figures_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in EBS_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        let reported =
            instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"]) as i64;
        assert_eq!(
            reported, row.attachments,
            "case {case:?}: expected maximumEbsAttachments {}, got {reported}",
            row.attachments
        );
        let reported = required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
        assert_eq!(
            reported, row.limit_type,
            "case {case:?}: expected attachmentLimitType {:?}, got {reported:?}",
            row.limit_type
        );
    }
}

/// The published network row of one instance type: the text of its "Network performance" column,
/// the Gbps figures EACH of its cards carries and how many cards its interfaces are attached to.
struct NetworkRow {
    /// `m8gn.48xlarge` and the like.
    instance_type: &'static str,
    /// `NetworkInfo$NetworkPerformance`.
    performance: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` of one card.
    card_baseline: f64,
    /// `NetworkCardInfo$PeakBandwidthInGbps` of the same card.
    card_peak: f64,
    /// `NetworkInfo$MaximumNetworkCards`.
    cards: i64,
}

/// The published network rows: a size that bursts above the share it sustains, the first size
/// whose share is dedicated, and the sizes whose host carries its bandwidth on one card per
/// processor socket.
const NETWORK_ROWS: [NetworkRow; 8] = [
    NetworkRow {
        instance_type: "m8gd.medium",
        performance: "Up to 12.5 Gigabit",
        card_baseline: 0.52,
        card_peak: 12.5,
        cards: 1,
    },
    NetworkRow {
        instance_type: "m8gd.8xlarge",
        performance: "15 Gigabit",
        card_baseline: 15.0,
        card_peak: 15.0,
        cards: 1,
    },
    NetworkRow {
        instance_type: "m8gn.large",
        performance: "Up to 30 Gigabit",
        card_baseline: 6.25,
        card_peak: 30.0,
        cards: 1,
    },
    // The whole Graviton4 network optimized host: its 600 Gigabit is carried on TWO cards, so a
    // card's own column names the 300 it carries rather than the instance's figure.
    NetworkRow {
        instance_type: "m8gn.48xlarge",
        performance: "600 Gigabit",
        card_baseline: 300.0,
        card_peak: 300.0,
        cards: 2,
    },
    NetworkRow {
        instance_type: "r8idb.large",
        performance: "Up to 16.66 Gigabit",
        card_baseline: 2.083,
        card_peak: 16.667,
        cards: 1,
    },
    NetworkRow {
        instance_type: "r8idb.96xlarge",
        performance: "400 Gigabit",
        card_baseline: 200.0,
        card_peak: 200.0,
        cards: 2,
    },
    NetworkRow {
        instance_type: "r8idn.large",
        performance: "Up to 25 Gigabit",
        card_baseline: 3.125,
        card_peak: 25.0,
        cards: 1,
    },
    // The whole Xeon 6 network optimized host: its 600 Gigabit is carried on TWO cards, so a
    // card's own column names the 300 it carries rather than the instance's figure.
    NetworkRow {
        instance_type: "r8idn.96xlarge",
        performance: "600 Gigabit",
        card_baseline: 300.0,
        card_peak: 300.0,
        cards: 2,
    },
];

/// Rule: the network column a type publishes and the figures its cards carry are one published
/// fact read two ways, so neither is a share of the host computed from the size.
#[tokio::test]
async fn published_network_rows_are_the_figures_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in NETWORK_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
        let reported = required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, row.performance,
            "case {case:?}: expected networkPerformance {:?}, got {reported:?}",
            row.performance
        );
        let reported =
            instance_type_member_number(case, &body, &["networkInfo", "maximumNetworkCards"]) as i64;
        assert_eq!(
            reported, row.cards,
            "case {case:?}: expected maximumNetworkCards {}, got {reported}",
            row.cards
        );
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.card_baseline),
            ("peakBandwidthInGbps", row.card_peak),
        ] {
            let reported = instance_type_member_number(
                case,
                &body,
                &["networkInfo", "networkCards", "item", member],
            );
            assert!(
                (reported - expected).abs() < 0.001,
                "case {case:?}: expected the card's {member} {expected}, got {reported}"
            );
        }
    }
}

/// The published interface row of one instance type: the interfaces it holds attached, the private
/// IPv4 addresses one of them takes, and the ENA queues its adapter hands an interface by default.
const INTERFACE_ROWS: [(&str, i64, i64, i64); 10] = [
    // The narrowest Graviton4 size takes two interfaces of four addresses, which its step of the
    // size ladder does not give it.
    ("m8gd.medium", 2, 4, 1),
    ("m8gd.12xlarge", 8, 30, 8),
    ("m8gn.8xlarge", 10, 30, 8),
    ("m8gn.16xlarge", 16, 50, 16),
    ("m8gn.48xlarge", 24, 50, 32),
    ("r8idb.large", 4, 20, 2),
    ("r8idb.24xlarge", 16, 64, 16),
    ("r8idn.large", 4, 20, 2),
    // The Xeon 6 network optimized memory family takes the eight interfaces of its width while an
    // interface of it holds 50 addresses rather than the 30 that width would give.
    ("r8idn.8xlarge", 8, 50, 16),
    ("r8idn.96xlarge", 24, 64, 32),
];

/// Rule: the interfaces a type attaches, the addresses one of them holds — which is also the IPv6
/// addresses it holds, every one of these types supporting IPv6 — and the queues its adapter hands
/// an interface are the published figures of THAT type.
#[tokio::test]
async fn published_interface_rows_are_the_figures_of_the_host() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, interfaces, addresses, queues) in INTERFACE_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        for (path, expected) in [
            (
                vec!["networkInfo", "maximumNetworkInterfaces"],
                interfaces,
            ),
            (vec!["networkInfo", "ipv4AddressesPerInterface"], addresses),
            (vec!["networkInfo", "ipv6AddressesPerInterface"], addresses),
            (
                vec![
                    "networkInfo",
                    "networkCards",
                    "item",
                    "defaultEnaQueueCountPerInterface",
                ],
                queues,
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

/// The published local store of one instance type: how many devices it carries and how big each
/// one is, which multiply to the total it reports.
const INSTANCE_STORE_ROWS: [(&str, i64, i64); 9] = [
    ("m8gd.medium", 1, 59),
    // A size whose published device is 474 GB rather than the 475 an even split of the host's
    // storage would give it.
    ("m8gd.2xlarge", 1, 474),
    // Three 950 GB devices rather than the halves a 2,850 GB total split in two would give.
    ("m8gd.12xlarge", 3, 950),
    ("m8gd.48xlarge", 6, 1_900),
    ("r8idb.2xlarge", 1, 474),
    ("r8idb.16xlarge", 1, 3_800),
    ("r8idb.24xlarge", 2, 2_850),
    ("r8idn.12xlarge", 1, 2_850),
    ("r8idn.96xlarge", 6, 3_800),
];

/// Rule: the geometry of a type's instance store — the device count and the size of one device —
/// is published per type, so a total is not split into equal parts of a size the derivation picks.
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

/// The published capability row of one instance type: the idle timeout its connection tracking
/// applies to an established TCP connection, whether the number of its ENA queues can be changed,
/// whether an instance of it is migrated on a user-initiated reboot, and whether it carries a local
/// PTP hardware clock.
struct CapabilityRow {
    /// `r8idn.8xlarge` and the like.
    instance_type: &'static str,
    /// `NetworkInfo$ConnectionTrackingConfiguration$DefaultTcpEstablishedTimeout`, in seconds.
    tcp_established_timeout: i64,
    /// `NetworkInfo$FlexibleEnaQueuesSupport`.
    flexible_ena_queues: &'static str,
    /// `InstanceTypeInfo$RebootMigrationSupport`.
    reboot_migration: &'static str,
    /// `InstanceTypeInfo$PhcSupport`.
    phc: &'static str,
}

/// The published capability rows: the Graviton4 general purpose host with local devices, whose
/// data a reboot migration could not carry over and whose adapter takes a fixed number of queues,
/// its network optimized variant, and the two Xeon 6 memory optimized hosts, which hold an
/// established connection for a fraction of the time the earlier hardware does.
const CAPABILITY_ROWS: [CapabilityRow; 5] = [
    CapabilityRow {
        instance_type: "m8gd.4xlarge",
        // The timeout of the hardware generations before this one, which this family's row does
        // not change.
        tcp_established_timeout: 432_000,
        flexible_ena_queues: "unsupported",
        reboot_migration: "unsupported",
        phc: "supported",
    },
    CapabilityRow {
        instance_type: "m8gd.metal-24xl",
        tcp_established_timeout: 432_000,
        flexible_ena_queues: "unsupported",
        reboot_migration: "unsupported",
        phc: "supported",
    },
    CapabilityRow {
        instance_type: "m8gn.12xlarge",
        tcp_established_timeout: 350,
        flexible_ena_queues: "supported",
        reboot_migration: "supported",
        phc: "unsupported",
    },
    CapabilityRow {
        instance_type: "r8idb.8xlarge",
        tcp_established_timeout: 350,
        flexible_ena_queues: "supported",
        // The local data of the instance store these two families carry is what a move to another
        // host could not carry over, so neither is offered reboot migration at any size.
        reboot_migration: "unsupported",
        phc: "unsupported",
    },
    CapabilityRow {
        instance_type: "r8idn.32xlarge",
        tcp_established_timeout: 350,
        flexible_ena_queues: "supported",
        reboot_migration: "unsupported",
        phc: "unsupported",
    },
];

/// Rule: the host features a type is offered are published per type, so two families of one
/// hardware generation answer differently — and none of the answers follows from the generation
/// in the name.
#[tokio::test]
async fn published_capability_rows_are_the_features_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in CAPABILITY_ROWS {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;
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
            reported, row.tcp_established_timeout,
            "case {case:?}: expected defaultTcpEstablishedTimeout {}, got {reported}",
            row.tcp_established_timeout
        );
        for (path, expected) in [
            (
                vec!["networkInfo", "flexibleEnaQueuesSupport"],
                row.flexible_ena_queues,
            ),
            (vec!["rebootMigrationSupport"], row.reboot_migration),
            (vec!["phcSupport"], row.phc),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported,
                expected,
                "case {case:?}: expected {} {expected:?}, got {reported:?}",
                path.join("/")
            );
        }
        // None of these families takes an interface attachment from a secondary network, so no
        // private address at all is available on one — which is a figure, not an absence.
        let reported = required_instance_type_member(case, &body, &["networkInfo", "secondaryNetworkSupported"]);
        assert_eq!(
            reported, "false",
            "case {case:?}: expected secondaryNetworkSupported \"false\", got {reported:?}"
        );
        let reported = instance_type_member_number(
            case,
            &body,
            &["networkInfo", "ipv4AddressesPerSecondaryInterface"],
        ) as i64;
        assert_eq!(
            reported, 0,
            "case {case:?}: expected ipv4AddressesPerSecondaryInterface 0, got {reported}"
        );
    }
}

/// Rule: a member AWS publishes for one family and not another is served for the first and left
/// ABSENT for the second — the general purpose host's bandwidth can be weighted towards its
/// network or its EBS, while the family whose `n` IS that allocation publishes no weighting at
/// all.
#[tokio::test]
async fn bandwidth_weightings_are_served_only_where_the_type_publishes_them() {
    let (router, _engine) = super::ec2_query::emulator();

    for instance_type in ["m8gd.8xlarge", "m8gd.medium", "m8gd.metal-48xl"] {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["networkInfo", "bandwidthWeightings"]);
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
    for instance_type in ["m8gn.8xlarge", "r8idb.8xlarge", "r8idn.8xlarge"] {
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

/// The core counts a size publishes (`VCpuInfo$ValidCores`), for the widest sizes of these hosts:
/// a size whose cores sit on hardware enabled two at a time publishes the even counts from four,
/// and one that holds half a Xeon 6 host or the whole of it publishes the counts of the groups
/// that hardware enables its cores in, from twice a group up.
const CORE_COUNT_ROWS: [(&str, &[i64]); 4] = [
    ("m8gd.48xlarge", &[4, 6, 8]),
    ("r8idb.48xlarge", &[6, 9, 12]),
    ("r8idn.48xlarge", &[6, 9, 12]),
    ("r8idn.24xlarge", &[4, 6, 8]),
];

/// Rule: the core counts a type can be configured with are the published ones of its hardware, so
/// a size whose cores are taken two at a time publishes no odd count and one whose cores are
/// enabled in groups publishes the multiples of a group up to its own count.
#[tokio::test]
async fn published_core_counts_are_the_counts_of_the_hardware() {
    let (router, _engine) = super::ec2_query::emulator();

    for (instance_type, leading) in CORE_COUNT_ROWS {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let reported: Vec<i64> = reported
            .iter()
            .map(|count| {
                count
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: a core count must be a number, got {count:?}"))
            })
            .collect();
        assert!(
            reported.starts_with(leading),
            "case {case:?}: expected the published counts to start {leading:?}, got {reported:?}"
        );
        let default_cores =
            instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]) as i64;
        assert_eq!(
            reported.last().copied(),
            Some(default_cores),
            "case {case:?}: the published counts end at the size's own {default_cores}, got \
             {reported:?}"
        );
    }
}

/// Pairs of instance types of the SAME size whose published rows disagree, each with the member
/// they disagree on: the sharp edge of the rule, since no function of the size multiplier can
/// answer two ways for one size.
const SAME_SIZE_PAIRS: [(&str, &str, &[&str]); 4] = [
    (
        "m8gd.8xlarge",
        "m8gn.8xlarge",
        &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
    ),
    (
        "m8gd.8xlarge",
        "m8gn.8xlarge",
        &["networkInfo", "networkPerformance"],
    ),
    (
        "r8idb.large",
        "r8idn.large",
        &["ebsInfo", "ebsOptimizedInfo", "maximumIops"],
    ),
    (
        "m8gd.12xlarge",
        "r8idn.12xlarge",
        &["networkInfo", "ipv4AddressesPerInterface"],
    ),
];

/// Rule, the sharp edge: two instance types of ONE size publish different hardware, so the
/// reported figures cannot be a function of the vCPUs the name gives.
#[tokio::test]
async fn two_types_of_one_size_publish_different_hardware() {
    let (router, _engine) = super::ec2_query::emulator();

    for (left_type, right_type, path) in SAME_SIZE_PAIRS {
        let case = format!("{left_type} against {right_type} on {}", path.join("/"));
        let left = described(&case, &router, left_type).await;
        let right = described(&case, &router, right_type).await;
        let left_vcpus = instance_type_member_number(&case, &left, &["vCpuInfo", "defaultVCpus"]);
        let right_vcpus = instance_type_member_number(&case, &right, &["vCpuInfo", "defaultVCpus"]);
        assert_eq!(
            left_vcpus, right_vcpus,
            "case {case:?}: both types must be the same size, got {left_vcpus} and {right_vcpus}"
        );
        let left_value = reported_instance_type_member(&case, &left, path);
        let right_value = reported_instance_type_member(&case, &right, path);
        assert_ne!(
            left_value, right_value,
            "case {case:?}: two types of one size must publish a different {}, got {left_value:?}",
            path.join("/")
        );
    }
}
