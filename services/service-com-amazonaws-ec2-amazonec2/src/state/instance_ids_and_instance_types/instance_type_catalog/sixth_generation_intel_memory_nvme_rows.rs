// SPDX-License-Identifier: CC0-1.0

//! The published rows of the sixth generation Intel MEMORY optimized family that carries local
//! NVMe devices, read through [`super::published_instance_type_facts`] like every other row of the
//! catalog.
//!
//! The family sits on the same 128-vCPU Intel Xeon 8375C (Ice Lake) host, at a sustained 3.5 GHz,
//! as the general purpose family with those same devices
//! ([`super::general_purpose_nvme_rows`]), and differs from it only in the memory it is offered
//! per vCPU — which follows from its name and not from its hardware. So every HARDWARE figure of a
//! size is that sibling's row for the same width: the four EBS figures, the published "Network
//! performance" column and the Gbps figure its card carries, the local devices it holds, the ENA
//! queue counts of that host's adapter, and the core counts a size can be configured with.
//!
//! The EBS figures are the host's rows of "Amazon EBS optimized instance types": 1,250 Mbps per
//! `xlarge` of width beside an IOPS column of its own that starts at 3,600 and reaches 160,000,
//! with the sizes below the `8xlarge` publishing a baseline they burst above up to 10,000 Mbps and
//! 40,000 IOPS, and a dedicated figure per size from that width up. The network column is the
//! family's share of a 50 Gigabit host — `Up to` that host's 12.5 Gigabit burst ceiling on the
//! four narrowest sizes, and the share the size sustains from the `8xlarge` up.
//!
//! The local store is the `d` of the name read per type rather than per size multiplier: ONE
//! device up to the `8xlarge`, two from the `12xlarge` and four from the `24xlarge`, each of the
//! published size of its own row, and the EBS volumes share their attachment pool with those
//! devices. Local data is what neither a reboot migration nor a move to another host can carry
//! over, so no size of the family is offered reboot migration, and it carries no local PTP
//! hardware clock either. Those devices do NOT decide hibernation, which the published
//! prerequisites offer the `d` variants of these families on the same terms as the plain ones, so
//! no row below states it: every size keeps the answer
//! [`super::super::hibernation_supported`] reads off those prerequisites, which is the answer the
//! general purpose family on this host keeps at the same width. The Scalable Reliable Datagram
//! transport of ENA Express is offered from the size that carries the family's whole dedicated
//! network share up — the narrower sizes carry less of it than that transport needs — while a BARE
//! METAL guest drives the adapter directly and so carries that transport itself.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! local devices and the network performance), the "Amazon EBS optimized instance types" table,
//! "Instance volume limits", the published list of the sizes offered an Elastic Fabric Adapter,
//! "Boot modes" (the modes a bare metal size is offered) and the "CPU cores and threads per CPU
//! core per instance type" table.

use super::*;

