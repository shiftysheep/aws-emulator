// SPDX-License-Identifier: CC0-1.0

//! The published rows of the fourth generation NVIDIA graphics family, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! What this family publishes that no size multiplier yields: its accelerators
//! (`InstanceTypeInfo$GpuInfo` — the T4 devices it carries, one on every size but the two that
//! hold a quarter of the host's accelerators and the whole of them), the local NVMe device each
//! size carries, the four EBS figures of the size's own row of the published table, the network
//! column of its host, the 2nd generation Intel Xeon Scalable part it runs on and that part's
//! sustained frequency, the ENA queues its adapter gives one interface, and the host features
//! the generation is NOT offered: CloudWatch action based recovery cannot carry the data of a
//! local instance store over, On-Demand hibernation is not offered on an accelerated family at
//! all, the virtual trusted platform module arrived on a later hardware generation, and an
//! instance of the family is not migrated to another host on a user-initiated reboot and carries
//! no local PTP hardware clock.
//!
//! The figures come from the family's own instance-type specification page (the accelerators,
//! the vCPUs and memory of the bare metal size, the local devices, the network performance and
//! the processor) and the "Amazon EBS optimized instance types" table (the four EBS figures per
//! size): the two sizes below the `4xlarge` publish a baseline they burst above, up to 3,500
//! Mbps and 20,000 IOPS, and the bandwidth is dedicated from that size up, reaching the host's
//! own 19,000 Mbps and 80,000 IOPS on the bare metal size that holds it whole.
//!
//! Its interface limits are the family's rows of "IP addresses per network interface per
//! instance type" — three interfaces of ten private addresses each up to the `4xlarge`, four of
//! fifteen on the two sizes above it, eight of thirty on the size that holds a quarter of the
//! host's accelerators and fifteen of fifty on the bare metal size — and the counts each size's
//! cores can be configured with are the "CPU cores and threads per CPU core per instance type"
//! column of its host: a virtualized size's cores are enabled two at a time, so the counts it
//! publishes are the even ones up to its own and a size with two cores publishes that one count
//! alone, while the bare metal size takes any count. The network baseline a size below the
//! host's dedicated allocation SUSTAINS is the family's published figure for that step of the
//! ladder, under the ceiling its own column names, while the bare metal size's own column names
//! the whole host's 100 Gigabit, sustained and reached alike. Its bare metal size publishes the
//! EBS volumes "Instance volume limits" gives a bare metal instance, its local devices being the
//! host's own hardware rather than attachments out of the pool a virtualized size shares with
//! its interfaces.
//!
//! A Dedicated Host runs the family at the sizes AWS's list of the instance types offered on one
//! names — the size that holds a quarter of the host's accelerators and the bare metal size —
//! and the Elastic Fabric Adapter is offered on the two virtualized sizes that carry the host's
//! whole dedicated network share.

use super::*;

/// The `GpuDeviceInfo$Name` of the accelerator this family carries, and its published memory in
/// MiB: a 16 GB device.
const T4_ACCELERATOR: (&str, i32) = ("T4", 16_384);

/// The `GpuDeviceInfo$Manufacturer` of that accelerator.
const NVIDIA: &str = "NVIDIA";

/// The sustained all-core frequency, in GHz, the family's instance-type specification page
/// publishes for the 2nd generation Intel Xeon Scalable (Cascade Lake) part it runs on.
///
/// The frequency is the PROCESSOR's rather than this family's, so the module above reads it
/// from here for the other families built on that part instead of writing it twice.
pub(super) const CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ: f64 = 2.5;

/// The ENA queues each interface of an instance of this family is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count of the adapter the
/// family's network card carries, which every size publishes whatever its own vCPUs.
const T4_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// And the count the NARROWEST size of the family publishes: the queues that adapter hands an
/// interface of a size that holds this little of the host.
const T4_NARROW_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The Amazon EBS volumes the family's BARE METAL size holds attached, as "Instance volume
/// limits" publishes it for a bare metal instance: its local NVMe devices are the host's own
/// hardware rather than attachments out of the pool a virtualized size shares with its
/// interfaces, so the whole figure is the volumes'.
const G4DN_BARE_METAL_EBS_ATTACHMENTS: i32 = 31;

