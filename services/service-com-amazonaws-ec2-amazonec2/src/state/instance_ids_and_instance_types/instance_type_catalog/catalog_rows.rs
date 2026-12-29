// SPDX-License-Identifier: CC0-1.0

//! The published rows of the families the catalog's module root still carries, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! Split out of [`super`] so that file holds the row TYPE and the builder that writes one while
//! this one holds the rows themselves, the way every per-family file beside it does. The table
//! is one `static` rather than one per family because the families here share the hosts and the
//! published columns their comments name, so a figure is read off one host's table once.

use super::*;

/// The published hardware facts of the instance types recorded so far, one row per type.
///
/// Read through [`published_instance_type_facts`]. The rows are grouped by family, and each
/// family's comment says where its figures come from: the family's own specification page
/// (vCPUs, memory, instance store devices, network performance, accelerators), the
/// "Amazon EBS optimized instance types" table (the four EBS figures), "Instance volume
/// limits" (the EBS attachment limit and whether it is dedicated), and the "IP addresses per
/// network interface per instance type" table (the interface limits).
pub(super) static PUBLISHED_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // C5ad — compute optimized, 2nd generation AMD EPYC 7002 series (7R32) at a sustained
    // 3.3 GHz, with local NVMe SSD devices. The family's EBS figures are DEDICATED from
    // `8xlarge` up — 3,170 Mbps and 13,300 IOPS there, then its own figure per size — and the
    // four sizes below it burst to that dedicated figure from a baseline that is their share
    // of the figures the family's largest size carries; the `4xlarge` publishes HALF the
    // dedicated figures of the `8xlarge`, bandwidth and IOPS alike, rather than the four IOPS
    // per Mbps the three smaller sizes carry, exactly as the family's sibling with no local
    // store does. The devices come out of the shared attachment pool, so the EBS volume limit each
    // size reports is what the pool leaves and these rows leave it unset. Dedicated Hosts are
    // not offered on the family, hibernation is not (a local instance store cannot be carried
    // over one), and neither reboot migration nor a PTP hardware clock is on this hardware
    // generation. The whole family's cores sit on ONE processor socket — its largest size
    // carries the 48 of an EPYC 7R32 — and that processor enables them a core at a time within
    // one compute complex and a whole complex beyond it, so the counts published for a size are
    // every one up to a complex's four and then the multiples of four up to its own.
    PublishedInstanceTypeFacts::of("c5ad.large")
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(200, 800, 3_170, 13_300)
        .instance_store(1, 75)
        .network("Up to 10 Gigabit")
        .network_bandwidth(EPYC_ROME_LARGE_BASELINE_GBPS, EPYC_ROME_BURST_GBPS)
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("c5ad.xlarge")
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(400, 1_600, 3_170, 13_300)
        .instance_store(1, 150)
        .network("Up to 10 Gigabit")
        .network_bandwidth(EPYC_ROME_XLARGE_BASELINE_GBPS, EPYC_ROME_BURST_GBPS)
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("c5ad.2xlarge")
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(800, 3_200, 3_170, 13_300)
        .instance_store(1, 300)
        .network("Up to 10 Gigabit")
        .network_bandwidth(EPYC_ROME_2XLARGE_BASELINE_GBPS, EPYC_ROME_BURST_GBPS)
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("c5ad.4xlarge")
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(1_580, 6_600, 3_170, 13_300)
        .instance_store(2, 300)
        .network("Up to 10 Gigabit")
        .network_bandwidth(EPYC_ROME_4XLARGE_BASELINE_GBPS, EPYC_ROME_BURST_GBPS)
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("c5ad.8xlarge")
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(3_170, 13_300, 3_170, 13_300)
        .instance_store(2, 600)
        .network("10 Gigabit")
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("c5ad.12xlarge")
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .instance_store(2, 900)
        .network("12 Gigabit")
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("c5ad.16xlarge")
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(6_300, 26_700, 6_300, 26_700)
        .instance_store(2, 1_200)
        .network("20 Gigabit")
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("c5ad.24xlarge")
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(2, 1_900)
        .network("20 Gigabit")
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false)
        .host_features(false, false),
    // C8g — compute optimized on AWS Graviton4, at a sustained 2.8 GHz on the sizes whose cores
    // sit on ONE processor socket and 2.7 on the two that carry both, with no local instance
    // store. The family's network and EBS bandwidth is CONFIGURABLE, so every size publishes the
    // bandwidth weightings a launch may ask for. Its EBS figures are the Graviton4 compute
    // ladder's rows of "Amazon EBS optimized instance types": the sizes below the `8xlarge`
    // publish a baseline they burst above, up to 10,000 Mbps and 40,000 IOPS, and the bandwidth
    // is dedicated from that size up, reaching 40,000 Mbps and 240,000 IOPS on the sizes that
    // hold the whole host. Those volumes are attached to EBS hardware of the type's own rather
    // than out of the pool shared with the interfaces, so the limit every size reports is the
    // EBS devices' own and is of the `dedicated` kind: 32 volumes up to the `12xlarge`, then 48,
    // 64 and 128 as the size grows, while each bare metal size reports its host's own limit — 79
    // volumes on the whole host and 39 on the half of it the smaller one holds. The network
    // figures are the family's published ones, up to 12.5 and up to 15 Gigabit below the
    // `8xlarge` and its share of the host's 50 from there up; the smallest size takes two
    // interfaces of four private addresses each rather than the count its step of the size
    // ladder publishes. The family takes no interface attachment from a secondary network, so no
    // private address at all is available on one, the number of ENA queues cannot be changed on
    // its adapter and the packets of a session cannot be copied under its guest. The Elastic
    // Fabric Adapter is offered on the two sizes that hold the whole host and on both bare metal
    // ones, which are also offered CloudWatch action based recovery, reboot migration and a
    // local PTP hardware clock; ENA Express is offered from the `8xlarge` up, the sizes under it
    // carrying less dedicated network bandwidth than its transport needs. An enclave is offered
    // from two vCPUs up on this architecture rather than from the four an x86 type needs, so the
    // `large` size carries one, and the `48xlarge` — the size that holds the whole host — takes
    // its cores all at once, so the one count it publishes is its default.
    PublishedInstanceTypeFacts::of("c8g.medium")
        .ebs(315, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        // The share of the host's 30 Gigabit this size sustains under that ceiling, which the
        // `Up to` of its column does not name: the share grows with the size's vCPUs up to the
        // one that carries the whole figure, and the published column truncates it to three
        // decimals.
        .network_bandwidth(0.52, GRAVITON4_COMPUTE_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.large")
        .ebs(630, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON4_COMPUTE_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .nitro_enclaves(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.875, GRAVITON4_COMPUTE_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        .network_bandwidth(3.75, GRAVITON4_COMPUTE_WIDE_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        .network_bandwidth(7.5, GRAVITON4_COMPUTE_WIDE_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("22.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("30 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .network("40 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.8)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.48xlarge")
        // The size holds both of its host's processor sockets, so it takes its cores one per
        // socket from two cores on each.
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.7)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .network("40 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.8)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8g.metal-48xl")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .network("50 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.7)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // C8gd — the same Graviton4 compute hardware as C8g above, carrying local NVMe devices, so
    // every figure of the C8g rows holds here and the rows add the family's published store: the
    // share of the host's devices each size holds, which is one device of a size of its own up to
    // the `8xlarge` and whole or half 1,900 GB devices above it. Because the local data of an
    // instance store cannot be carried over to another host, no size of the family is offered
    // CloudWatch action based recovery or reboot migration, the bare metal ones included — while
    // the PTP hardware clock of this hardware generation is offered on every size.
    PublishedInstanceTypeFacts::of("c8gd.medium")
        .ebs(315, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 59)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.52, GRAVITON4_COMPUTE_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.large")
        .ebs(630, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 118)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON4_COMPUTE_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .nitro_enclaves(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 237)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.875, GRAVITON4_COMPUTE_NARROW_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 474)
        .network("Up to 15 Gigabit")
        .network_bandwidth(3.75, GRAVITON4_COMPUTE_WIDE_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 950)
        .network("Up to 15 Gigabit")
        .network_bandwidth(7.5, GRAVITON4_COMPUTE_WIDE_BURST_GBPS)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
        .network("15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .instance_store(3, 950)
        .network("22.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .instance_store(2, 1_900)
        .network("30 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .instance_store(3, 1_900)
        .network("40 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.8)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.48xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .instance_store(6, 1_900)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.7)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .instance_store(3, 1_900)
        .network("40 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.8)
        .ena_srd(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8gd.metal-48xl")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .instance_store(6, 1_900)
        .network("50 Gigabit")
        .ena_queues(GRAVITON4_FULL_ENA_QUEUES)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.7)
        .ena_srd(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // C5a — compute optimized on the AMD EPYC 7R32 at a sustained 3.3 GHz, with no local
    // instance store, and a family AWS's "Previous generation instances" page lists, so no size
    // of it is the latest generation of its family.
    // The family's EBS bandwidth doubles up the ladder and is DEDICATED from
    // the 8xlarge up, the four sizes below that one bursting to the 8xlarge's figure; the
    // `4xlarge` publishes HALF the dedicated figures of that size, bandwidth and IOPS alike,
    // rather than the four IOPS per Mbps the three smaller sizes carry. Its EBS
    // volumes come out of the shared Nitro attachment pool, which the derivation above already
    // counts, so these rows leave that limit unset. The family is offered on NO Dedicated Host
    // and supports no On-Demand hibernation. Its cores sit on the ONE socket of an EPYC 7R32,
    // the same processor its sibling with local NVMe devices carries, and that processor enables
    // them a core at a time within one compute complex and a whole complex beyond it, so the
    // counts published for a size are every one up to a complex's four and then the multiples of
    // four up to its own.
    //
    // Its network figures are the host's published ones: the four narrowest sizes sustain the
    // share of it their vCPUs carry and burst to the host's 10 Gigabit, and from the `8xlarge`
    // up each size reports the dedicated figure published for it. Each of its interfaces is
    // given the [`EPYC_ROME_ENA_QUEUES_PER_INTERFACE`] queues its adapter carries, whatever the
    // size.
    PublishedInstanceTypeFacts::of("c5a.large")
        .previous_generation()
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(200, 800, 3_170, 13_300)
        .network("Up to 10 Gigabit")
        .network_bandwidth(EPYC_ROME_LARGE_BASELINE_GBPS, EPYC_ROME_BURST_GBPS)
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5a.xlarge")
        .previous_generation()
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(400, 1_600, 3_170, 13_300)
        .network("Up to 10 Gigabit")
        .network_bandwidth(EPYC_ROME_XLARGE_BASELINE_GBPS, EPYC_ROME_BURST_GBPS)
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5a.2xlarge")
        .previous_generation()
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(800, 3_200, 3_170, 13_300)
        .network("Up to 10 Gigabit")
        .network_bandwidth(EPYC_ROME_2XLARGE_BASELINE_GBPS, EPYC_ROME_BURST_GBPS)
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5a.4xlarge")
        .previous_generation()
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(1_580, 6_600, 3_170, 13_300)
        .network("Up to 10 Gigabit")
        .network_bandwidth(EPYC_ROME_4XLARGE_BASELINE_GBPS, EPYC_ROME_BURST_GBPS)
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5a.8xlarge")
        .previous_generation()
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(3_170, 13_300, 3_170, 13_300)
        .network("10 Gigabit")
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5a.12xlarge")
        .previous_generation()
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .network("12 Gigabit")
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5a.16xlarge")
        .previous_generation()
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(6_300, 26_700, 6_300, 26_700)
        .network("20 Gigabit")
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5a.24xlarge")
        .previous_generation()
        .cores_in_complexes_of(EPYC_ROME_CORES_PER_COMPLEX)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .network("20 Gigabit")
        .ena_queues(EPYC_ROME_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", 3.3)
        .dedicated_hosts(false)
        .hibernation(false),
    // C5n — the C5 family's hardware built for the NETWORK, on the same Intel Xeon Platinum
    // 8000 series (Skylake) processors at a sustained 3.4 GHz and with no local instance
    // store at any size. Two columns are the family's own rather than the C5 ladder's: its
    // memory, 5.25 GiB per two vCPUs (which is not a whole number of GiB per vCPU, so the
    // smaller sizes are stated in MiB), and its network performance — the four smallest sizes
    // burst up to 25 Gigabit, the `9xlarge` carries half of the host's 100 and the two
    // full-size rows carry all of it. Its EBS figures are the family's own rows of "Amazon
    // EBS optimized instance types": the three smallest sizes publish a baseline they burst
    // above, up to 4,750 Mbps and 20,000 IOPS, and the bandwidth is dedicated from the
    // `4xlarge` up. The Elastic Fabric Adapter is offered from the `9xlarge` up ("Elastic
    // Fabric Adapter"), which is below the size an adapter is first offered at elsewhere in
    // the catalog. The hibernation prerequisites do not name this family, so NO size of it
    // hibernates. The published core counts go up in twos from the `xlarge` and start at four
    // on the `18xlarge`, whose published list begins above that step, while the bare metal
    // size publishes every count; that size's EBS volumes are attached beside the shared
    // pool rather than out of it, so it holds the 31 volumes "Instance volume limits"
    // publishes for a bare metal instance, it is offered the legacy BIOS boot mode alone, it
    // supports CloudWatch action based recovery — which the sizes with no instance store
    // already do — and it supports reboot migration, the move to another host being the
    // HOST's to make and not the hypervisor's that a bare metal instance has none of. The
    // network figures are the family's own published pair per size — the Gbps each size
    // sustains and the Gbps it reaches, the four narrowest sizes sustaining 3, 5, 10 and 15
    // of the 25 Gigabit they burst to, the `9xlarge` holding half the host and the two
    // full-size rows the whole of it — which is neither the size's share of the host nor a
    // multiple of the size below it; and each interface is given the queues the family's
    // adapter publishes for the size, eight on the three narrowest sizes and the adapter's
    // full thirty-two from the `4xlarge` up ([`C5N_ENA_QUEUES_PER_INTERFACE`]).
    PublishedInstanceTypeFacts::of("c5n.large")
        .memory_mib(5_376)
        .ebs(650, 4_000, 4_750, 20_000)
        .network("Up to 25 Gigabit")
        .network_bandwidth(3.0, C5N_BURST_GBPS)
        .ena_queues(C5N_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.4)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5n.xlarge")
        .memory_mib(10_752)
        .cores_in_steps_of(2)
        .ebs(1_150, 6_000, 4_750, 20_000)
        .network("Up to 25 Gigabit")
        .network_bandwidth(5.0, C5N_BURST_GBPS)
        .ena_queues(C5N_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.4)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5n.2xlarge")
        .memory_mib(21_504)
        .cores_in_steps_of(2)
        .ebs(2_300, 10_000, 4_750, 20_000)
        .network("Up to 25 Gigabit")
        .network_bandwidth(10.0, C5N_BURST_GBPS)
        .ena_queues(C5N_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.4)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5n.4xlarge")
        .memory_mib(43_008)
        .cores_in_steps_of(2)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .network("Up to 25 Gigabit")
        .network_bandwidth(15.0, C5N_BURST_GBPS)
        .ena_queues(C5N_FULL_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.4)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5n.9xlarge")
        .memory_gib(96)
        .cores_in_steps_of(2)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .network("50 Gigabit")
        // Half of the family's 100 Gigabit host, held dedicated: the figure the size
        // sustains IS the figure it reaches.
        .network_bandwidth(50.0, 50.0)
        .ena_queues(C5N_FULL_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .processor("Intel", 3.4)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5n.18xlarge")
        .memory_gib(192)
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .network("100 Gigabit")
        .network_bandwidth(C5N_HOST_GBPS, C5N_HOST_GBPS)
        .ena_queues(C5N_FULL_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .processor("Intel", 3.4)
        .hibernation(false),
    PublishedInstanceTypeFacts::of("c5n.metal")
        .memory_gib(192)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .ebs_attachments(31)
        .network("100 Gigabit")
        .network_bandwidth(C5N_HOST_GBPS, C5N_HOST_GBPS)
        .ena_queues(C5N_FULL_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .processor("Intel", 3.4)
        .auto_recovery(true)
        .host_features(true, false)
        .boot_modes(&["legacy-bios"]),
    // C6g — compute optimized on AWS Graviton2, at a sustained 2.5 GHz, with no local instance
    // store. Its EBS figures are the Graviton2 compute ladder's rows of "Amazon EBS optimized
    // instance types": the sizes below the `4xlarge` publish a baseline they burst above, up to
    // 4,750 Mbps and 20,000 IOPS, and the bandwidth is dedicated from that size up. The network
    // figures are the family's published ones — up to 10 Gigabit below the `8xlarge`, then 12,
    // 20 and the host's 25 — carried as the pair each row SUSTAINS and can reach, since the
    // text of an `Up to` column names the ceiling alone and not the share the size sustains
    // under it; each of its interfaces is given the eight ENA queues its adapter carries,
    // whatever the vCPUs of the size, and its smallest size takes two interfaces of four
    // private addresses each rather than the count its step of the size ladder publishes. The
    // volumes
    // come out of the shared attachment pool, so the virtualized sizes leave the limit the
    // derivation above counts, while the bare metal size takes the 31 EBS volumes published for
    // a bare metal instance and IS offered CloudWatch action based recovery. ENA Express is not
    // offered on this hardware generation — the adapter that carries it arrives with the
    // network optimized sibling — and the Elastic Fabric Adapter is offered on no size. An
    // enclave is offered from two vCPUs up on this architecture rather than from the four an
    // x86 type needs, so the `large` size carries one; the bare metal size is offered reboot
    // migration and copies a session's packets for Traffic Mirroring, while it carries no local
    // PTP hardware clock.
    PublishedInstanceTypeFacts::of("c6g.medium")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(315, 2_500, 4_750, 20_000)
        .network("Up to 10 Gigabit")
        .network_bandwidth(
            GRAVITON2_COMPUTE_MEDIUM_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6g.large")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(630, 3_600, 4_750, 20_000)
        .network("Up to 10 Gigabit")
        .network_bandwidth(
            GRAVITON2_COMPUTE_LARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .nitro_enclaves(true),
    PublishedInstanceTypeFacts::of("c6g.xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(1_188, 6_000, 4_750, 20_000)
        .network("Up to 10 Gigabit")
        .network_bandwidth(
            GRAVITON2_COMPUTE_XLARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6g.2xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(2_375, 12_000, 4_750, 20_000)
        .network("Up to 10 Gigabit")
        .network_bandwidth(
            GRAVITON2_COMPUTE_2XLARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6g.4xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .network("Up to 10 Gigabit")
        .network_bandwidth(
            GRAVITON2_COMPUTE_4XLARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6g.8xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .network("12 Gigabit")
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6g.12xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(14_250, 50_000, 14_250, 50_000)
        .network("20 Gigabit")
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6g.16xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .network("25 Gigabit")
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6g.metal")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .ebs_attachments(31)
        .network("25 Gigabit")
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .auto_recovery(true)
        .host_features(true, false)
        .traffic_mirroring(true),
    // C6in — compute optimized built for the network, on the same Ice Lake host at the same
    // sustained 3.5 GHz and with no local instance store. The family carries up to 200 Gigabit
    // of network and 100 Gbps of EBS bandwidth on its largest size, each size taking its
    // published share of both, so its EBS figures are the `n` ladder's rows of "Amazon EBS
    // optimized instance types": a baseline the sizes below the `8xlarge` burst above, up to
    // 25,000 Mbps and 100,000 IOPS, then dedicated bandwidth from that size up to 100,000 Mbps
    // and 400,000 IOPS. The adapter takes a configurable number of ENA queues, ENA Express is
    // offered from the size that carries the family's whole dedicated share up, and the
    // Elastic Fabric Adapter only on the two sizes that hold the whole host — which carry TWO
    // cards and so two Elastic Fabric Adapters, one per card. The family takes no interface
    // attachment from a secondary network, so no address at all is available on one, and
    // carries no local PTP hardware clock. Its two largest sizes publish core counts that go
    // up in twos from four rather than every count up to their default, the sizes below them
    // publishing every count. Its bare metal size is offered the legacy BIOS boot
    // mode alone, supports CloudWatch action based recovery and reboot migration — having no
    // local device whose data either would have to carry over, and the move to another host
    // being the HOST's to make and not the hypervisor's it has none of — and takes the 31 EBS
    // volumes published for a bare metal instance.
    //
    // The network figures of each size are the host's published ones, the same ladder its
    // general purpose sibling publishes: the share of the host's 200 Gigabit the size sustains
    // and the ceiling its column names, then the figure it sustains outright from the
    // `8xlarge` up. The two sizes that hold the whole host take eight interfaces PER CARD — so
    // sixteen for the instance — and each of their two cards carries the instance's whole
    // published bandwidth while publishing the ceiling that card reaches
    // ([`NETWORK_OPTIMIZED_ICE_LAKE_CARD_PERFORMANCE`]). The adapter's queue figures are the
    // host's own: the queues one interface is given by default, which a size narrower than that
    // count publishes its own vCPUs as, the queues one card holds — those interfaces' own
    // together — and the ceiling one interface may be given.
    PublishedInstanceTypeFacts::of("c6in.large")
        // The smallest size's published share of its host is 1,562.5 Mbps — 15,625 tenths of
        // an Mbps — which the integer bandwidth member reports as 1,562 while the throughput
        // member carries the megabytes of the whole figure.
        .ebs_in_tenth_mbps(15_625, 6_250, 250_000, 100_000)
        .network("Up to 25 Gigabit")
        .network_bandwidth(3.125, 25.0)
        .flexible_ena_queues(true)
        // Three interfaces of the two queues this size's adapter hands each of them, and the
        // two vCPUs of the size as the most one interface may be given.
        .ena_queues(2)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c6in.xlarge")
        .ebs(3_125, 12_500, 25_000, 100_000)
        .network("Up to 30 Gigabit")
        .network_bandwidth(6.25, 30.0)
        .flexible_ena_queues(true)
        // Four interfaces of four queues each, and four vCPUs to give them to.
        .ena_queues(4)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c6in.2xlarge")
        .ebs(6_250, 25_000, 25_000, 100_000)
        .network("Up to 40 Gigabit")
        .network_bandwidth(12.5, 40.0)
        .flexible_ena_queues(true)
        .ena_queues(8)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c6in.4xlarge")
        .ebs(12_500, 50_000, 25_000, 100_000)
        .network("Up to 50 Gigabit")
        .network_bandwidth(25.0, 50.0)
        .flexible_ena_queues(true)
        // Eight interfaces of the eight queues this size's adapter hands each of them, and the
        // sixteen vCPUs of the size as the most one interface may be given.
        .ena_queues(8)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c6in.8xlarge")
        .ebs(25_000, 100_000, 25_000, 100_000)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(128, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        // The eight-interface card of this adapter takes two interfaces beyond the ones the
        // size publishes once its queues are redistributed.
        .additional_flexible_interfaces(2)
        .efa(0)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c6in.12xlarge")
        .ebs(37_500, 150_000, 37_500, 150_000)
        .network("75 Gigabit")
        .network_bandwidth(75.0, 75.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(128, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        // The queues this size's card holds leave room for four interfaces beyond the eight it
        // publishes once they are redistributed.
        .additional_flexible_interfaces(4)
        .efa(0)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c6in.16xlarge")
        .ebs(50_000, 200_000, 50_000, 200_000)
        .network("100 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .flexible_ena_queues(true)
        // Fifteen interfaces of sixteen queues each, and one interface beyond them.
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(240, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(1)
        .efa(0)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c6in.24xlarge")
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(75_000, 300_000, 75_000, 300_000)
        .network("150 Gigabit")
        .network_bandwidth(150.0, 150.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(480, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        // Fifteen interfaces, and nine beyond them: the queues this size's card holds leave
        // room for the whole host's interface count once they are redistributed.
        .additional_flexible_interfaces(9)
        .efa(0)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c6in.32xlarge")
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(100_000, 400_000, 100_000, 400_000)
        .network("200 Gigabit")
        // The whole host's 200 Gigabit, which EACH of its two cards carries — a card of a
        // multi-card type is the instance's network adapter rather than a share of it — while
        // each card's own column names the ceiling that card reaches.
        .network_bandwidth(200.0, 200.0)
        .network_card(NETWORK_OPTIMIZED_ICE_LAKE_CARD_PERFORMANCE)
        // Eight interfaces per card, so the sixteen its two cards take together.
        .interfaces(16)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(256, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(4)
        .efa(2)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c6in.metal")
        .ebs(100_000, 400_000, 100_000, 400_000)
        .ebs_attachments(31)
        .network("200 Gigabit")
        .network_bandwidth(200.0, 200.0)
        .network_card(NETWORK_OPTIMIZED_ICE_LAKE_CARD_PERFORMANCE)
        .interfaces(16)
        // The guest drives the adapter directly, so an interface is given the adapter's full
        // count of queues by default; the queues of the card as a whole cannot be
        // redistributed with no hypervisor to redistribute them, so no total is published.
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .efa(2)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .auto_recovery(true)
        .host_features(true, false)
        .ipv4_per_secondary_interface(0)
        .boot_modes(&["legacy-bios"]),
    // C7g — compute optimized on AWS Graviton3, at a sustained 2.6 GHz, with no local
    // instance store. Its EBS figures are the Graviton3 compute ladder's rows of "Amazon EBS
    // optimized instance types": the sizes below the `8xlarge` publish a baseline they burst
    // above, up to 10,000 Mbps and 40,000 IOPS, and the bandwidth is dedicated from that size
    // up, reaching the host's 20,000 Mbps and 80,000 IOPS on the sizes that hold it whole. The
    // network figures are the family's published ones — up to 12.5 Gigabit at the three
    // smallest sizes and up to 15 at the two above them, then the 15, 22.5 and 30 Gigabit the
    // dedicated sizes carry — each row carrying the pair it SUSTAINS and can reach, since the
    // text of an `Up to` column names the ceiling alone and not the share the size sustains
    // under it: that share is the size's own step of the host's 30 Gigabit, counted off its
    // vCPUs. ENA Express is offered on the two sizes above the one that
    // carries the family's whole dedicated share and on the bare metal size, and the Elastic
    // Fabric Adapter on the two sizes that hold the whole host. Its smallest size takes two
    // interfaces of four private addresses each rather than the count its step of the size
    // ladder publishes, and an enclave is offered from two vCPUs up on this architecture rather
    // than from the four an x86 type needs, so the `large` size carries one. The hardware
    // generation takes no configurable ENA queue count and no interface attachment from a
    // secondary network — so no address at all is available on one — and carries no local PTP
    // hardware clock, while reboot migration IS offered, on the bare metal size too. The host
    // carries one Graviton3 socket whose cores are configured one at a time, which is what the
    // derivation counts, so no row publishes a step; the bare metal size takes the 31 EBS
    // volumes published for a bare metal instance and supports CloudWatch action based
    // recovery.
    PublishedInstanceTypeFacts::of("c7g.medium")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(315, 2_500, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.52, GRAVITON3_NARROW_BURST_GBPS)
        // The queues one interface is given by default grow with the size on this generation —
        // a queue pair per vCPU — so the one-vCPU size is given a single pair where the `large`
        // is given two and the `2xlarge` the eight its adapter hands out at most.
        .ena_queues(1)
        .interfaces(2)
        .ipv4_per_interface(4)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7g.large")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(630, 3_600, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON3_NARROW_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7g.xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(1_250, 6_000, 10_000, 40_000)
        // The sustained figure of this one width carries a fraction finer than the tenth of an
        // Mbps the row above holds, so its published MB/s column is not the eighth of the whole
        // 1,250 Mbps the integer member reports: the megabytes are carried as published.
        .ebs_baseline_throughput(GRAVITON3_XLARGE_BASELINE_MEGABYTES_PER_SECOND)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.876, GRAVITON3_NARROW_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7g.2xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .network("Up to 15 Gigabit")
        .network_bandwidth(3.75, GRAVITON3_WIDE_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7g.4xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .network("Up to 15 Gigabit")
        .network_bandwidth(7.5, GRAVITON3_WIDE_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7g.8xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .network("15 Gigabit")
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7g.12xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .network("22.5 Gigabit")
        .efa(0)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7g.16xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .network("30 Gigabit")
        .efa(1)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7g.metal")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .ebs_attachments(31)
        .network("30 Gigabit")
        .efa(1)
        .ena_srd(true)
        .processor("AWS", 2.6)
        .auto_recovery(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // C7gd — the C7g host with local NVMe SSD. It is the SAME Graviton3 hardware as the family
    // above, so it publishes that family's rows of "Amazon EBS optimized instance types" and
    // its network figures unchanged — a baseline the sizes below the `8xlarge` burst above, up
    // to 10,000 Mbps and 40,000 IOPS, dedicated bandwidth from that size up, and up to 12.5
    // Gigabit of network at the three smallest sizes, up to 15 at the two above them, then the
    // 15, 22.5 and 30 Gigabit of the dedicated sizes. What the `d` adds is the local store, and
    // its device SIZE is what the family's specification publishes per size while the device
    // COUNT only grows at the two largest sizes: the figures below are that published column,
    // not a multiple of the size in the type's name. The devices come out of the attachment
    // pool the type shares with its interfaces and its EBS volumes, so the EBS limit each size
    // reports is what that pool leaves — except on the bare metal size, which publishes the 31
    // volumes a bare metal instance takes. The rest of the family's capabilities are the C7g
    // ones: the smallest size takes two interfaces of four private addresses each, an enclave is
    // offered from the `large` size up on this architecture, the Elastic Fabric Adapter only on
    // the two sizes that hold the whole host, ENA Express on the two sizes above the one that
    // carries the family's whole dedicated share and on the bare metal size, and the hardware
    // generation takes no configurable ENA queue count and no interface attachment from a
    // secondary network, with no local PTP hardware clock while reboot migration IS offered.
    // Because the local data of an instance store cannot be carried over to another host, no
    // size of the family is offered reboot migration or CloudWatch action based recovery, the
    // bare metal one included — while the PTP hardware clock of this hardware generation is
    // offered on every size.
    PublishedInstanceTypeFacts::of("c7gd.medium")
        .previous_generation()
        .dedicated_hosts(true)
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
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7gd.large")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(630, 3_600, 10_000, 40_000)
        .instance_store(1, 118)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON3_NARROW_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7gd.xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(1_250, 6_000, 10_000, 40_000)
        // The sustained bandwidth of this row carries a fraction of an Mbps, so its two readings
        // do not divide into each other: the integer Mbps member reports the whole 1,250 below
        // the figure while the MB/s one publishes the megabytes of the whole figure.
        .ebs_baseline_throughput(GRAVITON3_XLARGE_BASELINE_MEGABYTES_PER_SECOND)
        .instance_store(1, 237)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.876, GRAVITON3_NARROW_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7gd.2xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .instance_store(1, 474)
        .network("Up to 15 Gigabit")
        .network_bandwidth(3.75, GRAVITON3_WIDE_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7gd.4xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .instance_store(1, 950)
        .network("Up to 15 Gigabit")
        .network_bandwidth(7.5, GRAVITON3_WIDE_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7gd.8xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .instance_store(1, 1_900)
        .network("15 Gigabit")
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7gd.12xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .instance_store(2, 1_425)
        .network("22.5 Gigabit")
        .efa(0)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7gd.16xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .instance_store(2, 1_900)
        .network("30 Gigabit")
        .efa(1)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7gd.metal")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .ebs_attachments(31)
        .instance_store(2, 1_900)
        .network("30 Gigabit")
        .efa(1)
        .ena_srd(true)
        .processor("AWS", 2.6)
        .auto_recovery(false)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // C7gn — compute optimized built for the NETWORK, on AWS Graviton3E at a sustained 2.6 GHz
    // and with no local instance store. Its published network column is the family's own ladder —
    // up to 25, 30, 40 and 50 Gigabit on the four smallest sizes, then the share of the host's
    // 200 the dedicated sizes carry (50, 100, 150 and 200) — and its EBS column is the family's
    // rows of "Amazon EBS optimized instance types": a baseline that is the size's share of the
    // host's sustained 33,333 Mbps and 133,333 IOPS, each share published rounded to the whole
    // figure nearest it, and a maximum that is the size's own ceiling, 10,000 Mbps and 40,000
    // IOPS up to the `4xlarge` and the share of the host's 40,000 Mbps and 160,000 IOPS above it.
    // So no size of this family sustains its ceiling: the largest ones publish 33,333 Mbps of
    // baseline under a 40,000 Mbps maximum. The adapter of this family takes no configurable
    // number of ENA queues and no interface attachment from a secondary network — so no private
    // address at all is available on one — the packets of a session cannot be copied under its
    // guest, it carries no local PTP hardware clock, and Nitro Enclaves is offered on every size
    // but the narrowest, whose single vCPU leaves nothing to carve an enclave out of, and the
    // bare metal one, which has no hypervisor to carve it;
    // ENA Express is offered from the `4xlarge`, the first size carrying a dedicated network
    // share, up, and on the bare metal size. Reboot migration IS offered, on the bare metal size
    // too, and that size is offered CloudWatch action based recovery and takes the 31 EBS volumes
    // "Instance volume limits" publishes for a bare metal instance, while the trusted platform
    // module its row publishes none of is the one the published list of the types offered NitroTPM
    // leaves every bare metal instance out of — the virtualized sizes of the family are offered
    // one. The smallest size takes two
    // interfaces of four private addresses each rather than the count its step of the size ladder
    // publishes.
    PublishedInstanceTypeFacts::of("c7gn.medium")
        .ebs(521, 2_083, 10_000, 40_000)
        .network("Up to 25 Gigabit")
        // The share of the host's 200 Gigabit this size sustains under that ceiling, which the
        // `Up to` of its column does not name: the host carries that figure across the 64 vCPUs
        // of the size that holds it whole, so a size sustains 3.125 Gigabit per vCPU.
        .network_bandwidth(3.125, 25.0)
        .interfaces(2)
        .ipv4_per_interface(4)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .nitro_enclaves(false)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c7gn.large")
        .ebs(1_042, 4_167, 10_000, 40_000)
        .network("Up to 30 Gigabit")
        .network_bandwidth(6.25, 30.0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c7gn.xlarge")
        .ebs(2_083, 8_333, 10_000, 40_000)
        .network("Up to 40 Gigabit")
        .network_bandwidth(12.5, 40.0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c7gn.2xlarge")
        .ebs(4_167, 16_667, 10_000, 40_000)
        .network("Up to 50 Gigabit")
        .network_bandwidth(25.0, 50.0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c7gn.4xlarge")
        .ebs(8_333, 33_333, 10_000, 40_000)
        .network("50 Gigabit")
        // A queue per vCPU, which this host's adapter hands out up to the count its own rows
        // publish — well above the ceiling an ordinary adapter of the generation stops at.
        .ena_queues(16)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c7gn.8xlarge")
        .ebs(16_667, 66_667, 20_000, 80_000)
        .network("100 Gigabit")
        .ena_queues(NETWORK_OPTIMIZED_GRAVITON_ENA_QUEUES)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c7gn.12xlarge")
        .ebs(25_000, 100_000, 30_000, 120_000)
        .network("150 Gigabit")
        .ena_queues(NETWORK_OPTIMIZED_GRAVITON_ENA_QUEUES)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c7gn.16xlarge")
        .ebs(33_333, 133_333, 40_000, 160_000)
        .network("200 Gigabit")
        .ena_queues(NETWORK_OPTIMIZED_GRAVITON_ENA_QUEUES)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c7gn.metal")
        .ebs(33_333, 133_333, 40_000, 160_000)
        .ebs_attachments(31)
        .network("200 Gigabit")
        .ena_queues(NETWORK_OPTIMIZED_GRAVITON_ENA_QUEUES)
        .ena_srd(true)
        .flexible_ena_queues(false)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .processor("AWS", 2.6)
        .auto_recovery(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // C7i — compute optimized, 4th generation Intel Xeon Scalable (Sapphire Rapids) at a
    // sustained 3.2 GHz, with no local instance store. It sits on the same 192-vCPU host as its
    // general purpose sibling M7i, so its EBS figures are that host's rows of "Amazon EBS
    // optimized instance types" — the sizes below the `8xlarge` publish a baseline they burst
    // above, up to 10,000 Mbps and 40,000 IOPS, and the bandwidth is dedicated from that size up,
    // reaching 40,000 Mbps and 240,000 IOPS on the sizes that hold the whole host — and its
    // network figures are that host's published ones, up to 12.5 Gigabit below the `8xlarge` and
    // the size's share of the host's 50 from there up. Its EBS volumes are attached to EBS
    // hardware of the type's own rather than out of the pool shared with its interfaces, so every
    // size reports the `dedicated` kind of limit: 32 volumes up to the `12xlarge`, then 48, 64
    // and 128 as the size grows, while each bare metal size reports its host's own — 79 on the
    // whole host and 39 on the half of it the smaller one holds. Its processor runs a hypervisor
    // inside the guest, so every virtualized size publishes nested virtualization as a processor
    // feature, which a bare metal size — running the caller's software with no hypervisor under
    // it — does not. The number of ENA queues cannot be changed on its adapter and it takes no
    // interface attachment from a secondary network, so no private address at all is available on
    // one; ENA Express is offered from the `12xlarge` up, the sizes under it carrying less than
    // the family's dedicated network share. Dedicated Hosts are offered except on the sizes that
    // hold most of the host — the `24xlarge`, the `48xlarge` and the smaller bare metal size —
    // the Elastic Fabric Adapter only on the `48xlarge` and the bare metal size that holds the
    // whole host, and the `48xlarge` takes its cores all at once, so the one count it publishes
    // is its default. Both bare metal sizes are offered CloudWatch action based recovery, reboot
    // migration, a local PTP hardware clock, ENA Express and the legacy BIOS boot mode alone, and
    // publish NO trusted platform module: the published list of the instance types offered
    // NitroTPM leaves every bare metal instance out of it, while the virtualized sizes of this
    // family are offered one.
    PublishedInstanceTypeFacts::of("c7i.large")
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        // The share of the host's dedicated 50 Gigabit this size's vCPUs carry, which the `Up
        // to` of its column does not name: the host carries that figure across the 128 vCPUs of
        // the size whose share reaches it, so a size sustains 0.390625 Gigabit per vCPU and the
        // published column truncates it to three decimals.
        .network_bandwidth(0.781, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("12.5 Gigabit")
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("18.75 Gigabit")
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("25 Gigabit")
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .network("37.5 Gigabit")
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.48xlarge")
        // The size holds both of its host's processor sockets, so it takes its cores one per
        // socket from two cores on each.
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .efa(1)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .network("37.5 Gigabit")
        .processor("Intel", 3.2)
        .ena_srd(true)
        .nitro_tpm(false)
        .dedicated_hosts(false)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i.metal-48xl")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .efa(1)
        .processor("Intel", 3.2)
        .ena_srd(true)
        .nitro_tpm(false)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    // Dl2q — inference accelerated, 2nd generation Intel Xeon Scalable (Cascade Lake) at a
    // sustained 2.5 GHz, carrying
    // eight Qualcomm AI100 accelerators of 16 GB each and NO local instance store, with the
    // 100 Gigabit network and the in-transit encryption of that class of adapter. Its EBS
    // volumes are limited to 19 attachments, below what the shared Nitro pool would leave, and
    // its 48 cores sit on two sockets, so they are configured one per socket. It takes no
    // interface attachment from a secondary network, so it publishes none of the addresses
    // such an interface would take. Its size holds the WHOLE accelerated host, so each of its
    // interfaces is given that host's whole network card queue count by default; the published
    // prerequisites of NitroTPM and of CloudWatch action based recovery leave its hardware out,
    // so neither is offered on it whatever its hypervisor and its lack of local devices would
    // otherwise give.
    PublishedInstanceTypeFacts::of("dl2q.24xlarge")
        .memory_gib(768)
        .cores_in_steps_of(2)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .ebs_attachments(19)
        .no_instance_store()
        .network("100 Gigabit")
        .ena_queues(ACCELERATED_WHOLE_CARD_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", CASCADE_LAKE_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .encryption_in_transit(true)
        .ipv4_per_secondary_interface(0)
        .inference(8, "Qualcomm AI100", "Qualcomm", 16_000),
    // I4i — storage optimized, 3rd generation Intel Xeon Scalable (Ice Lake) at a sustained
    // 3.5 GHz, carrying the AWS Nitro SSD devices the family is built around: the share of the
    // host's eight 3,750 GB devices each size holds, which is one device of a size of its own up
    // to the `4xlarge` and whole 3,750 GB devices above it. Its EBS figures are the family's own
    // rows of "Amazon EBS optimized instance types": the sizes below the `8xlarge` publish a
    // baseline they burst above, up to 10,000 Mbps and 40,000 IOPS, and the bandwidth is
    // dedicated from that size up, reaching 40,000 Mbps and 160,000 IOPS on the sizes that hold
    // the whole host. The EBS volumes share the Nitro attachment pool with the local devices and
    // the interfaces, so the limit each virtualized size reports is what that pool leaves once
    // its devices are counted — which the derivation above already does, so those rows leave it
    // unset — while the bare metal size holds 31 volumes, its local devices being the host's own
    // hardware. The network figures are the published ones: up to 10, 12.5 and 25 Gigabit below
    // the `8xlarge`, then the size's share of the host's 75. Neither reboot migration nor a PTP
    // hardware clock is offered on this hardware generation; ENA Express is offered from the
    // `8xlarge` up, the sizes under it carrying less than the family's dedicated network share,
    // and on the bare metal size; Dedicated Hosts are offered except
    // on the two sizes added later, the `12xlarge` and the `24xlarge`; the Elastic Fabric Adapter
    // is offered on the size that holds the whole host and on the bare metal one; and the sizes
    // whose cores sit on two processor sockets publish their core counts one per socket. The
    // bare metal size is offered the legacy BIOS boot mode alone.
    // Each row carries the PAIR its "Network performance" column stands for — the Gigabit the
    // size sustains and the Gigabit it reaches — because the text of an `Up to` column names
    // the ceiling alone: the `2xlarge` and the `4xlarge` sustain their own step of the host's
    // 75 Gigabit, counted off their vCPUs and written to three decimals, while the two sizes
    // under them publish figures of their own that sit below the step their vCPUs would give;
    // and from the `8xlarge` up the published figure is sustained and reached alike, the
    // `12xlarge` carrying the exact share of the host's 75 Gigabit its truncated column
    // (`28.12`) is written from.
    PublishedInstanceTypeFacts::of("i4i.large")
        .ebs(625, 2_500, 10_000, 40_000)
        .instance_store(1, 468)
        .network("Up to 10 Gigabit")
        .network_bandwidth(0.781, 10.0)
        .processor("Intel", 3.5)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("i4i.xlarge")
        .ebs(1_250, 5_000, 10_000, 40_000)
        .instance_store(1, 937)
        .network("Up to 10 Gigabit")
        .network_bandwidth(1.875, 10.0)
        .processor("Intel", 3.5)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("i4i.2xlarge")
        .ebs(2_500, 10_000, 10_000, 40_000)
        .instance_store(1, 1_875)
        .network("Up to 12 Gigabit")
        .network_bandwidth(4.687, 12.0)
        .processor("Intel", 3.5)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("i4i.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .instance_store(1, 3_750)
        .network("Up to 25 Gigabit")
        .network_bandwidth(9.375, 25.0)
        .processor("Intel", 3.5)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("i4i.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .instance_store(2, 3_750)
        .network("18.75 Gigabit")
        .processor("Intel", 3.5)
        .ena_srd(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("i4i.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .instance_store(3, 3_750)
        .network("28.12 Gigabit")
        // The column is the figure TRUNCATED to the hundredth it is written to; the share of
        // the host this size holds, which its card carries, is the exact 28.125.
        .network_bandwidth(28.125, 28.125)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("i4i.16xlarge")
        .cores_in_steps_of(2)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .instance_store(4, 3_750)
        .network("37.5 Gigabit")
        .processor("Intel", 3.5)
        .ena_srd(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("i4i.24xlarge")
        .cores_in_steps_of(2)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .instance_store(6, 3_750)
        .network("56.25 Gigabit")
        .ipv4_per_interface(30)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("i4i.32xlarge")
        .cores_in_steps_of(2)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .instance_store(8, 3_750)
        .network("75 Gigabit")
        .efa(1)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("i4i.metal")
        .ebs(40_000, 160_000, 40_000, 160_000)
        .ebs_attachments(31)
        .instance_store(8, 3_750)
        .network("75 Gigabit")
        .efa(1)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false),
    // I4g — storage optimized on AWS Graviton2 at a sustained 2.5 GHz, carrying the same AWS
    // Nitro SSD devices as the I4i family on a 64-vCPU host: the share of the host's four
    // 3,750 GB devices each size holds, which is one device of a size of its own up to the
    // `4xlarge` and whole 3,750 GB devices above it. Its EBS figures are that store's rows of
    // "Amazon EBS optimized instance types" — the sizes below the `8xlarge` publish a baseline
    // they burst above, up to 10,000 Mbps and 40,000 IOPS, and the bandwidth is dedicated from
    // that size up, reaching 20,000 Mbps and 80,000 IOPS on the size that holds the whole host —
    // and its network figures are the family's published ones: up to 10, 12 and 25 Gigabit below
    // the `8xlarge`, then the size's share of the host's 37.5, each size's published row naming
    // the figure it SUSTAINS beside that ceiling — the same pair the I4i family's rows carry at
    // each step of the same ladder: the `2xlarge` and the `4xlarge` sustain their own step of the
    // host's 37.5 Gigabit, counted off their vCPUs and written to three decimals (4.687 and
    // 9.375), while the two sizes under them publish figures of their own (0.781 and 1.875) that
    // sit below the step their vCPUs would give, and from the `8xlarge` up the published figure is
    // sustained and reached alike. The EBS volumes share the Nitro
    // attachment pool with the local devices and the interfaces, so the limit each size reports
    // is what that pool leaves once its devices are counted, which the derivation above already
    // does. Hibernation IS offered on the family, up to the memory the hibernation prerequisites
    // bound an instance at, so the sizes from the `8xlarge` up — which carry more — are not
    // offered it; neither reboot migration nor a PTP hardware clock is offered on this hardware
    // generation, the local devices being what a reboot migration could not carry over, and
    // ENA Express is offered from the `4xlarge` up, as is the Elastic Fabric Adapter on the size
    // that holds the whole host. An enclave is offered from two vCPUs up on this architecture
    // rather than from the four an x86 type needs, so the smallest size carries one. NitroTPM is
    // NOT offered on this hardware: the published list of the instance types that present that
    // virtual device leaves the family out, though its adapter DOES encrypt in-transit traffic,
    // which the published list of the families that do names it among.
    // No private address at all is available on an interface attached from a secondary network,
    // which the family takes none of.
    PublishedInstanceTypeFacts::of("i4g.large")
        .ebs(625, 2_500, 10_000, 40_000)
        .instance_store(1, 468)
        .network("Up to 10 Gigabit")
        .network_bandwidth(0.781, 10.0)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .hibernation(true)
        .nitro_enclaves(true)
        .nitro_tpm(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("i4g.xlarge")
        .ebs(1_250, 5_000, 10_000, 40_000)
        .instance_store(1, 937)
        .network("Up to 10 Gigabit")
        .network_bandwidth(1.875, 10.0)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .hibernation(true)
        .nitro_tpm(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("i4g.2xlarge")
        .ebs(2_500, 10_000, 10_000, 40_000)
        .instance_store(1, 1_875)
        .network("Up to 12 Gigabit")
        .network_bandwidth(4.687, 12.0)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .hibernation(true)
        .nitro_tpm(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("i4g.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .instance_store(1, 3_750)
        .network("Up to 25 Gigabit")
        .network_bandwidth(9.375, 25.0)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(true)
        .hibernation(true)
        .nitro_tpm(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("i4g.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .instance_store(2, 3_750)
        .network("18.75 Gigabit")
        .network_bandwidth(18.75, 18.75)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(true)
        .nitro_tpm(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("i4g.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .instance_store(4, 3_750)
        .network("37.5 Gigabit")
        .network_bandwidth(37.5, 37.5)
        .efa(1)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(true)
        .nitro_tpm(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // M6i — general purpose, 3rd generation Intel Xeon Scalable (Ice Lake) at a sustained
    // 3.5 GHz, with NO local instance store and up to 50 Gigabit of network on the sizes that
    // hold the whole host. The family is not the latest generation of its family. Its EBS
    // figures are its own rows of "Amazon EBS optimized instance types": the sizes below the
    // `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and 40,000 IOPS, and
    // the bandwidth is dedicated from that size up. The adapter takes a configurable number of
    // ENA queues, while ENA Express is offered only from the size that carries the family's
    // whole dedicated network share, and the Elastic Fabric Adapter only on the two sizes that
    // hold the whole host. The published core counts go up in twos from the `2xlarge`, the
    // bare metal size publishing every count, and that bare metal size is offered the legacy
    // BIOS boot mode alone and supports CloudWatch action based recovery. Its adapter is the
    // HOST's, so the queues one of its cards holds, the ceiling one interface may be given and the
    // interfaces a card takes once those queues are configured are the same published figures the
    // compute optimized family of each width on this host reports.
    PublishedInstanceTypeFacts::of("m6i.large")
        .previous_generation()
        .ebs(650, 3_600, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.781, ICE_LAKE_BURST_GBPS)
        .flexible_ena_queues(true)
        // Three interfaces of the two queues this size's adapter hands each of them, and the
        // two vCPUs of the size as the most one interface may be given.
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.5)
        .ena_srd(false)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("m6i.xlarge")
        .previous_generation()
        .ebs(1_250, 6_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, ICE_LAKE_BURST_GBPS)
        .flexible_ena_queues(true)
        // Four interfaces of four queues each, and four vCPUs to give them to.
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.5)
        .ena_srd(false)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("m6i.2xlarge")
        .previous_generation()
        .cores_in_steps_of(2)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, ICE_LAKE_BURST_GBPS)
        .flexible_ena_queues(true)
        // Four interfaces of the eight queues the adapter hands an interface in full, which is
        // also the eight vCPUs of the size.
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.5)
        .ena_srd(false)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("m6i.4xlarge")
        .previous_generation()
        .cores_in_steps_of(2)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, ICE_LAKE_BURST_GBPS)
        .flexible_ena_queues(true)
        // Eight interfaces of eight queues each, which is the card's whole queue count from this
        // size up to the one that takes fifteen interfaces; one interface may be given the
        // sixteen vCPUs of the size.
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.5)
        .ena_srd(false)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("m6i.8xlarge")
        .previous_generation()
        .cores_in_steps_of(2)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .network("12.5 Gigabit")
        .network_bandwidth(12.5, 12.5)
        .flexible_ena_queues(true)
        .ena_queue_limits(64, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("m6i.12xlarge")
        .previous_generation()
        .cores_in_steps_of(2)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .network("18.75 Gigabit")
        .network_bandwidth(18.75, 18.75)
        .flexible_ena_queues(true)
        .ena_queue_limits(64, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("m6i.16xlarge")
        .previous_generation()
        .cores_in_steps_of(2)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .flexible_ena_queues(true)
        // Fifteen interfaces of eight queues each.
        .ena_queue_limits(120, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("m6i.24xlarge")
        .previous_generation()
        .cores_in_steps_of(2)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .network("37.5 Gigabit")
        .network_bandwidth(37.5, 37.5)
        .flexible_ena_queues(true)
        .ena_queue_limits(120, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("m6i.32xlarge")
        .previous_generation()
        .cores_in_steps_of(2)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .flexible_ena_queues(true)
        .ena_queue_limits(120, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("m6i.metal")
        .previous_generation()
        .ebs(40_000, 160_000, 40_000, 160_000)
        // A bare metal instance's volumes come out of the larger attachment pool the whole host
        // carries, and it has no hypervisor passing anything else through to draw on it.
        .ebs_attachments(31)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        // A bare metal guest drives the adapter itself, so the ceiling one of its interfaces may
        // be given is published while the card's own queue total, which no hypervisor is there to
        // redistribute, is not — and for that same reason the queue count cannot be reconfigured
        // at all, which is why no `flexible_ena_queues` is published for this size.
        .ena_queue_limit_per_interface(ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .efa(1)
        .processor("Intel", 3.5)
        .ena_srd(true)
        .dedicated_hosts(true)
        .auto_recovery(true)
        // The move to another host on a user-initiated reboot is the HOST's to make rather than
        // the hypervisor's a bare metal instance has none of.
        .host_features(true, false)
        .boot_modes(&["legacy-bios"]),
    // M6idn — general purpose with local NVMe and the enhanced network the family's `n`
    // names, 3rd generation Intel Xeon Scalable (Ice Lake) at a sustained 3.5 GHz. The
    // family carries up to 200 Gigabit of network and 100 Gbps of EBS bandwidth on its
    // largest size, each size taking its share of both, and the Elastic Fabric Adapter is
    // offered only on that largest size and the bare metal one. It sits on the same network
    // optimized host as the family without local devices, so the two Gbps figures of each size's
    // card, the queues its adapter hands an interface by default, the queues one of its cards
    // holds and the ceiling one interface may be given, the private addresses an interface
    // attached
    // from a secondary network takes — none at all, the family taking no such attachment — and
    // ENA Express, which is offered from the width that carries the family's whole dedicated
    // share up, are that host's published facts. Its local devices are the guest's own hardware
    // rather than interfaces the card can hand out, so no size takes an interface beyond the ones
    // it publishes once those queues are redistributed.
    PublishedInstanceTypeFacts::of("m6idn.large")
        // The smallest size's published share of its host is 1,562.5 Mbps — 15,625 tenths of an
        // Mbps — which the integer bandwidth member reports as 1,562 while the throughput member
        // carries the megabytes of the whole figure.
        .ebs_in_tenth_mbps(15_625, 6_250, 250_000, 100_000)
        .instance_store(1, 118)
        .network("Up to 25 Gigabit")
        .network_bandwidth(3.125, 25.0)
        .flexible_ena_queues(true)
        // Three interfaces of the two queues this size's adapter hands each of them, and the two
        // vCPUs of the size as the most one interface may be given — this host's published queue
        // ladder, which its family without local devices reads the same rungs of.
        .ena_queues(2)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .interfaces(3)
        .ipv4_per_interface(10)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6idn.xlarge")
        .ebs(3_125, 12_500, 25_000, 100_000)
        .instance_store(1, 237)
        .network("Up to 30 Gigabit")
        .network_bandwidth(6.25, 30.0)
        .flexible_ena_queues(true)
        .ena_queues(4)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .interfaces(4)
        .ipv4_per_interface(15)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6idn.2xlarge")
        .ebs(6_250, 25_000, 25_000, 100_000)
        .instance_store(1, 474)
        .network("Up to 40 Gigabit")
        .network_bandwidth(12.5, 40.0)
        .flexible_ena_queues(true)
        .ena_queues(8)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .interfaces(4)
        .ipv4_per_interface(15)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6idn.4xlarge")
        .ebs(12_500, 50_000, 25_000, 100_000)
        .instance_store(1, 950)
        .network("Up to 50 Gigabit")
        .network_bandwidth(25.0, 50.0)
        .flexible_ena_queues(true)
        .ena_queues(8)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .interfaces(8)
        .ipv4_per_interface(30)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6idn.8xlarge")
        .ebs(25_000, 100_000, 25_000, 100_000)
        .instance_store(1, 1_900)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(128, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .interfaces(8)
        .ipv4_per_interface(30)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6idn.12xlarge")
        .ebs(37_500, 150_000, 37_500, 150_000)
        .instance_store(2, 1_425)
        .network("75 Gigabit")
        .network_bandwidth(75.0, 75.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(128, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .interfaces(8)
        .ipv4_per_interface(30)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6idn.16xlarge")
        .ebs(50_000, 200_000, 50_000, 200_000)
        .instance_store(2, 1_900)
        .network("100 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .flexible_ena_queues(true)
        // Fifteen interfaces of sixteen queues each, on a card holding 240 of them.
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(240, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .interfaces(15)
        .ipv4_per_interface(50)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6idn.24xlarge")
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(75_000, 300_000, 75_000, 300_000)
        .instance_store(4, 1_425)
        .network("150 Gigabit")
        .network_bandwidth(150.0, 150.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(480, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .interfaces(15)
        .ipv4_per_interface(50)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6idn.32xlarge")
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(100_000, 400_000, 100_000, 400_000)
        .instance_store(4, 1_900)
        .network("200 Gigabit")
        .network_bandwidth(200.0, 200.0)
        .flexible_ena_queues(true)
        // The whole host's TWO cards, each holding 256 of the adapter's queues and handing each
        // of its interfaces the full count.
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(256, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .interfaces(16)
        .ipv4_per_interface(50)
        .efa(2)
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6idn.metal")
        .ebs(100_000, 400_000, 100_000, 400_000)
        // The whole host's own attachment pool: its four local NVMe devices are the guest's own
        // hardware on a bare metal size rather than attachments drawn from that pool, so the
        // size reports the pool whole — the figure the family without local devices reports at
        // this width.
        .ebs_attachments(31)
        .instance_store(4, 1_900)
        .network("200 Gigabit")
        .network_bandwidth(200.0, 200.0)
        // The bare metal size IS the whole host, so it carries that host's TWO network cards —
        // and with them the interfaces of both and an Elastic Fabric Adapter on each.
        .interfaces(16)
        .ipv4_per_interface(50)
        .efa(2)
        // A bare metal guest drives the adapter itself, so an interface is given the adapter's
        // full count of queues by default, while the card's own total — which no hypervisor is
        // there to redistribute — is not published.
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        // A bare metal guest drives the adapter itself, so it carries the adapter's own Scalable
        // Reliable Datagram transport; the local NVMe devices hold data a recovery or a move to
        // another host cannot carry over, so neither CloudWatch action based recovery nor reboot
        // migration is offered on this size.
        .ena_srd(true)
        .processor("Intel", 3.5)
        .ipv4_per_secondary_interface(0)
        .auto_recovery(false)
        .host_features(false, false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE),
    // M7i — general purpose, 4th generation Intel Xeon Scalable (Sapphire Rapids) at a sustained
    // 3.2 GHz, with no local instance store. Its processor runs a hypervisor inside the guest and
    // the same silicon is offered as a bare metal size, so every VIRTUALIZED size publishes
    // nested virtualization and metal compatibility as its processor features, while a bare metal
    // size — which runs no hypervisor inside a guest there is none of — publishes the first
    // alone. Its EBS volumes are
    // attached to EBS hardware of the type's own rather than out of the pool shared with its
    // interfaces, so every size reports the `dedicated` kind of limit: 32 volumes up to the
    // `12xlarge`, then 48, 64 and 128 as the size grows, while each bare metal size reports its
    // host's own — 79 on the whole host and 39 on the half of it the smaller one holds. The EBS
    // figures are the family's own rows of "Amazon EBS optimized instance types": the sizes below
    // the `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and 40,000 IOPS, and
    // the bandwidth is dedicated from that size up, reaching 40,000 Mbps and 240,000 IOPS on the
    // sizes that hold the whole host. The network figures are the published ones: the size's own
    // share of the host — 0.390625 Gigabit per vCPU, truncated to the three decimals the
    // published figures carry — which the sizes below the `8xlarge` sustain under the one 12.5
    // Gigabit ceiling their `Up to` column names, and which the sizes from that one up sustain
    // AND reach, capped at the 50 Gigabit of the adapter itself on the sizes that hold the whole
    // host. Each interface is given the
    // [`SEVENTH_GENERATION_INTEL_ENA_QUEUES`] of that adapter. The split
    // between network and EBS bandwidth is fixed on this family, so it publishes no bandwidth
    // weightings at all; the number of ENA queues cannot be changed on its adapter; and it takes
    // no interface attachment from a secondary network, so no private address at all is available
    // on one. ENA Express is offered from the `12xlarge` up, the sizes under it carrying less
    // than the family's dedicated network share. Dedicated Hosts are offered except on the sizes
    // that
    // hold most of the host — the `24xlarge`, the `48xlarge` and the smaller bare metal size — and
    // the
    // Elastic Fabric Adapter only on the `48xlarge` and the bare metal size that holds the whole
    // host. Its cores are taken one at a time at every size, the published counts of a size being
    // every count up to its own. Both bare metal sizes are
    // offered CloudWatch action based recovery, reboot migration, a local PTP hardware clock and
    // ENA Express, and the legacy BIOS boot mode alone.
    PublishedInstanceTypeFacts::of("m7i.large")
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.781, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("12.5 Gigabit")
        .network_bandwidth(12.5, 12.5)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("18.75 Gigabit")
        .network_bandwidth(18.75, 18.75)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .network("37.5 Gigabit")
        .network_bandwidth(37.5, 37.5)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.48xlarge")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .efa(1)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .network("37.5 Gigabit")
        .network_bandwidth(37.5, 37.5)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION)
        .ena_srd(true)
        .dedicated_hosts(false)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i.metal-48xl")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .efa(1)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION)
        .ena_srd(true)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    // M7gd — general purpose with local NVMe on AWS Graviton3, at a sustained 2.6 GHz. Its
    // four EBS figures are the Graviton3 ladder's rows of "Amazon EBS optimized instance
    // types": a baseline the sizes below the `8xlarge` burst above, up to 10,000 Mbps and
    // 40,000 IOPS, then dedicated bandwidth from that size up to the host's 20,000 Mbps and
    // 80,000 IOPS. Its local store is the family's published NVMe ladder — one device per two
    // vCPUs up to the `8xlarge`, then two of the published sizes — which is not a smooth
    // function of the size: the `2xlarge` carries a 474 GB device and the `12xlarge` two of
    // 1,425 GB rather than the quarter and the three quarters of a 1,900 GB device the ladder
    // would give. The network figures are the family's published ones — up to 12.5 Gigabit at
    // the three smallest sizes and up to 15 at the two above them, then the 15, 22.5 and 30
    // Gigabit the dedicated sizes carry — each row below the dedicated ones carrying the pair
    // it SUSTAINS and can reach, since the text of an `Up to` column names the ceiling alone
    // and not the share the size sustains under it: that share is the size's own step of the
    // generation's 30 Gigabit, counted off its vCPUs, and it is the same step the compute
    // family on this host publishes. The Elastic Fabric
    // Adapter is offered on the size that holds the whole host and on the bare metal size, and
    // ENA Express only from the size above the one that carries the family's whole dedicated
    // share. The hardware generation takes no configurable ENA queue count and no interface
    // attachment from a secondary network — so no address at all is available on one — while a
    // local PTP hardware clock IS carried, on the bare metal size too, that clock being the
    // host's own hardware rather than something the hypervisor provides. The local devices are
    // what a reboot migration cannot carry over, so the family is not offered it. An enclave
    // is offered from two vCPUs
    // up on this architecture rather than from the four an x86 type needs, so the `large` size
    // carries one, and the smallest size takes two interfaces of four private addresses each
    // rather than the count its step of the size ladder publishes. The bare metal size takes
    // the 31 EBS volumes published for a bare metal instance.
    PublishedInstanceTypeFacts::of("m7gd.medium")
        .ebs(315, 2_500, 10_000, 40_000)
        .instance_store(1, 59)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.52, GRAVITON3_NARROW_BURST_GBPS)
        // The queues one interface is given by default grow with the size on this generation —
        // a queue pair per vCPU — so the one-vCPU size is given a single pair where the `large`
        // is given two and the `2xlarge` the eight its adapter hands out at most.
        .ena_queues(1)
        .interfaces(2)
        .ipv4_per_interface(4)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7gd.large")
        .ebs(630, 3_600, 10_000, 40_000)
        .instance_store(1, 118)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.937, GRAVITON3_NARROW_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .nitro_enclaves(true)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7gd.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        // The sustained bandwidth of this row carries a fraction of an Mbps, so its two readings
        // do not divide into each other: the integer Mbps member reports the whole 1,250 below
        // the figure while the MB/s one publishes the megabytes of the whole figure.
        .ebs_baseline_throughput(GRAVITON3_XLARGE_BASELINE_MEGABYTES_PER_SECOND)
        .instance_store(1, 237)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.876, GRAVITON3_NARROW_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7gd.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .instance_store(1, 474)
        .network("Up to 15 Gigabit")
        .network_bandwidth(3.75, GRAVITON3_WIDE_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7gd.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .instance_store(1, 950)
        .network("Up to 15 Gigabit")
        .network_bandwidth(7.5, GRAVITON3_WIDE_BURST_GBPS)
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7gd.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .instance_store(1, 1_900)
        .network("15 Gigabit")
        .efa(0)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7gd.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .instance_store(2, 1_425)
        .network("22.5 Gigabit")
        .efa(0)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7gd.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .instance_store(2, 1_900)
        .network("30 Gigabit")
        .efa(1)
        .flexible_ena_queues(false)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7gd.metal")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .ebs_attachments(31)
        .instance_store(2, 1_900)
        .network("30 Gigabit")
        .efa(1)
        .ena_srd(true)
        .processor("AWS", 2.6)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // P6-B200 — accelerated compute carrying EIGHT NVIDIA B200 accelerators of 183,359 MiB
    // each, 2 TiB of system memory, eight 3,800 GB local NVMe devices and the family's 100 Gbps
    // of EBS bandwidth on EBS hardware of its own (so its 64 volume attachments are the EBS
    // devices' own limit rather than a share of the Nitro pool). Its Elastic Fabric Adapters
    // are one per network card, its connection tracking applies the shorter established-TCP
    // idle timeout the newest hardware publishes, Nitro Enclaves is not offered on it, and its
    // cores are configured two at a time.
    //
    // Its network is EIGHT cards of [`B200_CARD_GBPS`] Gigabit, which is what each card publishes
    // and carries — a card's column names the rate of that card rather than the instance's own —
    // and the interfaces it can attach ([`B200_MAXIMUM_NETWORK_INTERFACES`]) are spread over the
    // eight. An
    // accelerated family is offered on no Dedicated Host and takes no interface attachment from a
    // secondary network, so no private address at all is available on one. A reboot migration
    // cannot carry the data of its local devices over to another host, so it is not offered one,
    // and the packets of a session cannot be copied under the guest of this hardware generation.
    PublishedInstanceTypeFacts::of("p6-b200.48xlarge")
        .memory_gib(2_048)
        .cores_in_steps_of(2)
        .ebs(100_000, 400_000, 100_000, 400_000)
        .dedicated_ebs_attachments(64)
        .instance_store(8, 3_800)
        .network("3200 Gigabit")
        .network_bandwidth(B200_CARD_GBPS, B200_CARD_GBPS)
        .network_card(B200_CARD_PERFORMANCE)
        .ena_queues(BLACKWELL_ENA_QUEUES_PER_INTERFACE)
        .interfaces(B200_MAXIMUM_NETWORK_INTERFACES)
        .efa(8)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .nitro_enclaves(false)
        .dedicated_hosts(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false)
        .host_features(false, false)
        .gpus(8, "B200", "NVIDIA", 183_359, ML_AI_WORKLOAD),
    // P6-B300 — the same shape of accelerated instance as P6-B200 above, with EIGHT NVIDIA
    // B300 accelerators of 275,040 MiB each and 4 TiB of system memory.
    //
    // Its network is TWICE the B200's: SIXTEEN cards of [`BLACKWELL_CARD_GBPS`] Gigabit, each
    // carrying one Elastic Fabric Adapter, beside the DEFAULT card that carries the instance's
    // ordinary interface traffic — which publishes its own rate and takes no adapter, so it lists
    // the plain interface alone. The interfaces the instance can attach are spread over those
    // seventeen cards, four to each.
    PublishedInstanceTypeFacts::of("p6-b300.48xlarge")
        .memory_gib(4_096)
        .cores_in_steps_of(2)
        .ebs(100_000, 400_000, 100_000, 400_000)
        .dedicated_ebs_attachments(64)
        .instance_store(8, 3_800)
        .network("6400 Gigabit")
        .network_bandwidth(BLACKWELL_CARD_GBPS, BLACKWELL_CARD_GBPS)
        .network_card(BLACKWELL_CARD_PERFORMANCE)
        .default_network_card(BLACKWELL_DEFAULT_CARD_GBPS, BLACKWELL_CARD_GBPS)
        .ena_queues(BLACKWELL_ENA_QUEUES_PER_INTERFACE)
        .interfaces(68)
        .efa(16)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .nitro_enclaves(false)
        .dedicated_hosts(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false)
        .host_features(false, false)
        .gpus(8, "B300", "NVIDIA", 275_040, ML_AI_WORKLOAD),
    // R3 — memory optimized of a PREVIOUS generation, Intel Xeon E5-2670 v2 (Ivy Bridge) at a
    // sustained 2.5 GHz on the Xen hypervisor, with local SATA SSD devices: one device of a size
    // of its own up to the `4xlarge` and two 320 GB devices on the size that holds the whole
    // host. Its memory is the family's own published figure at every size rather than a whole
    // number of GiB per vCPU. EBS optimization is an OPTION of the launch on the three middle
    // sizes, each of which publishes ONE fixed figure — a pre-Nitro instance has no baseline it
    // bursts above — and is not offered at all on the smallest size nor on the one that holds the
    // whole host, which has the host's own 10 Gigabit network instead; those two therefore have
    // no EBS-optimized performance to report. The EBS volumes share their 39 attachments with the
    // interfaces and the local devices. The network figures are the published words of the "Network
    // performance" column with the type's OWN two Gigabit figures beside them — a ladder of 0.5,
    // 0.7, 1.0, 2.0 and the adapter's sustained ceiling, each size reaching the ceiling its own
    // row names rather than one the family shares — and each of its interfaces is given the eight
    // queues its network device hands out, whatever the size's vCPUs.
    // Dedicated Hosts and CloudWatch action
    // based recovery are offered on the family, and so is every placement group strategy,
    // including the cluster groups the generation introduced; its AMIs may be backed by either an
    // EBS volume or the local instance store. Copying the packets of a session is done by the
    // Nitro System, which this generation predates, so Traffic Mirroring is offered on no size of
    // it, and the cores of the size that spans two processor sockets are configured one per
    // socket.
    PublishedInstanceTypeFacts::of("r3.large")
        // The smallest size is the one place the family's memory is NOT its ratio: the recorded
        // `DescribeInstanceTypes` page reports a whole 15 GiB for it, where the sizes above it
        // report the 15.25 GiB per `large` unit the rows below carry.
        .memory_mib(15_360)
        .ebs_optimized(EBS_OPTIMIZED_UNSUPPORTED)
        .shared_ebs_attachments(39)
        .instance_store(1, 32)
        .network("Moderate")
        .network_bandwidth(0.5, XEN_NARROW_PEAK_GBPS)
        .ena_queues(R3_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 2.5)
        .dedicated_hosts(true)
        .auto_recovery(true)
        .placement_strategies(EVERY_PLACEMENT_STRATEGY)
        .root_devices(EBS_AND_INSTANCE_STORE_ROOT_DEVICES)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r3.xlarge")
        .memory_mib(31_232)
        .ebs(500, 4_000, 500, 4_000)
        .shared_ebs_attachments(39)
        .instance_store(1, 80)
        .network("Moderate")
        .network_bandwidth(0.7, XEN_MID_PEAK_GBPS)
        .ena_queues(R3_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 2.5)
        .dedicated_hosts(true)
        .auto_recovery(true)
        .placement_strategies(EVERY_PLACEMENT_STRATEGY)
        .root_devices(EBS_AND_INSTANCE_STORE_ROOT_DEVICES)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r3.2xlarge")
        .memory_mib(62_464)
        .ebs(1_000, 8_000, 1_000, 8_000)
        .shared_ebs_attachments(39)
        .instance_store(1, 160)
        .network("High")
        .network_bandwidth(1.0, XEN_ADAPTER_PEAK_GBPS)
        .ena_queues(R3_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 2.5)
        .dedicated_hosts(true)
        .auto_recovery(true)
        .placement_strategies(EVERY_PLACEMENT_STRATEGY)
        .root_devices(EBS_AND_INSTANCE_STORE_ROOT_DEVICES)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r3.4xlarge")
        .memory_mib(124_928)
        .ebs(2_000, 16_000, 2_000, 16_000)
        .shared_ebs_attachments(39)
        .instance_store(1, 320)
        .network("High")
        .network_bandwidth(2.0, XEN_ADAPTER_PEAK_GBPS)
        .ena_queues(R3_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 2.5)
        .dedicated_hosts(true)
        .auto_recovery(true)
        .placement_strategies(EVERY_PLACEMENT_STRATEGY)
        .root_devices(EBS_AND_INSTANCE_STORE_ROOT_DEVICES)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r3.8xlarge")
        .memory_mib(249_856)
        .cores_in_steps_of(2)
        .ebs_optimized(EBS_OPTIMIZED_UNSUPPORTED)
        .shared_ebs_attachments(39)
        .instance_store(2, 320)
        .network("10 Gigabit")
        .network_bandwidth(XEN_SUSTAINED_CEILING_GBPS, XEN_ADAPTER_PEAK_GBPS)
        .ena_queues(R3_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 2.5)
        .dedicated_hosts(true)
        .auto_recovery(true)
        .placement_strategies(EVERY_PLACEMENT_STRATEGY)
        .root_devices(EBS_AND_INSTANCE_STORE_ROOT_DEVICES)
        .traffic_mirroring(false),
    // R8ib — memory optimized on the EBS-optimized hardware the family's `b` names, 8th
    // generation Intel at a sustained 3.9 GHz: 3,125 Mbps and 15,000 IOPS of EBS performance
    // per `xlarge` of the ladder, dedicated from the 8xlarge up with the sizes below it
    // bursting to that 8xlarge figure, and up to 300 Gbps of bandwidth with the family's
    // published ceiling of 1,200,000 IOPS on its largest size. Those volumes attach to EBS
    // hardware of their own, so the family's 32 attachments are the EBS devices' own limit
    // rather than a share of the Nitro pool. ENA Express is not offered on the family, its
    // connection tracking applies the shorter established-TCP idle timeout the newest hardware
    // publishes, the Elastic Fabric Adapter is offered on the two largest sizes and the bare
    // metal ones alone, and from the 24xlarge up its cores are configured two at a time. ENA
    // Express is not offered below the 8xlarge, the sizes under it carrying less than the
    // family's full network share, and the family's hardware carries no local PTP clock and
    // copies no session's packets for Traffic Mirroring, while reboot migration is offered on
    // it. It takes no interface attachment from a secondary network, so it reports no
    // secondary interface limit either.
    PublishedInstanceTypeFacts::of("r8ib.large")
        .ebs(1_563, 7_500, 25_000, 120_000)
        .dedicated_ebs_attachments(32)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.xlarge")
        .ebs(3_125, 15_000, 25_000, 120_000)
        .dedicated_ebs_attachments(32)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.2xlarge")
        .ebs(6_250, 30_000, 25_000, 120_000)
        .dedicated_ebs_attachments(32)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.4xlarge")
        .ebs(12_500, 60_000, 25_000, 120_000)
        .dedicated_ebs_attachments(32)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.8xlarge")
        .ebs(25_000, 120_000, 25_000, 120_000)
        .dedicated_ebs_attachments(32)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.12xlarge")
        .ebs(37_500, 180_000, 37_500, 180_000)
        .dedicated_ebs_attachments(32)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.16xlarge")
        .ebs(50_000, 240_000, 50_000, 240_000)
        .dedicated_ebs_attachments(32)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.24xlarge")
        .cores_in_steps_of(2)
        .ebs(75_000, 360_000, 75_000, 360_000)
        .dedicated_ebs_attachments(32)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.32xlarge")
        .cores_in_steps_of(2)
        .ebs(100_000, 480_000, 100_000, 480_000)
        .dedicated_ebs_attachments(32)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.48xlarge")
        .cores_in_steps_of(2)
        .ebs(150_000, 720_000, 150_000, 720_000)
        .dedicated_ebs_attachments(32)
        .efa(1)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.96xlarge")
        .cores_in_steps_of(2)
        .ebs(300_000, 1_200_000, 300_000, 1_200_000)
        .dedicated_ebs_attachments(32)
        .efa(1)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.metal-48xl")
        .cores_in_steps_of(2)
        .ebs(150_000, 720_000, 150_000, 720_000)
        .dedicated_ebs_attachments(32)
        .efa(1)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    PublishedInstanceTypeFacts::of("r8ib.metal-96xl")
        .cores_in_steps_of(2)
        .ebs(300_000, 1_200_000, 300_000, 1_200_000)
        .dedicated_ebs_attachments(32)
        .efa(1)
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(true, false)
        .traffic_mirroring(false)
        .secondary_network(false),
    // R8g — memory optimized on AWS Graviton4, at a sustained 2.8 GHz, with no local instance
    // store. Its network and EBS bandwidth is CONFIGURABLE: every size publishes the bandwidth
    // weightings a launch may ask for, which the families whose split is fixed publish none of.
    // The EBS figures are the Graviton4 memory ladder's rows of "Amazon EBS optimized instance
    // types": the sizes below the `8xlarge` publish a baseline they burst above, up to 10,000
    // Mbps and 40,000 IOPS, and the bandwidth is dedicated from that size up, reaching 40,000
    // Mbps and 240,000 IOPS on the sizes that hold the whole host. Those volumes are attached to
    // EBS hardware of the type's own rather than out of the pool shared with the interfaces, so
    // the limit every size reports is the EBS devices' own and is of the `dedicated` kind: 32
    // volumes up to the `12xlarge`, then 48, 64 and 128 as the size grows. The network figures
    // are the family's published ones — up to 12.5 and up to 15 Gigabit below the `8xlarge`,
    // then its share of the host's 50 — and the smallest size takes two interfaces of four
    // private addresses each rather than the count its step of the size ladder publishes. The
    // family takes no interface attachment from a secondary network, so no private address at
    // all is available on one, and the Elastic Fabric Adapter is offered on the two sizes that
    // hold the whole host and on both bare metal ones, which are also offered CloudWatch action
    // based recovery, reboot migration and a local PTP hardware clock, and whose EBS attachment
    // limit is their host's own — 79 volumes on the whole host, 39 on the half of it the smaller
    // bare metal size holds — rather than a rung of the ladder above. The sizes that carry the
    // cores of TWO processor sockets publish the lower sustained frequency of that part,
    // 2.7 GHz, where every size that sits on one publishes 2.8. ENA Express is offered from the
    // `8xlarge` up, the sizes under it carrying less dedicated network bandwidth than its
    // transport needs; the number of ENA queues cannot be changed on this family's adapter, the
    // packets of a session cannot be copied under its guest, and an enclave is offered from two
    // vCPUs up on this architecture rather than from the four an x86 type needs, so the `large`
    // size carries one.
    PublishedInstanceTypeFacts::of("r8g.medium")
        .ebs(315, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.large")
        .ebs(630, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .nitro_enclaves(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.8xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("15 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("22.5 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("30 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .processor("AWS", 2.8)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .network("40 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.8)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.48xlarge")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .network("50 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.7)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .network("40 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.8)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("r8g.metal-48xl")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .network("50 Gigabit")
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .efa(1)
        .processor("AWS", 2.7)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(true, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    // T3 — burstable performance, Intel Xeon Scalable at a sustained 2.5 GHz. The family's
    // EBS figures do not follow the size ladder: they double up to `large` and then stop, so
    // `large`, `xlarge` and `2xlarge` share one row, and `large` takes 12 private addresses
    // per interface rather than the 10 the ladder's step publishes. Dedicated Hosts ARE
    // offered on the family. Every size shares one host's adapter and publishes the same
    // ceiling ([`T3_ADAPTER_PEAK_GBPS`], the figure its column's `Up to` names), over its own
    // step of the published baseline ladder, which doubles from 32 Megabit at the `nano`.
    // The cores of this host are enabled a PAIR at a time, so the counts a size publishes are the
    // even ones up to its own ([`T3_CORE_PAIR_STEP`]) — which leaves a size holding a single core
    // the one count it can be configured with, its default.
    PublishedInstanceTypeFacts::of("t3.nano")
        .cores_in_steps_of(T3_CORE_PAIR_STEP)
        .ebs(43, 250, 2_085, 11_800)
        .network(T3_NETWORK_PERFORMANCE)
        .network_bandwidth(0.032, T3_ADAPTER_PEAK_GBPS)
        .interfaces(2)
        .ipv4_per_interface(2)
        .processor("Intel", 2.5)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("t3.micro")
        .cores_in_steps_of(T3_CORE_PAIR_STEP)
        .ebs(87, 500, 2_085, 11_800)
        .network(T3_NETWORK_PERFORMANCE)
        .network_bandwidth(0.064, T3_ADAPTER_PEAK_GBPS)
        .interfaces(2)
        .ipv4_per_interface(2)
        .processor("Intel", 2.5)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("t3.small")
        .cores_in_steps_of(T3_CORE_PAIR_STEP)
        .ebs(174, 1_000, 2_085, 11_800)
        .network(T3_NETWORK_PERFORMANCE)
        .network_bandwidth(0.128, T3_ADAPTER_PEAK_GBPS)
        .interfaces(3)
        .ipv4_per_interface(4)
        .processor("Intel", 2.5)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("t3.medium")
        .cores_in_steps_of(T3_CORE_PAIR_STEP)
        .ebs(347, 2_000, 2_085, 11_800)
        .network(T3_NETWORK_PERFORMANCE)
        .network_bandwidth(0.256, T3_ADAPTER_PEAK_GBPS)
        .interfaces(3)
        .ipv4_per_interface(6)
        .processor("Intel", 2.5)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("t3.large")
        .cores_in_steps_of(T3_CORE_PAIR_STEP)
        .ebs(695, 4_000, 2_780, 15_700)
        .network(T3_NETWORK_PERFORMANCE)
        .network_bandwidth(0.512, T3_ADAPTER_PEAK_GBPS)
        .interfaces(3)
        .ipv4_per_interface(12)
        .processor("Intel", 2.5)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("t3.xlarge")
        .cores_in_steps_of(T3_CORE_PAIR_STEP)
        .ebs(695, 4_000, 2_780, 15_700)
        .network(T3_NETWORK_PERFORMANCE)
        .network_bandwidth(1.024, T3_ADAPTER_PEAK_GBPS)
        .interfaces(4)
        .ipv4_per_interface(15)
        .processor("Intel", 2.5)
        .dedicated_hosts(true),
    PublishedInstanceTypeFacts::of("t3.2xlarge")
        .cores_in_steps_of(T3_CORE_PAIR_STEP)
        .ebs(695, 4_000, 2_780, 15_700)
        .network(T3_NETWORK_PERFORMANCE)
        .network_bandwidth(2.048, T3_ADAPTER_PEAK_GBPS)
        .interfaces(4)
        .ipv4_per_interface(15)
        .processor("Intel", 2.5)
        .dedicated_hosts(true),
    // C7i-flex — the C7i hardware offered with a FLEXIBLE share of it: the same 4th generation
    // Intel Xeon Scalable (Sapphire Rapids) processor at a sustained 3.2 GHz, publishing nested
    // virtualization as a processor feature the way its C7i sibling does, and the same
    // `dedicated` kind of EBS attachment limit — 32 volumes up to the `12xlarge`, then 48. What
    // the `flex` changes is what the size is GUARANTEED. Its published EBS baseline is a flat
    // 625 Mbps per `xlarge` of size — half of what the C7i ladder gives the same size from the
    // `xlarge` up, and half of the 625 the line itself carries at `large` rather than half of
    // the 650 C7i publishes for that one irregular row, so the smallest size sustains a figure
    // that is not a whole number of Mbps — while the maximum it bursts to is the C7i row's own.
    // The IOPS beside each baseline is the figure the published table carries at THAT bandwidth
    // whatever size holds it: 2,500 at 312.5 Mbps, 3,600 at 625, then 6,000, 12,000, 20,000,
    // 30,000 and 40,000. Its network is a burst ceiling rather than a dedicated share at every
    // size, so each row reads "Up to". Because the share is not a fixed allocation, the family is
    // offered neither a Dedicated Host nor a cluster placement group, and the Nitro features its
    // generation otherwise carries — Nitro Enclaves, ENA Express, a configurable number of ENA
    // queues and interface attachments from a secondary network, of which no private address at
    // all is available — are not offered on it either.
    PublishedInstanceTypeFacts::of("c7i-flex.large")
        .ebs_in_tenth_mbps(3_125, 2_500, 100_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        // HALF the share of the host its C7i sibling of the same size sustains, the way every
        // other guaranteed figure of this family is half that sibling's: what the `flex` changes
        // is what the size is guaranteed, not the ceiling it can reach.
        .network_bandwidth(0.39, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_NARROWEST_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i-flex.xlarge")
        .ebs(625, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.781, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_SECOND_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i-flex.2xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i-flex.4xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i-flex.8xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i-flex.12xlarge")
        .ebs(7_500, 30_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 18.75 Gigabit")
        .network_bandwidth(9.375, 18.75)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("c7i-flex.16xlarge")
        .ebs(10_000, 40_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("Up to 25 Gigabit")
        .network_bandwidth(12.5, 25.0)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 3.2)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    // M1 — the general purpose family of AWS's FIRST generation, on AWS's "Previous generation
    // instances" page, running paravirtual and HVM AMIs on the Xen hypervisor with a magnetic
    // local instance store. Nothing about its ladder follows the modern ratios: its published
    // memory is 1.7, 3.7, 7.5 and 15 GiB, its instance store is one 160 GB device at the
    // smallest size, one of 410 GB at the next and then 420 GB devices two and four at a time,
    // and its hardware runs ONE thread per core, so a size's vCPUs are that many cores. Its
    // smallest two sizes take two network interfaces rather than the three their step of the
    // published "IP addresses per network interface per instance type" table gives. Its network
    // figures are the published words of the "Network performance" column with the type's OWN two
    // Gigabit figures beside them — 0.3 Gigabit sustained under a 1.2 ceiling at the two smallest
    // sizes, 0.7 under 2.8 at the `large` and the host's own 1.0 under the adapter's figure at the
    // `xlarge` — and each interface is given the queues its size publishes, one per vCPU. Amazon
    // EBS
    // encryption IS supported on the family, while Traffic Mirroring — which copies a session's
    // packets under the guest, on the Nitro System this generation predates — is not, and its
    // EBS volumes share one attachment total of 39 with its other devices. Only its two largest
    // sizes have an EBS-optimized mode at all, at the 500 and 1,000 Mbps their rows of "Amazon
    // EBS optimized instance types" publish (a pre-Nitro type does not burst above its figure).
    PublishedInstanceTypeFacts::of("m1.small")
        .memory_mib(1_740)
        .threads_per_core(1)
        .instance_store(1, 160)
        .network("Low")
        .network_bandwidth(0.3, XEN_NARROW_PEAK_GBPS)
        .interfaces(2)
        .shared_ebs_attachments(39)
        .ebs_encryption(true)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m1.medium")
        .memory_mib(3_788)
        .threads_per_core(1)
        .instance_store(1, 410)
        .network("Moderate")
        .network_bandwidth(0.3, XEN_NARROW_PEAK_GBPS)
        .interfaces(2)
        .shared_ebs_attachments(39)
        .ebs_encryption(true)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m1.large")
        .memory_mib(7_680)
        .threads_per_core(1)
        .instance_store(2, 420)
        .network("Moderate")
        .network_bandwidth(0.7, XEN_MID_PEAK_GBPS)
        .ena_queues(2)
        .shared_ebs_attachments(39)
        .ebs_encryption(true)
        .ebs_optimized("supported")
        .ebs(500, 4_000, 500, 4_000)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m1.xlarge")
        .memory_mib(15_360)
        .threads_per_core(1)
        .instance_store(4, 420)
        .network("High")
        .network_bandwidth(1.0, XEN_ADAPTER_PEAK_GBPS)
        .ena_queues(4)
        .shared_ebs_attachments(39)
        .ebs_encryption(true)
        .ebs_optimized("supported")
        .ebs(1_000, 8_000, 1_000, 8_000)
        .traffic_mirroring(false),
    // M2 — the memory optimized family of the SECOND generation, on the same previous
    // generation page and the same Xen hardware as M1 above: paravirtual and HVM AMIs, a
    // magnetic instance store, one thread per core, Amazon EBS encryption supported, no Traffic
    // Mirroring and the same shared attachment total of 39. Its published sizes are 2, 4 and 8
    // vCPUs, and it carries one local device of 420 and 850 GB at the two smaller sizes, then
    // two of 840 GB. Its
    // `2xlarge` takes 30 private addresses per interface rather than the 15 its step of the
    // published table gives, and the two larger sizes have an EBS-optimized mode at 500 and
    // 1,000 Mbps while the smallest has none. Its network figures are the published words of the
    // "Network performance" column with the type's OWN two Gigabit figures beside them, the same
    // ladder of 0.3 under 1.2, 0.7 under 2.8 and 1.0 under the adapter's figure that M1 publishes,
    // while each of its interfaces is given the ONE queue its pre-adapter network device presents
    // whatever the size's vCPUs. Its published memory is 17.1, 34.2 and 68.4 GiB —
    // a ratio no family letter carries.
    PublishedInstanceTypeFacts::of("m2.xlarge")
        .memory_mib(17_510)
        .vcpus(2)
        .threads_per_core(1)
        .instance_store(1, 420)
        .network("Moderate")
        .network_bandwidth(0.3, XEN_NARROW_PEAK_GBPS)
        .shared_ebs_attachments(39)
        .ebs_encryption(true)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m2.2xlarge")
        .memory_mib(35_020)
        .vcpus(4)
        .threads_per_core(1)
        .instance_store(1, 850)
        .network("Moderate")
        .network_bandwidth(0.7, XEN_MID_PEAK_GBPS)
        .ipv4_per_interface(30)
        .shared_ebs_attachments(39)
        .ebs_encryption(true)
        .ebs_optimized("supported")
        .ebs(500, 4_000, 500, 4_000)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m2.4xlarge")
        .memory_mib(70_041)
        .vcpus(8)
        .threads_per_core(1)
        .instance_store(2, 840)
        .network("High")
        .network_bandwidth(1.0, XEN_ADAPTER_PEAK_GBPS)
        .shared_ebs_attachments(39)
        .ebs_encryption(true)
        .ebs_optimized("supported")
        .ebs(1_000, 8_000, 1_000, 8_000)
        .traffic_mirroring(false),
    // U-6tb1 — a High Memory instance: 6 TiB of memory on an eight-socket Intel Xeon Platinum
    // (Skylake) server at a sustained 2.1 GHz, with no local instance store. Its name states the
    // memory rather than a generation, and its two sizes are the SAME server with its second
    // thread per core shipped on and off: 448 vCPUs on 224 cores, and 224 vCPUs on those same
    // 224 cores. So both publish the server's own figures — a dedicated 38,000 Mbps and 160,000
    // IOPS of EBS, 27 volumes attached out of the pool it shares with its interfaces, 100
    // Gigabit of network sustained and reached alike, and the 32 queues that server's network
    // device hands each interface — and both take their cores one per SOCKET, so the counts each
    // publishes are the multiples of its eight sockets from two cores per socket up. The family is
    // offered On-Demand capacity only, boots in the
    // legacy BIOS mode alone, and is offered neither Nitro Enclaves nor a trusted platform
    // module.
    PublishedInstanceTypeFacts::of("u-6tb1.56xlarge")
        .threads_per_core(1)
        .cores_in_steps_of(EIGHT_SOCKET_CORE_STEP)
        .cores_from(EIGHT_SOCKET_MINIMUM_CORES)
        .ebs(38_000, 160_000, 38_000, 160_000)
        .ebs_attachments(27)
        .network("100 Gigabit")
        .ena_queues(HIGH_MEMORY_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 2.1)
        .usage_classes(ON_DEMAND_USAGE_CLASS)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .nitro_enclaves(false)
        .nitro_tpm(false),
    PublishedInstanceTypeFacts::of("u-6tb1.112xlarge")
        .cores_in_steps_of(EIGHT_SOCKET_CORE_STEP)
        .cores_from(EIGHT_SOCKET_MINIMUM_CORES)
        .ebs(38_000, 160_000, 38_000, 160_000)
        .ebs_attachments(27)
        .network("100 Gigabit")
        .ena_queues(HIGH_MEMORY_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", 2.1)
        .usage_classes(ON_DEMAND_USAGE_CLASS)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .nitro_enclaves(false)
        .nitro_tpm(false),
];