/// The published hardware facts of the sixth generation Intel memory optimized family with local
/// NVMe devices, one row per instance type.
pub(super) static SIXTH_GENERATION_INTEL_MEMORY_NVME_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("r6id.large")
        .ebs(650, 3_600, ICE_LAKE_BURST_MBPS, ICE_LAKE_BURST_IOPS)
        .instance_store(1, 118)
        .network("Up to 12.5 Gigabit")
        // The share of the host's bandwidth this size SUSTAINS under that ceiling, which the
        // `Up to` of its published column does not name.
        .network_bandwidth(0.781, ICE_LAKE_BURST_GBPS)
        .flexible_ena_queues(true)
        // Three interfaces of the two queues this size's adapter hands each of them, and the two
        // vCPUs of the size as the most one interface may be given.
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r6id.xlarge")
        .ebs(1_250, 6_000, ICE_LAKE_BURST_MBPS, ICE_LAKE_BURST_IOPS)
        .instance_store(1, 237)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, ICE_LAKE_BURST_GBPS)
        .flexible_ena_queues(true)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r6id.2xlarge")
        // From this width up the host's cores are enabled two at a time, so the counts a size
        // publishes are the even ones up to its own.
        .cores_in_steps_of(ICE_LAKE_CORE_STEP)
        .ebs(2_500, 12_000, ICE_LAKE_BURST_MBPS, ICE_LAKE_BURST_IOPS)
        .instance_store(1, 474)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, ICE_LAKE_BURST_GBPS)
        .flexible_ena_queues(true)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r6id.4xlarge")
        .cores_in_steps_of(ICE_LAKE_CORE_STEP)
        .ebs(5_000, 20_000, ICE_LAKE_BURST_MBPS, ICE_LAKE_BURST_IOPS)
        .instance_store(1, 950)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, ICE_LAKE_BURST_GBPS)
        .flexible_ena_queues(true)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .host_features(false, false),
    // The first size whose share of the host's EBS allocation and of its network is dedicated
    // rather than a ceiling it bursts to, and the first offered ENA Express.
    PublishedInstanceTypeFacts::of("r6id.8xlarge")
        .cores_in_steps_of(ICE_LAKE_CORE_STEP)
        .ebs(
            ICE_LAKE_BURST_MBPS,
            ICE_LAKE_BURST_IOPS,
            ICE_LAKE_BURST_MBPS,
            ICE_LAKE_BURST_IOPS,
        )
        .instance_store(1, 1_900)
        .network("12.5 Gigabit")
        .network_bandwidth(ICE_LAKE_BURST_GBPS, ICE_LAKE_BURST_GBPS)
        .flexible_ena_queues(true)
        .ena_queue_limits(64, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r6id.12xlarge")
        .cores_in_steps_of(ICE_LAKE_CORE_STEP)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .instance_store(2, 1_425)
        .network("18.75 Gigabit")
        .network_bandwidth(18.75, 18.75)
        .flexible_ena_queues(true)
        .ena_queue_limits(64, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r6id.16xlarge")
        .cores_in_steps_of(ICE_LAKE_CORE_STEP)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .instance_store(2, 1_900)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .flexible_ena_queues(true)
        // Fifteen interfaces of eight queues each.
        .ena_queue_limits(120, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r6id.24xlarge")
        .cores_in_steps_of(ICE_LAKE_CORE_STEP)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .instance_store(4, 1_425)
        .network("37.5 Gigabit")
        .network_bandwidth(37.5, 37.5)
        .flexible_ena_queues(true)
        .ena_queue_limits(120, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .host_features(false, false),
    // The size that holds the whole host, and the first offered an Elastic Fabric Adapter.
    PublishedInstanceTypeFacts::of("r6id.32xlarge")
        .cores_in_steps_of(ICE_LAKE_CORE_STEP)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .instance_store(4, 1_900)
        .network("50 Gigabit")
        .network_bandwidth(ICE_LAKE_HOST_GBPS, ICE_LAKE_HOST_GBPS)
        .flexible_ena_queues(true)
        .ena_queue_limits(120, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r6id.metal")
        .ebs(40_000, 160_000, 40_000, 160_000)
        // A bare metal instance's volumes come out of the larger attachment pool the whole host
        // carries; its local devices are the host's own hardware rather than attachments.
        .ebs_attachments(31)
        .instance_store(4, 1_900)
        .network("50 Gigabit")
        .network_bandwidth(ICE_LAKE_HOST_GBPS, ICE_LAKE_HOST_GBPS)
        // A bare metal guest drives the adapter itself, so the ceiling one of its interfaces may be
        // given is published while the card's own queue total, which no hypervisor is there to
        // redistribute, is not.
        .ena_queue_limit_per_interface(ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .efa(1)
        // A bare metal guest drives the adapter directly, so it carries the adapter's own Scalable
        // Reliable Datagram transport rather than a hypervisor's.
        .ena_srd(true)
        .processor("Intel", ICE_LAKE_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE),
];

/// The EBS bandwidth, in Mbps, the sizes of this host below its dedicated share can REACH: the
/// ceiling each of those sizes' rows names, whatever share of it the size sustains.
const ICE_LAKE_BURST_MBPS: i32 = 10_000;

/// And the I/O operations per second they can reach, on the same terms.
const ICE_LAKE_BURST_IOPS: i32 = 40_000;

/// The network bandwidth, in Gbps, of a WHOLE host of this generation: the figure the published
/// column of the size that holds all of it names.
const ICE_LAKE_HOST_GBPS: f64 = 50.0;

/// The sustained all-core frequency, in GHz, of the Intel Xeon 8375C (Ice Lake) part this host
/// runs, as the EC2 User Guide's "Instance types" chapter publishes it.
const ICE_LAKE_SUSTAINED_GHZ: f64 = 3.5;

/// The step the published core counts of a size of this host go up in (`VCpuInfo$ValidCores`) from
/// the `2xlarge`: its cores are enabled a PAIR at a time, so the counts such a size publishes are
/// the even ones up to its own.
const ICE_LAKE_CORE_STEP: i32 = 2;
