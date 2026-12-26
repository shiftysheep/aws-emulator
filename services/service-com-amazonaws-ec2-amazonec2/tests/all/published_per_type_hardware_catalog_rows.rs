// SPDX-License-Identifier: CC0-1.0

//! The hardware facts a `DescribeInstanceTypes` row carries, driven over the wire this service
//! speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML;
//! README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: every hardware member of a row — the core counts the type can be
//! configured with (`VCpuInfo$ValidCores`), the ENA queues one of its cards holds and hands an
//! interface (`NetworkCardInfo$MaximumEnaQueueCount` /
//! `$DefaultEnaQueueCountPerInterface`), its EBS-optimized figures and volume limit, its local
//! devices and its accelerators (`InstanceTypeInfo$GpuInfo`) — is the figure AWS publishes for
//! THAT instance type, looked up per type. None of them is a function of the size token in the
//! name, of the vCPUs that token gives, or of one answer for a whole hardware generation.
//!
//! The tables below span what the rule generalises over: four hosts (the eighth generation
//! Intel block storage optimized and NVMe compute ones, the seventh generation Intel storage
//! one, and an accelerated host), the whole width of a ladder from the two-vCPU size to the one
//! that holds a whole host, sizes that carry one network card beside sizes that carry one per
//! processor socket, a virtualized size beside the bare metal size of the same width, and two
//! families meeting at ONE size with different figures — so no single row can be read as the
//! specification.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    described_instance_type, instance_type_member_number, reported_instance_type_list,
    reported_instance_type_member, reported_network_cards, required,
    required_instance_type_member,
};

/// The Region every call here is signed for; the catalog is the same in each.
const REGION: &str = "us-east-1";

/// How close two reported figures must be to count as the same published figure.
const FIGURE_TOLERANCE: f64 = 0.001;

/// The core counts `instance_type` reports (`VCpuInfo$ValidCores`), in the order it reports
/// them.
async fn reported_valid_cores(router: &MultiServiceRouter, instance_type: &str) -> Vec<i64> {
    let case = instance_type;
    let body = described_instance_type(case, router, REGION, instance_type).await;
    reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
        .iter()
        .map(|cores| {
            cores
                .parse()
                .unwrap_or_else(|_| panic!("case {case:?}: a core count, got {cores:?}"))
        })
        .collect()
}

/// Rule: `ValidCores` is the LIST of core counts AWS publishes for the type — the multiples of
/// the group its hardware enables cores in, from twice that group up, where the group is the
/// type's own and not its size's.
#[tokio::test]
async fn valid_cores_are_the_counts_published_for_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the eighth generation Intel block storage optimized ladder, whose group grows with
    // the width — every count on a size that shares the host narrowly, pairs from the
    // `24xlarge`, threes on the size that holds half the host and sixes on the one whose cores
    // sit on both processor sockets; the NVMe compute family on the SAME processor, which
    // publishes that same ladder; and the seventh generation Intel storage family, whose whole
    // host publishes PAIRS at the width where the eighth generation publishes threes.
    let rows: [(&str, Vec<i64>); 8] = [
        ("c8ib.12xlarge", (1..=24).collect()),
        ("c8ib.24xlarge", (2..=24).map(|group| group * 2).collect()),
        ("c8ib.48xlarge", (2..=32).map(|group| group * 3).collect()),
        ("c8ib.96xlarge", (2..=32).map(|group| group * 6).collect()),
        ("c8id.24xlarge", (2..=24).map(|group| group * 2).collect()),
        ("c8id.96xlarge", (2..=32).map(|group| group * 6).collect()),
        ("c8id.metal-48xl", (2..=32).map(|group| group * 3).collect()),
        ("i7i.48xlarge", (2..=48).map(|pair| pair * 2).collect()),
    ];

    for (instance_type, expected) in rows {
        let case = instance_type;
        let reported = reported_valid_cores(&router, instance_type).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected validCores {expected:?}, got {reported:?}"
        );
        // The invariants every published list holds, whatever its group: it is a LIST rather
        // than the single count a scalar reading would report, it rises, and no count in it is
        // above the cores the type runs with.
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let cores = instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]) as i64;
        assert!(
            reported.len() > 1 && reported.windows(2).all(|pair| pair[0] < pair[1]),
            "case {case:?}: expected a rising list of counts, got {reported:?}"
        );
        assert!(
            reported.iter().all(|count| (1..=cores).contains(count)),
            "case {case:?}: expected every count within 1..={cores}, got {reported:?}"
        );
    }
}

