// SPDX-License-Identifier: CC0-1.0

//! The published per-type hardware facts `DescribeInstanceTypes` serves for the memory-rich
//! seventh generation graphics family, and the kind of EBS attachment limit a BARE METAL size
//! publishes, driven over the wire the service speaks through the shared `super::ec2_query`
//! harness.
//!
//! The rule under test: every member of `InstanceTypeInfo` that is not a function of the type's
//! NAME is the figure AWS publishes for that type, carried as that type's own row of the catalog —
//! so a family whose processor runs two threads on each core reports half its vCPUs as cores at
//! every width, a size holds the accelerators its share of its host comes to rather than the
//! inventory of the family beside it, the adapters and cards of a size are the host's for that
//! width, and whether a type's volumes have a limit of their own is published per type rather than
//! read off "is it bare metal".
//!
//! Each table spans what the rule generalises over — the width of the size on its family's ladder,
//! the member being read, and, for the attachment limit, three hosts and both kinds of limit — so
//! no single row is the specification.

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, reported_instance_type_list,
    reported_instance_type_member, reported_network_cards, required_instance_type_member,
};

/// The Region the catalog is read for; every row below is published the same in each.
const REGION: &str = "us-west-2";

/// One width of the memory-rich seventh generation graphics family, as its published row reads.
struct GraphicsExtendedRow {
    case: &'static str,
    instance_type: &'static str,
    /// `VCpuInfo$DefaultVCpus` — the vCPUs the width carries.
    vcpus: f64,
    /// `$DefaultCores` — those vCPUs' cores, the part running two threads on each.
    cores: f64,
    /// `MemoryInfo$SizeInMiB`.
    memory_mib: f64,
    /// `GpuDeviceInfo$Count` — the whole accelerators the size holds.
    accelerators: f64,
    /// `GpuInfo$TotalGpuMemoryInMiB` — the memory of the devices it holds together.
    total_accelerator_memory_mib: f64,
    /// `InstanceTypeInfo$DedicatedHostsSupported`.
    dedicated_hosts: &'static str,
    /// `NetworkInfo$EnaSrdSupported`.
    ena_express: &'static str,
    /// `EfaInfo$MaximumEfaInterfaces`, or `None` where the width is offered no Elastic Fabric
    /// Adapter at all.
    efa_interfaces: Option<f64>,
    /// `NetworkInfo$MaximumNetworkCards` — the cards that carry the width's share of the host's
    /// network.
    network_cards: f64,
}

/// The whole published ladder of that family.
const GRAPHICS_EXTENDED_ROWS: &[GraphicsExtendedRow] = &[
    GraphicsExtendedRow {
        case: "the narrowest size, which holds a single accelerator",
        instance_type: "g7e.2xlarge",
        vcpus: 8.0,
        cores: 4.0,
        memory_mib: 65_536.0,
        accelerators: 1.0,
        total_accelerator_memory_mib: 98_304.0,
        dedicated_hosts: "false",
        ena_express: "false",
        efa_interfaces: None,
        network_cards: 1.0,
    },
    GraphicsExtendedRow {
        case: "the width above it, which holds one as well",
        instance_type: "g7e.4xlarge",
        vcpus: 16.0,
        cores: 8.0,
        memory_mib: 131_072.0,
        accelerators: 1.0,
        total_accelerator_memory_mib: 98_304.0,
        dedicated_hosts: "false",
        ena_express: "false",
        efa_interfaces: None,
        network_cards: 1.0,
    },
    GraphicsExtendedRow {
        case: "the narrowest width offered an Elastic Fabric Adapter",
        instance_type: "g7e.8xlarge",
        vcpus: 32.0,
        cores: 16.0,
        memory_mib: 262_144.0,
        accelerators: 1.0,
        total_accelerator_memory_mib: 98_304.0,
        dedicated_hosts: "false",
        ena_express: "false",
        efa_interfaces: Some(1.0),
        network_cards: 1.0,
    },
    GraphicsExtendedRow {
        case: "the size that holds a quarter of the accelerated host",
        instance_type: "g7e.12xlarge",
        vcpus: 48.0,
        cores: 24.0,
        memory_mib: 393_216.0,
        accelerators: 2.0,
        total_accelerator_memory_mib: 196_608.0,
        dedicated_hosts: "true",
        ena_express: "true",
        efa_interfaces: Some(1.0),
        network_cards: 1.0,
    },
    GraphicsExtendedRow {
        case: "the size that holds half of it, on two of its network cards",
        instance_type: "g7e.24xlarge",
        vcpus: 96.0,
        cores: 48.0,
        memory_mib: 786_432.0,
        accelerators: 4.0,
        total_accelerator_memory_mib: 393_216.0,
        dedicated_hosts: "true",
        ena_express: "true",
        efa_interfaces: Some(2.0),
        network_cards: 2.0,
    },
    GraphicsExtendedRow {
        case: "the size that holds the whole host, on all four of them",
        instance_type: "g7e.48xlarge",
        vcpus: 192.0,
        cores: 96.0,
        memory_mib: 1_572_864.0,
        accelerators: 8.0,
        total_accelerator_memory_mib: 786_432.0,
        dedicated_hosts: "true",
        ena_express: "true",
        efa_interfaces: Some(4.0),
        network_cards: 4.0,
    },
];

