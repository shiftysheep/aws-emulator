// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the NETWORK CARDS of an instance type and for the core
//! counts it can be configured with, over the families whose published rows this fix carries.
//!
//! The rule under test: every per-instance-type figure the operation reports — the rate a network
//! card carries and the column that card publishes, the ENA queues one of its interfaces is given
//! and the ceilings beside them, the interfaces a card takes and the kinds of adapter it takes
//! them as, and the core counts the type's processor offers — is the figure AWS publishes for that
//! type's HARDWARE. So two families sitting on ONE host publish the same card at the same size,
//! and none of these members is a quantity computed from the size multiplier in the type's name or
//! a constant the adapter never had.
//!
//! The rows of each table differ along what the rule generalises over: the family and its
//! hardware generation (two generations of AWS Graviton, a burstable Intel host and two
//! accelerated Blackwell and Hopper hosts), the place of a size on its ladder (the narrowest size,
//! a bursting middle one, a size whose share is dedicated and the one that holds whole network
//! cards of its host), the number of cards an instance carries (one, seventeen, thirty-two) and
//! whether its cards are alike — the default card of an accelerated instance carries its ordinary
//! interface traffic beside the cards holding its Elastic Fabric Adapters, so it publishes a rate
//! of its own and takes no adapter. Every call goes over the wire the service speaks, through the
//! shared `super::ec2_query` harness.

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, reported_instance_type_list,
    reported_instance_type_member,
};

/// The Region every call here is signed for: the published hardware of an instance type is the
/// same in every Region, so one Region covers the rules.
const REGION: &str = "us-west-2";

/// How close two published figures have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// One network card as the operation reported it.
#[derive(Debug, PartialEq, Eq)]
struct ReportedCard {
    index: Option<String>,
    performance: Option<String>,
    interfaces: Option<String>,
    additional_interfaces: Option<String>,
    baseline_gbps: Option<String>,
    peak_gbps: Option<String>,
    default_queues: Option<String>,
    maximum_queues: Option<String>,
    maximum_queues_per_interface: Option<String>,
    interface_types: Vec<String>,
}

