// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the WIDEST rows of a host — the size that holds all of
//! it and the bare metal size of the same width — and for a row whose published EBS throughput
//! column cannot be computed back from the integer bandwidth member beside it.
//!
//! Three rules, each read off a published column rather than computed from the size in a type's
//! name:
//!
//! * `EbsInfo$EbsOptimizedInfo$BaselineThroughputInMBps` is the MB/s column published for the
//!   type. Where the sustained bandwidth of a row carries a fraction of an Mbps, the integer
//!   `BaselineBandwidthInMbps` member holds the whole Mbps below it, so the published megabytes
//!   are NOT an eighth of that member — every family carved out of one host publishes the same
//!   megabytes at the width whose row carries that fraction.
//! * `VCpuInfo$ValidCores` is the ladder the type's hardware enables: every count of ONE memory
//!   domain up to the size's own and then whole domains, with the counts INSIDE a domain wide
//!   enough for its cores to be handed out a pair at a time being the even ones from four — the
//!   same ladder for every family carved out of that host.
//! * `EbsInfo$AttachmentLimitType` is a fact of the host's EBS hardware rather than of the
//!   hypervisor: where a host's volumes are attached to EBS hardware of the type's own, every
//!   size of it publishes the `dedicated` kind, the bare metal size that IS the whole host
//!   included, while a host whose volumes come out of the pool shared with its interfaces
//!   publishes `shared` on every size of it.
//!
//! Each table spans what its rule generalises over — the processor and its host, the family
//! carved out of that host, the width of the size and whether its figure carries a fraction — so
//! no row of a table is the specification, and the narrower rows of each host are carried beside
//! the widest ones as the controls that keep the rule from collapsing into "every size".

use super::ec2_query::{
    self, described_instance_type, paired_core_counts_in_domains_of, reported_instance_type_list,
    required_instance_type_member,
};

/// The Region the catalog is read for; every row below is published the same in each.
const REGION: &str = "us-east-1";

/// Rule: the published MB/s column of a row whose sustained EBS bandwidth is not a whole number
/// of Mbps is the megabytes of the WHOLE published figure, which is not the eighth of the whole
/// Mbps the integer member reports; where the row's figure IS a whole number of Mbps, the two
/// readings do divide into each other.
#[tokio::test]
async fn the_published_ebs_throughput_column_is_the_types_own_megabytes() {
    let (router, _engine) = ec2_query::emulator();

    // (case, instance type, the whole Mbps the integer member reports, the published megabytes)
    // Rows: the `xlarge` width of EVERY family carved out of the one host whose row at that width
    // carries a fraction of an Mbps — three family letters, with and without local NVMe — and two
    // widths of the same ladder whose published figure is a whole number of Mbps, which the two
    // readings of therefore agree about.
    let rows: [(&str, &str, &str, &str); 8] = [
        (
            "the compute optimized xlarge of the host whose row carries a fraction",
            "c7g.xlarge",
            "1250",
            "156.25039999999998",
        ),
        (
            "the same width of that family with local NVMe",
            "c7gd.xlarge",
            "1250",
            "156.25039999999998",
        ),
        (
            "the general purpose family on the same host",
            "m7g.xlarge",
            "1250",
            "156.25039999999998",
        ),
        (
            "and that family with local NVMe",
            "m7gd.xlarge",
            "1250",
            "156.25039999999998",
        ),
        (
            "the memory optimized family on the same host",
            "r7g.xlarge",
            "1250",
            "156.25039999999998",
        ),
        (
            "and that family with local NVMe",
            "r7gd.xlarge",
            "1250",
            "156.25039999999998",
        ),
        (
            "a wider size of that ladder, whose figure is a whole number of Mbps",
            "c7g.2xlarge",
            "2500",
            "312.5",
        ),
        (
            "the size at which its bandwidth stops growing, on the same terms",
            "c7g.8xlarge",
            "10000",
            "1250.0",
        ),
    ];

    for (case, instance_type, whole_mbps, megabytes) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let path = ["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"];
        let reported = required_instance_type_member(case, &body, &path);
        assert_eq!(
            reported, whole_mbps,
            "case {case:?}: expected {instance_type} to report baselineBandwidthInMbps \
             {whole_mbps:?}, got {reported:?}"
        );
        let path = ["ebsInfo", "ebsOptimizedInfo", "baselineThroughputInMBps"];
        let reported = required_instance_type_member(case, &body, &path);
        assert_eq!(
            reported, megabytes,
            "case {case:?}: expected {instance_type} to report baselineThroughputInMBps \
             {megabytes:?}, got {reported:?}"
        );
    }
}

