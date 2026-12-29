// SPDX-License-Identifier: CC0-1.0

//! The per-type hardware facts `DescribeInstanceTypes` serves for the eighth generation AMD
//! EPYC general purpose family, driven over the wire the service speaks through the shared
//! `super::ec2_query` harness.
//!
//! The rule under test: EVERY MEMBER OF `InstanceTypeInfo` THAT IS NOT A FUNCTION OF THE TYPE'S
//! NAME IS THE PUBLISHED ROW OF THAT TYPE. A name gives a type its vCPUs, its cores and its
//! memory; its EBS-optimized figures, its attachment limit and the kind of that limit, its
//! network column and interface ceilings, the ENA queue counts of its cards, its processor's
//! sustained frequency and its capability flags are facts AWS publishes per type. So a figure
//! that is a smooth function of the size is wrong wherever AWS publishes a constant, a member
//! AWS populates is never absent, and a flag is the type's own answer rather than its
//! generation's.
//!
//! Each table spans what the rule generalises over — the place of a size on its ladder (the
//! narrowest size, the sizes that burst above what they sustain, the sizes whose share is
//! dedicated, the one that holds a whole host) and the two bare metal sizes against the
//! virtualized sizes of the same widths — so no row is the specification. The cross-family
//! table is the point of the rule: the general purpose family and the compute optimized family
//! carved out of ONE host publish that host's columns identically at every shared width, and
//! differ only in the memory their names carry.

use super::ec2_query::{
    self, assert_published_ebs, core_counts_in_domains_of, described_instance_type,
    instance_type_member_number, paired_core_counts_in_domains_of, reported_instance_type_list,
    reported_instance_type_member, required_instance_type_member,
};

/// The Region the catalog is read for; every row below is published the same in each.
const REGION: &str = "us-west-2";

/// The member path of one member of the type's FIRST network card.
fn card(member: &str) -> Vec<String> {
    vec![
        "networkInfo".to_string(),
        "networkCards".to_string(),
        "item".to_string(),
        member.to_string(),
    ]
}

/// That path as the harness takes it.
fn path_of(path: &[String]) -> Vec<&str> {
    path.iter().map(String::as_str).collect()
}

