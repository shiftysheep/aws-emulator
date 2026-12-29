// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the general purpose family built on the fourth
//! generation AMD EPYC host, and for the core counts the fifth generation of that host
//! publishes — driven over the wire this service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! THE RULE: every member `DescribeInstanceTypes` reports about an instance type is the figure
//! AWS PUBLISHES for that type, taken from the catalog's row for it, never a function of the
//! size in its name. The members are the ones
//! `smithy_query(query="shape",shape="EbsInfo,EbsOptimizedInfo,VCpuInfo,NetworkInfo,NetworkCardInfo")`
//! models: `EbsInfo$EbsOptimizedInfo` (the four bandwidth and IOPS figures and the two
//! throughput readings of the same bandwidth), `EbsInfo$MaximumEbsAttachments` and
//! `$AttachmentLimitType`, `NetworkInfo$NetworkPerformance`, `$MaximumNetworkInterfaces`,
//! `$Ipv4AddressesPerInterface`, `$EnaSrdSupported`, `$FlexibleEnaQueuesSupport`,
//! `$SecondaryNetworkSupported`, `$Ipv4AddressesPerSecondaryInterface`, `$EfaSupported`, the
//! card's `NetworkCardInfo$BaselineBandwidthInGbps`, `$PeakBandwidthInGbps` and
//! `$DefaultEnaQueueCountPerInterface`, and the whole of `VCpuInfo` — `DefaultVCpus`,
//! `DefaultCores`, `DefaultThreadsPerCore`, `ValidThreadsPerCore` and `ValidCores`.
//!
//! The figures asserted below are the published ones: the family's rows of "Amazon EBS
//! optimized instance types" (the EBS figures), "Instance volume limits" (how many volumes a
//! size holds attached and whether that limit is the volumes' own), its own specification page
//! (vCPUs, network performance, the Elastic Fabric Adapter), "IP addresses per network
//! interface per instance type" (the interface and address limits) and "Optimize CPU options"
//! (the core counts a size can be configured with).
//!
//! The second table is the half of the rule no step can serve: `VCpuInfo$ValidCores` is a LIST
//! of every core count a size may be configured with, and on these hosts a size wider than one
//! memory domain publishes every count inside one domain and then whole domains — so a row
//! that answered with the size's default alone, or with one step over the whole width, reports
//! legal core counts as illegal. Both tables span what the rule generalises over — the smallest
//! size, each rung at which a published figure stops scaling, the size that holds the whole
//! host and the bare metal size beside it — so no row is the specification.

use super::ec2_query::{
    assert_published_ebs, core_counts_in_domains_of, described_instance_type,
    instance_type_member_number, paired_core_counts_in_domains_of, reported_instance_type_list,
    required_instance_type_member,
};

/// The Region every call here is signed for; the catalog is the same in each.
const REGION: &str = "us-east-1";

/// How the core counts a size can be configured with read (`VCpuInfo$ValidCores`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PublishedCores {
    /// Every count from one up to the size's own cores.
    EveryCount,
    /// Every count up to the cores of ONE of the memory domains the size's share of the host is
    /// spread over, and the multiples of them above that.
    InDomainsOf(i64),
    /// The EVEN counts of one such domain, from four up, and the multiples of a whole domain
    /// above that: the ladder of a width whose domain is wide enough for its cores to be
    /// configured a pair at a time.
    InPairedDomainsOf(i64),
}

impl PublishedCores {
    /// The counts this reading publishes for a size of `cores` cores, as the text the report
    /// carries them in.
    fn counts(self, cores: i64) -> Vec<String> {
        match self {
            Self::EveryCount => (1..=cores).map(|count| count.to_string()).collect(),
            Self::InDomainsOf(domain) => core_counts_in_domains_of(cores, domain)
                .iter()
                .map(|count| count.to_string())
                .collect(),
            Self::InPairedDomainsOf(domain) => paired_core_counts_in_domains_of(cores, domain)
                .iter()
                .map(|count| count.to_string())
                .collect(),
        }
    }
}

