// SPDX-License-Identifier: CC0-1.0

//! The published rows of the compute optimized family with local NVMe devices on the newest AWS
//! Graviton hardware, read through [`super::published_instance_type_facts`] like every other row
//! of the catalog.
//!
//! The family is the hardware of its sibling without the `d`
//! ([`super::newest_generation_graviton_rows`]) carrying that host's local NVMe devices, so what
//! that hardware generation publishes it publishes at every size: the bandwidth weightings a
//! launch may ask for, which the families whose network and EBS split is fixed publish none of;
//! the shorter idle timeout its connection tracking holds an established TCP connection for; no
//! interface attachment from a secondary network, so no private address at all is available on
//! one; and no copying of a session's packets under its guest. Its processor runs its cores at a
//! sustained [`NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ`], whatever the size.
//!
//! The EBS figures are the family's rows of "Amazon EBS optimized instance types", which are the
//! share of its host each size holds: the host carries 72,000 Mbps and 288,000 IOPS across its
//! 192 vCPUs, so a size sustains 375 Mbps and 1,500 IOPS per vCPU — and the sizes below the one
//! whose share reaches the published ceiling burst up to that ceiling, 12,000 Mbps and 48,000
//! IOPS, instead. The two narrowest sizes are the rows that do NOT follow from that share: their
//! published IOPS are the 2,500 and 3,600 of the table's floor rather than the share's 1,500 and
//! 3,000. Its EBS volumes are attached
//! to EBS hardware of the type's own, so every size reports the `dedicated` kind of limit
//! and the volumes its row publishes — 32 of them up to the `12xlarge`, then 48, 64 and 128 as
//! the size grows, and the volumes a whole host of this generation holds on the BARE METAL size.
//!
//! What the `d` adds is the published store: the share of the host's three 3,800 GB devices each
//! size holds, which is a whole device where the share is one and slices of every device where it
//! is not — no function of the size, since a quarter of the host carries three 950 GB devices
//! while a third of it carries one whole 3,800 GB one. Local data is what a reboot migration
//! cannot carry over, so no size of the family is offered it, and CloudWatch action based
//! recovery — which brings an instance up on another host, where that data is not — is offered on
//! none of them either, while the PTP hardware clock of this hardware generation is offered on
//! every size.
//!
//! Everything about the NETWORK of a size of this family is the figure its sibling without the
//! `d` publishes at the same size ([`super::newest_generation_graviton_rows`]), the two being one
//! host read twice: the interfaces it takes and the private IPv4 addresses each of them carries
//! from the published "IP addresses per network interface per instance type" table — the whole
//! host taking [`WHOLE_HOST_NETWORK_INTERFACES`] interfaces of
//! [`WHOLE_HOST_IPV4_PER_INTERFACE`] addresses and the smallest size two interfaces; the share of
//! the host's [`NEWEST_GENERATION_GRAVITON_HOST_GBPS`] Gigabit it sustains and the ceiling it
//! bursts to, which the "Network performance" column reads as `Up to` that ceiling below the
//! host's dedicated share and as the sustained figure itself from that share up; and the ENA queue
//! figures of that host's adapter — an interface given its own vCPUs' worth of queues up to the
//! sixteen the adapter hands a size that SHARES the host and the
//! [`NEWEST_GENERATION_GRAVITON_ENA_QUEUES`] of the whole adapter on the sizes that hold it, one
//! card holding the queues its published interfaces are given together, one interface reaching at
//! most the published ceiling of its size, and no card taking an interface beyond the ones its
//! size publishes.

use super::*;

/// The step the published core counts of a WIDE size of this hardware go up in
/// (`VCpuInfo$ValidCores`): its cores are enabled a PAIR at a time rather than one by one, so
/// the counts published for such a size are the even ones up to its own.
///
/// Read by the memory optimized family on the same host
/// ([`super::newest_generation_graviton_storage_memory_rows`]) as well: one host, one published
/// way of enabling its cores.
pub(super) const GRAVITON_CORE_PAIR_STEP: i32 = 2;

/// And the smallest count such a size publishes: its published list starts at two pairs rather
/// than at one.
pub(super) const GRAVITON_MINIMUM_PAIRED_CORES: i32 = 4;

/// The published hardware facts of the newest generation AWS Graviton compute optimized family
/// with local NVMe devices, one row per type.
pub(super) static NEWEST_GENERATION_GRAVITON_STORAGE_COMPUTE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("c9gd.medium")
        .ebs(380, 2_500, 12_000, 48_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 59)
        .network("Up to 15 Gigabit")
        // The share of the host's bandwidth this size sustains under that ceiling: the figure
        // its sibling without the `d` publishes at this size, the two being one host.
        .network_bandwidth(0.55, 15.0)
        .interfaces(2)
        // The published row of this size, which is the one its `large` carries: the two
        // narrowest sizes of this hardware differ in the interfaces they attach, not in the
        // addresses each one holds.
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
    PublishedInstanceTypeFacts::of("c9gd.large")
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
    PublishedInstanceTypeFacts::of("c9gd.xlarge")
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
    PublishedInstanceTypeFacts::of("c9gd.2xlarge")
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
    PublishedInstanceTypeFacts::of("c9gd.4xlarge")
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
    PublishedInstanceTypeFacts::of("c9gd.8xlarge")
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
    PublishedInstanceTypeFacts::of("c9gd.12xlarge")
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
    PublishedInstanceTypeFacts::of("c9gd.16xlarge")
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
    PublishedInstanceTypeFacts::of("c9gd.24xlarge")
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
    PublishedInstanceTypeFacts::of("c9gd.48xlarge")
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
    PublishedInstanceTypeFacts::of("c9gd.metal-48xl")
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