/// Rule, the sharp edge of the same member: two families whose sizes carry the SAME vCPUs and
/// the same cores publish different lists, so the list cannot be a function of the size.
#[tokio::test]
async fn two_hosts_of_one_width_publish_different_core_counts() {
    let (router, _engine) = super::ec2_query::emulator();

    for (left, right) in [
        // 192 vCPUs and 96 cores each: the eighth generation block storage optimized host
        // publishes its counts in threes, the seventh generation storage one in pairs.
        ("c8ib.48xlarge", "i7i.48xlarge"),
        // And 96 vCPUs each: pairs on the eighth generation host, every count on the seventh.
        ("c8id.24xlarge", "i7i.24xlarge"),
    ] {
        let case = format!("{left} beside {right}");
        let left_cores = reported_valid_cores(&router, left).await;
        let right_cores = reported_valid_cores(&router, right).await;
        assert_eq!(
            left_cores.last(),
            right_cores.last(),
            "case {case:?}: both rows must hold the same cores, got {left_cores:?} beside \
             {right_cores:?}"
        );
        assert_ne!(
            left_cores, right_cores,
            "case {case:?}: two hosts of one width publish different core counts"
        );
    }
}

/// Rule: `MaximumEnaQueueCount` is a fact of a CARD — the queues of the adapter that card is —
/// so a type whose host carries one card per processor socket reports the same figure on each
/// of them as the single-card size of half that host does, rather than twice it.
#[tokio::test]
async fn one_card_holds_the_queues_of_the_adapter_it_is() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the size that holds HALF the block storage optimized host on its one card, the size
    // that holds all of it on one card per socket, and the compute optimized family on the same
    // generation whose whole host is ONE card — where the whole adapter's count is what that
    // single card holds.
    let rows: [(&str, usize, i64); 3] = [
        ("c8ib.48xlarge", 1, 768),
        ("c8ib.96xlarge", 2, 768),
        ("c8i.96xlarge", 1, 1_536),
    ];

    for (instance_type, cards, per_card) in rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_network_cards(case, &body);
        assert_eq!(
            reported.len(),
            cards,
            "case {case:?}: expected {cards} network card(s), got {}",
            reported.len()
        );
        for card in &reported {
            let queues = card.get("maximumEnaQueueCount").cloned();
            assert_eq!(
                queues,
                Some(per_card.to_string()),
                "case {case:?}: expected maximumEnaQueueCount {per_card} on every card, got \
                 {queues:?}"
            );
        }
    }
}

/// Rule: `DefaultEnaQueueCountPerInterface` is the published count of the type's adapter — a
/// per-vCPU ladder on one host, one flat count on another — never a single figure for a whole
/// family or generation.
#[tokio::test]
async fn default_ena_queues_per_interface_are_published_per_type() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the seventh generation Intel storage ladder, whose interfaces are given a queue per
    // vCPU up to the eight its adapter hands out and the whole adapter's sixteen on the sizes
    // whose guest holds it — the bare metal size of HALF the host being given the eight its
    // vCPUs come to, not the whole count — beside the first inference family, which publishes
    // ONE count at every size of a ladder running from four vCPUs to ninety-six.
    let rows: [(&str, i64); 11] = [
        ("i7i.large", 2),
        ("i7i.xlarge", 4),
        ("i7i.2xlarge", 8),
        ("i7i.16xlarge", 8),
        ("i7i.metal-24xl", 8),
        ("i7i.48xlarge", 16),
        ("i7i.metal-48xl", 16),
        ("inf1.xlarge", 32),
        ("inf1.2xlarge", 32),
        ("inf1.6xlarge", 32),
        ("inf1.24xlarge", 32),
    ];

    for (instance_type, queues) in rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for card in reported_network_cards(case, &body) {
            let reported = card.get("defaultEnaQueueCountPerInterface").cloned();
            assert_eq!(
                reported,
                Some(queues.to_string()),
                "case {case:?}: expected defaultEnaQueueCountPerInterface {queues}, got \
                 {reported:?}"
            );
        }
    }
}

