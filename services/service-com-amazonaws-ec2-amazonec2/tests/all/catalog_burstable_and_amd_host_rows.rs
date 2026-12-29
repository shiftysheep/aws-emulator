// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the BURSTABLE families and for the families carved
//! out of one AMD EPYC host.
//!
//! The rule under test: every hardware fact of a reported instance type — the two Gigabit
//! figures of its network card and the words of its published "Network performance" column, the
//! ENA queues one interface is given by default and the limits of the card that holds them, the
//! four figures of `EbsInfo$EbsOptimizedInfo`, `ProcessorInfo$SustainedClockSpeedInGhz`,
//! `VCpuInfo$ValidCores`, the interface types a card takes and the per-type support flags — is
//! the figure AWS publishes for THAT type, read off the type's own catalog row, and never a
//! function of the size multiplier in its name. Two sizes of one family do not stand in the
//! ratio of their sizes: a burstable ladder's EBS baseline stops partway up it, one adapter
//! hands every size of a family the same queue count whatever its vCPUs while another's climbs
//! with the share of the host a size holds, a family's processor frequency can differ between
//! its own sizes, and a member AWS publishes for every modern type is reported for every type.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness, and the rows of each table differ along what the rule generalises over: the silicon
//! (a pre-Nitro Intel Xeon, two AMD EPYC generations, AWS Graviton2, two Intel Xeon
//! generations), the place of a size on its ladder (the narrowest, a burst size, the first
//! dedicated share, a wide share, a whole host and the bare metal size of that width), whether
//! the family predates the Elastic Network Adapter, and whether a fact is published as a figure,
//! as words, as a list or as a support flag.

use super::ec2_query::{
    self, assert_published_ebs, core_counts_in_domains_of, described_instance_type,
    instance_type_member_number, paired_core_counts_in_domains_of, reported_instance_type_list,
    reported_instance_type_member, required_instance_type_member,
};

/// The Region every call here is signed for. The published hardware of an instance type is the
/// same in every Region, so one Region covers the rule.
const REGION: &str = "us-west-2";

/// How close two published figures in Gbps have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The member path of one figure of the first (and, for every type here, only) network card.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// One row of the card table: what one instance type's own published row serves for its card.
struct CardRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps`.
    baseline_gbps: f64,
    peak_gbps: f64,
    /// `NetworkInfo$NetworkPerformance`, the words of the published column, which the single
    /// card of these types reports as its own.
    performance: &'static str,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`, which AWS reports for every type —
    /// the one queue of a pre-ENA device included.
    queues: &'static str,
    /// `NetworkCardInfo$MaximumEnaQueueCount` and `$MaximumEnaQueueCountPerInterface`, where the
    /// type's row publishes the limits of its card, and `None` for a type that publishes none —
    /// which reports neither, nor the additional interfaces beside them.
    queue_limits: Option<(&'static str, &'static str)>,
}

