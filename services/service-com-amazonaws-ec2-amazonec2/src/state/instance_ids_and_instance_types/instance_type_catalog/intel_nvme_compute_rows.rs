// SPDX-License-Identifier: CC0-1.0

//! The published rows of the eighth generation Intel compute families that carry local NVMe
//! devices, read through [`super::published_instance_type_facts`] like every other row of the
//! catalog.
//!
//! This hardware generation's host is TWICE the width of the one before it — 384 vCPUs where
//! the seventh generation's compute host has 192 — so no step of the size ladder lines up
//! with the earlier families' figures: the EBS bandwidth and IOPS, the network performance and
//! the local devices of a size are the host's figures divided by the share that size holds,
//! and the largest sizes reach figures no earlier compute family publishes. Its network and
//! EBS bandwidth is configurable, so every size publishes the weightings a launch may ask for,
//! and its connection tracking applies this generation's own, much shorter established-TCP
//! idle timeout.
//!
//! Each family's comment says where its figures come from: the family's own instance-type
//! specification page (vCPUs, memory, network performance, the local devices, the ENA queue
//! counts of its adapter and the interfaces each size attaches), the "Amazon EBS
//! optimized instance types" table (the four EBS figures), "Instance volume limits" (how many
//! volumes a type holds attached and whether that limit is the volumes' own) and the "CPU
//! cores and threads per CPU core per instance type" table (the core counts a size publishes).

use super::*;

