// SPDX-License-Identifier: CC0-1.0

//! The published rows of the seventh generation graphics family, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! What this family publishes that no size multiplier yields: its accelerators
//! (`InstanceTypeInfo$GpuInfo` — a professional NVIDIA device of 32 GiB, one of them up to the
//! `8xlarge` and the whole host's eight on the widest size), the EBS hardware of its own its
//! volumes are attached to (so the limit it reports is the volumes' own rather than a share of
//! the pool its interfaces draw on), the local NVMe device each size carries, the Intel Xeon 6
//! part it runs on — whose cores run ONE thread each, so a size reports its vCPUs as that many
//! cores — and the host features an accelerated type is not offered: it is not offered on a
//! Dedicated Host, an instance of it is not migrated to another host on a user-initiated
//! reboot, it carries no local PTP hardware clock, the packets of a session cannot be copied
//! under its guest, ENA Express is offered on the two sizes that hold half the accelerated host
//! and the whole of it — the narrower sizes carrying less dedicated network bandwidth than its
//! transport needs — and it takes no interface attachment from a secondary network, so no
//! private address at all is available on one. The Elastic Fabric Adapter is offered from the
//! size that holds a dedicated share of the host's network up.
//!
//! The figures come from the family's own instance-type specification page (the accelerators,
//! the local devices and the processor), the "Amazon EBS optimized instance types" table,
//! "Instance volume limits" and "Connection tracking timeouts" (the established-TCP idle
//! timeout of this hardware generation). The recorded `8xlarge`, `12xlarge` and `24xlarge` rows
//! are the ones the ladders here are read from: the EBS figures are the graphics ladder's rows
//! of that table, dedicated from the `4xlarge` up and doubling with the share of the host above
//! the `12xlarge`, the local device is the family's own 1,900 GB NVMe one from the `12xlarge`
//! through that size — 930 GB on the `8xlarge`, 3,800 GB on the size that holds half the host and
//! two of those on the whole of it, while the two narrowest sizes carry a device this table does
//! not publish yet — and the volume limit grows with the share too: 32 volumes up to the
//! `12xlarge`, then 64 and 128, with the widest size spreading its figures over two EBS cards,
//! carrying a network card per processor socket and taking its cores all at once.
//!
//! Its network column is read off the recorded rows of the family: a size that holds a sixth of
//! the accelerated host's vCPUs carries a DEDICATED 100 Gigabit, and the size that holds a QUARTER
//! of that host carries 175 — so the host carries 700 and each size from that quarter up carries
//! the share of it its own vCPUs hold, the widest size's share being carried on its two cards, one
//! half on each. The three narrowest sizes are published BELOW that share: their columns are the
//! figures of their own rows, not fractions of the host's, so nothing here derives them from the
//! 700. The interfaces each size attaches, the addresses each of them holds and the ENA
//! queue figures of its card are the published ladder of this hardware generation's adapter: an
//! interface is given its own vCPUs' worth of queues up to the eight a size that shares the host
//! is handed, [`XEON6_WIDE_ENA_QUEUES`] from the quarter-host size up and the whole adapter's
//! [`XEON6_WHOLE_HOST_ENA_QUEUES`] on the size that holds the host; one card holds the queues the
//! interfaces attached to IT are given together; one interface may be given up to four times the
//! count it is handed by default, on queues the card's others give up; and no size takes an
//! interface beyond the ones it publishes once those queues are configured. The two narrowest
//! sizes, which this catalog has no published figures for, leave the interfaces and the addresses
//! to the derivation, and their queue bounds are read off the ladder the module above derives
//! rather than invented row by row.

use super::*;

/// The `GpuDeviceInfo$Name` of the accelerator this family carries, and its published memory in
/// MiB: a 32 GiB professional device.
const RTX_PRO_4500_ACCELERATOR: (&str, i32) = ("RTX PRO 4500", 32_768);

/// The `GpuDeviceInfo$Manufacturer` of that accelerator.
const NVIDIA: &str = "NVIDIA";

/// The threads one core of this family's processor runs: the part ships with simultaneous
/// multithreading off, so a size's vCPUs ARE its cores.
const ONE_THREAD_PER_CORE: i32 = 1;

/// The network bandwidth, in Gbps, the `2xlarge` row of this family publishes: a column of its
/// own row, published below the share of the host its vCPUs hold rather than derived from the
/// host's figure.
const G7_EIGHTH_HOST_GBPS: f64 = 25.0;

