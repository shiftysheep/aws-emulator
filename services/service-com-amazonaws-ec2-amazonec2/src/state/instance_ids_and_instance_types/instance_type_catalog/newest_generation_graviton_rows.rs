// SPDX-License-Identifier: CC0-1.0

//! The published rows of the compute optimized family on the newest AWS Graviton hardware,
//! read through [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! What this hardware generation publishes that no size multiplier yields: its network and EBS
//! bandwidth is CONFIGURABLE, so every size publishes the weightings a launch may ask for
//! (the families whose split is fixed publish none at all); its EBS volumes are attached to
//! EBS hardware of the type's own rather than out of the pool shared with its interfaces, so a
//! virtualized size reports the `dedicated` kind of limit while the bare metal size shares its
//! host's pool; its connection tracking holds an established TCP connection for the shorter
//! idle timeout the newest hardware publishes; it takes no interface attachment from a
//! secondary network, so no private address at all is available on one; and the packets of a
//! session cannot be copied under its guest. The Elastic Fabric Adapter is offered on the two
//! sizes that hold a whole host.
//!
//! The bare metal size runs the caller's software on the host with no hypervisor under it, and
//! what it publishes is the HOST's own features rather than a hypervisor's: CloudWatch action
//! based recovery is the host's to make, the PTP hardware clock and the ENA Express transport
//! sit on its Nitro card whether or not a hypervisor sits under the guest, and the move to
//! another host on a user-initiated reboot and the virtual trusted platform module — both of
//! which the hypervisor provides — are not offered on it.
//!
//! The EBS figures are the family's rows of "Amazon EBS optimized instance types", which are the
//! share of its host each size holds: the host carries 72,000 Mbps and 288,000 IOPS across its
//! 192 vCPUs, so a size sustains 375 Mbps and 1,500 IOPS per vCPU — and the sizes below the one
//! whose share reaches the published ceiling burst up to that ceiling, 12,000 Mbps and 48,000
//! IOPS, instead. The two narrowest sizes are the rows that do NOT follow from that share: their
//! published bandwidth is above it and their published IOPS are the 2,500 and 3,600 of the
//! table's floor rather than the share's 1,500 and 3,000.
//!
//! The family is the HARDWARE of its sibling with local NVMe devices
//! ([`super::newest_generation_graviton_storage_compute_rows`]) without those devices, so the
//! figures of that host it publishes are the same at every size — one ladder read twice: the EBS
//! rows above, the EBS volumes each size holds, the interfaces it takes and the addresses each of
//! them carries from the published "IP addresses per network interface per instance type" table,
//! and the network ladder — a "Network performance" column that reads `Up to` its ceiling below
//! the host's dedicated share and the figure the size sustains from that share up, which is its
//! own share of the host's [`NEWEST_GENERATION_GRAVITON_HOST_GBPS`] Gigabit. The ceiling a
//! bursting size reaches is its own published figure rather than one ceiling for the family: the
//! narrowest sizes burst to 15 Gigabit and the two below the dedicated share to the 17 the
//! `8xlarge` sustains.
//!
//! The cores of this host are enabled a PAIR at a time from two pairs up, so the two sizes wide
//! enough to hold more than one pair — the `16xlarge`, a third of the host, and the `48xlarge`,
//! the whole of it — publish the even counts from four up to their own, which is the ladder the
//! family's sibling with local NVMe devices publishes at those same widths: one host, one
//! published way of enabling its cores.
//!
//! The ENA queue figures are that host's adapter's: an interface is given its own vCPUs' worth
//! of queues by default up to the sixteen the adapter hands a size that SHARES the host, and the
//! [`NEWEST_GENERATION_GRAVITON_ENA_QUEUES`] of the whole adapter on the sizes that hold the
//! host; one card holds the queues its published interfaces are given together; and one
//! interface may be given up to the published ceiling of the size — the power of two its vCPUs
//! reach, up to the [`WHOLE_HOST_ENA_QUEUES_PER_INTERFACE`] of a whole host — out of the queues
//! the card's other interfaces give up.
//!
//! The NETWORK figure a size publishes is its share of that host's
//! [`NEWEST_GENERATION_GRAVITON_HOST_GBPS`] Gigabit as the published column writes it: the share
//! itself to one decimal place, a sub-Gigabit share to two, which is why a size whose exact
//! share carries further digits publishes the rounded figure rather than the quotient — and the
//! narrowest size, the one vCPU whose share is the smallest fraction the ladder holds, publishes
//! the figure of the host's own one-vCPU column rather than that fraction.

