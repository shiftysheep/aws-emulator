// SPDX-License-Identifier: CC0-1.0

//! The published rows of the seventh generation graphics family's `e` variant, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family is the memory-rich variant of the seventh generation graphics family: a professional
//! NVIDIA device of 96 GiB in place of the 32 GiB one — the fact the `e` names — and EIGHT GiB of
//! memory for each vCPU, twice what the family beside it is offered and twice what the general
//! ratio of a graphics family yields, which is why every size carries its published memory here.
//!
//! The rest of what these rows publish is the hardware of the type: the devices a size holds out of
//! the eight its accelerated host carries, the local NVMe device it carries, the four EBS figures of
//! its row, the share of the host's network it is given and the cards that share is carried on, the
//! private addresses one of its interfaces holds, the Elastic Fabric Adapters it is offered — one
//! per network card — and the host features it is offered with: the sizes that hold a quarter of the
//! accelerated host and more are offered on a Dedicated Host and offered the ENA Express transport,
//! which the narrower sizes, holding a single accelerator each, are not. Its adapter hands out a
//! FIXED number of ENA queues, so the queue count of an interface cannot be reconfigured.
//!
//! Its processor runs TWO threads on each of its cores, which is the figure of every Intel part, so
//! a size's cores are half its vCPUs and the counts it can be configured with are read off that
//! half; the widest size, the one whose cores sit on both of the host's processor sockets, takes
//! them one per socket.
//!
//! The figures come from the family's own instance-type specification page (the accelerators, their
//! memory, the memory of each size and its local devices), the "Amazon EBS optimized instance
//! types" table, "Instance volume limits", the "IP addresses per network interface per instance
//! type" table and "Connection tracking timeouts" (the established-TCP idle timeout of this hardware
//! generation).

use super::*;

/// The `GpuDeviceInfo$Name` of the accelerator this family carries, and its published memory in
/// MiB: a 96 GiB professional device, three times the one the family beside it carries.
const RTX_PRO_SERVER_6000_ACCELERATOR: (&str, i32) = ("RTX PRO Server 6000", 98_304);

/// The `GpuDeviceInfo$Manufacturer` of that accelerator.
const NVIDIA: &str = "NVIDIA";

/// The GiB of memory this family is offered for each of a size's vCPUs: the ratio its own
/// specification page publishes, which is twice the one a graphics family's name reads as.
const GRAPHICS_EXTENDED_MEMORY_GIB_PER_VCPU: i64 = 8;

/// The memory, in GiB, of the size that holds an eighth of the accelerated host's vCPUs — the
/// narrowest size of the family — with the ratio above applied to the vCPUs of each width.
const G7E_2XLARGE_MEMORY_GIB: i64 = 8 * GRAPHICS_EXTENDED_MEMORY_GIB_PER_VCPU;

/// The memory of the next width up, and of each one after it.
const G7E_4XLARGE_MEMORY_GIB: i64 = 16 * GRAPHICS_EXTENDED_MEMORY_GIB_PER_VCPU;

/// The memory of the size that holds a sixth of the host.
const G7E_8XLARGE_MEMORY_GIB: i64 = 32 * GRAPHICS_EXTENDED_MEMORY_GIB_PER_VCPU;

/// The memory of the size that holds a QUARTER of it.
const G7E_12XLARGE_MEMORY_GIB: i64 = 48 * GRAPHICS_EXTENDED_MEMORY_GIB_PER_VCPU;

/// The memory of the size that holds HALF of it.
const G7E_24XLARGE_MEMORY_GIB: i64 = 96 * GRAPHICS_EXTENDED_MEMORY_GIB_PER_VCPU;

/// And the memory of the size that holds the WHOLE host.
const G7E_48XLARGE_MEMORY_GIB: i64 = 192 * GRAPHICS_EXTENDED_MEMORY_GIB_PER_VCPU;

/// The private IPv4 addresses one interface of this host holds, whichever width is attached to it:
/// the published row of the "IP addresses per network interface per instance type" table for this
/// hardware, which the recorded row of the family beside it carries too.
const G7E_IPV4_PER_INTERFACE: i32 = 64;

/// The accelerators the host carries, which the size that holds the whole of it is given: a size
/// narrower than that holds the whole devices its share of the host comes to, and never fewer than
/// one.
const G7E_HOST_ACCELERATORS: i32 = 8;

/// The devices the size that holds HALF the accelerated host is given.
const G7E_HALF_HOST_ACCELERATORS: i32 = G7E_HOST_ACCELERATORS / 2;

/// And the devices the size that holds a QUARTER of it is given.
const G7E_QUARTER_HOST_ACCELERATORS: i32 = G7E_HOST_ACCELERATORS / 4;

/// The accelerators one of the narrower sizes holds: a single device, the smallest inventory an
/// accelerated type is offered.
const G7E_ONE_ACCELERATOR: i32 = 1;

/// The network performance, as the published column writes it, of ONE network card of this host —
/// the whole share the size that holds a quarter of the host is given, carried on the single card
/// that size has.
const G7E_CARD_NETWORK_PERFORMANCE: &str = "150 Gigabit";