/// How close two reported figures have to be to be the same figure.
const SAME_FIGURE: f64 = 0.0001;

/// The private IPv4 addresses one interface of this host holds at every width, and the answer its
/// adapter gives about reconfiguring an interface's ENA queues.
const GRAPHICS_EXTENDED_ADDRESSES_PER_INTERFACE: f64 = 64.0;

/// `NetworkInfo$FlexibleEnaQueuesSupport` as every width of the family publishes it.
const FIXED_ENA_QUEUES: &str = "unsupported";

/// Rule: at every width, the family reports the figures its own published row carries — its vCPUs
/// and the HALF of them its cores are, its memory, the accelerators of its share of the host and
/// their memory together, the host features that share is offered, the adapters it takes and the
/// cards its network is carried on.
#[tokio::test]
async fn every_width_of_the_graphics_extended_family_serves_its_published_row() {
    let (router, _engine) = ec2_query::emulator();

    for row in GRAPHICS_EXTENDED_ROWS {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;

        for (path, expected) in [
            (vec!["vCpuInfo", "defaultVCpus"], row.vcpus),
            (vec!["vCpuInfo", "defaultCores"], row.cores),
            // The part runs two threads on each core, whatever the width.
            (vec!["vCpuInfo", "defaultThreadsPerCore"], 2.0),
            (vec!["memoryInfo", "sizeInMiB"], row.memory_mib),
            (vec!["gpuInfo", "gpus", "item", "count"], row.accelerators),
            (
                vec!["gpuInfo", "gpus", "item", "logicalGpuCount"],
                row.accelerators,
            ),
            (
                vec!["gpuInfo", "totalGpuMemoryInMiB"],
                row.total_accelerator_memory_mib,
            ),
            (
                vec!["networkInfo", "ipv4AddressesPerInterface"],
                GRAPHICS_EXTENDED_ADDRESSES_PER_INTERFACE,
            ),
            (
                vec!["networkInfo", "maximumNetworkCards"],
                row.network_cards,
            ),
        ] {
            let reported = instance_type_member_number(case, &body, &path);
            assert!(
                (reported - expected).abs() < SAME_FIGURE,
                "case {case:?}: expected {} to report {path:?} {expected}, got {reported}",
                row.instance_type
            );
        }

        for (path, expected) in [
            (vec!["dedicatedHostsSupported"], row.dedicated_hosts),
            (vec!["networkInfo", "enaSrdSupported"], row.ena_express),
            (
                vec!["networkInfo", "flexibleEnaQueuesSupport"],
                FIXED_ENA_QUEUES,
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {} to report {path:?} {expected:?}, got {reported:?}",
                row.instance_type
            );
        }

        // Both thread counts can be configured wherever a core runs two threads, so disabling
        // simultaneous multithreading is offered at every width.
        let threads = reported_instance_type_list(case, &body, &["vCpuInfo", "validThreadsPerCore"]);
        assert_eq!(
            threads,
            vec!["1".to_string(), "2".to_string()],
            "case {case:?}: expected {} to publish both thread counts, got {threads:?}",
            row.instance_type
        );

        // The Elastic Fabric Adapters of a width are one per network card, and a width offered
        // none reports no `efaInfo` at all rather than a count of zero.
        let efa = reported_instance_type_member(
            case,
            &body,
            &["networkInfo", "efaInfo", "maximumEfaInterfaces"],
        );
        let efa = efa.map(|count| {
            count
                .parse::<f64>()
                .unwrap_or_else(|_| panic!("case {case:?}: maximumEfaInterfaces must be a number"))
        });
        match (efa, row.efa_interfaces) {
            (Some(reported), Some(expected)) => assert!(
                (reported - expected).abs() < SAME_FIGURE,
                "case {case:?}: expected {} to report maximumEfaInterfaces {expected}, got \
                 {reported}",
                row.instance_type
            ),
            (reported, expected) => assert!(
                reported.is_none() && expected.is_none(),
                "case {case:?}: expected {} to report maximumEfaInterfaces {expected:?}, got \
                 {reported:?}",
                row.instance_type
            ),
        }
    }
}