/// Rule: the EBS and network figures of a row are the type's own published ones — two sizes of
/// one family publish the same sustained bandwidth where the published table gives them one
/// figure, and differ in the IOPS beside it where the table does.
#[tokio::test]
async fn published_ebs_and_card_figures_are_the_rows_own() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the two narrowest sizes of the first inference family — one is twice the other's
    // width and both sustain 5 Gigabit under the 25 their column names, while the narrower
    // publishes 4,000 sustained IOPS against the other's 6,000 at the same bandwidth.
    let rows: [(&str, f64, f64, f64); 2] = [
        ("inf1.xlarge", 5.0, 25.0, 4_000.0),
        ("inf1.2xlarge", 5.0, 25.0, 6_000.0),
    ];

    for (instance_type, baseline_gbps, peak_gbps, baseline_iops) in rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [
            ("baselineBandwidthInGbps", baseline_gbps),
            ("peakBandwidthInGbps", peak_gbps),
        ] {
            let path = ["networkInfo", "networkCards", "item", member];
            let reported = instance_type_member_number(case, &body, &path);
            assert!(
                (reported - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected the card's {member} {expected}, got {reported}"
            );
        }
        let path = ["ebsInfo", "ebsOptimizedInfo", "baselineIops"];
        let reported = instance_type_member_number(case, &body, &path);
        assert!(
            (reported - baseline_iops).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected baselineIops {baseline_iops}, got {reported}"
        );
    }
}

/// Rule: `MaximumEbsAttachments` is the limit published for the type, so two bare metal sizes —
/// each of its own host's width — report their
/// own hosts' figures rather than one count derived from their width.
#[tokio::test]
async fn attachment_limits_are_published_per_type() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the bare metal size of half an eighth generation Intel NVMe compute host, whose
    // volumes are attached to EBS hardware of the type's own as its virtualized siblings' are,
    // the bare metal size of half a seventh generation Intel storage one, which shares its
    // host's one pool between volumes, interfaces and devices, and the virtualized size of
    // that first host's same width.
    let rows: [(&str, i64, &str); 3] = [
        ("c8id.metal-48xl", 64, "dedicated"),
        ("i7i.metal-24xl", 39, "shared"),
        ("c8id.48xlarge", 128, "dedicated"),
    ];

    for (instance_type, attachments, limit_type) in rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let ebs_info = required(case, &body, "ebsInfo");
        let reported = required(case, &ebs_info, "maximumEbsAttachments");
        assert_eq!(
            reported,
            attachments.to_string(),
            "case {case:?}: expected maximumEbsAttachments {attachments}, got {reported:?}"
        );
        let reported = required(case, &ebs_info, "attachmentLimitType");
        assert_eq!(
            reported, limit_type,
            "case {case:?}: expected attachmentLimitType {limit_type:?}, got {reported:?}"
        );
    }
}