/// One published row of the family: the figures AWS's tables carry for one of its sizes.
struct PublishedRow {
    case: &'static str,
    instance_type: &'static str,
    /// The four EBS figures: sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it
    /// reaches.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments` and `EbsInfo$AttachmentLimitType`.
    attachments: &'static str,
    attachment_limit: &'static str,
    /// `NetworkInfo$NetworkPerformance`, as the published table writes that column.
    network: &'static str,
    /// `NetworkInfo$MaximumNetworkInterfaces` and `$Ipv4AddressesPerInterface`.
    interfaces: &'static str,
    ipv4_per_interface: &'static str,
    /// The card's `DefaultEnaQueueCountPerInterface`, `MaximumEnaQueueCount` and
    /// `MaximumEnaQueueCountPerInterface`.
    queues: (&'static str, &'static str, &'static str),
    /// `NetworkInfo$EnaSrdSupported`, offered from the width whose dedicated bandwidth its
    /// transport needs.
    ena_srd: &'static str,
}

/// The whole published ladder of the family, one row per size, read from the published tables
/// of the host it is carved out of: "Amazon EBS optimized instance types" (the four EBS
/// figures), "Instance volume limits" (how many volumes a size holds attached and whether that
/// limit is the volumes' own), the family's instance-type specification page (the network
/// column) and "IP addresses per network interface per instance type" (the interface and
/// address ceilings).
const PUBLISHED_LADDER: [PublishedRow; 12] = [
    PublishedRow {
        case: "the narrowest size, which bursts far above what it sustains",
        instance_type: "m8a.medium",
        ebs: (325.0, 2_500.0, 10_000.0, 40_000.0),
        attachments: "32",
        attachment_limit: "dedicated",
        network: "Up to 12.5 Gigabit",
        interfaces: "2",
        ipv4_per_interface: "4",
        queues: ("1", "2", "1"),
        ena_srd: "false",
    },
    PublishedRow {
        case: "the size above it, which takes one interface more",
        instance_type: "m8a.large",
        ebs: (650.0, 3_600.0, 10_000.0, 40_000.0),
        attachments: "32",
        attachment_limit: "dedicated",
        network: "Up to 12.5 Gigabit",
        interfaces: "3",
        ipv4_per_interface: "20",
        queues: ("2", "6", "2"),
        ena_srd: "false",
    },
    PublishedRow {
        case: "the size whose sustained bandwidth is a round figure",
        instance_type: "m8a.xlarge",
        ebs: (1_250.0, 6_000.0, 10_000.0, 40_000.0),
        attachments: "32",
        attachment_limit: "dedicated",
        network: "Up to 12.5 Gigabit",
        interfaces: "4",
        ipv4_per_interface: "20",
        queues: ("4", "16", "4"),
        ena_srd: "false",
    },
    PublishedRow {
        case: "the first size whose network column names the higher ceiling",
        instance_type: "m8a.2xlarge",
        ebs: (2_500.0, 12_000.0, 10_000.0, 40_000.0),
        attachments: "32",
        attachment_limit: "dedicated",
        network: "Up to 15 Gigabit",
        interfaces: "4",
        ipv4_per_interface: "40",
        queues: ("8", "32", "8"),
        ena_srd: "false",
    },
    PublishedRow {
        case: "a size that doubles the interfaces of the one below it",
        instance_type: "m8a.4xlarge",
        ebs: (5_000.0, 20_000.0, 10_000.0, 40_000.0),
        attachments: "32",
        attachment_limit: "dedicated",
        network: "Up to 15 Gigabit",
        interfaces: "8",
        ipv4_per_interface: "40",
        queues: ("8", "64", "16"),
        ena_srd: "false",
    },
    PublishedRow {
        case: "the first size whose bandwidth is dedicated rather than burst",
        instance_type: "m8a.8xlarge",
        ebs: (10_000.0, 40_000.0, 10_000.0, 40_000.0),
        attachments: "32",
        attachment_limit: "dedicated",
        network: "15 Gigabit",
        interfaces: "10",
        ipv4_per_interface: "40",
        queues: ("8", "128", "32"),
        ena_srd: "false",
    },
    PublishedRow {
        case: "the size whose interfaces are given the next step of the queue ladder",
        instance_type: "m8a.12xlarge",
        ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
        attachments: "32",
        attachment_limit: "dedicated",
        network: "22.5 Gigabit",
        interfaces: "12",
        ipv4_per_interface: "64",
        queues: ("16", "192", "64"),
        ena_srd: "false",
    },
    PublishedRow {
        case: "the first size offered ENA Express, which also holds more volumes",
        instance_type: "m8a.16xlarge",
        ebs: (20_000.0, 80_000.0, 20_000.0, 80_000.0),
        attachments: "48",
        attachment_limit: "dedicated",
        network: "30 Gigabit",
        interfaces: "16",
        ipv4_per_interface: "64",
        queues: ("16", "256", "64"),
        ena_srd: "true",
    },
    PublishedRow {
        case: "the size that holds half its host",
        instance_type: "m8a.24xlarge",
        ebs: (30_000.0, 120_000.0, 30_000.0, 120_000.0),
        attachments: "64",
        attachment_limit: "dedicated",
        network: "40 Gigabit",
        interfaces: "16",
        ipv4_per_interface: "64",
        queues: ("16", "384", "128"),
        ena_srd: "true",
    },
    PublishedRow {
        // The widest row of the ladder: the size that holds a whole host carries that host's own
        // figure in both bandwidth columns, as the bare metal size of the same width does.
        case: "the size that holds the whole host",
        instance_type: "m8a.48xlarge",
        ebs: (60_000.0, 240_000.0, 60_000.0, 240_000.0),
        attachments: "128",
        attachment_limit: "dedicated",
        network: "75 Gigabit",
        interfaces: "24",
        ipv4_per_interface: "64",
        queues: ("32", "768", "128"),
        ena_srd: "true",
    },
    PublishedRow {
        // A bare metal size IS its host rather than a share of one, so its attachments are the
        // ones its own hardware publishes rather than the virtualized ladder's step.
        case: "the bare metal size of half a host",
        instance_type: "m8a.metal-24xl",
        ebs: (30_000.0, 120_000.0, 30_000.0, 120_000.0),
        attachments: "39",
        attachment_limit: "dedicated",
        network: "40 Gigabit",
        interfaces: "16",
        ipv4_per_interface: "64",
        queues: ("16", "384", "128"),
        ena_srd: "true",
    },
    PublishedRow {
        // The whole host's volumes are attached to the same EBS hardware of its own that every
        // other size of this host publishes, so its limit is the volumes' own kind too — the kind
        // being a fact of that hardware rather than of the hypervisor a bare metal size has none
        // of — at its own count.
        case: "the bare metal size of a whole host",
        instance_type: "m8a.metal-48xl",
        ebs: (60_000.0, 240_000.0, 60_000.0, 240_000.0),
        attachments: "79",
        attachment_limit: "dedicated",
        network: "75 Gigabit",
        interfaces: "24",
        ipv4_per_interface: "64",
        queues: ("32", "768", "128"),
        ena_srd: "true",
    },
];

/// Rule: the EBS figures, the attachment limit and its kind, the network column and the
/// interface and address ceilings of a size are the published row of THAT size, so none of them
/// is its neighbour's figure scaled by the ratio of their vCPUs.
#[tokio::test]
async fn published_rows_carry_the_hosts_figures_at_every_width() {
    let (router, _engine) = ec2_query::emulator();
    for row in PUBLISHED_LADDER {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        for (path, expected) in [
            (
                vec!["ebsInfo", "maximumEbsAttachments"],
                row.attachments,
            ),
            (
                vec!["ebsInfo", "attachmentLimitType"],
                row.attachment_limit,
            ),
            (vec!["networkInfo", "networkPerformance"], row.network),
            (
                vec!["networkInfo", "maximumNetworkInterfaces"],
                row.interfaces,
            ),
            (
                vec!["networkInfo", "ipv4AddressesPerInterface"],
                row.ipv4_per_interface,
            ),
            // An interface of a type that supports IPv6 takes as many of them as it takes
            // private IPv4 addresses, so the two ceilings are one published figure.
            (
                vec!["networkInfo", "ipv6AddressesPerInterface"],
                row.ipv4_per_interface,
            ),
            (vec!["networkInfo", "enaSrdSupported"], row.ena_srd),
        ] {
            let got = required_instance_type_member(case, &body, &path);
            assert_eq!(
                got,
                expected,
                "case {case:?}: expected {} to report {} {expected:?}, got {got:?}",
                row.instance_type,
                path.join("/")
            );
        }
    }
}

/// Rule: the ENA queues one interface of a size is given by default, the queues its card holds
/// and the ceiling one interface may be given are published per size, and so is the fact that
/// its card takes no interface beyond the ones the size publishes — a member AWS populates is
/// never absent.
#[tokio::test]
async fn card_queue_figures_are_published_per_size() {
    let (router, _engine) = ec2_query::emulator();
    for row in PUBLISHED_LADDER {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let (default_queues, per_card, per_interface) = row.queues;
        for (member, expected) in [
            ("defaultEnaQueueCountPerInterface", default_queues),
            ("maximumEnaQueueCount", per_card),
            ("maximumEnaQueueCountPerInterface", per_interface),
            ("additionalFlexibleNetworkInterfaces", "0"),
        ] {
            let path = card(member);
            let got = reported_instance_type_member(case, &body, &path_of(&path));
            assert_eq!(
                got.as_deref(),
                Some(expected),
                "case {case:?}: expected the card of {} to report {member} {expected:?}, got \
                 {got:?}",
                row.instance_type
            );
        }
    }
}

/// One width of the host the two families share.
struct SharedWidth {
    case: &'static str,
    /// The general purpose size and the compute optimized size of the same width.
    general_purpose: &'static str,
    compute_optimized: &'static str,
}

/// Rule: two families carved out of ONE host publish that host's columns identically at every
/// shared width — the same EBS figures, the same attachment limit and kind, the same network
/// column and the same processor frequency — and differ only in the memory their names carry,
/// which is the one column a name does yield.
///
/// The rows span the ladder: a size that bursts above what it sustains, the first size whose
/// share is dedicated, two sizes of dedicated share, the one that holds the whole host and both
/// bare metal sizes.
#[tokio::test]
async fn two_families_of_one_host_publish_one_hosts_columns() {
    /// The megabytes of memory a general purpose vCPU carries for every one a compute optimized
    /// vCPU does: 4 GiB against 2 GiB, the ratio each family's NAME carries.
    const MEMORY_RATIO: f64 = 2.0;

    let (router, _engine) = ec2_query::emulator();
    let widths: [SharedWidth; 6] = [
        SharedWidth {
            case: "a width that bursts above what it sustains",
            general_purpose: "m8a.2xlarge",
            compute_optimized: "c8a.2xlarge",
        },
        SharedWidth {
            case: "the first width whose bandwidth is dedicated",
            general_purpose: "m8a.8xlarge",
            compute_optimized: "c8a.8xlarge",
        },
        SharedWidth {
            case: "the width whose EBS share is 15,000 Mbps",
            general_purpose: "m8a.12xlarge",
            compute_optimized: "c8a.12xlarge",
        },
        SharedWidth {
            case: "the width that holds half the host",
            general_purpose: "m8a.24xlarge",
            compute_optimized: "c8a.24xlarge",
        },
        SharedWidth {
            case: "the width that holds the whole host",
            general_purpose: "m8a.48xlarge",
            compute_optimized: "c8a.48xlarge",
        },
        SharedWidth {
            case: "the bare metal size of a whole host",
            general_purpose: "m8a.metal-48xl",
            compute_optimized: "c8a.metal-48xl",
        },
    ];

    for width in widths {
        let case = width.case;
        let general = described_instance_type(case, &router, REGION, width.general_purpose).await;
        let compute = described_instance_type(case, &router, REGION, width.compute_optimized).await;
        for path in [
            vec!["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
            vec!["ebsInfo", "ebsOptimizedInfo", "baselineIops"],
            vec!["ebsInfo", "ebsOptimizedInfo", "maximumBandwidthInMbps"],
            vec!["ebsInfo", "ebsOptimizedInfo", "maximumIops"],
            vec!["ebsInfo", "maximumEbsAttachments"],
            vec!["ebsInfo", "attachmentLimitType"],
            vec!["networkInfo", "networkPerformance"],
            vec!["networkInfo", "maximumNetworkInterfaces"],
            vec!["processorInfo", "sustainedClockSpeedInGhz"],
            vec!["vCpuInfo", "defaultVCpus"],
            vec!["vCpuInfo", "defaultCores"],
        ] {
            let on_general = required_instance_type_member(case, &general, &path);
            let on_compute = required_instance_type_member(case, &compute, &path);
            assert_eq!(
                on_general,
                on_compute,
                "case {case:?}: expected {} and {} to publish one {} , got {on_general:?} and \
                 {on_compute:?}",
                width.general_purpose,
                width.compute_optimized,
                path.join("/")
            );
        }
        let memory = ["memoryInfo", "sizeInMiB"];
        let general_memory = instance_type_member_number(case, &general, &memory);
        let compute_memory = instance_type_member_number(case, &compute, &memory);
        assert!(
            (general_memory - compute_memory * MEMORY_RATIO).abs() < 0.001,
            "case {case:?}: expected {} to carry {MEMORY_RATIO} times the memory of {} \
             ({compute_memory}), got {general_memory}",
            width.general_purpose,
            width.compute_optimized
        );
    }
}

/// How the cores of ONE memory domain of a size are handed out, where its cores are spread over
/// the host's domains.
#[derive(Debug, Clone, Copy)]
struct DomainLadder {
    /// The cores of one of those domains.
    cores: i64,
    /// Whether that domain hands its cores out a PAIR at a time, which is what the widest sizes
    /// of this host publish.
    paired: bool,
}

/// Rule: a family shipped with simultaneous multithreading disabled publishes every vCPU of a
/// size as a CORE of its own and one thread per core, and the core counts it can be configured
/// with are the counts its hardware enables — every count up to the cores of one memory domain
/// and the multiples of them above that, on a size whose cores are spread over the host's
/// domains, the even counts of a domain wide enough for its cores to be configured a pair at a
/// time, and every count up to its own on a narrower size.
#[tokio::test]
async fn cores_and_threads_are_the_published_counts() {
    let (router, _engine) = ec2_query::emulator();
    // The size, its vCPUs — each of them a core — and the cores of ONE of the eight memory
    // domains this host presents a guest, where the size's cores are spread over them, with
    // whether that domain hands its cores out in PAIRS.
    let rows: [(&str, &str, i64, Option<DomainLadder>); 6] = [
        ("the narrowest size", "m8a.medium", 1, None),
        ("a size inside one domain", "m8a.2xlarge", 8, None),
        (
            "the narrowest size whose cores sit in domains of their own",
            "m8a.8xlarge",
            32,
            Some(DomainLadder {
                cores: 4,
                paired: false,
            }),
        ),
        (
            "the first size whose cores are spread over the domains",
            "m8a.12xlarge",
            48,
            Some(DomainLadder {
                cores: 6,
                paired: false,
            }),
        ),
        (
            "a wider size of the same host",
            "m8a.24xlarge",
            96,
            Some(DomainLadder {
                cores: 12,
                paired: false,
            }),
        ),
        (
            "the size that holds the whole host, whose domain is configured a pair at a time",
            "m8a.48xlarge",
            192,
            Some(DomainLadder {
                cores: 24,
                paired: true,
            }),
        ),
    ];

    for (case, instance_type, vcpus, domain_cores) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (path, expected) in [
            (vec!["vCpuInfo", "defaultVCpus"], vcpus),
            (vec!["vCpuInfo", "defaultCores"], vcpus),
            (vec!["vCpuInfo", "defaultThreadsPerCore"], 1),
        ] {
            let got = required_instance_type_member(case, &body, &path);
            assert_eq!(
                got,
                expected.to_string(),
                "case {case:?}: expected {instance_type} to report {} {expected}, got {got:?}",
                path.join("/")
            );
        }
        let threads = reported_instance_type_list(case, &body, &["vCpuInfo", "validThreadsPerCore"]);
        assert_eq!(
            threads,
            vec!["1".to_string()],
            "case {case:?}: expected {instance_type} to publish one thread count, got {threads:?}"
        );
        let expected_cores: Vec<String> = match domain_cores {
            Some(DomainLadder {
                cores,
                paired: true,
            }) => paired_core_counts_in_domains_of(vcpus, cores),
            Some(DomainLadder {
                cores,
                paired: false,
            }) => core_counts_in_domains_of(vcpus, cores),
            None => (1..=vcpus).collect(),
        }
        .iter()
        .map(i64::to_string)
        .collect();
        let cores = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            cores, expected_cores,
            "case {case:?}: expected {instance_type} to publish validCores {expected_cores:?}, \
             got {cores:?}"
        );
    }
}