/// The same column of the `4xlarge` row, on the same terms.
const G7_QUARTER_HOST_GBPS: f64 = 50.0;

/// The recorded column of the `8xlarge`, the narrowest size whose share of the host's network is
/// DEDICATED.
const G7_SIXTH_HOST_GBPS: f64 = 100.0;

/// The recorded share of the size that holds a quarter of the host's accelerators, and so a
/// quarter of its network.
const G7_QUARTER_ACCELERATOR_HOST_GBPS: f64 = 175.0;

/// The share of the size that holds HALF the host, which is also what each of the two cards of
/// the widest size carries.
const G7_HALF_HOST_GBPS: f64 = G7_WHOLE_HOST_GBPS / 2.0;

/// And the whole host's own figure, which the widest size publishes and carries on those two
/// cards.
const G7_WHOLE_HOST_GBPS: f64 = 700.0;

/// The interfaces the recorded `8xlarge` row takes, and the private addresses each of them
/// holds: published for that size rather than read off the size ladder.
const G7_RECORDED_INTERFACES: i32 = 10;

/// The interfaces the size that holds a QUARTER of the host takes, as the published "IP addresses
/// per network interface per instance type" table carries them for this hardware at that width.
const G7_QUARTER_HOST_INTERFACES: i32 = 12;

/// And the interfaces the size that holds HALF of it takes.
const G7_HALF_HOST_INTERFACES: i32 = 20;

/// The accelerators a WHOLE host of this family carries, which is what the share of them each
/// size holds is counted off: the size that holds a quarter of the host holds a quarter of them.
const G7_WHOLE_HOST_ACCELERATORS: i32 = 8;

/// The accelerators the size that holds a quarter of that host carries.
const G7_QUARTER_HOST_ACCELERATORS: i32 = G7_WHOLE_HOST_ACCELERATORS / 4;

/// And the accelerators the size that holds half of it carries.
const G7_HALF_HOST_ACCELERATORS: i32 = G7_WHOLE_HOST_ACCELERATORS / 2;

/// How many times the queues one interface is given by DEFAULT it may be given at most, on queues
/// the card's other interfaces give up: the ratio every recorded row of this adapter carries
/// between `defaultEnaQueueCountPerInterface` and `maximumEnaQueueCountPerInterface`.
const G7_ENA_QUEUE_CEILING_FACTOR: i32 = 4;

/// The private IPv4 addresses one of those interfaces holds — which is also how many IPv6
/// addresses it takes.
const G7_RECORDED_IPV4_PER_INTERFACE: i32 = 64;

/// The ENA queues the card of that size holds: the queues its published interfaces are given
/// together, eight to each.
const G7_RECORDED_CARD_ENA_QUEUES: i32 = 80;

/// And the most queues ONE of its interfaces may be given, on queues the card's others give up.
const G7_RECORDED_ENA_QUEUES_PER_INTERFACE_CEILING: i32 = 32;

/// The interfaces that card takes BEYOND the ones the size publishes: none at all, which is a
/// figure rather than an absence.
const G7_NO_ADDITIONAL_FLEXIBLE_INTERFACES: i32 = 0;

