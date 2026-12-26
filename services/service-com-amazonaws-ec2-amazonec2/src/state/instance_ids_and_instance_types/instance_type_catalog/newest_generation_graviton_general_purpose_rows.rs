// SPDX-License-Identifier: CC0-1.0

//! The published rows of the general purpose family on the newest AWS Graviton hardware with NO
//! local instance store, read through [`super::published_instance_type_facts`] like every other
//! row of the catalog.
//!
//! The family is carved out of the SAME host as the memory optimized one with no local devices
//! ([`super::newest_generation_graviton_memory_rows`]) — one host of 192 vCPUs — so every
//! HARDWARE figure of a size is the figure that family's row of the same width carries: the four
//! EBS figures and the volumes the size holds attached, the published "Network performance"
//! column and the Gbps figure its card carries, the interfaces it attaches and the private
//! addresses each of those takes, the ENA queue counts of the host's adapter, the sustained
//! frequency of its processor and the core counts it can be configured with. Two families on one
//! host publish ONE set of figures, and what differs between them is the memory offered per vCPU,
//! which follows from the name rather than from the hardware — so no row below publishes memory
//! or vCPUs.
//!
//! What the hardware generation publishes, it publishes at every size of this family too: the
//! bandwidth weightings a launch may ask for, the shorter idle timeout its connection tracking
//! holds an established TCP connection for, no interface attachment from a secondary network — so
//! no private address at all is available on one — and no copying of a session's packets under its
//! guest. A size with nothing stored on the host can be recovered by a CloudWatch action and
//! carried over to another host on a user-initiated reboot, which is what the derivation already
//! answers for a family with no local devices, so no virtualized row restates it.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! network performance and the ENA queue counts of its adapter), the "Amazon EBS optimized
//! instance types" table (the four EBS figures per size), "Instance volume limits" (how many
//! volumes a size holds attached and whether that limit is the volumes' own), the "IP addresses
//! per network interface per instance type" table, "Connection tracking timeouts" and the "CPU
//! cores and threads per CPU core per instance type" table.

use super::*;
// The EBS ceiling the narrow sizes of this host burst to, and the core ladder its cores are
// enabled in: both are the HOST's, so they are read from the tables of the families already
// carved out of it rather than written again here.
use super::newest_generation_graviton_memory_rows::{
    NEWEST_GENERATION_GRAVITON_BURST_IOPS, NEWEST_GENERATION_GRAVITON_BURST_MBPS,
};
use super::newest_generation_graviton_storage_compute_rows::{
    GRAVITON_CORE_PAIR_STEP, GRAVITON_MINIMUM_PAIRED_CORES,
};

