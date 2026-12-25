// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for an ACCELERATED instance type: its accelerator
//! inventory, and the figures each of its network cards publishes.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness.
//!
//! The rules under test:
//!
//! 1. A type AWS publishes accelerators for reports that inventory — the devices, the device's
//!    name, maker and memory, the fraction of a device each one is and the workloads it is
//!    published for — and the total accelerator memory of the devices it holds. A type whose
//!    accelerators are not GPUs reports its own kind of inventory and no `gpuInfo` at all.
//! 2. A network card reports what THAT CARD publishes — the bandwidth it carries, the text of
//!    that bandwidth and the interfaces attached to it — rather than the instance's own column,
//!    which on a multi-card type names what its cards are given together; the interfaces of the
//!    cards add up to the instance's published total.
//!
//! The rows differ along what those rules generalise over: the accelerator (two generations of
//! one NVIDIA device with different memory apiece, a later one, and an AWS Neuron device that is
//! no GPU), the number of cards a type carries (one, four, eight and thirty-two), the rate one
//! card carries (100 and 200 Gigabit) and the interfaces one card takes (two, four, five and
//! fifteen).

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, reported_instance_type_list,
    reported_instance_type_member, reported_network_cards, required_instance_type_member,
};

/// The Region the catalog is read for; it is the same in each.
const REGION: &str = "us-east-1";

/// How close two bandwidth figures must be to count as the same published figure.
const BANDWIDTH_TOLERANCE: f64 = 0.001;

/// What one instance type publishes about its network cards.
#[derive(Debug, Clone, Copy)]
struct CardRow {
    /// `p4d.24xlarge` and the like.
    instance_type: &'static str,
    /// How many network cards the type carries (`NetworkInfo$MaximumNetworkCards`).
    cards: usize,
    /// The instance's own column (`NetworkInfo$NetworkPerformance`).
    instance_performance: &'static str,
    /// The column ONE of its cards publishes (`NetworkCardInfo$NetworkPerformance`).
    card_performance: &'static str,
    /// The bandwidth that card carries, in Gbps, sustained and reached alike.
    card_gbps: f64,
    /// The interfaces attached to ONE card (`NetworkCardInfo$MaximumNetworkInterfaces`).
    interfaces_per_card: i64,
    /// The interfaces the whole instance can attach (`NetworkInfo$MaximumNetworkInterfaces`).
    instance_interfaces: i64,
    /// The ENA queues each of those interfaces is given by default.
    queues: i64,
}

/// The published card rows, one per instance type.
///
/// The figures are the per-type columns of each family's own specification page and of the
/// "IP addresses per network interface per instance type" table, read here through the catalog
/// `crate::state::instance_type_info` projects.
fn card_rows() -> Vec<CardRow> {
    vec![
        // The Ampere accelerated family: four cards of a hundred Gigabit apiece, fifteen
        // interfaces on each.
        CardRow {
            instance_type: "p4d.24xlarge",
            cards: 4,
            instance_performance: "400 Gigabit",
            card_performance: "100 Gigabit",
            card_gbps: 100.0,
            interfaces_per_card: 15,
            instance_interfaces: 60,
            queues: 32,
        },
        CardRow {
            instance_type: "p4de.24xlarge",
            cards: 4,
            instance_performance: "400 Gigabit",
            card_performance: "100 Gigabit",
            card_gbps: 100.0,
            interfaces_per_card: 15,
            instance_interfaces: 60,
            queues: 32,
        },
        // The Hopper family's whole-host size: thirty-two cards of the same hundred Gigabit,
        // two interfaces each.
        CardRow {
            instance_type: "p5.48xlarge",
            cards: 32,
            instance_performance: "3200 Gigabit",
            card_performance: "100 Gigabit",
            card_gbps: 100.0,
            interfaces_per_card: 2,
            instance_interfaces: 64,
            queues: 32,
        },
        // And the quarter-size rung of that family, whose ONE card carries the whole instance's
        // figure and whose interfaces are given half the queues of a whole card.
        CardRow {
            instance_type: "p5.4xlarge",
            cards: 1,
            instance_performance: "100 Gigabit",
            card_performance: "100 Gigabit",
            card_gbps: 100.0,
            interfaces_per_card: 4,
            instance_interfaces: 4,
            queues: 16,
        },
        // The first Blackwell type: eight cards of two hundred Gigabit, four interfaces each.
        CardRow {
            instance_type: "p6-b200.48xlarge",
            cards: 8,
            instance_performance: "3200 Gigabit",
            card_performance: "200 Gigabit",
            card_gbps: 200.0,
            interfaces_per_card: 4,
            instance_interfaces: 32,
            queues: 32,
        },
        // The first generation Trainium host: eight cards of a hundred Gigabit, five interfaces
        // each — the same card count as the row above at half its rate.
        CardRow {
            instance_type: "trn1.32xlarge",
            cards: 8,
            instance_performance: "800 Gigabit",
            card_performance: "100 Gigabit",
            card_gbps: 100.0,
            interfaces_per_card: 5,
            instance_interfaces: 40,
            queues: 32,
        },
    ]
}

