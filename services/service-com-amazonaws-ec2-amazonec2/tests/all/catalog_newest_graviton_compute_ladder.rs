// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the two families on the newest AWS Graviton compute
//! hardware — the one with local NVMe devices and the one without them.
//!
//! The rules under test:
//!
//! 1. Every EBS-optimized figure of an instance type — the bandwidth and IOPS it sustains, the
//!    ones it can reach, both of them read again in MB/s, and the volumes it holds attached — is
//!    the figure AWS publishes for THAT type, read off the type's own catalog row rather than
//!    computed from the size multiplier in its name. The sustained figures ARE a share of the
//!    host from the `xlarge` up, but the narrowest sizes publish the floor of the published
//!    table instead of their share, and the `xlarge` publishes IOPS above the share its
//!    bandwidth stands in — so no multiplier applied to one row yields another.
//! 2. One HARDWARE, two families: a size of the family with local NVMe devices publishes the
//!    same EBS ladder as the size of the same width without them, those figures being the
//!    host's rather than the family's.
//! 3. The "Network performance" column of a type is the published text of its own row — `Up to`
//!    the ceiling it bursts to while its share is below it, and the figure it sustains from the
//!    dedicated share up — and the Gigabit figures its network card reports are that same
//!    published pair.
//! 4. `VCpuInfo$ValidCores` carries the core counts the type is offered, the whole list of them:
//!    a size wide enough to hold more than one of the core groups its host enables at a time
//!    publishes every multiple of that group up to its own count, while a narrower size
//!    publishes every count up to its own.
//!
//! The figures are the published "Amazon EBS optimized instance types" and "Network performance"
//! rows of this hardware generation, which the catalog holds per type
//! (`crate::state::published_instance_type_facts`); every call goes over the wire the service
//! speaks, through the shared `super::ec2_query` harness. The rows of each table differ along
//! what its rule generalises over: where a size sits on the ladder (the narrowest size, the two
//! whose IOPS are the table's floor, the burst sizes below the dedicated share, the first
//! dedicated size, a wide share, a third of the host, half of it, the whole of it and the bare
//! metal size of that width), whether the share bursts or is dedicated, and whether the local
//! NVMe devices of the `d` family are there.

use super::ec2_query::{
    self, assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, required_instance_type_member,
};

/// The Region every call here is signed for. The published hardware of an instance type is the
/// same in every Region, so one Region covers the rules.
const REGION: &str = "us-west-2";

/// How close two published Gigabit figures have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The Mbps one vCPU of this hardware generation's host sustains: its 72,000 Mbps across the 192
/// vCPUs of the whole host, which is the share every size from the `xlarge` up publishes.
const SUSTAINED_MBPS_PER_VCPU: f64 = 375.0;

/// The IOPS a published row carries per Mbps of sustained bandwidth, which every size whose
/// share is its own publishes.
const IOPS_PER_MBPS: f64 = 4.0;

/// The bandwidth and IOPS a size whose share is under them bursts to, the published ceiling of
/// this hardware generation's EBS rows.
const BURST_CEILING: (f64, f64) = (12_000.0, 48_000.0);

/// One row of the EBS table: the four published figures of one instance type, and the volumes it
/// holds attached.
struct EbsRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    /// The size, as its name reads after the family — the one text both families share.
    size: &'static str,
    /// The vCPUs the size runs with, which its share of the host is read from.
    vcpus: f64,
    /// `(sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments` and `$AttachmentLimitType`.
    attachments: &'static str,
    limit_type: &'static str,
}

/// The published EBS rows of this hardware generation, one per size.
///
/// The rows are the sizes of the ladder, so both families are asserted against the same table:
/// `c9g.<size>` and `c9gd.<size>` are one host's figures read twice (rule 2).
const EBS_ROWS: &[EbsRow] = &[
    EbsRow {
        case: "the narrowest size, whose published IOPS are the table's floor",
        size: "medium",
        vcpus: 1.0,
        ebs: (380.0, 2_500.0, 12_000.0, 48_000.0),
        attachments: "32",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "the size above it, whose IOPS are the floor of its own row",
        size: "large",
        vcpus: 2.0,
        ebs: (760.0, 3_600.0, 12_000.0, 48_000.0),
        attachments: "32",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "the first size whose bandwidth and IOPS are both its share of the host",
        size: "xlarge",
        vcpus: 4.0,
        ebs: (1_500.0, 6_000.0, 12_000.0, 48_000.0),
        attachments: "32",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "a burst size whose share is a quarter of the ceiling it reaches",
        size: "2xlarge",
        vcpus: 8.0,
        ebs: (3_000.0, 12_000.0, 12_000.0, 48_000.0),
        attachments: "32",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "the burst size whose share is half that ceiling",
        size: "4xlarge",
        vcpus: 16.0,
        ebs: (6_000.0, 24_000.0, 12_000.0, 48_000.0),
        attachments: "32",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "the first size whose share reaches the ceiling, so its bandwidth is dedicated",
        size: "8xlarge",
        vcpus: 32.0,
        ebs: (12_000.0, 48_000.0, 12_000.0, 48_000.0),
        attachments: "32",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "a wide share, past the ceiling the narrower sizes burst to",
        size: "12xlarge",
        vcpus: 48.0,
        ebs: (18_000.0, 72_000.0, 18_000.0, 72_000.0),
        attachments: "32",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "a third of the host, whose row publishes more volumes than the narrower sizes",
        size: "16xlarge",
        vcpus: 64.0,
        ebs: (24_000.0, 96_000.0, 24_000.0, 96_000.0),
        attachments: "48",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "half the host",
        size: "24xlarge",
        vcpus: 96.0,
        ebs: (36_000.0, 144_000.0, 36_000.0, 144_000.0),
        attachments: "64",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "the virtualized size that holds the whole host",
        size: "48xlarge",
        vcpus: 192.0,
        ebs: (72_000.0, 288_000.0, 72_000.0, 288_000.0),
        attachments: "128",
        limit_type: "dedicated",
    },
    EbsRow {
        case: "the bare metal size of that width, whose volumes are attached to hardware of its \
               own",
        size: "metal-48xl",
        vcpus: 192.0,
        ebs: (72_000.0, 288_000.0, 72_000.0, 288_000.0),
        attachments: "79",
        limit_type: "dedicated",
    },
];