/// Rule: a capability flag is the type's own published answer rather than the one its hardware
/// generation or its hypervisor would give — so the bare metal sizes of this host answer for
/// the clock and the recovery their own hardware carries, the queue count of every size of it
/// can be changed, no size of it takes an interface attachment from a secondary network or lets
/// the packets of a session be copied, and the enclave this hardware is offered reaches below
/// the vCPUs a carve-out otherwise needs.
#[tokio::test]
async fn capability_flags_are_the_types_own_published_answers() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, Vec<&str>, &str); 14] = [
        // Changing the number of ENA queues is this adapter's feature at every width — on a bare
        // metal size as much as on a virtualized one.
        (
            "m8a.medium",
            vec!["networkInfo", "flexibleEnaQueuesSupport"],
            "supported",
        ),
        (
            "m8a.metal-24xl",
            vec!["networkInfo", "flexibleEnaQueuesSupport"],
            "supported",
        ),
        (
            "m8a.metal-48xl",
            vec!["networkInfo", "flexibleEnaQueuesSupport"],
            "supported",
        ),
        // No size of this family takes an interface attachment from a secondary network, so no
        // private address at all is available on one — which is a figure, not an absence.
        (
            "m8a.4xlarge",
            vec!["networkInfo", "secondaryNetworkSupported"],
            "false",
        ),
        (
            "m8a.4xlarge",
            vec!["networkInfo", "ipv4AddressesPerSecondaryInterface"],
            "0",
        ),
        // The idle timeout this generation's connection tracking applies to an established TCP
        // connection, which is far shorter than the one the generations before it publish.
        (
            "m8a.12xlarge",
            vec![
                "networkInfo",
                "connectionTrackingConfiguration",
                "defaultTcpEstablishedTimeout",
            ],
            "350",
        ),
        (
            "m8a.metal-48xl",
            vec![
                "networkInfo",
                "connectionTrackingConfiguration",
                "defaultTcpEstablishedTimeout",
            ],
            "350",
        ),
        // The Elastic Fabric Adapter is offered on the whole host and on the bare metal size of
        // that width, and on no narrower size.
        (
            "m8a.48xlarge",
            vec!["networkInfo", "efaInfo", "maximumEfaInterfaces"],
            "1",
        ),
        (
            "m8a.metal-48xl",
            vec!["networkInfo", "efaSupported"],
            "true",
        ),
        ("m8a.24xlarge", vec!["networkInfo", "efaSupported"], "false"),
        // An enclave is carved out of the instance's own vCPUs, and this hardware is offered one
        // from the `large` up — while the one-vCPU size has none to carve.
        ("m8a.large", vec!["nitroEnclavesSupport"], "supported"),
        ("m8a.medium", vec!["nitroEnclavesSupport"], "unsupported"),
        // A bare metal size carries the local PTP hardware clock and is offered CloudWatch
        // action based recovery, both of which the hypervisor would otherwise answer for.
        ("m8a.metal-24xl", vec!["phcSupport"], "supported"),
        ("m8a.metal-48xl", vec!["autoRecoverySupported"], "true"),
    ];

    for (instance_type, path, expected) in rows {
        let case = format!("{instance_type} {}", path.join("/"));
        let body = described_instance_type(&case, &router, REGION, instance_type).await;
        let members: Vec<&str> = path.clone();
        let got = required_instance_type_member(&case, &body, &members);
        assert_eq!(
            got,
            expected,
            "case {case:?}: expected {} {expected:?}, got {got:?}",
            path.join("/")
        );
    }
}