/// The rule for a card: each row's type serves the figures, the words and the queue counts
/// published for that type, and the queue limits appear exactly where its row publishes them.
#[tokio::test]
async fn a_published_row_serves_the_card_facts_of_its_own_burstable_or_epyc_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [CardRow; 14] = [
        CardRow {
            case: "the smallest size of the pre-Nitro burstable family",
            instance_type: "t2.nano",
            baseline_gbps: 0.032,
            peak_gbps: 1.024,
            performance: "Very Low",
            // A device that predates the Elastic Network Adapter presents ONE queue.
            queues: "1",
            queue_limits: None,
        },
        CardRow {
            case: "a middle size of that family, whose column names a range",
            instance_type: "t2.small",
            baseline_gbps: 0.128,
            peak_gbps: 1.024,
            performance: "Low to Moderate",
            queues: "1",
            queue_limits: None,
        },
        CardRow {
            case: "its widest size, which reaches its device's whole figure",
            instance_type: "t2.2xlarge",
            baseline_gbps: 1.024,
            peak_gbps: 1.024,
            performance: "Moderate",
            queues: "1",
            queue_limits: None,
        },
        CardRow {
            case: "the smallest size of the first generation EPYC burstable family",
            instance_type: "t3a.nano",
            baseline_gbps: 0.032,
            peak_gbps: 5.0,
            performance: "Up to 5 Gigabit",
            // That host's adapter hands an interface eight queues at every size of the ladder,
            // two vCPUs or eight.
            queues: "8",
            queue_limits: None,
        },
        CardRow {
            case: "a middle size of that family, sharing the same adapter",
            instance_type: "t3a.small",
            baseline_gbps: 0.128,
            peak_gbps: 5.0,
            performance: "Up to 5 Gigabit",
            queues: "8",
            queue_limits: None,
        },
        CardRow {
            case: "its widest size, four times the vCPUs and the same queue count",
            instance_type: "t3a.2xlarge",
            baseline_gbps: 2.048,
            peak_gbps: 5.0,
            performance: "Up to 5 Gigabit",
            queues: "8",
            queue_limits: None,
        },
        CardRow {
            case: "the Graviton2 burstable family, whose adapter hands out two queues",
            instance_type: "t4g.micro",
            baseline_gbps: 0.064,
            peak_gbps: 5.0,
            performance: "Up to 5 Gigabit",
            queues: "2",
            queue_limits: None,
        },
        CardRow {
            case: "its widest size, which keeps that count",
            instance_type: "t4g.2xlarge",
            baseline_gbps: 2.048,
            peak_gbps: 5.0,
            performance: "Up to 5 Gigabit",
            queues: "2",
            queue_limits: None,
        },
        CardRow {
            case: "the Intel Xeon 6 burstable family, whose ceiling is a burstable share",
            instance_type: "t8i.nano",
            baseline_gbps: 0.032,
            peak_gbps: 6.25,
            performance: "Up to 6.25 Gigabit",
            queues: "1",
            queue_limits: Some(("2", "1")),
        },
        CardRow {
            case: "a middle size of that family, under the same ceiling",
            instance_type: "t8i.small",
            baseline_gbps: 0.128,
            peak_gbps: 6.25,
            performance: "Up to 6.25 Gigabit",
            queues: "1",
            queue_limits: Some(("2", "1")),
        },
        CardRow {
            case: "an Ice Lake memory optimized size that shares its host's adapter",
            instance_type: "x2idn.16xlarge",
            baseline_gbps: 50.0,
            peak_gbps: 50.0,
            performance: "50 Gigabit",
            queues: "16",
            queue_limits: None,
        },
        CardRow {
            case: "the bare metal size of that host, whose guest drives the whole adapter",
            instance_type: "x2idn.metal",
            baseline_gbps: 100.0,
            peak_gbps: 100.0,
            performance: "100 Gigabit",
            queues: "32",
            queue_limits: None,
        },
        CardRow {
            case: "the first wide share of a fifth generation EPYC compute host",
            instance_type: "c8a.12xlarge",
            baseline_gbps: 22.5,
            peak_gbps: 22.5,
            performance: "22.5 Gigabit",
            queues: "16",
            queue_limits: Some(("192", "64")),
        },
        CardRow {
            case: "the bare metal size that holds a whole host of that generation",
            instance_type: "c8a.metal-48xl",
            baseline_gbps: 75.0,
            peak_gbps: 75.0,
            performance: "75 Gigabit",
            queues: "32",
            queue_limits: Some(("768", "128")),
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.baseline_gbps),
            ("peakBandwidthInGbps", row.peak_gbps),
        ] {
            let actual = instance_type_member_number(case, &body, &card(member));
            assert!(
                (actual - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected the card of {} to report {member} {expected}, got \
                 {actual}",
                row.instance_type
            );
        }
        // The card's words and the instance's own are one published column read twice.
        for path in [
            vec!["networkInfo", "networkPerformance"],
            card("networkPerformance").to_vec(),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, row.performance,
                "case {case:?}: expected {} to report {path:?} {:?}, got {reported:?}",
                row.instance_type, row.performance
            );
        }
        let queues =
            required_instance_type_member(case, &body, &card("defaultEnaQueueCountPerInterface"));
        assert_eq!(
            queues, row.queues,
            "case {case:?}: expected the card of {} to report \
             defaultEnaQueueCountPerInterface {:?}, got {queues:?}",
            row.instance_type, row.queues
        );
        for (member, expected) in [
            ("maximumEnaQueueCount", row.queue_limits.map(|pair| pair.0)),
            (
                "maximumEnaQueueCountPerInterface",
                row.queue_limits.map(|pair| pair.1),
            ),
        ] {
            let reported = reported_instance_type_member(case, &body, &card(member));
            assert_eq!(
                reported.as_deref(),
                expected,
                "case {case:?}: expected the card of {} to report {member} {expected:?}, got \
                 {reported:?}",
                row.instance_type
            );
        }
    }
}