/// The published hardware facts of the seventh generation graphics family's instance types,
/// one row per type.
pub(super) static SEVENTH_GENERATION_GRAPHICS_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("g7.2xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        // The two sizes below the family's dedicated row sustain their share and burst above
        // it, up to the 8,000 Mbps and 32,000 IOPS of the `4xlarge`, the first row of the
        // ladder whose bandwidth is dedicated.
        .ebs(4_000, 16_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .network("25 Gigabit")
        .network_bandwidth(G7_EIGHTH_HOST_GBPS, G7_EIGHTH_HOST_GBPS)
        .gpus(
            1,
            RTX_PRO_4500_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_4500_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g7.4xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        .ebs(8_000, 32_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .network("50 Gigabit")
        .network_bandwidth(G7_QUARTER_HOST_GBPS, G7_QUARTER_HOST_GBPS)
        .gpus(
            1,
            RTX_PRO_4500_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_4500_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g7.8xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        .ebs(16_000, 64_000, 16_000, 64_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 930)
        .network("100 Gigabit")
        .network_bandwidth(G7_SIXTH_HOST_GBPS, G7_SIXTH_HOST_GBPS)
        .interfaces(G7_RECORDED_INTERFACES)
        .ipv4_per_interface(G7_RECORDED_IPV4_PER_INTERFACE)
        .ena_queue_limits(
            G7_RECORDED_CARD_ENA_QUEUES,
            G7_RECORDED_ENA_QUEUES_PER_INTERFACE_CEILING,
        )
        .additional_flexible_interfaces(G7_NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .gpus(
            1,
            RTX_PRO_4500_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_4500_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g7.12xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
        .network("175 Gigabit")
        .network_bandwidth(
            G7_QUARTER_ACCELERATOR_HOST_GBPS,
            G7_QUARTER_ACCELERATOR_HOST_GBPS,
        )
        .interfaces(G7_QUARTER_HOST_INTERFACES)
        .ipv4_per_interface(G7_RECORDED_IPV4_PER_INTERFACE)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        .ena_queue_limits(
            G7_QUARTER_HOST_INTERFACES * XEON6_WIDE_ENA_QUEUES,
            G7_ENA_QUEUE_CEILING_FACTOR * XEON6_WIDE_ENA_QUEUES,
        )
        .additional_flexible_interfaces(G7_NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        // The size that holds a quarter of the accelerated host holds a quarter of its
        // accelerators, the published inventory of this family's class being read per share of
        // the host rather than per vCPU.
        .gpus(
            G7_QUARTER_HOST_ACCELERATORS,
            RTX_PRO_4500_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_4500_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        // A Dedicated Host of this family is offered the sizes that hold a quarter of its
        // accelerated host or more, and not the narrower ones.
        .dedicated_hosts(true)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g7.24xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .dedicated_ebs_attachments(64)
        .instance_store(1, 3_800)
        .network("350 Gigabit")
        .network_bandwidth(G7_HALF_HOST_GBPS, G7_HALF_HOST_GBPS)
        .interfaces(G7_HALF_HOST_INTERFACES)
        .ipv4_per_interface(G7_RECORDED_IPV4_PER_INTERFACE)
        .ena_queues(XEON6_WIDE_ENA_QUEUES)
        .ena_queue_limits(
            G7_HALF_HOST_INTERFACES * XEON6_WIDE_ENA_QUEUES,
            G7_ENA_QUEUE_CEILING_FACTOR * XEON6_WIDE_ENA_QUEUES,
        )
        .additional_flexible_interfaces(G7_NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .gpus(
            G7_HALF_HOST_ACCELERATORS,
            RTX_PRO_4500_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_4500_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        // The sizes that hold half the accelerated host and the whole of it carry enough
        // dedicated network bandwidth for ENA Express, which the narrower sizes do not.
        .ena_srd(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g7.48xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        // The size that holds the whole host takes its cores ALL at once, so the one count it
        // can be configured with is its default.
        .cores_all_at_once()
        .ebs(80_000, 320_000, 80_000, 320_000)
        .dedicated_ebs_attachments(128)
        // The size that holds the WHOLE accelerated host carries that host's two EBS cards,
        // which is what spreads its figures over a card each.
        .ebs_cards(2)
        .instance_store(2, 3_800)
        // The whole host's network is carried on its two cards, one half of the figure on each:
        // the instance publishes the whole in the words of its own column, while the Gbps pair a
        // row carries is what ONE CARD of the type reports, so it is the half a card carries.
        .network("700 Gigabit")
        .network_card("350 Gigabit")
        .network_bandwidth(G7_HALF_HOST_GBPS, G7_HALF_HOST_GBPS)
        // The interfaces a whole host of this hardware generation attaches, spread over those two
        // cards — an interface is attached to one card or the other — and the addresses each of
        // them holds.
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(G7_RECORDED_IPV4_PER_INTERFACE)
        // The whole adapter's queues are what an interface of a size that holds the host is given
        // by default; a CARD of it holds the queues the interfaces attached to THAT card are given
        // together, which is half the instance's interfaces on each of its two cards. The cards of
        // this accelerated family carry an adapter of their own, whose published total is that
        // product at every width of the ladder — the recorded rows above carry it too — rather
        // than the [`XEON6_PER_SOCKET_ENA_QUEUES_PER_CARD`] a family whose two cards are one per
        // socket of the host's single adapter publishes.
        .ena_queues(XEON6_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(
            (WHOLE_HOST_NETWORK_INTERFACES / 2) * XEON6_WHOLE_HOST_ENA_QUEUES,
            G7_ENA_QUEUE_CEILING_FACTOR * XEON6_WHOLE_HOST_ENA_QUEUES,
        )
        .additional_flexible_interfaces(G7_NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .gpus(
            G7_WHOLE_HOST_ACCELERATORS,
            RTX_PRO_4500_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_4500_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .ena_srd(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
];