/// How many megabits a published MB/s column counts to one megabyte, which is what makes the
/// two readings of a WHOLE number of Mbps divide into each other and a fractional one not.
const MEGABITS_PER_MEGABYTE: f64 = 8.0;

/// And the slack an equality of two of those figures is read with: a published column that IS the
/// eighth of the Mbps member carries that eighth exactly, so anything above this is a different
/// figure.
const FIGURE_TOLERANCE: f64 = 0.000_000_001;

/// Rule, read the other way round: the published megabytes of a row that carries a fraction of
/// an Mbps are ABOVE the eighth of the integer member beside them, while a row whose figure is a
/// whole number of Mbps publishes exactly that eighth.
#[tokio::test]
async fn published_megabytes_divide_into_the_integer_member_only_where_it_holds_the_figure() {
    let (router, _engine) = ec2_query::emulator();

    // (case, instance type, whether the published megabytes are the eighth of the integer member)
    let rows: [(&str, &str, bool); 4] = [
        (
            "the width whose published figure carries a fraction of an Mbps",
            "c7g.xlarge",
            false,
        ),
        (
            "the same width of the family with local NVMe on that host",
            "m7gd.xlarge",
            false,
        ),
        (
            "a width of the same ladder whose figure is a whole number of Mbps",
            "c7g.2xlarge",
            true,
        ),
        (
            "a width of another host whose figure is a whole number of Mbps",
            "c8a.12xlarge",
            true,
        ),
    ];

    for (case, instance_type, divides) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let mbps = ec2_query::instance_type_member_number(
            case,
            &body,
            &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
        );
        let megabytes = ec2_query::instance_type_member_number(
            case,
            &body,
            &["ebsInfo", "ebsOptimizedInfo", "baselineThroughputInMBps"],
        );
        let eighth = mbps / MEGABITS_PER_MEGABYTE;
        let agrees = (megabytes - eighth).abs() < FIGURE_TOLERANCE;
        assert_eq!(
            agrees, divides,
            "case {case:?}: expected {instance_type} megabytes {megabytes} to {} the eighth of \
             {mbps} Mbps ({eighth})",
            if divides { "equal" } else { "differ from" }
        );
        assert!(
            megabytes >= eighth,
            "case {case:?}: the published megabytes of {instance_type} are never below the \
             eighth of the whole Mbps the integer member reports, got {megabytes} against \
             {eighth}"
        );
    }
}