use super::*;
// The step this host enables its cores in, and where its published lists start, read from the
// rows of the family carved out of the SAME host with local NVMe devices: one host, one published
// way of enabling its cores rather than the same pair of figures written twice.
use super::newest_generation_graviton_storage_compute_rows::{
    GRAVITON_CORE_PAIR_STEP, GRAVITON_MINIMUM_PAIRED_CORES,
};

/// The published hardware facts of the newest generation AWS Graviton compute optimized
/// family's instance types, one row per type.
pub(super) static NEWEST_GENERATION_GRAVITON_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // C9g — compute optimized on the newest AWS Graviton hardware, with no local instance
    // store. The sizes below the `8xlarge` sustain their share of the family's EBS bandwidth
    // and burst to its published ceiling; from that size up the share passes the ceiling and
    // the bandwidth is dedicated, up to the whole host's own figure, which the two widest sizes
    // reach and cannot pass.
    PublishedInstanceTypeFacts::of("c9g.medium")
        .ebs(380, 2_500, 12_000, 48_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        // The figure the published column of a one-vCPU size of this host names under that
        // ceiling, which is NOT the quotient its share of the host's Gigabit yields: the figure
        // every family carved out of the host publishes at this width.
        .network_bandwidth(0.55, 15.0)
        .interfaces(2)
        // The published "IP addresses per network interface per instance type" row of this
        // size, which is the one its `large` carries: the two narrowest sizes of this hardware
        // differ in the interfaces they attach, not in the addresses each one holds.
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
        .host_features(true, true),
    PublishedInstanceTypeFacts::of("c9g.large")
        .ebs(760, 3_600, 12_000, 48_000)
        .dedicated_ebs_attachments(32)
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
        .host_features(true, true),
    PublishedInstanceTypeFacts::of("c9g.xlarge")
        .ebs(1_500, 6_000, 12_000, 48_000)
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
        .ipv4_per_secondary_interface(0)
        .host_features(true, true),
    PublishedInstanceTypeFacts::of("c9g.2xlarge")
        .ebs(3_000, 12_000, 12_000, 48_000)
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
        .ipv4_per_secondary_interface(0)
        .host_features(true, true),
    PublishedInstanceTypeFacts::of("c9g.4xlarge")
        .ebs(6_000, 24_000, 12_000, 48_000)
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
        .ipv4_per_secondary_interface(0)
        .host_features(true, true),
    PublishedInstanceTypeFacts::of("c9g.8xlarge")
        .ebs(12_000, 48_000, 12_000, 48_000)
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
        .ipv4_per_secondary_interface(0)
        .host_features(true, true),
    PublishedInstanceTypeFacts::of("c9g.12xlarge")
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
        .ipv4_per_secondary_interface(0)
        .host_features(true, true),
    PublishedInstanceTypeFacts::of("c9g.16xlarge")
        .ebs(24_000, 96_000, 24_000, 96_000)
        .dedicated_ebs_attachments(48)
        .network_bandwidth(34.0, 34.0)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        // A third of the host: wide enough to hold more than one of the core pairs this hardware
        // enables at a time, so its published counts are the even ones from four up to its own.
        .cores_in_steps_of(GRAVITON_CORE_PAIR_STEP)
        .cores_from(GRAVITON_MINIMUM_PAIRED_CORES)
        .ena_queues(16)
        .ena_queue_limits(256, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AWS", NEWEST_GENERATION_GRAVITON_SUSTAINED_GHZ)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .host_features(true, true),
    PublishedInstanceTypeFacts::of("c9g.24xlarge")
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
        .ipv4_per_secondary_interface(0)
        .host_features(true, true),
    PublishedInstanceTypeFacts::of("c9g.48xlarge")
        .ebs(72_000, 288_000, 72_000, 288_000)
        .dedicated_ebs_attachments(128)
        // The whole host, whose cores are enabled a pair at a time like every other size of it.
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
        // ONE Elastic Fabric Adapter, as the bare metal size of the same width publishes: the
        // one adapter the host's single network card carries.
        .efa(1),
    PublishedInstanceTypeFacts::of("c9g.metal-48xl")
        .ebs(72_000, 288_000, 72_000, 288_000)
        // The volumes a whole host of this generation holds attached: the published figure of a
        // bare metal size of this hardware, whose volumes are attached to EBS hardware of the
        // type's own rather than out of a pool shared with its other devices.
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
        // ONE Elastic Fabric Adapter: the published figure of a bare metal size of this
        // hardware, whose guest drives the one adapter its card carries.
        .efa(1)
        .auto_recovery(true)
        .ena_srd(true)
        // The trusted platform module the published list of the types offered NitroTPM leaves
        // every bare metal instance out of, and the move to another host on a user-initiated
        // reboot, which needs the hypervisor a bare metal size has none of.
        .nitro_tpm(false)
        .host_features(false, true),
];
