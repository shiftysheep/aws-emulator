// SPDX-License-Identifier: CC0-1.0

//! The published rows of the seventh generation AWS Graviton general purpose family with NO
//! local instance store, read through [`super::published_instance_type_facts`] like every other
//! row of the catalog.
//!
//! The family is the hardware of its sibling with the `d` — the ladder the catalog's own table
//! holds — without that host's local NVMe devices, and it shares the host with the memory
//! optimized family of the same generation
//! ([`super::seventh_generation_graviton_memory_rows`]), so all three publish ONE host's EBS and
//! network figures and this ladder reads them off the same tables.
//!
//! Its EBS figures are the Graviton3 rows of "Amazon EBS optimized instance types": the sizes
//! below the `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and 40,000 IOPS,
//! and the bandwidth is dedicated from that size up, reaching the host's own 20,000 Mbps and
//! 80,000 IOPS on the two sizes that hold one. The `xlarge`'s sustained figure carries a FRACTION
//! of an Mbps, so its two readings do not divide into each other: the integer Mbps member reports
//! the whole figure below it while the MB/s one publishes the megabytes of the whole. Its volumes
//! come out of the pool shared with its interfaces, which — the family carrying no local devices —
//! leaves the limit that pool's own arithmetic counts, so no virtualized row carries a figure for
//! it, while the BARE METAL size publishes the 31 volumes a bare metal instance of this generation
//! takes.
//!
//! The NETWORK column of a size is that host's: up to 12.5 Gigabit at the three narrowest sizes,
//! up to 15 at the two above them, then the 15, 22.5 and 30 Gigabit the dedicated sizes sustain.
//! The text of an `Up to` column names the CEILING alone and not the share the size sustains under
//! it, so each such row carries that share beside it — the size's own step of the host's 30
//! Gigabit, which is the figure its network card reports.
//!
//! What the family's adapter publishes: the number of ENA queues cannot be changed at any size,
//! and ENA Express reaches the two sizes above the one that carries the family's whole dedicated
//! share and the bare metal size. No size takes an interface attachment from a secondary network,
//! so no private address at all is available on one. The smallest size takes two interfaces of
//! four private addresses each rather than the count its step of the size ladder publishes, an
//! enclave is offered from two vCPUs up on this architecture — so the `large` size carries one —
//! and the Elastic Fabric Adapter is offered on the two sizes that hold the whole host. That bare
//! metal size runs the caller's software on the host with no hypervisor under it and publishes the
//! HOST's own features: CloudWatch action based recovery and the move to another host on a
//! user-initiated reboot are the host's to make, and the PTP hardware clock sits on its Nitro card
//! whether or not a hypervisor sits under the guest.

use super::seventh_generation_graviton_memory_rows::GRAVITON3_SUSTAINED_GHZ;
use super::*;

/// The published hardware facts of the seventh generation AWS Graviton general purpose family's
/// instance types, one row per type.
pub(super) static SEVENTH_GENERATION_GRAVITON_GENERAL_PURPOSE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("m7g.medium")
        .ebs(315, 2_500, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        // The share of the host's 30 Gigabit this size sustains under that ceiling, which the
        // `Up to` of its column does not name.
        .network_bandwidth(0.52, GRAVITON3_NARROW_BURST_GBPS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7g.large")
        .ebs(630, 3_600, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON3_NARROW_BURST_GBPS)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", GRAVITON3_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7g.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        // The megabytes of the whole sustained figure, which carries a fraction of an Mbps the
        // integer member cannot hold — the published MB/s column of this row of the Graviton3
        // host's EBS table, the same one the memory optimized ladder on that host publishes for
        // its own `xlarge` (`seventh_generation_graviton_memory_rows`, `r7g.xlarge`) and the
        // general purpose ladder WITH local NVMe for `m7gd.xlarge`: one host, one figure, so the
        // three are written from the same column rather than derived from the Mbps member.
        .ebs_baseline_throughput(GRAVITON3_XLARGE_BASELINE_MEGABYTES_PER_SECOND)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.876, GRAVITON3_NARROW_BURST_GBPS)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7g.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .network("Up to 15 Gigabit")
        .network_bandwidth(3.75, GRAVITON3_WIDE_BURST_GBPS)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7g.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .network("Up to 15 Gigabit")
        .network_bandwidth(7.5, GRAVITON3_WIDE_BURST_GBPS)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7g.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .network("15 Gigabit")
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7g.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .network("22.5 Gigabit")
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7g.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .network("30 Gigabit")
        .flexible_ena_queues(false)
        .efa(1)
        .processor("AWS", GRAVITON3_SUSTAINED_GHZ)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7g.metal")
        .ebs(20_000, 80_000, 20_000, 80_000)
        // The volumes a bare metal instance of this generation publishes, rather than what its
        // shared attachment pool leaves.
        .ebs_attachments(31)
        .network("30 Gigabit")
        // The ENA Express transport sits on the Nitro card whether or not a hypervisor sits under
        // the guest, so the bare metal size is offered it where the narrower virtualized sizes
        // are not.
        .ena_srd(true)
        .flexible_ena_queues(false)
        .efa(1)
        .processor("AWS", GRAVITON3_SUSTAINED_GHZ)
        .auto_recovery(true)
        // The move to another host on a user-initiated reboot is the HOST's to make with no
        // hypervisor under the guest, and the PTP hardware clock of this generation sits on the
        // Nitro card either way.
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
];