/// Rule: a size whose memory domain is wide enough for its cores to be handed out a PAIR at a
/// time publishes the even counts of one domain from four up and then whole domains, whatever
/// family of that host it belongs to — while a narrower size of the same host publishes every
/// count of its own domain, and a bare metal size, which IS the host, takes any count.
#[tokio::test]
async fn the_published_core_ladder_is_the_hosts_rather_than_the_familys() {
    let (router, _engine) = ec2_query::emulator();

    // (case, instance type, its cores, the cores of one memory domain)
    // Rows: the widest virtualized size of the two AMD EPYC generations, read on the compute
    // optimized, the general purpose and the memory optimized family carved out of each host, and
    // the width below it on the older host whose domain is also wide enough to be paired — so the
    // ladder is not one family's, one generation's or one width's.
    let paired: [(&str, &str, i64, i64); 5] = [
        (
            "the whole-host size of the newest AMD compute optimized family",
            "c8a.48xlarge",
            192,
            24,
        ),
        (
            "the general purpose family carved out of that same host",
            "m8a.48xlarge",
            192,
            24,
        ),
        (
            "the whole-host size of the generation before it",
            "c7a.48xlarge",
            192,
            24,
        ),
        (
            "the general purpose family on that older host",
            "m7a.48xlarge",
            192,
            24,
        ),
        (
            "the width below it on the memory optimized family of that host",
            "r7a.32xlarge",
            128,
            16,
        ),
    ];

    for (case, instance_type, cores, domain) in paired {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = paired_core_counts_in_domains_of(cores, domain)
            .into_iter()
            .map(|count| count.to_string())
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {reported:?}"
        );
    }

    // The two ladders above, written out in full rather than generated, so the check does not rest
    // on the same reading of the rule the report is built from: one width whose domain holds 24
    // cores and one whose domain holds 16.
    let written_out: [(&str, &str, &[i64]); 2] = [
        (
            "the whole-host size, whose eight domains hold 24 cores each",
            "c8a.48xlarge",
            &[
                4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 48, 72, 96, 120, 144, 168, 192,
            ],
        ),
        (
            "the width below it, whose domains hold 16",
            "r7a.32xlarge",
            &[4, 6, 8, 10, 12, 14, 16, 32, 48, 64, 80, 96, 112, 128],
        ),
    ];

    for (case, instance_type, counts) in written_out {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = counts.iter().map(i64::to_string).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {reported:?}"
        );
    }

    // (case, instance type, the smallest count it publishes, how many counts it publishes)
    // The controls: a size of the same hosts whose domain hands its cores out one at a time, and
    // the bare metal size that IS the host and takes any count.
    let unpaired: [(&str, &str, &str, usize); 3] = [
        (
            "half a host of the newest AMD generation, whose domain is handed out one at a time",
            "c8a.24xlarge",
            "1",
            // Every count up to one 12-core domain, then the eight whole domains of the size.
            12 + 7,
        ),
        (
            "a narrower size of that host",
            "c8a.12xlarge",
            "1",
            6 + 7,
        ),
        (
            "the bare metal size of the whole host, which takes any count",
            "c8a.metal-48xl",
            "1",
            192,
        ),
    ];

    for (case, instance_type, smallest, counts) in unpaired {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            reported.first().map(String::as_str),
            Some(smallest),
            "case {case:?}: expected {instance_type} to publish {smallest:?} as its smallest core \
             count, got {reported:?}"
        );
        assert_eq!(
            reported.len(),
            counts,
            "case {case:?}: expected {instance_type} to publish {counts} core counts, got \
             {reported:?}"
        );
    }
}

/// Rule: the kind of a type's EBS volume limit is a fact of its host's EBS hardware — where the
/// volumes are attached to hardware of the type's own, every size of that host publishes the
/// `dedicated` kind, the bare metal size that holds all of it included, and where they come out
/// of the pool the host shares with its interfaces every size publishes `shared`.
#[tokio::test]
async fn the_attachment_limit_kind_follows_the_hosts_ebs_hardware() {
    let (router, _engine) = ec2_query::emulator();

    // (case, instance type, the volumes it holds attached, the kind of that limit)
    // Rows: the bare metal size that holds a WHOLE host of three hosts whose virtualized sizes
    // are published with EBS hardware of their own, the half-host bare metal size and a
    // virtualized size of one of them, and the bare metal and virtualized sizes of a host whose
    // volumes come out of its shared pool.
    let rows: [(&str, &str, &str, &str); 7] = [
        (
            "the bare metal size of a whole newest-generation AMD compute optimized host",
            "c8a.metal-48xl",
            "79",
            "dedicated",
        ),
        (
            "the general purpose family on that same host",
            "m8a.metal-48xl",
            "79",
            "dedicated",
        ),
        (
            "the bare metal size of a whole frequency optimized host",
            "m8azn.metal-24xl",
            "79",
            "dedicated",
        ),
        (
            "the bare metal size of HALF such a host",
            "c8a.metal-24xl",
            "39",
            "dedicated",
        ),
        (
            "a virtualized size of the same host",
            "c8a.48xlarge",
            "128",
            "dedicated",
        ),
        (
            "the bare metal size of a host whose volumes share its pool",
            "c5.metal",
            "31",
            "shared",
        ),
        (
            "a virtualized size of that host",
            "c5.9xlarge",
            "27",
            "shared",
        ),
    ];

    for (case, instance_type, attachments, kind) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported =
            required_instance_type_member(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert_eq!(
            reported, attachments,
            "case {case:?}: expected {instance_type} to report maximumEbsAttachments \
             {attachments:?}, got {reported:?}"
        );
        let reported =
            required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
        assert_eq!(
            reported, kind,
            "case {case:?}: expected {instance_type} to report attachmentLimitType {kind:?}, got \
             {reported:?}"
        );
    }
}