/// One member of one card, as a number.
fn card_number(case: &str, card: &std::collections::BTreeMap<String, String>, member: &str) -> f64 {
    let text = card
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: the card reports no {member}, got {card:?}"));
    text.parse()
        .unwrap_or_else(|_| panic!("case {case:?}: {member} is a number, got {text:?}"))
}

/// The same member read as a whole number.
fn card_count(case: &str, card: &std::collections::BTreeMap<String, String>, member: &str) -> i64 {
    let text = card
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: the card reports no {member}, got {card:?}"));
    text.parse()
        .unwrap_or_else(|_| panic!("case {case:?}: {member} is a count, got {text:?}"))
}

/// Rule 2: every card of a type serves the figures published for that card, and the instance
/// serves its own column beside them.
#[tokio::test]
async fn every_card_serves_the_figures_published_for_that_card() {
    let (router, _engine) = ec2_query::emulator();

    for row in card_rows() {
        let case = row.instance_type;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let cards = reported_network_cards(case, &body);
        assert_eq!(
            cards.len(),
            row.cards,
            "case {case:?}: expected {} network cards, got {}",
            row.cards,
            cards.len()
        );

        let mut interfaces = 0;
        for (index, card) in cards.iter().enumerate() {
            for member in ["baselineBandwidthInGbps", "peakBandwidthInGbps"] {
                let actual = card_number(case, card, member);
                assert!(
                    (actual - row.card_gbps).abs() < BANDWIDTH_TOLERANCE,
                    "case {case:?}: expected card {index} to report {member} {}, got {actual}",
                    row.card_gbps
                );
            }
            let performance = card
                .get("networkPerformance")
                .map(String::as_str)
                .unwrap_or_default();
            assert_eq!(
                performance, row.card_performance,
                "case {case:?}: expected card {index} to report networkPerformance {:?}, got \
                 {performance:?}",
                row.card_performance
            );
            let queues = card_count(case, card, "defaultEnaQueueCountPerInterface");
            assert_eq!(
                queues, row.queues,
                "case {case:?}: expected card {index} to report \
                 defaultEnaQueueCountPerInterface {}, got {queues}",
                row.queues
            );
            let per_card = card_count(case, card, "maximumNetworkInterfaces");
            assert_eq!(
                per_card, row.interfaces_per_card,
                "case {case:?}: expected card {index} to report maximumNetworkInterfaces {}, got \
                 {per_card}",
                row.interfaces_per_card
            );
            interfaces += per_card;
        }

        let reported = required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, row.instance_performance,
            "case {case:?}: expected the instance's networkPerformance {:?}, got {reported:?}",
            row.instance_performance
        );
        let total = instance_type_member_number(
            case,
            &body,
            &["networkInfo", "maximumNetworkInterfaces"],
        ) as i64;
        assert_eq!(
            total, row.instance_interfaces,
            "case {case:?}: expected maximumNetworkInterfaces {}, got {total}",
            row.instance_interfaces
        );
        assert_eq!(
            interfaces, total,
            "case {case:?}: an interface is attached to one card, so the cards' counts must add \
             up to the instance's {total}, got {interfaces}"
        );
    }
}