/// Rule: the core counts a size can be configured with are every count up to its own cores, except
/// where its cores sit on more than one processor socket and are taken one per socket — the widest
/// size of this host — whose counts are the multiples of its sockets.
#[tokio::test]
async fn the_core_counts_of_a_width_follow_the_sockets_its_cores_sit_on() {
    let (router, _engine) = ec2_query::emulator();

    let rows: [(&str, &str, Vec<i64>); 3] = [
        (
            "the narrowest size, whose four cores sit on one socket",
            "g7e.2xlarge",
            (1..=4).collect(),
        ),
        (
            "the size that holds half the host, on one socket of it",
            "g7e.24xlarge",
            (1..=48).collect(),
        ),
        (
            "the size that holds the whole host, across both of its sockets",
            "g7e.48xlarge",
            (1..=48).map(|pair| pair * 2).collect(),
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported: Vec<i64> = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
            .iter()
            .map(|count| {
                count
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: a core count must be a number"))
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish the core counts {expected:?}, got \
             {reported:?}"
        );
    }
}

/// Rule: a card of a multi-card type is the whole instance's network adapter rather than a share of
/// it, so each card of a width reports the host card's own published figure while the instance
/// reports what its cards carry together.
#[tokio::test]
async fn each_card_of_a_multi_card_width_reports_the_hosts_card_figure() {
    let (router, _engine) = ec2_query::emulator();

    let rows: [(&str, &str, usize, &str); 2] = [
        (
            "the size that holds half the accelerated host",
            "g7e.24xlarge",
            2,
            "300 Gigabit",
        ),
        (
            "the size that holds the whole of it",
            "g7e.48xlarge",
            4,
            "600 Gigabit",
        ),
    ];

    for (case, instance_type, cards, instance_performance) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, instance_performance,
            "case {case:?}: expected {instance_type} to report networkPerformance \
             {instance_performance:?}, got {reported:?}"
        );

        let reported_cards = reported_network_cards(case, &body);
        assert_eq!(
            reported_cards.len(),
            cards,
            "case {case:?}: expected {instance_type} to report {cards} network cards, got {}",
            reported_cards.len()
        );
        for (index, card) in reported_cards.iter().enumerate() {
            for (member, expected) in [
                ("networkPerformance", "150 Gigabit".to_string()),
                ("baselineBandwidthInGbps", "150.0".to_string()),
                ("peakBandwidthInGbps", "150.0".to_string()),
            ] {
                let reported = card
                    .get(member)
                    .unwrap_or_else(|| panic!("case {case:?}: card {index} reports no {member}"));
                assert_eq!(
                    *reported, expected,
                    "case {case:?}: expected card {index} of {instance_type} to report {member} \
                     {expected:?}, got {reported:?}"
                );
            }
        }
    }
}