/// Rule: the bandwidth weightings a launch may ask for are published for a type whose network
/// and EBS bandwidth is configurable, at every width of it, and the boot modes a bare metal x86
/// size is offered are its own list.
#[tokio::test]
async fn published_lists_are_the_types_own() {
    let (router, _engine) = ec2_query::emulator();
    let weightings = ["default", "ebs-1", "vpc-1"];
    let rows: [(&str, &str, Vec<&str>, Vec<&str>); 5] = [
        (
            "the narrowest size's weightings",
            "m8a.medium",
            vec!["networkInfo", "bandwidthWeightings"],
            weightings.to_vec(),
        ),
        (
            "a dedicated-share size's weightings",
            "m8a.12xlarge",
            vec!["networkInfo", "bandwidthWeightings"],
            weightings.to_vec(),
        ),
        (
            "the bare metal size's weightings",
            "m8a.metal-48xl",
            vec!["networkInfo", "bandwidthWeightings"],
            weightings.to_vec(),
        ),
        (
            "the half-host bare metal size's boot modes",
            "m8a.metal-24xl",
            vec!["supportedBootModes"],
            vec!["legacy-bios"],
        ),
        (
            "the whole-host bare metal size's boot modes",
            "m8a.metal-48xl",
            vec!["supportedBootModes"],
            vec!["legacy-bios"],
        ),
    ];

    for (case, instance_type, path, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let members: Vec<&str> = path.clone();
        let got = reported_instance_type_list(case, &body, &members);
        let expected: Vec<String> = expected.iter().map(|value| value.to_string()).collect();
        assert_eq!(
            got,
            expected,
            "case {case:?}: expected {instance_type} to publish {} {expected:?}, got {got:?}",
            path.join("/")
        );
    }
}