/// Rule 2, the sharp edge: a card's column is the CARD's figure, not the instance's aggregate,
/// and two types that carry the same number of cards need not carry the same rate on them.
#[tokio::test]
async fn a_card_column_is_not_the_instance_aggregate() {
    let (router, _engine) = ec2_query::emulator();

    for row in card_rows().into_iter().filter(|row| row.cards > 1) {
        let case = row.instance_type;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let instance =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        let card = reported_network_cards(case, &body)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: no network card reported"));
        let reported = card
            .get("networkPerformance")
            .cloned()
            .unwrap_or_default();
        assert_ne!(
            reported, instance,
            "case {case:?}: a multi-card type's card column names that card's own rate, not the \
             instance's {instance:?}"
        );
    }

    // Two eight-card types whose cards carry different rates: the card's rate is a fact of the
    // type rather than of how many cards it has.
    let case = "two eight-card types beside each other";
    let left = described_instance_type(case, &router, REGION, "trn1.32xlarge").await;
    let right = described_instance_type(case, &router, REGION, "p6-b200.48xlarge").await;
    let rate = |body: &str| {
        let card = reported_network_cards(case, body)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: no network card reported"));
        card_number(case, &card, "baselineBandwidthInGbps")
    };
    let (left_gbps, right_gbps) = (rate(&left), rate(&right));
    assert!(
        (left_gbps - right_gbps).abs() > BANDWIDTH_TOLERANCE,
        "case {case:?}: two types of eight cards publish their own card rates, got {left_gbps} \
         for both"
    );
}

/// What one accelerated type publishes about its GPU accelerators.
#[derive(Debug, Clone, Copy)]
struct GpuRow {
    instance_type: &'static str,
    /// `GpuDeviceInfo$Name` and `$Manufacturer`.
    name: &'static str,
    manufacturer: &'static str,
    /// How many whole devices it holds (`$Count`), and the devices it is presented
    /// (`$LogicalGpuCount`).
    count: &'static str,
    logical_count: &'static str,
    /// The memory of ONE device, in MiB, and of the devices it holds together.
    memory_mib_each: &'static str,
    total_memory_mib: &'static str,
    /// The fraction of a full device each one is (`$GpuPartitionSize`).
    partition_size: &'static str,
    /// The workloads the device is published for (`$Workloads`).
    workloads: &'static [&'static str],
}

/// Rule 1: an accelerated type serves the accelerator inventory published for it.
///
/// The rows span the class: one device in two memory sizes on two types of one family, a later
/// device of another, and one size that holds a single accelerator rather than the host's whole
/// set.
#[tokio::test]
async fn an_accelerated_type_serves_its_published_accelerators() {
    let (router, _engine) = ec2_query::emulator();
    let rows = [
        GpuRow {
            instance_type: "p4d.24xlarge",
            name: "A100",
            manufacturer: "NVIDIA",
            count: "8",
            logical_count: "8",
            memory_mib_each: "40960",
            total_memory_mib: "327680",
            partition_size: "1.0",
            workloads: &["ml-ai"],
        },
        // The same accelerator with twice the memory apiece, which is what the `e` names.
        GpuRow {
            instance_type: "p4de.24xlarge",
            name: "A100",
            manufacturer: "NVIDIA",
            count: "8",
            logical_count: "8",
            memory_mib_each: "81920",
            total_memory_mib: "655360",
            partition_size: "1.0",
            workloads: &["ml-ai"],
        },
        GpuRow {
            instance_type: "p5.48xlarge",
            name: "H100",
            manufacturer: "NVIDIA",
            count: "8",
            logical_count: "8",
            memory_mib_each: "81920",
            total_memory_mib: "655360",
            partition_size: "1.0",
            workloads: &["ml-ai"],
        },
        // The size of that family that holds ONE of those devices rather than the host's eight.
        GpuRow {
            instance_type: "p5.4xlarge",
            name: "H100",
            manufacturer: "NVIDIA",
            count: "1",
            logical_count: "1",
            memory_mib_each: "81920",
            total_memory_mib: "81920",
            partition_size: "1.0",
            workloads: &["ml-ai"],
        },
        GpuRow {
            instance_type: "p6-b200.48xlarge",
            name: "B200",
            manufacturer: "NVIDIA",
            count: "8",
            logical_count: "8",
            memory_mib_each: "183359",
            total_memory_mib: "1466872",
            partition_size: "1.0",
            workloads: &["ml-ai"],
        },
    ];

    for row in rows {
        let case = row.instance_type;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        for (member, expected) in [
            ("name", row.name),
            ("manufacturer", row.manufacturer),
            ("count", row.count),
            ("logicalGpuCount", row.logical_count),
            ("gpuPartitionSize", row.partition_size),
        ] {
            let path = ["gpuInfo", "gpus", "item", member];
            let actual = reported_instance_type_member(case, &body, &path);
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected the accelerator's {member} {expected:?}, got {actual:?}"
            );
        }
        let path = ["gpuInfo", "gpus", "item", "memoryInfo", "sizeInMiB"];
        let actual = reported_instance_type_member(case, &body, &path);
        assert_eq!(
            actual.as_deref(),
            Some(row.memory_mib_each),
            "case {case:?}: expected each accelerator to report {} MiB, got {actual:?}",
            row.memory_mib_each
        );
        let path = ["gpuInfo", "totalGpuMemoryInMiB"];
        let actual = reported_instance_type_member(case, &body, &path);
        assert_eq!(
            actual.as_deref(),
            Some(row.total_memory_mib),
            "case {case:?}: expected totalGpuMemoryInMiB {}, got {actual:?}",
            row.total_memory_mib
        );
        let path = ["gpuInfo", "gpus", "item", "workloadSet"];
        let workloads = reported_instance_type_list(case, &body, &path);
        assert_eq!(
            workloads, row.workloads,
            "case {case:?}: expected the workloads {:?}, got {workloads:?}",
            row.workloads
        );
    }
}