/// The published hardware facts of the newest generation AWS Graviton general purpose family
/// with no local instance store, one row per type.
pub(super) static NEWEST_GENERATION_GRAVITON_GENERAL_PURPOSE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("m9g.medium")
        .ebs(380, 2_500, NEWEST_GENERATION_GRAVITON_BURST_MBPS, NEWEST_GENERATION_GRAVITON_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        // The figure the published column of a one-vCPU size of this host names under that
        // ceiling: the one every family carved out of the host publishes at this width.
        .network_bandwidth(0.55, 15.0)
        .interfaces(2)
        // The published "IP addresses per network interface per instance type" row of this size,
        // which is the one its `large` carries: the two narrowest sizes of this hardware differ in
        // the interfaces they attach, not in the addresses each one holds.
        .ipv4_per_interface(20)
        // Two interfaces of the ONE queue a one-vCPU guest's adapter hands each of them.
        .ena_queue_limits(2, 1)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .ena_srd(false)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m9g.large")
        .ebs(760, 3_600, NEWEST_GENERATION_GRAVITON_BURST_MBPS, NEWEST_GENERATION_GRAVITON_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        .network_bandwidth(1.0, 15.0)
        .ipv4_per_interface(20)
        .ena_queues(2)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .ena_srd(false)
        // An enclave is offered from two vCPUs up on this architecture, below the floor an x86
        // size needs for one.
        .nitro_enclaves(true)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m9g.xlarge")
        .ebs(1_500, 6_000, NEWEST_GENERATION_GRAVITON_BURST_MBPS, NEWEST_GENERATION_GRAVITON_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        .network_bandwidth(2.1, 15.0)
        .ipv4_per_interface(30)
        .ena_queues(4)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .ena_srd(false)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m9g.2xlarge")
        .ebs(3_000, 12_000, NEWEST_GENERATION_GRAVITON_BURST_MBPS, NEWEST_GENERATION_GRAVITON_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network_bandwidth(4.25, 17.0)
        .ipv4_per_interface(30)
        .ena_queues(8)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .ena_srd(false)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m9g.4xlarge")
        .ebs(6_000, 24_000, NEWEST_GENERATION_GRAVITON_BURST_MBPS, NEWEST_GENERATION_GRAVITON_BURST_IOPS)
        .dedicated_ebs_attachments(32)
        .network_bandwidth(8.5, 17.0)
        .ipv4_per_interface(50)
        .ena_queues(8)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .ena_srd(false)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // The first size whose share of the host's EBS allocation IS the ceiling the narrower sizes
    // burst to, and the first offered ENA Express.
    PublishedInstanceTypeFacts::of("m9g.8xlarge")
        .ebs(
            NEWEST_GENERATION_GRAVITON_BURST_MBPS,
            NEWEST_GENERATION_GRAVITON_BURST_IOPS,
            NEWEST_GENERATION_GRAVITON_BURST_MBPS,
            NEWEST_GENERATION_GRAVITON_BURST_IOPS,
        )
        .dedicated_ebs_attachments(32)
        .network_bandwidth(17.0, 17.0)
        .interfaces(10)
        .ipv4_per_interface(50)
        .ena_queues(8)
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m9g.12xlarge")
        .ebs(18_000, 72_000, 18_000, 72_000)
        .dedicated_ebs_attachments(32)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .interfaces(12)
        .ipv4_per_interface(50)
        .ena_queues(16)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m9g.16xlarge")
        .ebs(24_000, 96_000, 24_000, 96_000)
        .dedicated_ebs_attachments(48)
        .network_bandwidth(34.0, 34.0)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(16)
        .ena_queue_limits(256, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        // The cores of this hardware are enabled in PAIRS from four up, so the published counts
        // of a size wide enough to hold more than one pair are the even ones from four to its own.
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m9g.24xlarge")
        .ebs(36_000, 144_000, 36_000, 144_000)
        .dedicated_ebs_attachments(64)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(16)
        .ena_queue_limits(384, 128)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m9g.48xlarge")
        .ebs(72_000, 288_000, 72_000, 288_000)
        .dedicated_ebs_attachments(128)
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .network_bandwidth(
            NEWEST_GENERATION_GRAVITON_HOST_GBPS,
            NEWEST_GENERATION_GRAVITON_HOST_GBPS,
        )
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(NEWEST_GENERATION_GRAVITON_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .efa(1),
    PublishedInstanceTypeFacts::of("m9g.metal-48xl")
        .ebs(72_000, 288_000, 72_000, 288_000)
        // The volumes a whole host of this generation holds attached, which are attached to EBS
        // hardware of the type's own rather than out of a pool shared with its interfaces.
        .dedicated_ebs_attachments(79)
        .network_bandwidth(
            NEWEST_GENERATION_GRAVITON_HOST_GBPS,
            NEWEST_GENERATION_GRAVITON_HOST_GBPS,
        )
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(NEWEST_GENERATION_GRAVITON_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .efa(1)
        // The host's own features rather than a hypervisor's: the ENA Express transport and the
        // PTP hardware clock sit on its Nitro card whether or not a hypervisor sits under the
        // guest, and CloudWatch action based recovery is the host's to make for an instance with
        // nothing stored on it — while the move to another host on a user-initiated reboot, which
        // the hypervisor performs, is not offered on a bare metal size.
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(false, true),
];
