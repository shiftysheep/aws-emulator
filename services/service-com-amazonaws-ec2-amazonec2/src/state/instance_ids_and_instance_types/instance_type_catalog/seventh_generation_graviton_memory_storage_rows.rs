// SPDX-License-Identifier: CC0-1.0

//! The published rows of the seventh generation AWS Graviton memory optimized family WITH local
//! NVMe devices, read through [`super::published_instance_type_facts`] like every other row of the
//! catalog.
//!
//! The family is one host read twice with its sibling without the `d`
//! ([`super::seventh_generation_graviton_memory_rows`]) and publishes the Graviton3 generation's
//! own ladder at every size: its rows of "Amazon EBS optimized instance types" — a baseline the
//! sizes below the `8xlarge` burst above, up to 10,000 Mbps and 40,000 IOPS, dedicated bandwidth
//! from that size up, reaching 20,000 Mbps and 80,000 IOPS on the sizes that hold the whole host —
//! and that generation's network column: up to 12.5 Gigabit at the three narrowest sizes, up to 15
//! at the two above them, then the 15, 22.5 and 30 Gigabit the dedicated sizes sustain. The text of
//! an `Up to` column names the CEILING alone, so each such row carries beside it the share of the
//! host's 30 Gigabit the size sustains under it — the figure its network card reports — and the
//! `xlarge`'s sustained EBS bandwidth carries a fraction of an Mbps, which is why its published
//! megabytes are finer than the whole Mbps its integer member can hold.
//!
//! What the Graviton3 generation publishes about its adapter: the number of ENA queues cannot be
//! changed at any size; ENA Express reaches the two sizes above the one that carries the family's
//! whole dedicated share and the bare metal size; the Elastic Fabric Adapter only the two sizes
//! that hold the whole host; and an interface attachment from a secondary network is offered on no
//! size, so no private address at all is available on one. An enclave is offered from two vCPUs up
//! on this architecture rather than from the four an x86 type needs, so the `large` size carries
//! one. Local data is what a reboot migration cannot carry over, so NO size of the family is
//! offered the move to another host on a user-initiated reboot, nor CloudWatch action based
//! recovery, while the PTP hardware clock of this hardware generation is offered on every size, the
//! bare metal one included. That bare metal size takes the 31 EBS volumes published for a bare
//! metal instance rather than what its shared attachment pool leaves.

use super::*;
// The sustained frequency of the AWS Graviton3 processor this family's host carries, read from
// the rows of its sibling without the `d`: one host, one published frequency, rather than the same
// figure written twice.
use super::seventh_generation_graviton_memory_rows::GRAVITON3_SUSTAINED_GHZ as GRAVITON3_MEMORY_SUSTAINED_GHZ;

/// The published hardware facts of the seventh generation AWS Graviton memory optimized family
/// with local NVMe devices, one row per type.
pub(super) static SEVENTH_GENERATION_GRAVITON_MEMORY_STORAGE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("r7gd.medium")
        .previous_generation()
        .ebs(315, 2_500, 10_000, 40_000)
        .instance_store(1, 59)
        .network("Up to 12.5 Gigabit")
        // The share of the host's 30 Gigabit this size sustains under that ceiling, which the
        // `Up to` of its column does not name.
        .network_bandwidth(0.52, GRAVITON3_NARROW_BURST_GBPS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_MEMORY_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7gd.large")
        .previous_generation()
        .ebs(630, 3_600, 10_000, 40_000)
        .instance_store(1, 118)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON3_NARROW_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", GRAVITON3_MEMORY_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7gd.xlarge")
        .previous_generation()
        .ebs(1_250, 6_000, 10_000, 40_000)
        // The sustained bandwidth of this row carries a fraction of an Mbps, so its two readings
        // do not divide into each other: the integer Mbps member reports the whole 1,250 below the
        // figure while the MB/s one publishes the megabytes of the whole figure.
        .ebs_baseline_throughput(GRAVITON3_XLARGE_BASELINE_MEGABYTES_PER_SECOND)
        .instance_store(1, 237)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.876, GRAVITON3_NARROW_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_MEMORY_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7gd.2xlarge")
        .previous_generation()
        .ebs(2_500, 12_000, 10_000, 40_000)
        .instance_store(1, 474)
        .network("Up to 15 Gigabit")
        .network_bandwidth(3.75, GRAVITON3_WIDE_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_MEMORY_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7gd.4xlarge")
        .previous_generation()
        .ebs(5_000, 20_000, 10_000, 40_000)
        .instance_store(1, 950)
        .network("Up to 15 Gigabit")
        .network_bandwidth(7.5, GRAVITON3_WIDE_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_MEMORY_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7gd.8xlarge")
        .previous_generation()
        .ebs(10_000, 40_000, 10_000, 40_000)
        .instance_store(1, 1_900)
        .network("15 Gigabit")
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_MEMORY_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7gd.12xlarge")
        .previous_generation()
        .ebs(15_000, 60_000, 15_000, 60_000)
        .instance_store(2, 1_425)
        .network("22.5 Gigabit")
        .efa(0)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_MEMORY_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7gd.16xlarge")
        .previous_generation()
        .ebs(20_000, 80_000, 20_000, 80_000)
        .instance_store(2, 1_900)
        .network("30 Gigabit")
        .efa(1)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_MEMORY_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7gd.metal")
        .previous_generation()
        .ebs(20_000, 80_000, 20_000, 80_000)
        // The volumes a bare metal instance of this generation publishes, rather than what its
        // shared attachment pool leaves once its local devices are counted.
        .ebs_attachments(31)
        .instance_store(2, 1_900)
        .network("30 Gigabit")
        .efa(1)
        // The ENA Express transport sits on the Nitro card whether or not a hypervisor sits under
        // the guest, so the bare metal size is offered it where the virtualized sizes below the
        // family's dedicated share are not.
        .ena_srd(true)
        .flexible_ena_queues(false)
        .processor("AWS", GRAVITON3_MEMORY_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .auto_recovery(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
];
