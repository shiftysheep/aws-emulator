// SPDX-License-Identifier: CC0-1.0

//! The published rows of the memory optimized family with local NVMe devices on the newest AWS
//! Graviton hardware, read through [`super::published_instance_type_facts`] like every other row
//! of the catalog.
//!
//! The family sits on the same host as the compute optimized family with the same `d`
//! ([`super::newest_generation_graviton_storage_compute_rows`]) — one host of 192 vCPUs carrying
//! three 3,800 GB local NVMe devices — and differs from it only in the memory it is offered per
//! vCPU, which follows from its name and not from its hardware. So every HARDWARE figure of a
//! size is that host's: the four EBS figures, the local devices, the network performance and the
//! Gbps figure its card carries, the interfaces a size takes and the addresses each of those
//! carries, the ENA queue counts of that host's adapter, and the core counts a size can be
//! configured with.
//!
//! The EBS figures are the host's rows of "Amazon EBS optimized instance types": the host
//! carries 72,000 Mbps and 288,000 IOPS across its 192 vCPUs, so a size sustains 375 Mbps and
//! 1,500 IOPS per vCPU, and the sizes below the one whose share reaches the published ceiling
//! burst up to that ceiling, 12,000 Mbps and 48,000 IOPS, instead. The two narrowest sizes are
//! the rows that do NOT follow from that share: their published IOPS are the 2,500 and 3,600 of
//! the table's floor. Its EBS volumes
//! are attached to EBS hardware of the type's own, so a virtualized size reports the `dedicated`
//! kind of limit and the volumes its row publishes, while the BARE METAL size holds the
//! attachment limit of a whole host of this generation and reports the `dedicated` kind.
//!
//! The `d` adds the published store: the share of the host's three devices each size holds,
//! which is a whole device where the share is one and slices of every device where it is not.
//! Local data is what a reboot migration cannot carry over, so NO size of the family is offered
//! it — nor CloudWatch action based recovery, which brings an instance up on another host where
//! that data is not — while the PTP hardware clock of this hardware generation is offered on
//! every size. The bare metal size publishes the HOST's own features otherwise: the ENA Express
//! transport sits on its Nitro card whether or not a hypervisor sits under the guest, while the
//! virtual trusted platform module, which the hypervisor provides, is not offered on it.
//!
//! What the hardware generation publishes at every size: the bandwidth weightings a launch may
//! ask for, the shorter idle timeout its connection tracking holds an established TCP connection
//! for, no interface attachment from a secondary network — so no private address at all is
//! available on one — and no copying of a session's packets under its guest. The ENA queue
//! figures are that host's adapter's: an interface is given its own vCPUs' worth of queues up to
//! the sixteen the adapter hands a size that SHARES the host and the
//! [`NEWEST_GENERATION_GRAVITON_ENA_QUEUES`] of the whole adapter on the sizes that hold it; one
//! card holds the queues its published interfaces are given together; one interface may be given
//! at most the published ceiling of its size; and no card takes an interface beyond the ones its
//! size publishes.

use super::*;
// The core ladder of this host, read from the rows of the compute optimized family that sits on
// it: one host, one published way of enabling its cores, rather than the same figures written
// twice.
use super::newest_generation_graviton_storage_compute_rows::{
    GRAVITON_CORE_PAIR_STEP, GRAVITON_MINIMUM_PAIRED_CORES,
};

/// The published hardware facts of the newest generation AWS Graviton memory optimized family
/// with local NVMe devices, one row per type.
pub(super) static NEWEST_GENERATION_GRAVITON_STORAGE_MEMORY_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("r9gd.medium")
        .ebs(380, 2_500, 12_000, 48_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 59)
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
        .ipv4_per_secondary_interface(0)
        .host_features(false, true),
    PublishedInstanceTypeFacts::of("r9gd.large")
        .ebs(760, 3_600, 12_000, 48_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 118)
        .network("Up to 15 Gigabit")
        .network_bandwidth(1.0, 15.0)
        .ipv4_per_interface(20)
        .ena_queues(2)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .ena_srd(false)
        .nitro_enclaves(true)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .host_features(false, true),
    PublishedInstanceTypeFacts::of("r9gd.xlarge")
        .ebs(1_500, 6_000, 12_000, 48_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 237)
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
        .ipv4_per_secondary_interface(0)
        .host_features(false, true),
    PublishedInstanceTypeFacts::of("r9gd.2xlarge")
        .ebs(3_000, 12_000, 12_000, 48_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 474)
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
        .ipv4_per_secondary_interface(0)
        .host_features(false, true),
    PublishedInstanceTypeFacts::of("r9gd.4xlarge")
        .ebs(6_000, 24_000, 12_000, 48_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 950)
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
        .ipv4_per_secondary_interface(0)
        .host_features(false, true),
    PublishedInstanceTypeFacts::of("r9gd.8xlarge")
        .ebs(12_000, 48_000, 12_000, 48_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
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
        .ipv4_per_secondary_interface(0)
        .host_features(false, true),
    PublishedInstanceTypeFacts::of("r9gd.12xlarge")
        .ebs(18_000, 72_000, 18_000, 72_000)
        .dedicated_ebs_attachments(32)
        // A quarter of the host: half of each of its three devices.
        .instance_store(3, 950)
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
        .ipv4_per_secondary_interface(0)
        .host_features(false, true),
    PublishedInstanceTypeFacts::of("r9gd.16xlarge")
        .ebs(24_000, 96_000, 24_000, 96_000)
        .dedicated_ebs_attachments(48)
        // A third of the host: one of its three devices, whole.
        .instance_store(1, 3_800)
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
        .ipv4_per_secondary_interface(0)
        .host_features(false, true),
    PublishedInstanceTypeFacts::of("r9gd.24xlarge")
        .ebs(36_000, 144_000, 36_000, 144_000)
        .dedicated_ebs_attachments(64)
        // Half the host: half of each of its three devices.
        .instance_store(3, 1_900)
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
        .ipv4_per_secondary_interface(0)
        .host_features(false, true),
    PublishedInstanceTypeFacts::of("r9gd.48xlarge")
        .ebs(72_000, 288_000, 72_000, 288_000)
        .dedicated_ebs_attachments(128)
        // The whole host: its three devices, whole.
        .instance_store(3, 3_800)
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
        .host_features(false, true)
        .efa(1),
    PublishedInstanceTypeFacts::of("r9gd.metal-48xl")
        .ebs(72_000, 288_000, 72_000, 288_000)
        // The volumes a whole host of this generation holds attached, which are attached to EBS
        // hardware of the type's own rather than out of a pool shared with its other devices.
        .dedicated_ebs_attachments(79)
        .instance_store(3, 3_800)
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
        // The host's own features rather than a hypervisor's: the ENA Express transport sits on
        // its Nitro card whether or not a hypervisor sits under the guest, while the virtual
        // trusted platform module and the move to another host on a user-initiated reboot — both
        // of which the hypervisor provides — are not offered on a bare metal size, and neither is
        // CloudWatch action based recovery, which no size of a family holding local data is
        // offered.
        .ena_srd(true)
        .auto_recovery(false)
        .nitro_tpm(false)
        .host_features(false, true),
];