/// Reading a type twice reports it identically: an instance type is a published fact of the
/// catalog, so neither call changes what the other sees.
#[tokio::test]
async fn describing_a_type_twice_reports_the_same_facts() {
    let (router, _engine) = ec2_query::emulator();
    let case = "the same type read twice";
    for instance_type in ["m8a.12xlarge", "m8a.48xlarge", "m8a.metal-24xl"] {
        let first = described_instance_type(case, &router, REGION, instance_type).await;
        let second = described_instance_type(case, &router, REGION, instance_type).await;
        for member in [
            "baselineBandwidthInGbps",
            "peakBandwidthInGbps",
            "defaultEnaQueueCountPerInterface",
            "maximumEnaQueueCount",
            "maximumEnaQueueCountPerInterface",
            "additionalFlexibleNetworkInterfaces",
        ] {
            let path = card(member);
            let before = reported_instance_type_member(case, &first, &path_of(&path));
            let after = reported_instance_type_member(case, &second, &path_of(&path));
            assert_eq!(
                before, after,
                "case {case:?}: {instance_type} reported {member} {before:?} and then {after:?}"
            );
        }
        let before = reported_instance_type_list(case, &first, &["vCpuInfo", "validCores"]);
        let after = reported_instance_type_list(case, &second, &["vCpuInfo", "validCores"]);
        assert_eq!(
            before, after,
            "case {case:?}: {instance_type} reported validCores {before:?} and then {after:?}"
        );
    }
}