/// The ceiling the three narrowest sizes burst to, as the text of their published column names
/// it: they sustain the baseline below and reach this figure, never above it.
const G4DN_BURST_GBPS: f64 = 25.0;

/// The baseline the family's published network column carries per `xlarge` step of the size
/// ladder, for the sizes that burst above it: the ladder doubles with the size, so the baseline
/// of a size is this figure times the `xlarge` steps it holds, while a size whose column names a
/// dedicated figure carries that figure sustained and reached alike.
const G4DN_BASELINE_GBPS_PER_XLARGE: f64 = 5.0;

/// The share the narrowest size sustains: one `xlarge` step of that ladder.
const G4DN_XLARGE_BASELINE_GBPS: f64 = G4DN_BASELINE_GBPS_PER_XLARGE;

/// The share the size holding two of those steps sustains.
const G4DN_2XLARGE_BASELINE_GBPS: f64 = 2.0 * G4DN_BASELINE_GBPS_PER_XLARGE;

/// And the share the widest bursting size, holding four of them, sustains.
const G4DN_4XLARGE_BASELINE_GBPS: f64 = 4.0 * G4DN_BASELINE_GBPS_PER_XLARGE;

/// The published hardware facts of that family's instance types, one row per type.
pub(super) static FOURTH_GENERATION_GRAPHICS_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("g4dn.xlarge")
        .cores_in_steps_of(2)
        .ebs(950, 3_000, 3_500, 20_000)
        .instance_store(1, 125)
        .network("Up to 25 Gigabit")
        .network_bandwidth(G4DN_XLARGE_BASELINE_GBPS, G4DN_BURST_GBPS)
        .interfaces(3)
        .ipv4_per_interface(10)
        .ena_queues(T4_NARROW_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .dedicated_hosts(false)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g4dn.2xlarge")
        .cores_in_steps_of(2)
        .ebs(1_150, 6_000, 3_500, 20_000)
        .instance_store(1, 225)
        .network("Up to 25 Gigabit")
        .network_bandwidth(G4DN_2XLARGE_BASELINE_GBPS, G4DN_BURST_GBPS)
        .interfaces(3)
        .ipv4_per_interface(10)
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .dedicated_hosts(false)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g4dn.4xlarge")
        .cores_in_steps_of(2)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .instance_store(1, 225)
        .network("Up to 25 Gigabit")
        .network_bandwidth(G4DN_4XLARGE_BASELINE_GBPS, G4DN_BURST_GBPS)
        .interfaces(3)
        .ipv4_per_interface(10)
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .dedicated_hosts(false)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g4dn.8xlarge")
        .cores_in_steps_of(2)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(1, 900)
        .network("50 Gigabit")
        .interfaces(4)
        .ipv4_per_interface(15)
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .dedicated_hosts(false)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    // The size that holds a quarter of the host's accelerators holds four of its eight devices,
    // the published inventory of this class being read per share of the host rather than per
    // vCPU: the `16xlarge` beside it is twice as wide and carries ONE device.
    PublishedInstanceTypeFacts::of("g4dn.12xlarge")
        .cores_in_steps_of(2)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(1, 900)
        .network("50 Gigabit")
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            4,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g4dn.16xlarge")
        .cores_in_steps_of(2)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(1, 900)
        .network("50 Gigabit")
        .interfaces(4)
        .ipv4_per_interface(15)
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .dedicated_hosts(false)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    // The bare metal size holds the WHOLE host: its vCPUs and memory are the host's own rather
    // than the widest virtualized size's, and it carries that host's eight accelerators and both
    // of its local devices.
    PublishedInstanceTypeFacts::of("g4dn.metal")
        .vcpus(96)
        .memory_gib(384)
        .ebs(19_000, 80_000, 19_000, 80_000)
        // "Instance volume limits" publishes 31 EBS volumes for a bare metal instance: its local
        // devices are the host's own hardware rather than attachments out of the pool a
        // virtualized size shares with its interfaces.
        .ebs_attachments(G4DN_BARE_METAL_EBS_ATTACHMENTS)
        .instance_store(2, 900)
        .network("100 Gigabit")
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .gpus(
            8,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false),
];