/// Rule 1: each size of the family without local devices serves the four published EBS figures
/// of its own row, in both units, beside the volumes that row publishes.
#[tokio::test]
async fn a_published_row_serves_the_ebs_figures_of_its_own_type() {
    let (router, _engine) = ec2_query::emulator();
    for row in EBS_ROWS {
        let case = row.case;
        let instance_type = format!("c9g.{}", row.size);
        let body = described_instance_type(case, &router, REGION, &instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        for (member, expected) in [
            ("maximumEbsAttachments", row.attachments),
            ("attachmentLimitType", row.limit_type),
        ] {
            let reported = required_instance_type_member(case, &body, &["ebsInfo", member]);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {instance_type} to report {member} {expected:?}, got \
                 {reported:?}"
            );
        }
    }
}

/// Rule 2: the same table serves the family with local NVMe devices, those figures being the
/// HOST's rather than the family's — so neither family's row is read off the other's name.
#[tokio::test]
async fn the_sibling_family_publishes_the_same_ebs_ladder() {
    let (router, _engine) = ec2_query::emulator();
    for row in EBS_ROWS {
        let case = row.case;
        let instance_type = format!("c9gd.{}", row.size);
        let body = described_instance_type(case, &router, REGION, &instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        let reported =
            required_instance_type_member(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert_eq!(
            reported, row.attachments,
            "case {case:?}: expected {instance_type} to report maximumEbsAttachments {:?}, got \
             {reported:?}",
            row.attachments
        );
    }
}

/// The invariant behind rule 1: from the `xlarge` up a row's sustained bandwidth IS the size's
/// share of the host, its IOPS stand at the published ratio to that bandwidth once the share is
/// a whole one, and a size sustaining less than the published ceiling reports that ceiling as
/// the figure it reaches while a wider one reports its own share.
#[tokio::test]
async fn the_published_ladder_is_the_share_of_the_host_each_size_holds() {
    let (router, _engine) = ec2_query::emulator();
    for row in EBS_ROWS {
        let case = row.case;
        let (baseline_mbps, baseline_iops, maximum_mbps, maximum_iops) = row.ebs;
        let share = SUSTAINED_MBPS_PER_VCPU * row.vcpus;
        if row.vcpus >= 4.0 {
            assert!(
                (baseline_mbps - share).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected the {} vCPU size to sustain its {share} Mbps share, got \
                 {baseline_mbps}",
                row.vcpus
            );
        } else {
            assert!(
                baseline_iops > baseline_mbps * IOPS_PER_MBPS,
                "case {case:?}: expected the narrowest sizes to publish IOPS above the \
                 {IOPS_PER_MBPS} per Mbps of their bandwidth, got {baseline_iops} against \
                 {baseline_mbps}"
            );
        }
        if row.vcpus >= 4.0 {
            assert!(
                (baseline_iops - baseline_mbps * IOPS_PER_MBPS).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected {baseline_mbps} Mbps to carry \
                 {IOPS_PER_MBPS} IOPS per Mbps, got {baseline_iops}"
            );
        }
        let expected_maximum = if baseline_mbps < BURST_CEILING.0 {
            BURST_CEILING
        } else {
            (baseline_mbps, baseline_iops)
        };
        assert_eq!(
            (maximum_mbps, maximum_iops),
            expected_maximum,
            "case {case:?}: expected the figures a size sustaining {baseline_mbps} Mbps reaches \
             to be {expected_maximum:?}, got {:?}",
            (maximum_mbps, maximum_iops)
        );
        // The ladder is a claim about what the service SERVES, so each row is read back over the
        // wire rather than asserted against the table alone.
        let instance_type = format!("c9g.{}", row.size);
        let body = described_instance_type(case, &router, REGION, &instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
    }
}

/// Rule 3: the published "Network performance" column of a type, and the Gigabit pair its card
/// reports — `Up to` the ceiling while the share bursts, the share itself once it is dedicated.
#[tokio::test]
async fn the_published_network_column_is_the_type_s_own() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &str, f64, f64); 7] = [
        (
            "a size whose share bursts to the narrow ceiling of this hardware",
            "c9g.large",
            "Up to 15 Gigabit",
            1.0,
            15.0,
        ),
        (
            "a burst size on the wider ceiling, whose share is a quarter of it",
            "c9g.2xlarge",
            "Up to 17 Gigabit",
            4.25,
            17.0,
        ),
        (
            "the burst size whose share is half that ceiling",
            "c9g.4xlarge",
            "Up to 17 Gigabit",
            8.5,
            17.0,
        ),
        (
            "the first size whose share reaches it, so the column names the figure itself",
            "c9g.8xlarge",
            "17 Gigabit",
            17.0,
            17.0,
        ),
        (
            "a wide share, dedicated",
            "c9g.12xlarge",
            "25 Gigabit",
            25.0,
            25.0,
        ),
        (
            "a third of the host",
            "c9g.16xlarge",
            "34 Gigabit",
            34.0,
            34.0,
        ),
        (
            "the whole host, whose column names its whole figure",
            "c9g.48xlarge",
            "100 Gigabit",
            100.0,
            100.0,
        ),
    ];

    for (case, instance_type, performance, baseline_gbps, peak_gbps) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, performance,
            "case {case:?}: expected {instance_type} to report networkPerformance \
             {performance:?}, got {reported:?}"
        );
        for (member, expected) in [
            ("baselineBandwidthInGbps", baseline_gbps),
            ("peakBandwidthInGbps", peak_gbps),
        ] {
            let path = ["networkInfo", "networkCards", "item", member];
            let actual = instance_type_member_number(case, &body, &path);
            assert!(
                (actual - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected the card of {instance_type} to report {member} \
                 {expected}, got {actual}"
            );
        }
    }
}