/// The published figures of ONE network card of a type, as every card of that type reports them.
#[derive(Debug, Clone, Copy)]
struct PublishedCard {
    /// What the table under test is a case of.
    case: &'static str,
    /// `g7.48xlarge` and the like.
    instance_type: &'static str,
    /// The cards the type carries, each of which reports the figures below.
    cards: usize,
    /// The words of the card's own bandwidth column.
    performance: &'static str,
    /// That same figure in Gbps, which the card both sustains and reaches.
    gbps: f64,
    /// The interfaces attached to this card.
    interfaces: &'static str,
    /// The ENA queues each of them is given by default.
    default_queues: &'static str,
    /// The queues the whole card holds across those interfaces.
    card_queues: &'static str,
    /// The most queues one of them may be given.
    per_interface: &'static str,
    /// The interfaces the card takes beyond the ones the type publishes.
    additional: &'static str,
}

/// Rule: EVERY network card of a type reports the published figures of the card it is — its
/// bandwidth and the words of that figure, the interfaces attached to it, the ENA queues one of
/// them is given by default, the queues the card holds and the ceiling one interface may reach —
/// so a type whose host carries a card per processor socket answers for each of them rather than
/// leaving the queue members of the second card absent.
#[tokio::test]
async fn every_network_card_of_a_type_reports_its_published_figures() {
    let (router, _engine) = ec2_query::emulator();

    // Rows: the size that holds a WHOLE accelerated host, whose two cards carry half its figure
    // each; the size that holds a quarter of that host on one card; and the recorded size below
    // them, whose card is handed fewer queues — so neither the card count nor the queue figures
    // are one constant.
    let rows: [PublishedCard; 3] = [
        PublishedCard {
            case: "the size that holds the whole accelerated host, on its two cards",
            instance_type: "g7.48xlarge",
            cards: 2,
            performance: "350 Gigabit",
            gbps: 350.0,
            interfaces: "12",
            default_queues: "32",
            card_queues: "384",
            per_interface: "128",
            additional: "0",
        },
        PublishedCard {
            case: "the size that holds a quarter of that host",
            instance_type: "g7.12xlarge",
            cards: 1,
            performance: "175 Gigabit",
            gbps: 175.0,
            interfaces: "12",
            default_queues: "16",
            card_queues: "192",
            per_interface: "64",
            additional: "0",
        },
        PublishedCard {
            case: "the recorded size a sixth of it wide",
            instance_type: "g7.8xlarge",
            cards: 1,
            performance: "100 Gigabit",
            gbps: 100.0,
            interfaces: "10",
            default_queues: "8",
            card_queues: "80",
            per_interface: "32",
            additional: "0",
        },
    ];

    for row in rows {
        let case = row.case;
        let instance_type = row.instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = ec2_query::reported_network_cards(case, &body);
        assert_eq!(
            reported.len(),
            row.cards,
            "case {case:?}: expected {instance_type} to report {} network cards, got {reported:?}",
            row.cards
        );
        for (index, card) in reported.iter().enumerate() {
            let member = |name: &str| -> String {
                card.get(name).cloned().unwrap_or_else(|| {
                    panic!("case {case:?}: card {index} reports no {name}: {card:?}")
                })
            };
            for (name, expected) in [
                ("networkCardIndex", index.to_string()),
                ("networkPerformance", row.performance.to_string()),
                ("maximumNetworkInterfaces", row.interfaces.to_string()),
                (
                    "defaultEnaQueueCountPerInterface",
                    row.default_queues.to_string(),
                ),
                ("maximumEnaQueueCount", row.card_queues.to_string()),
                (
                    "maximumEnaQueueCountPerInterface",
                    row.per_interface.to_string(),
                ),
                (
                    "additionalFlexibleNetworkInterfaces",
                    row.additional.to_string(),
                ),
            ] {
                let got = member(name);
                assert_eq!(
                    got, expected,
                    "case {case:?}: expected card {index} of {instance_type} to report {name} \
                     {expected:?}, got {got:?}"
                );
            }
            for name in ["baselineBandwidthInGbps", "peakBandwidthInGbps"] {
                let got: f64 = member(name)
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: card {index} {name} is a figure"));
                assert!(
                    (got - row.gbps).abs() < FIGURE_TOLERANCE,
                    "case {case:?}: expected card {index} of {instance_type} to report {name} {}, \
                     got {got}",
                    row.gbps
                );
            }
        }
    }
}