/// The published facts of one size of the general purpose family.
#[derive(Debug, Clone, Copy)]
struct PublishedRow {
    /// `m7a.12xlarge` and the like.
    instance_type: &'static str,
    /// (sustained Mbps, sustained IOPS, Mbps it reaches, IOPS it reaches).
    ebs: (f64, f64, f64, f64),
    /// How many Amazon EBS volumes the size holds attached, and whether that limit is the
    /// volumes' own (`dedicated`) or shared with its interfaces and devices.
    ebs_attachments: (f64, &'static str),
    /// Its network performance, as the published table writes that column.
    network_performance: &'static str,
    /// What its ONE network card sustains and what it can reach, in Gbps.
    card_gbps: (f64, f64),
    /// The ENA queues each of its interfaces is given by default.
    ena_queues: f64,
    /// Its vCPUs, which are also its CORES: the family ships with multithreading disabled.
    vcpus: f64,
    /// How its published core counts read.
    valid_cores: PublishedCores,
    /// Whether ENA Express is offered on it, and whether the Elastic Fabric Adapter is.
    ena_srd_and_efa: (&'static str, &'static str),
}

/// Rule: every published member of an `m7a` size comes from that size's own row.
#[tokio::test]
async fn published_general_purpose_rows_are_served_per_instance_type() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the smallest size, whose interface and queue counts are its own; two sizes below
    // the rung at which the EBS bandwidth stops bursting; that rung, which is also where the
    // network column stops saying `Up to`; the rung at which ENA Express arrives; the rung at
    // which the attachment limit and the queue count stop growing; the size that holds the
    // whole host, which is the first offered the Elastic Fabric Adapter; and the bare metal
    // size of the same width, whose attachment limit is its host's own.
    let rows = [
        PublishedRow {
            instance_type: "m7a.medium",
            ebs: (325.0, 2_500.0, 10_000.0, 40_000.0),
            ebs_attachments: (32.0, "dedicated"),
            network_performance: "Up to 12.5 Gigabit",
            card_gbps: (0.39, 12.5),
            ena_queues: 1.0,
            vcpus: 1.0,
            valid_cores: PublishedCores::EveryCount,
            ena_srd_and_efa: ("false", "false"),
        },
        PublishedRow {
            instance_type: "m7a.large",
            ebs: (650.0, 3_600.0, 10_000.0, 40_000.0),
            ebs_attachments: (32.0, "dedicated"),
            network_performance: "Up to 12.5 Gigabit",
            card_gbps: (0.781, 12.5),
            ena_queues: 2.0,
            vcpus: 2.0,
            valid_cores: PublishedCores::EveryCount,
            ena_srd_and_efa: ("false", "false"),
        },
        PublishedRow {
            instance_type: "m7a.2xlarge",
            ebs: (2_500.0, 12_000.0, 10_000.0, 40_000.0),
            ebs_attachments: (32.0, "dedicated"),
            network_performance: "Up to 12.5 Gigabit",
            card_gbps: (3.125, 12.5),
            ena_queues: 8.0,
            vcpus: 8.0,
            valid_cores: PublishedCores::EveryCount,
            ena_srd_and_efa: ("false", "false"),
        },
        PublishedRow {
            instance_type: "m7a.8xlarge",
            ebs: (10_000.0, 40_000.0, 10_000.0, 40_000.0),
            ebs_attachments: (32.0, "dedicated"),
            network_performance: "12.5 Gigabit",
            card_gbps: (12.5, 12.5),
            ena_queues: 8.0,
            vcpus: 32.0,
            valid_cores: PublishedCores::InDomainsOf(4),
            ena_srd_and_efa: ("false", "false"),
        },
        PublishedRow {
            instance_type: "m7a.12xlarge",
            ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
            ebs_attachments: (32.0, "dedicated"),
            network_performance: "18.75 Gigabit",
            card_gbps: (18.75, 18.75),
            ena_queues: 8.0,
            vcpus: 48.0,
            valid_cores: PublishedCores::InDomainsOf(6),
            ena_srd_and_efa: ("true", "false"),
        },
        PublishedRow {
            instance_type: "m7a.32xlarge",
            ebs: (40_000.0, 160_000.0, 40_000.0, 160_000.0),
            ebs_attachments: (88.0, "dedicated"),
            network_performance: "50 Gigabit",
            card_gbps: (50.0, 50.0),
            ena_queues: 16.0,
            vcpus: 128.0,
            valid_cores: PublishedCores::InPairedDomainsOf(16),
            ena_srd_and_efa: ("true", "false"),
        },
        PublishedRow {
            instance_type: "m7a.48xlarge",
            ebs: (40_000.0, 240_000.0, 40_000.0, 240_000.0),
            ebs_attachments: (128.0, "dedicated"),
            network_performance: "50 Gigabit",
            card_gbps: (50.0, 50.0),
            ena_queues: 16.0,
            vcpus: 192.0,
            valid_cores: PublishedCores::InPairedDomainsOf(24),
            ena_srd_and_efa: ("true", "true"),
        },
        PublishedRow {
            instance_type: "m7a.metal-48xl",
            ebs: (40_000.0, 240_000.0, 40_000.0, 240_000.0),
            ebs_attachments: (79.0, "dedicated"),
            network_performance: "50 Gigabit",
            card_gbps: (50.0, 50.0),
            ena_queues: 16.0,
            vcpus: 192.0,
            // The bare metal size IS the whole host, so it takes any count of its cores.
            valid_cores: PublishedCores::EveryCount,
            ena_srd_and_efa: ("true", "true"),
        },
    ];