/// That card's bandwidth in Gbps: a card of this host carries a dedicated share, so the figure it
/// sustains is the figure it reaches.
const G7E_CARD_GBPS: f64 = 150.0;

/// The cards the size that holds half the accelerated host carries, each with an Elastic Fabric
/// Adapter of its own: its published 300 Gigabit is that half's two cards.
const G7E_HALF_HOST_CARDS: i32 = 2;

/// And the cards of the size that holds the whole host, whose published 600 Gigabit is the host's
/// four.
const G7E_WHOLE_HOST_CARDS: i32 = 4;

/// The processor sockets of the accelerated host: the size that holds the whole of it is the one
/// size whose cores sit on both.
const G7E_HOST_SOCKETS: i32 = 2;

/// The published hardware facts of that family's instance types, one row per type.
pub(super) static SEVENTH_GENERATION_GRAPHICS_EXTENDED_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("g7e.2xlarge")
        .memory_gib(G7E_2XLARGE_MEMORY_GIB)
        // The narrowest size sustains its own share of the host's EBS allocation and bursts above
        // it, up to the figures of the row the family's ladder reaches.
        .ebs(2_000, 8_000, 5_000, 20_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .ipv4_per_interface(G7E_IPV4_PER_INTERFACE)
        .flexible_ena_queues(false)
        .gpus(
            G7E_ONE_ACCELERATOR,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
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
    PublishedInstanceTypeFacts::of("g7e.4xlarge")
        .memory_gib(G7E_4XLARGE_MEMORY_GIB)
        .ebs(8_000, 32_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .ipv4_per_interface(G7E_IPV4_PER_INTERFACE)
        .flexible_ena_queues(false)
        .gpus(
            G7E_ONE_ACCELERATOR,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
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
    PublishedInstanceTypeFacts::of("g7e.8xlarge")
        .memory_gib(G7E_8XLARGE_MEMORY_GIB)
        .ebs(16_000, 64_000, 16_000, 64_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 930)
        .network("100 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .ipv4_per_interface(G7E_IPV4_PER_INTERFACE)
        .flexible_ena_queues(false)
        .efa(1)
        .gpus(
            G7E_ONE_ACCELERATOR,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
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
    // The size that holds a quarter of the accelerated host holds two of its eight accelerators,
    // the family's own 1,900 GB local NVMe device and one of the host's network cards — and is the
    // narrowest size offered on a Dedicated Host and offered the ENA Express transport.
    PublishedInstanceTypeFacts::of("g7e.12xlarge")
        .memory_gib(G7E_12XLARGE_MEMORY_GIB)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
        .network(G7E_CARD_NETWORK_PERFORMANCE)
        .network_bandwidth(G7E_CARD_GBPS, G7E_CARD_GBPS)
        .ipv4_per_interface(G7E_IPV4_PER_INTERFACE)
        .flexible_ena_queues(false)
        .efa(1)
        .gpus(
            G7E_QUARTER_HOST_ACCELERATORS,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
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
    PublishedInstanceTypeFacts::of("g7e.24xlarge")
        .memory_gib(G7E_24XLARGE_MEMORY_GIB)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .dedicated_ebs_attachments(64)
        .instance_store(1, 3_800)
        // Half the host's network, carried on the two cards that half holds: the instance publishes
        // the whole figure and a card of it the share that card carries.
        .network("300 Gigabit")
        .network_card(G7E_CARD_NETWORK_PERFORMANCE)
        .network_bandwidth(G7E_CARD_GBPS, G7E_CARD_GBPS)
        .ipv4_per_interface(G7E_IPV4_PER_INTERFACE)
        .flexible_ena_queues(false)
        // One Elastic Fabric Adapter per network card.
        .efa(G7E_HALF_HOST_CARDS)
        .gpus(
            G7E_HALF_HOST_ACCELERATORS,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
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
    PublishedInstanceTypeFacts::of("g7e.48xlarge")
        .memory_gib(G7E_48XLARGE_MEMORY_GIB)
        // The size that holds the whole host is the only one whose cores sit on BOTH of its
        // processor sockets, and they are taken one per socket, so the counts it publishes are
        // the multiples of its sockets rather than every count up to its own — which is what
        // every narrower size, sitting on one socket, publishes.
        .cores_in_steps_of(G7E_HOST_SOCKETS)
        .ebs(80_000, 320_000, 80_000, 320_000)
        .dedicated_ebs_attachments(128)
        // The size that holds the WHOLE accelerated host carries that host's two EBS cards,
        // which is what spreads its figures over a card each.
        .ebs_cards(2)
        .instance_store(2, 3_800)
        // The whole host's network, carried on its four cards.
        .network("600 Gigabit")
        .network_card(G7E_CARD_NETWORK_PERFORMANCE)
        .network_bandwidth(G7E_CARD_GBPS, G7E_CARD_GBPS)
        .ipv4_per_interface(G7E_IPV4_PER_INTERFACE)
        .flexible_ena_queues(false)
        .efa(G7E_WHOLE_HOST_CARDS)
        .gpus(
            G7E_HOST_ACCELERATORS,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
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