/// Rule 3, second half: the interfaces a size attaches and the private IPv4 and IPv6 addresses
/// each of those carries are the published figures of the type's own row — a ladder that climbs
/// in steps of its own and stops at the whole host's figure, so neither member follows the size
/// multiplier in the name.
#[tokio::test]
async fn the_published_interface_counts_are_the_type_s_own() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &str, &str); 6] = [
        ("the narrowest size", "c9g.medium", "2", "20"),
        ("the size above it", "c9g.large", "3", "20"),
        ("a burst size", "c9g.xlarge", "4", "30"),
        ("the widest burst size", "c9g.4xlarge", "8", "50"),
        ("the first dedicated size", "c9g.8xlarge", "10", "50"),
        ("a third of the host", "c9g.16xlarge", "16", "64"),
    ];
    for (case, instance_type, interfaces, addresses) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [
            ("maximumNetworkInterfaces", interfaces),
            ("ipv4AddressesPerInterface", addresses),
            // The published allowance is ONE figure: an interface carries as many IPv6
            // addresses as it carries private IPv4 ones.
            ("ipv6AddressesPerInterface", addresses),
        ] {
            let reported = required_instance_type_member(case, &body, &["networkInfo", member]);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {instance_type} to report {member} {expected:?}, got \
                 {reported:?}"
            );
        }
    }
}

/// Rule 4: the core counts a size of this hardware is offered — the even counts from four where
/// its width holds more than one of the core pairs the host enables at a time, and every count up
/// to its own where they are enabled one by one.
#[tokio::test]
async fn the_wide_sizes_publish_every_core_count_their_pairs_offer() {
    let (router, _engine) = ec2_query::emulator();
    // One host, one published way of enabling its cores: the two widest sizes of BOTH families
    // carved out of it publish the even counts from four up to their own.
    let paired: [(&str, &str, i64); 4] = [
        ("a third of the host", "c9g.16xlarge", 64),
        ("the whole host", "c9g.48xlarge", 192),
        (
            "a third of the host of the family with local devices",
            "c9gd.16xlarge",
            64,
        ),
        ("the whole host of that family", "c9gd.48xlarge", 192),
    ];
    for (case, instance_type, cores) in paired {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = (2..=cores / 2).map(|pairs| (pairs * 2).to_string()).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish the even core counts from four up \
             to {cores}, got {reported:?}"
        );
    }

    // A narrower size of the same hardware is offered every count up to its own, so the paired
    // list above is a published fact of those widths rather than of the family.
    let case = "a burst size of the same hardware, whose cores are enabled one at a time";
    let body = described_instance_type(case, &router, REGION, "c9g.4xlarge").await;
    let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
    let expected: Vec<String> = (1..=16).map(|cores| cores.to_string()).collect();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected c9g.4xlarge to publish every core count up to its own, got \
         {reported:?}"
    );
}