/// Every network card the one reported instance type of `body` carries, in the order it reported
/// them.
fn reported_cards(case: &str, body: &str) -> Vec<ReportedCard> {
    let parsed = super::wire::document(case, body);
    let network_info = parsed
        .descendants()
        .find(|node| node.is_element() && super::wire::child(*node, "networkCards").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no network cards reported in {body}"));
    super::wire::set_items(network_info, "networkCards")
        .into_iter()
        .map(|item| ReportedCard {
            index: super::wire::child_text(item, "networkCardIndex"),
            performance: super::wire::child_text(item, "networkPerformance"),
            interfaces: super::wire::child_text(item, "maximumNetworkInterfaces"),
            additional_interfaces: super::wire::child_text(
                item,
                "additionalFlexibleNetworkInterfaces",
            ),
            baseline_gbps: super::wire::child_text(item, "baselineBandwidthInGbps"),
            peak_gbps: super::wire::child_text(item, "peakBandwidthInGbps"),
            default_queues: super::wire::child_text(item, "defaultEnaQueueCountPerInterface"),
            maximum_queues: super::wire::child_text(item, "maximumEnaQueueCount"),
            maximum_queues_per_interface: super::wire::child_text(
                item,
                "maximumEnaQueueCountPerInterface",
            ),
            interface_types: super::wire::child(item, "interfaceTypeSet")
                .map(|set| {
                    set.children()
                        .filter(roxmltree::Node::is_element)
                        .map(|entry| entry.text().unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

/// One row of the card table: the cards AWS publishes for one instance type.
struct CardRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkInfo$MaximumNetworkCards`: how many cards the instance carries.
    cards: usize,
    /// What the card at `card_index` publishes: its column, the interfaces it takes, the
    /// interfaces it takes beyond them, the rate it sustains and the one it reaches, the queues
    /// one interface is given, the queues the card holds, the most one interface may be given,
    /// and the kinds of adapter an interface of it may be.
    card_index: usize,
    performance: &'static str,
    interfaces: &'static str,
    additional_interfaces: Option<&'static str>,
    baseline_gbps: f64,
    peak_gbps: f64,
    default_queues: &'static str,
    maximum_queues: Option<&'static str>,
    maximum_queues_per_interface: Option<&'static str>,
    interface_types: &'static [&'static str],
}

/// Rule: a card serves the rate and the queue budget of the hardware it IS.
#[tokio::test]
async fn a_card_serves_the_published_rate_and_queue_budget_of_its_own_hardware() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [CardRow; 8] = [
        CardRow {
            case: "the narrowest size of the newest Graviton storage memory ladder",
            instance_type: "r9gd.medium",
            cards: 1,
            card_index: 0,
            performance: "Up to 15 Gigabit",
            interfaces: "2",
            additional_interfaces: Some("0"),
            baseline_gbps: 0.55,
            peak_gbps: 15.0,
            // Two interfaces of the ONE queue a one-vCPU guest's adapter hands each of them.
            default_queues: "1",
            maximum_queues: Some("2"),
            maximum_queues_per_interface: Some("1"),
            interface_types: &["interface"],
        },
        CardRow {
            case: "a bursting middle size of that ladder",
            instance_type: "r9gd.2xlarge",
            cards: 1,
            card_index: 0,
            performance: "Up to 17 Gigabit",
            interfaces: "4",
            additional_interfaces: Some("0"),
            baseline_gbps: 4.25,
            peak_gbps: 17.0,
            default_queues: "8",
            maximum_queues: Some("32"),
            maximum_queues_per_interface: Some("8"),
            interface_types: &["interface"],
        },
        CardRow {
            case: "the size of that ladder that holds a third of its host",
            instance_type: "r9gd.16xlarge",
            cards: 1,
            card_index: 0,
            performance: "34 Gigabit",
            interfaces: "16",
            additional_interfaces: Some("0"),
            baseline_gbps: 34.0,
            peak_gbps: 34.0,
            default_queues: "16",
            maximum_queues: Some("256"),
            maximum_queues_per_interface: Some("64"),
            interface_types: &["interface"],
        },
        CardRow {
            case: "a bursting size of the Graviton3 memory ladder, which publishes no queue \
                   ceiling at all",
            instance_type: "r7g.2xlarge",
            cards: 1,
            card_index: 0,
            performance: "Up to 15 Gigabit",
            interfaces: "4",
            additional_interfaces: None,
            baseline_gbps: 3.75,
            peak_gbps: 15.0,
            default_queues: "8",
            maximum_queues: None,
            maximum_queues_per_interface: None,
            interface_types: &["interface"],
        },
        CardRow {
            case: "the size of that ladder whose sustained share is a finer fraction",
            instance_type: "r7gd.xlarge",
            cards: 1,
            card_index: 0,
            performance: "Up to 12.5 Gigabit",
            interfaces: "4",
            additional_interfaces: None,
            baseline_gbps: 1.876,
            peak_gbps: 12.5,
            default_queues: "4",
            maximum_queues: None,
            maximum_queues_per_interface: None,
            interface_types: &["interface"],
        },
        CardRow {
            case: "one of the thirty-two cards of a Hopper accelerated instance, which carries \
                   its own rate and not the instance's total",
            instance_type: "p5.48xlarge",
            cards: 32,
            card_index: 7,
            performance: "100 Gigabit",
            interfaces: "2",
            additional_interfaces: None,
            baseline_gbps: 100.0,
            peak_gbps: 100.0,
            default_queues: "32",
            maximum_queues: None,
            maximum_queues_per_interface: None,
            interface_types: &["interface", "efa", "efa-only"],
        },
        CardRow {
            case: "the DEFAULT card of a Blackwell accelerated instance, which carries the \
                   ordinary interface traffic and takes no adapter",
            instance_type: "p6-b300.48xlarge",
            cards: 17,
            card_index: 0,
            performance: "400 Gigabit",
            interfaces: "4",
            additional_interfaces: None,
            baseline_gbps: 350.0,
            peak_gbps: 400.0,
            default_queues: "32",
            maximum_queues: None,
            maximum_queues_per_interface: None,
            interface_types: &["interface"],
        },
        CardRow {
            case: "one of the sixteen adapter cards beside it, which sustains the whole rate of \
                   the card",
            instance_type: "p6-b300.48xlarge",
            cards: 17,
            card_index: 16,
            performance: "400 Gigabit",
            interfaces: "4",
            additional_interfaces: None,
            baseline_gbps: 400.0,
            peak_gbps: 400.0,
            default_queues: "32",
            maximum_queues: None,
            maximum_queues_per_interface: None,
            interface_types: &["interface", "efa", "efa-only"],
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let reported = reported_cards(case, &body);
        assert_eq!(
            reported.len(),
            row.cards,
            "case {case:?}: expected {} to report {} network card(s), got {}",
            row.instance_type,
            row.cards,
            reported.len()
        );
        let count = instance_type_member_number(
            case,
            &body,
            &["networkInfo", "maximumNetworkCards"],
        );
        assert!(
            (count - row.cards as f64).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected {} to publish maximumNetworkCards {}, got {count}",
            row.instance_type,
            row.cards
        );
        let expected = ReportedCard {
            index: Some(row.card_index.to_string()),
            performance: Some(row.performance.to_string()),
            interfaces: Some(row.interfaces.to_string()),
            additional_interfaces: row.additional_interfaces.map(str::to_string),
            baseline_gbps: Some(format_gbps(row.baseline_gbps)),
            peak_gbps: Some(format_gbps(row.peak_gbps)),
            default_queues: Some(row.default_queues.to_string()),
            maximum_queues: row.maximum_queues.map(str::to_string),
            maximum_queues_per_interface: row.maximum_queues_per_interface.map(str::to_string),
            interface_types: row
                .interface_types
                .iter()
                .map(|kind| (*kind).to_string())
                .collect(),
        };
        let actual = &reported[row.card_index];
        assert_eq!(
            actual, &expected,
            "case {case:?}: expected card {} of {} to report {expected:?}, got {actual:?}",
            row.card_index, row.instance_type
        );
    }
}

/// A published Gbps figure as the wire carries it: the service writes a double with its fraction,
/// so a whole number of Gbps reaches the caller as `100.0` rather than `100`.
fn format_gbps(gbps: f64) -> String {
    let text = format!("{gbps}");
    if text.contains('.') {
        text
    } else {
        format!("{text}.0")
    }
}

/// Rule: the core counts a type publishes are the ones published for THAT type at its width —
/// the counts its hardware is offered with, which two types sharing one processor need not share.
#[tokio::test]
async fn published_core_counts_are_the_ones_the_processor_offers() {
    let (router, _engine) = ec2_query::emulator();
    // (the case, the type, the counts its processor publishes at that width)
    let rows: [(&str, &str, Vec<i64>); 6] = [
        (
            "a burstable size holding a single core, which takes it or none",
            "t3.nano",
            vec![1],
        ),
        (
            "a burstable size holding one pair of cores",
            "t3.xlarge",
            vec![2],
        ),
        (
            "the widest burstable size, which enables its cores a pair at a time",
            "t3.2xlarge",
            vec![2, 4],
        ),
        (
            "a narrow Graviton size, whose cores are enabled one by one",
            "r7g.xlarge",
            (1..=4).collect(),
        ),
        (
            "a wide size of the newest Graviton hardware, whose published list starts at two \
             pairs",
            "r9gd.16xlarge",
            (2..=32).map(|pair| pair * 2).collect(),
        ),
        (
            "an accelerated size holding every core of both of its host's processors, whose own \
             published column steps in twelfths of them",
            "p5.48xlarge",
            vec![12, 24, 36, 48, 60, 72, 84, 96],
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported: Vec<i64> =
            reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
                .into_iter()
                .map(|count| {
                    count.parse().unwrap_or_else(|_| {
                        panic!("case {case:?}: a core count must be a number, got {count:?}")
                    })
                })
                .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {reported:?}"
        );
    }
}

/// The invariant behind the rows: the figures are the HOST's, so two families carved out of ONE
/// host publish the same card at the same size.
///
/// Each pair is one size of a family and the same size of its sibling on that host — the compute
/// optimized family and the memory optimized one, which differ in the memory they are offered per
/// vCPU and in nothing their network card reports.
#[tokio::test]
async fn two_families_on_one_host_publish_one_card_row() {
    let (router, _engine) = ec2_query::emulator();
    // (the case, one family's size, its sibling's)
    let pairs: [(&str, &str, &str); 6] = [
        (
            "the narrowest size of the newest Graviton storage host",
            "c9gd.medium",
            "r9gd.medium",
        ),
        (
            "a bursting middle size of it",
            "c9gd.2xlarge",
            "r9gd.2xlarge",
        ),
        (
            "the size that holds a third of it",
            "c9gd.16xlarge",
            "r9gd.16xlarge",
        ),
        (
            "the size that holds the whole of it",
            "c9gd.48xlarge",
            "r9gd.48xlarge",
        ),
        (
            "a narrow size of the Graviton3 storage host",
            "c7gd.xlarge",
            "r7gd.xlarge",
        ),
        (
            "a bursting size of that host",
            "c7gd.2xlarge",
            "r7gd.2xlarge",
        ),
    ];

    for (case, compute, memory) in pairs {
        let compute_body = described_instance_type(case, &router, REGION, compute).await;
        let memory_body = described_instance_type(case, &router, REGION, memory).await;
        let compute_cards = reported_cards(case, &compute_body);
        let memory_cards = reported_cards(case, &memory_body);
        assert_eq!(
            memory_cards, compute_cards,
            "case {case:?}: {memory} and {compute} sit on one host, so {memory} must report the \
             cards {compute} does, got {memory_cards:?} against {compute_cards:?}"
        );
        for member in ["networkPerformance", "maximumNetworkCards"] {
            let compute_member =
                reported_instance_type_member(case, &compute_body, &["networkInfo", member]);
            let memory_member =
                reported_instance_type_member(case, &memory_body, &["networkInfo", member]);
            assert_eq!(
                memory_member, compute_member,
                "case {case:?}: expected {memory} to publish the {member} of {compute}, \
                 {compute_member:?}, got {memory_member:?}"
            );
        }
    }
}