/// Rule, for a row whose hardware NO reading of the name yields: an accelerated type reports the
/// accelerators it carries (`InstanceTypeInfo$GpuInfo`, a modelled member an accelerated row
/// must not leave absent), the EBS hardware, the local devices and the network cards its own
/// specification publishes.
#[tokio::test]
async fn an_accelerated_row_reports_its_published_accelerators_and_hardware() {
    let (router, _engine) = super::ec2_query::emulator();

    // The Hopper generation's network-uplifted size: eight accelerators of 141 GiB, 2 TiB of
    // system memory, eight local 3,800 GB devices, 100,000 Mbps and 400,000 IOPS of EBS on
    // hardware of its own, and 3,200 Gigabit carried on sixteen cards of 200 each.
    let case = "p5en.48xlarge";
    let body = described_instance_type(case, &router, REGION, case).await;

    for (path, expected) in [
        (vec!["gpuInfo", "gpus", "item", "count"], "8"),
        (vec!["gpuInfo", "gpus", "item", "name"], "H200"),
        (vec!["gpuInfo", "gpus", "item", "manufacturer"], "NVIDIA"),
        (
            vec!["gpuInfo", "gpus", "item", "memoryInfo", "sizeInMiB"],
            "144384",
        ),
        (vec!["gpuInfo", "totalGpuMemoryInMiB"], "1155072"),
        (vec!["memoryInfo", "sizeInMiB"], "2097152"),
        (vec!["ebsInfo", "maximumEbsAttachments"], "64"),
        (vec!["ebsInfo", "attachmentLimitType"], "dedicated"),
        (
            vec!["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
            "100000",
        ),
        (
            vec!["ebsInfo", "ebsOptimizedInfo", "maximumBandwidthInMbps"],
            "100000",
        ),
        (vec!["ebsInfo", "ebsOptimizedInfo", "baselineIops"], "400000"),
        (vec!["ebsInfo", "ebsOptimizedInfo", "maximumIops"], "400000"),
        (
            vec!["instanceStorageInfo", "disks", "item", "count"],
            "8",
        ),
        (
            vec!["instanceStorageInfo", "disks", "item", "sizeInGB"],
            "3800",
        ),
        (vec!["instanceStorageInfo", "totalSizeInGB"], "30400"),
        (vec!["dedicatedHostsSupported"], "false"),
        (vec!["networkInfo", "efaInfo", "maximumEfaInterfaces"], "16"),
    ] {
        let reported = required_instance_type_member(case, &body, &path);
        assert_eq!(
            reported,
            expected,
            "case {case:?}: expected {} {expected:?}, got {reported:?}",
            path.join("/")
        );
    }
    // The throughput members are the bandwidth ones in the other unit, which is how the
    // published table's Mbps and MB/s columns relate.
    for member in ["baselineThroughputInMBps", "maximumThroughputInMBps"] {
        let path = ["ebsInfo", "ebsOptimizedInfo", member];
        let reported = instance_type_member_number(case, &body, &path);
        assert!(
            (reported - 12_500.0).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected {member} 12500, got {reported}"
        );
    }
    // And the cards the instance's published column is carried on: each names what IT carries
    // rather than restating the instance's figure.
    let cards = reported_network_cards(case, &body);
    assert_eq!(
        cards.len(),
        16,
        "case {case:?}: expected 16 network cards, got {}",
        cards.len()
    );
    for card in &cards {
        let reported = card.get("baselineBandwidthInGbps").cloned().unwrap_or_else(|| {
            panic!("case {case:?}: every card reports its baselineBandwidthInGbps, got {body}")
        });
        let carried: f64 = reported
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: a Gbps figure, got {reported:?}"));
        assert!(
            (carried - 200.0).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected every card to carry 200 Gbps, got {carried}"
        );
    }
    let network_info = required(case, &body, "networkInfo");
    let reported = required(case, &network_info, "networkPerformance");
    assert_eq!(
        reported, "3200 Gigabit",
        "case {case:?}: expected the instance's networkPerformance \"3200 Gigabit\", got \
         {reported:?}"
    );
    // A row the catalog holds no accelerator for must not invent one, which is the other half of
    // the same rule: a GPU member is reported exactly where the type has GPUs.
    let unaccelerated = "c8id.48xlarge";
    let body = described_instance_type(unaccelerated, &router, REGION, unaccelerated).await;
    let reported = reported_instance_type_member(
        unaccelerated,
        &body,
        &["gpuInfo", "totalGpuMemoryInMiB"],
    );
    assert!(
        reported.is_none(),
        "case {unaccelerated:?}: a type with no GPUs reports no gpuInfo, got {reported:?}"
    );
}