/// The published hardware facts of the eighth generation Intel NVMe compute families' instance
/// types, one row per type.
pub(super) static INTEL_NVME_COMPUTE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // C8id — compute optimized on Intel Xeon 6, at a sustained 3.9 GHz, carrying local NVMe
    // devices. Its EBS figures are the ladder's rows of "Amazon EBS optimized instance types":
    // the sizes below the `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and
    // 40,000 IOPS, and the bandwidth is dedicated from that size up, reaching the host's own
    // 80,000 Mbps and 480,000 IOPS on the two sizes that hold the whole host — the bandwidth
    // stops at the host's ceiling where the IOPS keep doubling with the size. Those volumes
    // are attached to EBS hardware of the type's own rather than out of the pool shared with
    // its interfaces and its devices, so every virtualized size reports the `dedicated` kind of
    // limit — 32 volumes up to the `12xlarge`, then 48 and 64 as the size grows and 128 from
    // the `32xlarge` up — and each bare metal size reports that same kind of limit with the
    // published figure of its own width. Its local store is ONE device of the share of the host's storage
    // the size holds up to the 3,800 GB device this hardware carries, and whole or halved
    // devices of that size above it, so the `96xlarge` and the bare metal size of the same
    // width hold six of them. The network performance is the host's ladder, up to 12.5 Gigabit
    // below the `2xlarge`, up to 15 on the two sizes above them and the size's share of the
    // host's 100 from the `8xlarge` up; each row carries the pair of Gbps figures behind its
    // column, a size below the dedicated share sustaining the 0.469 Gigabit per vCPU the first
    // dedicated size publishes while it bursts to the ceiling its own column names.
    //
    // Its ENA queue figures are that host's adapter's: an interface is given one queue per vCPU
    // up to the [`XEON6_SHARED_HOST_ENA_QUEUES`] the published ladder stops at, twice that from
    // the `12xlarge` up, and the [`XEON6_FULL_ENA_QUEUES`] of the whole adapter on the sizes
    // whose guest holds it — the half and whole host virtualized sizes above 128 vCPUs, and both
    // bare metal sizes, which drive that adapter with no hypervisor between them and it. One card
    // holds four queues for each of the size's vCPUs, the `large` holding instead the queues its
    // three interfaces are given together; one interface may be given up to the next power of two
    // above the size's vCPUs, never beyond the adapter's own ceiling; and no size takes an
    // interface beyond the ones it publishes once those queues are configured. The interfaces a
    // size attaches are the host's published ones, which stop climbing with the size at the
    // [`WHOLE_HOST_NETWORK_INTERFACES`] of the whole host.
    //
    // The private addresses one of those interfaces takes are the host's published ones too,
    // climbing with the size up to the [`WHOLE_HOST_IPV4_PER_INTERFACE`] of the sizes that hold
    // half the host or more — the same ladder its sibling with no local store publishes, one host
    // and one published interface table.
    //
    // ENA Express is offered from the `8xlarge` up, every size
    // from there stating it, the sizes under it carrying less dedicated network bandwidth than
    // its transport needs. The family is
    // not offered On-Demand hibernation at any size, and no size is offered reboot migration:
    // the local data of an instance store cannot be carried over to another host. A local PTP
    // hardware clock is offered on every size, the bare metal ones included. Its processor runs
    // a hypervisor inside the guest and the family has bare metal sizes of its own, so every
    // virtualized size publishes nested virtualization and the compatibility of its guest with
    // that bare metal hardware as processor features, which a bare metal size — running the
    // caller's software with no hypervisor under it — publishes neither of. It takes no interface
    // attachment from a secondary
    // network, so no private address at all is available on one, and the packets of a session
    // cannot be copied under its guest. Its cores are enabled one at a time up to the
    // `16xlarge`, so the counts those sizes publish are every one up to their own, while a size
    // holding a quarter of the host or more publishes them in the GROUPS that width is enabled
    // in — two at a time on the `24xlarge` and the `32xlarge`, three on the sizes that hold half
    // the host and six on the ones that hold all of it — from twice the group up. The Elastic Fabric
    // Adapter is offered on the two largest virtualized sizes and on both bare metal ones, each
    // of which boots the host's own firmware — the legacy BIOS mode alone — and publishes no
    // trusted platform module, the published list of the types offered NitroTPM leaving every
    // bare metal instance out of it.
    PublishedInstanceTypeFacts::of("c8id.large")
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 118)
        .ipv4_per_interface(20)
        .network(XEON6_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(XEON6_LARGE_BASELINE_GBPS, XEON6_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(2)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 237)
        .ipv4_per_interface(30)
        .network(XEON6_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(XEON6_XLARGE_BASELINE_GBPS, XEON6_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(4)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 474)
        .ipv4_per_interface(30)
        .network(XEON6_WIDER_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(XEON6_2XLARGE_BASELINE_GBPS, XEON6_WIDER_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_SHARED_HOST_ENA_QUEUES)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 950)
        .ipv4_per_interface(50)
        .network(XEON6_WIDER_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(XEON6_4XLARGE_BASELINE_GBPS, XEON6_WIDER_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_SHARED_HOST_ENA_QUEUES)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .ena_srd(false)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
        .interfaces(10)
        .ipv4_per_interface(50)
        .network("15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_SHARED_HOST_ENA_QUEUES)
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(true)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 2_850)
        .interfaces(12)
        .ipv4_per_interface(50)
        .network("22.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_WIDE_SIZE_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(true)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .instance_store(1, XEON6_LOCAL_DEVICE_GB)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("30 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_WIDE_SIZE_ENA_QUEUES)
        .ena_queue_limits(256, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(true)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.24xlarge")
        .cores_in_steps_of(XEON6_PAIRED_CORE_STEP)
        .cores_from(XEON6_MINIMUM_PAIRED_CORES)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .instance_store(2, 2_850)
        // The published interface count of this width of the host, which is the one the
        // `16xlarge` carries: the host's ladder stops climbing here rather than at the width
        // above.
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("40 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_WIDE_SIZE_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(true)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.32xlarge")
        .cores_in_steps_of(XEON6_PAIRED_CORE_STEP)
        .cores_from(XEON6_MINIMUM_PAIRED_CORES)
        .ebs(40_000, 160_000, 40_000, 160_000)
        // The step of the published limit ladder between the 64 the size below carries and the
        // 128 the size above does, which is the host's own figure for this width of it.
        .dedicated_ebs_attachments(88)
        .instance_store(2, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("50 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_WIDE_SIZE_ENA_QUEUES)
        .ena_queue_limits(512, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(true)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.48xlarge")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
        .instance_store(3, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("75 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_FULL_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(true)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.96xlarge")
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(80_000, 480_000, 80_000, 480_000)
        .dedicated_ebs_attachments(128)
        .instance_store(6, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network(XEON6_WHOLE_HOST_NETWORK_PERFORMANCE)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .ena_queues(XEON6_FULL_ENA_QUEUES)
        .ena_queue_limits(
            XEON6_WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(true)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.metal-48xl")
        .cores_in_steps_of(XEON6_HALF_HOST_CORE_STEP)
        .cores_from(XEON6_HALF_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(HALF_HOST_BARE_METAL_EBS_ATTACHMENTS)
        .instance_store(3, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network("75 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .flexible_ena_queues(true)
        .ena_queues(XEON6_FULL_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .ena_srd(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8id.metal-96xl")
        .cores_in_steps_of(XEON6_WHOLE_HOST_CORE_STEP)
        .cores_from(XEON6_WHOLE_HOST_CORE_STEP * TWICE_THE_CORE_GROUP)
        .ebs(80_000, 480_000, 80_000, 480_000)
        .dedicated_ebs_attachments(79)
        .instance_store(6, XEON6_LOCAL_DEVICE_GB)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .network(XEON6_WHOLE_HOST_NETWORK_PERFORMANCE)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .flexible_ena_queues(true)
        .ena_queues(XEON6_FULL_ENA_QUEUES)
        .ena_queue_limits(
            XEON6_WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .ena_srd(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .hibernation(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
];

/// "The network performance" the two smallest sizes publish: they burst above their share of
/// the host's bandwidth up to this ceiling.
pub(super) const XEON6_BURST_NETWORK_PERFORMANCE: &str = "Up to 12.5 Gigabit";

/// The same figure for the two sizes above them, whose adapter bursts to a wider ceiling.
pub(super) const XEON6_WIDER_BURST_NETWORK_PERFORMANCE: &str = "Up to 15 Gigabit";

/// The same figure for a size that holds the WHOLE host, which is the host's own bandwidth.
pub(super) const XEON6_WHOLE_HOST_NETWORK_PERFORMANCE: &str = "100 Gigabit";

/// The size, in GB, of ONE local NVMe device of this hardware generation: a store bigger than
/// this is more devices of this size, and a size whose share of the host's storage is below it
/// holds one device of that share.
pub(super) const XEON6_LOCAL_DEVICE_GB: i64 = 3_800;

/// The step the published core counts of a size holding a QUARTER of this host or more go up in
/// (`VCpuInfo$ValidCores`): its cores sit on hardware enabled two at a time, so the counts it
/// publishes are the multiples of two from [`XEON6_MINIMUM_PAIRED_CORES`] up.
pub(super) const XEON6_PAIRED_CORE_STEP: i32 = 2;

/// The smallest of those counts: twice the step, the published list of such a size starting at
/// two groups rather than at one.
pub(super) const XEON6_MINIMUM_PAIRED_CORES: i32 = XEON6_PAIRED_CORE_STEP * TWICE_THE_CORE_GROUP;

/// The step the size that holds HALF the host publishes its cores in: three at a time, the group
/// this host enables at that width.
pub(super) const XEON6_HALF_HOST_CORE_STEP: i32 = 3;

/// And the step the size that holds the WHOLE host publishes, its cores sitting on both of the
/// host's processor sockets: twice the group the half-host size names.
pub(super) const XEON6_WHOLE_HOST_CORE_STEP: i32 = XEON6_HALF_HOST_CORE_STEP * 2;

/// Where every one of those published lists STARTS, as a multiple of the step: twice the group
/// the size enables its cores in, no size publishing a single group on its own.
pub(super) const TWICE_THE_CORE_GROUP: i32 = 2;

/// The attachments the bare metal size of HALF this host publishes
/// (`EbsInfo$MaximumEbsAttachments`): the volumes it holds attached, as "Instance volume limits"
/// publishes it for that size — a figure of the type rather than a share of a pool.
pub(super) const HALF_HOST_BARE_METAL_EBS_ATTACHMENTS: i32 = 64;

/// The network performance ceiling, in Gbps, the two smallest sizes reach: the figure behind the
/// `Up to` of [`XEON6_BURST_NETWORK_PERFORMANCE`], above the share of the host each of them
/// sustains.
pub(super) const XEON6_BURST_GBPS: f64 = 12.5;

/// The same ceiling for the two sizes above them ([`XEON6_WIDER_BURST_NETWORK_PERFORMANCE`]).
pub(super) const XEON6_WIDER_BURST_GBPS: f64 = 15.0;

/// The network bandwidth, in Gbps, the `large` size SUSTAINS under that ceiling: the share of
/// the host its vCPUs carry at the rate the family's first dedicated size publishes — 15 Gigabit
/// across the 32 vCPUs of the `8xlarge` — which the published column truncates to three
/// decimals, and which the `Up to` of its own column does not name.
pub(super) const XEON6_LARGE_BASELINE_GBPS: f64 = 0.937;

/// The same figure for the `xlarge` step, twice the share above.
pub(super) const XEON6_XLARGE_BASELINE_GBPS: f64 = 1.875;

/// The same figure for the `2xlarge` step.
pub(super) const XEON6_2XLARGE_BASELINE_GBPS: f64 = 3.75;

/// The same figure for the `4xlarge` step, the widest size still below the family's dedicated
/// share.
pub(super) const XEON6_4XLARGE_BASELINE_GBPS: f64 = 7.5;

/// The ENA queues each interface of a size that SHARES this host is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the published ladder of this adapter
/// hands an interface one queue per vCPU up to this many, which is where it stops for every size
/// up to the `8xlarge`.
pub(super) const XEON6_SHARED_HOST_ENA_QUEUES: i32 = 8;

/// The queues one interface of a WIDE size that still shares the host is given — from the
/// `12xlarge` up — which is twice the count the narrower shares stop at.
pub(super) const XEON6_WIDE_SIZE_ENA_QUEUES: i32 = 16;

/// And the queues one interface of a size whose guest holds the WHOLE adapter is given: the size
/// that holds the whole host, and each bare metal size, whose guest drives that adapter directly
/// with no hypervisor between them to hand its queues to another instance.
pub(super) const XEON6_FULL_ENA_QUEUES: i32 = 32;