/// One row of the EBS table: the four figures AWS publishes for one type's EBS-optimized
/// performance, `(sustained Mbps, sustained IOPS, Mbps it reaches, IOPS it reaches)`.
struct EbsRow {
    case: &'static str,
    instance_type: &'static str,
    ebs: (f64, f64, f64, f64),
}

/// The rule for `EbsInfo$EbsOptimizedInfo`: the four figures are the type's own published row,
/// not a doubling of the size below it — a burstable ladder's sustained figure STOPS partway up,
/// and the two narrowest sizes of a host carry figures of their own.
#[tokio::test]
async fn published_ebs_performance_is_the_type_s_own_row() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [EbsRow; 8] = [
        EbsRow {
            case: "the smallest size of the first generation EPYC burstable family",
            instance_type: "t3a.nano",
            ebs: (45.0, 250.0, 2_085.0, 11_800.0),
        },
        EbsRow {
            case: "the step above it, twice the sustained bandwidth",
            instance_type: "t3a.micro",
            ebs: (90.0, 500.0, 2_085.0, 11_800.0),
        },
        EbsRow {
            case: "the Graviton2 burstable size where that ladder stops doubling",
            instance_type: "t4g.large",
            ebs: (695.0, 4_000.0, 2_780.0, 15_700.0),
        },
        EbsRow {
            case: "the step above it, which publishes the same sustained row",
            instance_type: "t4g.xlarge",
            ebs: (695.0, 4_000.0, 2_780.0, 15_700.0),
        },
        EbsRow {
            case: "its widest size, which publishes that row too",
            instance_type: "t4g.2xlarge",
            ebs: (695.0, 4_000.0, 2_780.0, 15_700.0),
        },
        EbsRow {
            case: "the smallest burstable size of the Intel Xeon 6 host",
            instance_type: "t8i.nano",
            ebs: (43.0, 250.0, 5_000.0, 20_000.0),
        },
        EbsRow {
            case: "the narrowest size of a fifth generation EPYC compute host",
            instance_type: "c8a.medium",
            ebs: (325.0, 2_500.0, 10_000.0, 40_000.0),
        },
        EbsRow {
            case: "the size that holds a whole host of that generation",
            instance_type: "c8a.48xlarge",
            ebs: (60_000.0, 240_000.0, 60_000.0, 240_000.0),
        },
    ];

    for row in rows {
        let body = described_instance_type(row.case, &router, REGION, row.instance_type).await;
        assert_published_ebs(row.case, &body, row.ebs);
    }
}

/// The rule for a per-type support flag and for the processor's frequency: both are read off the
/// type's own row, so two sizes of ONE family can answer differently and a family's answer is not
/// the one its hypervisor or its generation number alone would give.
#[tokio::test]
async fn published_support_flags_and_frequencies_are_per_type() {
    let (router, _engine) = ec2_query::emulator();
    // (case, instance type, member path, the published answer)
    let rows: [(&str, &str, &[&str], &str); 12] = [
        (
            "a pre-Nitro burstable guest, whose packets cannot be copied",
            "t2.small",
            &["networkInfo", "trafficMirroringSupport"],
            "unsupported",
        ),
        (
            "the widest size of that family, on the same hypervisor",
            "t2.2xlarge",
            &["networkInfo", "trafficMirroringSupport"],
            "unsupported",
        ),
        (
            "the Xeon part the three narrowest sizes of that family run on",
            "t2.small",
            &["processorInfo", "sustainedClockSpeedInGhz"],
            "2.5",
        ),
        (
            "the part the sizes from the medium up run on, in the SAME family",
            "t2.medium",
            &["processorInfo", "sustainedClockSpeedInGhz"],
            "2.3",
        ),
        (
            "a first generation EPYC burstable size, carried over on a reboot",
            "t3a.small",
            &["rebootMigrationSupport"],
            "supported",
        ),
        (
            "its widest size, which is carried over too",
            "t3a.2xlarge",
            &["rebootMigrationSupport"],
            "supported",
        ),
        (
            "the interfaces that same size publishes, below its ladder's step",
            "t3a.small",
            &["networkInfo", "maximumNetworkInterfaces"],
            "2",
        ),
        (
            "a burstable guest's adapter, whose queue count cannot be changed",
            "t8i.small",
            &["networkInfo", "flexibleEnaQueuesSupport"],
            "unsupported",
        ),
        (
            "a bare metal size whose guest drives that adapter itself",
            "c8a.metal-24xl",
            &["networkInfo", "flexibleEnaQueuesSupport"],
            "supported",
        ),
        (
            "the PTP hardware clock that same bare metal size carries",
            "c8a.metal-24xl",
            &["phcSupport"],
            "supported",
        ),
        (
            "the recovery action its host makes",
            "c8a.metal-24xl",
            &["autoRecoverySupported"],
            "true",
        ),
        (
            "an enclave carved out of the two vCPUs of an EPYC large size",
            "c8a.large",
            &["nitroEnclavesSupport"],
            "supported",
        ),
    ];

    for (case, instance_type, path, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = required_instance_type_member(case, &body, path);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to report {path:?} {expected:?}, got \
             {reported:?}"
        );
    }
}