    for row in rows {
        let case = row.instance_type;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;

        assert_published_ebs(case, &body, row.ebs);

        let (attachments, limit_type) = row.ebs_attachments;
        let reported =
            instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert!(
            (reported - attachments).abs() < f64::EPSILON,
            "case {case:?}: expected maximumEbsAttachments {attachments}, got {reported}"
        );
        let reported =
            required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
        assert_eq!(
            reported, limit_type,
            "case {case:?}: expected attachmentLimitType {limit_type:?}, got {reported:?}"
        );

        let reported =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, row.network_performance,
            "case {case:?}: expected networkPerformance {:?}, got {reported:?}",
            row.network_performance
        );

        // The card's two figures and the queues one interface of it is given: a card member is
        // published per type too, so each is read out of the reported card.
        let (baseline_gbps, peak_gbps) = row.card_gbps;
        for (member, expected) in [
            ("baselineBandwidthInGbps", baseline_gbps),
            ("peakBandwidthInGbps", peak_gbps),
            ("defaultEnaQueueCountPerInterface", row.ena_queues),
        ] {
            let path = ["networkInfo", "networkCards", "item", member];
            let reported = instance_type_member_number(case, &body, &path);
            assert!(
                (reported - expected).abs() < 0.001,
                "case {case:?}: expected the card's {member} {expected}, got {reported}"
            );
        }

        // Multithreading is disabled on the family, so a size's vCPUs ARE its cores and the one
        // thread count it can be configured with is one.
        for (member, expected) in [
            ("defaultVCpus", row.vcpus),
            ("defaultCores", row.vcpus),
            ("defaultThreadsPerCore", 1.0),
        ] {
            let reported = instance_type_member_number(case, &body, &["vCpuInfo", member]);
            assert!(
                (reported - expected).abs() < f64::EPSILON,
                "case {case:?}: expected {member} {expected}, got {reported}"
            );
        }
        let reported =
            reported_instance_type_list(case, &body, &["vCpuInfo", "validThreadsPerCore"]);
        assert_eq!(
            reported,
            vec!["1".to_string()],
            "case {case:?}: a size with one thread per core can be configured with that one \
             alone, got {reported:?}"
        );