/// Rule 1, the other half: a type whose accelerators are NOT GPUs publishes its own inventory
/// of them and no `gpuInfo` at all, so a client reading `gpuInfo` is not told a Neuron device is
/// a GPU.
#[tokio::test]
async fn a_neuron_accelerated_type_publishes_no_gpu_inventory() {
    let (router, _engine) = ec2_query::emulator();
    let case = "trn1.32xlarge";
    let body = described_instance_type(case, &router, REGION, case).await;
    let gpus = reported_instance_type_member(case, &body, &["gpuInfo", "totalGpuMemoryInMiB"]);
    assert_eq!(
        gpus, None,
        "case {case:?}: a Neuron accelerated type publishes no gpuInfo, got {gpus:?}"
    );
    for (member, expected) in [("name", "Trainium"), ("count", "16")] {
        let path = ["neuronInfo", "neuronDevices", "item", member];
        let actual = reported_instance_type_member(case, &body, &path);
        assert_eq!(
            actual.as_deref(),
            Some(expected),
            "case {case:?}: expected the Neuron device's {member} {expected:?}, got {actual:?}"
        );
    }
}

/// Rule 3, which the rows above share: the core counts a type can be configured with
/// (`VCpuInfo$ValidCores`) are the column published for THAT TYPE, not one its processor or its
/// width gives — two 96-core types on one processor publish different lists, and a type whose
/// cores are taken two at a time publishes the even counts of its own ladder.
#[tokio::test]
async fn valid_cores_are_the_column_published_for_the_type() {
    let (router, _engine) = ec2_query::emulator();
    // The accelerated family's whole-host size takes its cores a twelfth of the host at a time;
    // the general purpose family on the SAME 96-core processor publishes its own column; and the
    // earlier accelerated host's 48 cores are taken two at a time from a quarter of them.
    let p4d_cores: Vec<String> = (4..=48).step_by(2).map(|count| count.to_string()).collect();
    let rows: [(&str, Vec<String>); 3] = [
        (
            "p5.48xlarge",
            ["12", "24", "36", "48", "60", "72", "84", "96"]
                .iter()
                .map(|count| (*count).to_string())
                .collect(),
        ),
        (
            "m6a.48xlarge",
            ["8", "12", "16", "20", "24", "28", "32", "64", "96"]
                .iter()
                .map(|count| (*count).to_string())
                .collect(),
        ),
        ("p4d.24xlarge", p4d_cores),
    ];

    for (instance_type, expected) in rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected validCores {expected:?}, got {reported:?}"
        );
    }
}