/// Rule: whether a type's EBS volumes have a limit of their own (`EbsInfo$AttachmentLimitType`) is
/// published per type, the bare metal sizes included — a bare metal size of a host whose volumes
/// are attached to hardware of their own publishes that kind of limit with the figure of its own
/// width, while one of a host that shares a single pool between its volumes, its interfaces and
/// its devices publishes the shared kind.
#[tokio::test]
async fn the_attachment_limit_kind_of_a_bare_metal_size_is_published_per_type() {
    let (router, _engine) = ec2_query::emulator();

    // Rows: the bare metal sizes of three hosts — the newest AWS Graviton one (both families with
    // local devices and both without), the eighth generation Intel NVMe one at both of its widths,
    // and, for the contrast, a seventh generation Intel storage host and an earlier Graviton one,
    // whose pools ARE shared — beside the virtualized size of the same width, whose limit the bare
    // metal size of a dedicated-limit host reports the kind of.
    let rows: [(&str, &str, &str); 11] = [
        ("the newest Graviton compute host", "c9g.metal-48xl", "dedicated"),
        ("its family with local devices", "c9gd.metal-48xl", "dedicated"),
        ("the general purpose family of that host", "m9g.metal-48xl", "dedicated"),
        ("the memory optimized family of it", "r9g.metal-48xl", "dedicated"),
        ("that family's sibling with local devices", "r9gd.metal-48xl", "dedicated"),
        ("half the eighth generation Intel NVMe host", "m8id.metal-48xl", "dedicated"),
        ("the whole of that host", "m8id.metal-96xl", "dedicated"),
        ("its compute optimized family", "c8id.metal-96xl", "dedicated"),
        ("the virtualized size of that width", "c8id.96xlarge", "dedicated"),
        ("a seventh generation Intel storage host, which shares one pool", "i7i.metal-24xl", "shared"),
        ("an earlier Graviton storage host, which shares one too", "r7gd.metal", "shared"),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to report attachmentLimitType {expected:?}, \
             got {reported:?}"
        );
    }
}

/// Rule: the interfaces a width attaches are the published figure of its HOST for that width, so
/// the two families carved out of one host report it alike — and the card those interfaces are
/// attached to reports the same count, a single-card type's one card holding every interface the
/// type publishes.
#[tokio::test]
async fn the_interfaces_of_a_width_are_its_hosts_published_figure() {
    let (router, _engine) = ec2_query::emulator();

    // Rows: the widths of the eighth generation Intel NVMe host whose published counts plateau,
    // read on both families carved out of it, with the width below and the width above them so the
    // plateau is not read off one row.
    let rows: [(&str, &str, f64); 6] = [
        ("the general purpose family at the width below", "m8id.16xlarge", 16.0),
        ("the general purpose family at the plateau", "m8id.24xlarge", 16.0),
        ("the general purpose family above it", "m8id.32xlarge", 24.0),
        ("the compute optimized family at the width below", "c8id.16xlarge", 16.0),
        ("the compute optimized family at the plateau", "c8id.24xlarge", 16.0),
        ("the compute optimized family above it", "c8id.32xlarge", 24.0),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported =
            instance_type_member_number(case, &body, &["networkInfo", "maximumNetworkInterfaces"]);
        assert!(
            (reported - expected).abs() < SAME_FIGURE,
            "case {case:?}: expected {instance_type} to report maximumNetworkInterfaces \
             {expected}, got {reported}"
        );

        let per_card = instance_type_member_number(
            case,
            &body,
            &[
                "networkInfo",
                "networkCards",
                "item",
                "maximumNetworkInterfaces",
            ],
        );
        assert!(
            (per_card - expected).abs() < SAME_FIGURE,
            "case {case:?}: expected the one card of {instance_type} to hold {expected} \
             interfaces, got {per_card}"
        );
    }
}