/// The usage classes a type is offered in are its own published list as well: the smallest size
/// of the pre-Nitro burstable family is offered On-Demand alone, where the sizes above it are
/// offered Spot capacity too.
#[tokio::test]
async fn published_usage_classes_are_the_type_s_own_list() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &[&str]); 3] = [
        (
            "the smallest size of the pre-Nitro burstable family",
            "t2.nano",
            &["on-demand"],
        ),
        (
            "the step above it, offered Spot capacity as well",
            "t2.micro",
            &["on-demand", "spot"],
        ),
        (
            "a size of the burstable family on the newest Intel host",
            "t8i.small",
            &["on-demand", "spot"],
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["supportedUsageClasses"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish supportedUsageClasses \
             {expected:?}, got {reported:?}"
        );
    }
}

/// The rule for the lists a row publishes: the interface types a card takes name BOTH forms of
/// the Elastic Fabric Adapter on a type offered one, and the published core counts of a size
/// whose cores sit in memory domains are every count up to one domain's cores and the multiples
/// of them above that — a ladder that is the type's own rather than every count up to its vCPUs.
#[tokio::test]
async fn published_interface_types_and_core_counts_follow_the_type_s_row() {
    let (router, _engine) = ec2_query::emulator();
    let efa_rows: [(&str, &str, &[&str]); 3] = [
        (
            "the widest virtualized size of an Ice Lake memory optimized host",
            "x2idn.32xlarge",
            &["interface", "efa", "efa-only"],
        ),
        (
            "the bare metal size of that host",
            "x2idn.metal",
            &["interface", "efa", "efa-only"],
        ),
        (
            "a size of that host narrow enough to be offered no adapter",
            "x2idn.16xlarge",
            &["interface"],
        ),
    ];
    for (case, instance_type, expected) in efa_rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(
            case,
            &body,
            &["networkInfo", "networkCards", "item", "interfaceTypeSet"],
        );
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the card of {instance_type} to list {expected:?}, got \
             {reported:?}"
        );
    }

    // (case, instance type, its cores, the cores of ONE of its memory domains, whether that
    // domain hands its cores out in PAIRS)
    let core_rows: [(&str, &str, i64, i64, bool); 4] = [
        (
            "the narrowest EPYC size whose cores sit in domains of their own",
            "c8a.4xlarge",
            16,
            2,
            false,
        ),
        (
            "the size above it, whose domains are twice as wide",
            "c8a.8xlarge",
            32,
            4,
            false,
        ),
        (
            "the first wide share of that host",
            "c8a.12xlarge",
            48,
            6,
            false,
        ),
        (
            "the size that holds a whole host of that generation, whose domain is wide enough for \
             its cores to be configured a pair at a time",
            "c8a.48xlarge",
            192,
            24,
            true,
        ),
    ];
    for (case, instance_type, cores, domain_cores, paired) in core_rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let counts = if paired {
            paired_core_counts_in_domains_of(cores, domain_cores)
        } else {
            core_counts_in_domains_of(cores, domain_cores)
        };
        let expected: Vec<String> = counts.into_iter().map(|count| count.to_string()).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {reported:?}"
        );
    }
}
