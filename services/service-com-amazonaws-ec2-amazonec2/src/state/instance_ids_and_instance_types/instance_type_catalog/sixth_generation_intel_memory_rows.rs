// SPDX-License-Identifier: CC0-1.0

//! The published rows of the sixth generation Intel MEMORY optimized family with no local store,
//! read through [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family sits on the same 128-vCPU 3rd generation Intel Xeon Scalable (Ice Lake) host as the
//! compute optimized families of that generation ([`super::sixth_generation_intel_compute_rows`])
//! and as its own sibling carrying local NVMe devices
//! ([`super::sixth_generation_intel_memory_nvme_rows`]), so what this table holds is the ADAPTER
//! of that host, which every family on it publishes alike at each width: the queues one card
//! holds across the interfaces attached to it, the most queues one of those interfaces may be
//! given, and the interfaces the card takes beyond its published ones once those queues are
//! configured — of which this adapter takes none. The ladder climbs with the width of the size:
//! an interface is given at most one queue per vCPU of its instance, so a size narrower than the
//! adapter's own ceiling publishes its vCPUs as the ceiling, and the card's total is the queues
//! its published interfaces hold together. The bare metal size publishes the per-interface
//! ceiling alone, its guest driving the adapter directly with no hypervisor to redistribute the
//! card's queues, and so publishes neither a card total nor a configurable count.
//!
//! Every other column of these sizes — the EBS figures, the published network column, the
//! processor and its frequency — is one [`super::super`]'s derivation answers from the size's
//! width on this host, so no row below states it.

use super::*;

/// The published network-adapter facts of the sixth generation Intel memory optimized family,
/// one row per instance type.
pub(super) static SIXTH_GENERATION_INTEL_MEMORY_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("r6i.large")
        .flexible_ena_queues(true)
        // Three interfaces of the two queues this size's adapter hands each of them, and the two
        // vCPUs of the size as the most one interface may be given.
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES),
    PublishedInstanceTypeFacts::of("r6i.xlarge")
        .flexible_ena_queues(true)
        // Four interfaces of four queues each, and four vCPUs to give them to.
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES),
    PublishedInstanceTypeFacts::of("r6i.2xlarge")
        .flexible_ena_queues(true)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES),
    PublishedInstanceTypeFacts::of("r6i.4xlarge")
        .flexible_ena_queues(true)
        // Eight interfaces of eight queues each, and the sixteen vCPUs of the size as the most
        // one interface may be given.
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES),
    // From this width up one interface may be given the adapter's own ceiling, the size's vCPUs
    // having reached it.
    PublishedInstanceTypeFacts::of("r6i.8xlarge")
        .flexible_ena_queues(true)
        .ena_queue_limits(64, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES),
    PublishedInstanceTypeFacts::of("r6i.12xlarge")
        .flexible_ena_queues(true)
        .ena_queue_limits(64, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES),
    PublishedInstanceTypeFacts::of("r6i.16xlarge")
        .flexible_ena_queues(true)
        // Fifteen interfaces of eight queues each.
        .ena_queue_limits(120, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES),
    PublishedInstanceTypeFacts::of("r6i.24xlarge")
        .flexible_ena_queues(true)
        .ena_queue_limits(120, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES),
    PublishedInstanceTypeFacts::of("r6i.32xlarge")
        .flexible_ena_queues(true)
        .ena_queue_limits(120, ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES),
    PublishedInstanceTypeFacts::of("r6i.metal")
        // A bare metal guest drives the adapter itself, so the ceiling one of its interfaces may
        // be given is published while the card's own queue total, which no hypervisor is there to
        // redistribute, is not.
        .ena_queue_limit_per_interface(ICE_LAKE_ENA_QUEUE_CEILING_PER_INTERFACE),
];