        let expected = row.valid_cores.counts(row.vcpus as i64);
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the published core counts {expected:?}, got {reported:?}"
        );

        // The adapter and network features the family is published with, at every size: the
        // number of ENA queues cannot be changed on it and it takes no interface attachment
        // from a secondary network, so no private address at all is available on one.
        let (ena_srd, efa) = row.ena_srd_and_efa;
        for (path, expected) in [
            (["networkInfo", "flexibleEnaQueuesSupport"], "unsupported"),
            (["networkInfo", "secondaryNetworkSupported"], "false"),
            (["networkInfo", "ipv4AddressesPerSecondaryInterface"], "0"),
            (["networkInfo", "enaSrdSupported"], ena_srd),
            (["networkInfo", "efaSupported"], efa),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {path:?} {expected:?}, got {reported:?}"
            );
        }
    }
}

/// Rule: the interfaces a size attaches and the addresses each of them takes are published per
/// type, so the smallest size of the family answers its own counts rather than the ones its
/// step of the size ladder would give.
#[tokio::test]
async fn the_smallest_size_publishes_its_own_interface_and_address_limits() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the smallest size, whose published row is two interfaces of four private addresses
    // each, and the two rungs above it, where the published counts grow — three interfaces of
    // ten addresses and four of 15 — so the smallest size's answer cannot be the one the ladder
    // gives.
    let rows: [(&str, f64, f64); 3] = [
        ("m7a.medium", 2.0, 4.0),
        ("m7a.large", 3.0, 10.0),
        ("m7a.xlarge", 4.0, 15.0),
    ];

    for (instance_type, interfaces, addresses) in rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [
            ("maximumNetworkInterfaces", interfaces),
            ("ipv4AddressesPerInterface", addresses),
            ("ipv6AddressesPerInterface", addresses),
        ] {
            let reported = instance_type_member_number(case, &body, &["networkInfo", member]);
            assert!(
                (reported - expected).abs() < f64::EPSILON,
                "case {case:?}: expected {member} {expected}, got {reported}"
            );
        }
        // The card reports the interfaces it can hold, which for a single-card type is the
        // instance's own count.
        let path = ["networkInfo", "networkCards", "item", "maximumNetworkInterfaces"];
        let reported = instance_type_member_number(case, &body, &path);
        assert!(
            (reported - interfaces).abs() < f64::EPSILON,
            "case {case:?}: expected the card's maximumNetworkInterfaces {interfaces}, got \
             {reported}"
        );
    }
}

/// Rule: `VCpuInfo$ValidCores` is the LIST of core counts the type publishes — every count
/// inside one memory domain and then whole domains on a size wider than one — rather than the
/// single count a size takes all at once.
#[tokio::test]
async fn published_core_counts_are_a_list_per_instance_type() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the sizes of the fifth generation AMD EPYC compute family at which the ladder
    // changes — the widest size whose cores are each selectable, then every rung whose cores
    // are spread over the eight memory domains the host presents a guest — and the bare metal
    // size, which IS the host and so takes any count. The widths differ (8, 32, 48, 64, 96 and
    // 192 cores), so one domain size cannot describe them all.
    let rows: [(&str, i64, PublishedCores); 7] = [
        ("c8a.2xlarge", 8, PublishedCores::EveryCount),
        ("c8a.8xlarge", 32, PublishedCores::InDomainsOf(4)),
        ("c8a.12xlarge", 48, PublishedCores::InDomainsOf(6)),
        ("c8a.16xlarge", 64, PublishedCores::InDomainsOf(8)),
        ("c8a.24xlarge", 96, PublishedCores::InDomainsOf(12)),
        ("c8a.48xlarge", 192, PublishedCores::InPairedDomainsOf(24)),
        ("c8a.metal-48xl", 192, PublishedCores::EveryCount),
    ];

    for (instance_type, cores, published) in rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]);
        assert!(
            (reported - cores as f64).abs() < f64::EPSILON,
            "case {case:?}: expected defaultCores {cores}, got {reported}"
        );
        let expected = published.counts(cores);
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the published core counts {expected:?}, got {reported:?}"
        );
        assert!(
            reported.len() > 1,
            "case {case:?}: a configurable size publishes more than one core count, got \
             {reported:?}"
        );
    }
}
