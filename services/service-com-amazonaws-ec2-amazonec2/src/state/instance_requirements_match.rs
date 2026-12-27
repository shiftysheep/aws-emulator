// SPDX-License-Identifier: CC0-1.0

//! WHICH INSTANCE TYPES a set of instance requirements names: the one evaluation of
//! `InstanceRequirementsRequest` against the published instance type catalog
//! ([`super::instance_type_info`]).
//!
//! "When you specify instance attributes, Amazon EC2 will identify instance types with these
//! attributes" (`InstanceRequirementsRequest`), and "when you specify multiple attributes, you
//! get instance types that satisfy all of the specified attributes. If you specify multiple
//! values for an attribute, you get instance types that satisfy any of the specified values" —
//! so every attribute the request carries has to hold (AND), and the values of one attribute
//! are alternatives (OR). "Any unspecified optional attribute is set to its default", which is
//! what each rule below reads an absent member as: the defaults the members publish
//! (`BareMetal` and `BurstablePerformance` are `excluded`, `LocalStorage` is `included`,
//! `RequireHibernateSupport` is `false`, and everything else has "no minimum or maximum limits"
//! or "any manufacturer").
//!
//! The facts each rule reads are the ones `DescribeInstanceTypes` reports for the same type
//! ([`super::instance_type_info`]), so the preview a client gets here and the type it then
//! describes cannot disagree. A fact the catalog reports ABSENT for a type satisfies no
//! attribute that asks about it: the type is not reported as matching an attribute nothing is
//! known about, which is the same reading every `Describe*` filter of this crate takes.
//!
//! TWO SPELLINGS OF ONE NAME. `DescribeInstanceTypes` reports a processor's or a device's
//! manufacturer and name the way AWS PRINTS them — `Intel`, `NVIDIA`, `Gaudi HL-205` — while
//! the requirement members declare the API word for the same thing — `intel`, `nvidia`,
//! `gaudi-hl-205`. They are matched through [`api_word`], the one mapping between the two, so
//! an attribute a client may state cannot silently narrow to nothing.
//!
//! WHAT ONE REQUEST MAY SPEND. The work is the PRODUCT of the catalog's size, the lists the
//! request carries and the length of each pattern in them, and no per-factor bound caps that
//! product — so a caller is given ONE [`super::MatchBudget`] for the whole narrowing pass, every
//! comparison is charged to it, and each instance-type pattern is compiled ONCE before the
//! catalog is walked rather than per candidate ([`RequirementMatcher`]). A pass that spends the
//! budget has not "matched nothing": the caller reads [`super::MatchBudget::exhausted`] and
//! answers that the request asked for more narrowing than one call will do.

use crate::ops::types::{InstanceRequirementsRequest, InstanceTypeInfo};

use super::{FilterPattern, MatchBudget};

/// The `included` word of the three-way `BareMetal`, `BurstablePerformance` and `LocalStorage`
/// attributes: types with the property are reported beside the ones without it.
const INCLUDED: &str = "included";

/// The `required` word of those attributes: only types WITH the property are reported.
const REQUIRED: &str = "required";

/// The `excluded` word of those attributes: no type with the property is reported.
const EXCLUDED: &str = "excluded";

/// The `current` word of `InstanceGenerations`.
const CURRENT_GENERATION: &str = "current";

/// The `previous` word of `InstanceGenerations`.
const PREVIOUS_GENERATION: &str = "previous";

/// How many MiB make one GiB, for the attributes stated per GiB against a catalog that reports
/// memory in MiB.
const MIB_PER_GIB: f64 = 1024.0;

/// How the catalog publishes Amazon Web Services as a manufacturer, which is the one name it
/// does not print in full (`ProcessorInfo$Manufacturer` reports `AWS` for a Graviton processor).
const PUBLISHED_AMAZON_WEB_SERVICES: &str = "AWS";

/// The word the requirement members declare that same manufacturer by
/// (`CpuManufacturer`, `AcceleratorManufacturer`: `amazon-web-services`).
const AMAZON_WEB_SERVICES_WORD: &str = "amazon-web-services";

/// The API word a requirement member states for the processor or device the catalog publishes
/// as `published`.
///
/// The printed spelling in lower case, with each run of characters outside `[a-z0-9]` written
/// as one hyphen — `Gaudi HL-205` is `gaudi-hl-205`, `Radeon Pro V520` is `radeon-pro-v520`,
/// `NVIDIA` is `nvidia` — and the one name that is published as an acronym rather than printed
/// in full, Amazon Web Services, answered as the word its members declare.
///
/// Only a MANUFACTURER or a device NAME is read this way. The other members of a requirement
/// set — the architectures, the virtualization types, the local storage types, the generations
/// — are published by the catalog in the API's own spelling already, so they are compared as
/// they stand.
fn api_word(published: &str) -> String {
    if published.eq_ignore_ascii_case(PUBLISHED_AMAZON_WEB_SERVICES) {
        return AMAZON_WEB_SERVICES_WORD.to_string();
    }
    let mut word = String::with_capacity(published.len());
    for character in published.chars() {
        if character.is_ascii_alphanumeric() {
            word.push(character.to_ascii_lowercase());
        } else if !word.is_empty() && !word.ends_with('-') {
            word.push('-');
        }
    }
    while word.ends_with('-') {
        word.pop();
    }
    word
}

/// One requirement set, with its instance-type patterns compiled: what a narrowing pass holds
/// for the whole catalog rather than rebuilding per candidate.
///
/// "You can use strings with one or more wild cards, represented by an asterisk (`*`), to
/// exclude an instance family, type, size, or generation"
/// (`InstanceRequirementsRequest$ExcludedInstanceTypes`), so each entry of the two instance-type
/// lists is a PATTERN. Compiling is separate from matching in this crate's one matcher
/// ([`FilterPattern`]) exactly so a scan over many candidates parses each pattern once.
pub struct RequirementMatcher<'a> {
    /// The attributes the request stated.
    requirements: &'a InstanceRequirementsRequest,
    /// The operation's own required architecture list.
    architecture_types: &'a [String],
    /// The operation's own required virtualization list.
    virtualization_types: &'a [String],
    /// `AllowedInstanceTypes`, compiled.
    allowed: Vec<FilterPattern>,
    /// `ExcludedInstanceTypes`, compiled.
    excluded: Vec<FilterPattern>,
}

impl<'a> RequirementMatcher<'a> {
    /// Compile the patterns of `requirements` once, for a pass over the whole catalog.
    pub fn new(
        architecture_types: &'a [String],
        virtualization_types: &'a [String],
        requirements: &'a InstanceRequirementsRequest,
    ) -> Self {
        let compile = |entries: Option<&Vec<String>>| -> Vec<FilterPattern> {
            entries
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(|entry| FilterPattern::compile(entry))
                .collect()
        };
        Self {
            requirements,
            architecture_types,
            virtualization_types,
            allowed: compile(requirements.allowed_instance_types.as_ref()),
            excluded: compile(requirements.excluded_instance_types.as_ref()),
        }
    }

    /// Does the instance type `info` satisfy every attribute this requirement set states?
    ///
    /// Every comparison is charged to `budget`, so the PRODUCT of candidates, list entries and
    /// pattern length is bounded however the caller combines them. A pass that spends the
    /// budget answers `false` for the rest of the catalog; the caller tells that apart from a
    /// genuine non-match with [`MatchBudget::exhausted`].
    pub fn matches(&self, info: &InstanceTypeInfo, budget: &mut MatchBudget) -> bool {
        let requirements = self.requirements;
        self.architecture_matches(info, budget)
            && self.virtualization_matches(info, budget)
            && vcpus_match(info, requirements, budget)
            && memory_matches(info, requirements, budget)
            && memory_per_vcpu_matches(info, requirements, budget)
            && cpu_manufacturer_matches(info, requirements, budget)
            && self.instance_type_patterns_match(info, budget)
            && generation_matches(info, requirements, budget)
            && bare_metal_matches(info, requirements, budget)
            && burstable_matches(info, requirements, budget)
            && hibernation_matches(info, requirements, budget)
            && network_interfaces_match(info, requirements, budget)
            && local_storage_matches(info, requirements, budget)
            && baseline_ebs_bandwidth_matches(info, requirements, budget)
            && accelerators_match(info, requirements, budget)
            && network_bandwidth_matches(info, requirements, budget)
            && encryption_in_transit_matches(info, requirements, budget)
    }

    /// "The processor architecture type" (`GetInstanceTypesFromInstanceRequirementsRequest$
    /// ArchitectureTypes`), against the architectures the catalog publishes for the type.
    fn architecture_matches(&self, info: &InstanceTypeInfo, budget: &mut MatchBudget) -> bool {
        let supported = info
            .processor_info
            .as_ref()
            .and_then(|processor| processor.supported_architectures.as_deref())
            .unwrap_or_default();
        any_of(supported, self.architecture_types, budget)
    }

    /// "The virtualization type" (`GetInstanceTypesFromInstanceRequirementsRequest$
    /// VirtualizationTypes`).
    fn virtualization_matches(&self, info: &InstanceTypeInfo, budget: &mut MatchBudget) -> bool {
        let supported = info
            .supported_virtualization_types
            .as_deref()
            .unwrap_or_default();
        any_of(supported, self.virtualization_types, budget)
    }

    /// "The instance types to exclude" and "the instance types to apply your specified
    /// attributes against" (`InstanceRequirementsRequest$ExcludedInstanceTypes`,
    /// `$AllowedInstanceTypes`): each entry is a PATTERN — "you can use strings with one or more
    /// wild cards, represented by an asterisk (`*`), to exclude an instance family, type, size,
    /// or generation" — matched through this crate's one wildcard matcher, so an entry with no
    /// wildcard matches only the type it names. "Default: No excluded instance types" and
    /// "Default: All instance types".
    fn instance_type_patterns_match(
        &self,
        info: &InstanceTypeInfo,
        budget: &mut MatchBudget,
    ) -> bool {
        let Some(instance_type) = info.instance_type.as_deref() else {
            return false;
        };
        if self
            .excluded
            .iter()
            .any(|pattern| pattern.matches_within(instance_type, budget))
        {
            return false;
        }
        self.allowed.is_empty()
            || self
                .allowed
                .iter()
                .any(|pattern| pattern.matches_within(instance_type, budget))
    }
}

/// Whether `value` is within `[min, max]`, each bound read as "no limit" when the request
/// states none.
fn within<T: PartialOrd>(value: T, min: Option<T>, max: Option<T>) -> bool {
    min.is_none_or(|min| value >= min) && max.is_none_or(|max| value <= max)
}

/// Whether an absent fact can satisfy a range the request states: it cannot, so a type the
/// catalog reports nothing for is left out of a request that bounds that fact — and kept by
/// one that does not state the attribute at all. One comparison, charged to `budget`.
fn bounded_fact<T: PartialOrd>(
    value: Option<T>,
    min: Option<T>,
    max: Option<T>,
    budget: &mut MatchBudget,
) -> bool {
    if min.is_none() && max.is_none() {
        return true;
    }
    if !budget.spend() {
        return false;
    }
    value.is_some_and(|value| within(value, min, max))
}

/// Whether `held` names at least one of `wanted` — a request that names none narrows nothing.
/// The values of one attribute are alternatives ("you get instance types that satisfy any of
/// the specified values"), and each comparison is charged to `budget`.
fn any_of(held: &[String], wanted: &[String], budget: &mut MatchBudget) -> bool {
    if wanted.is_empty() {
        return true;
    }
    for value in wanted {
        for entry in held {
            if !budget.spend() {
                return false;
            }
            if entry == value {
                return true;
            }
        }
    }
    false
}

/// [`any_of`] for the members whose values the catalog publishes in AWS's PRINTED spelling and
/// the request states as the API word: each held spelling is read as that word ([`api_word`])
/// before it is compared.
fn any_named(held: &[String], wanted: &[String], budget: &mut MatchBudget) -> bool {
    if wanted.is_empty() {
        return true;
    }
    for entry in held {
        if !budget.spend() {
            return false;
        }
        let word = api_word(entry);
        if wanted.contains(&word) {
            return true;
        }
    }
    false
}

/// "The minimum and maximum number of vCPUs" (`InstanceRequirementsRequest$VCpuCount`),
/// against the type's default vCPU count. "To specify no minimum limit, specify 0", so the
/// member's own zero is no floor at all.
fn vcpus_match(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let min = Some(requirements.v_cpu_count.min);
    bounded_fact(
        default_vcpus(info),
        min,
        requirements.v_cpu_count.max,
        budget,
    )
}

/// The type's default vCPU count, as `DescribeInstanceTypes` reports it.
fn default_vcpus(info: &InstanceTypeInfo) -> Option<i32> {
    info.v_cpu_info
        .as_ref()
        .and_then(|vcpus| vcpus.default_v_cpus)
}

/// The type's memory in MiB, as `DescribeInstanceTypes` reports it.
fn memory_mib(info: &InstanceTypeInfo) -> Option<i64> {
    info.memory_info
        .as_ref()
        .and_then(|memory| memory.size_in_mi_b)
}

/// "The minimum and maximum amount of memory, in MiB"
/// (`InstanceRequirementsRequest$MemoryMiB`).
fn memory_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let min = Some(i64::from(requirements.memory_mi_b.min));
    let max = requirements.memory_mi_b.max.map(i64::from);
    bounded_fact(memory_mib(info), min, max, budget)
}

/// "The minimum and maximum amount of memory per vCPU, in GiB"
/// (`InstanceRequirementsRequest$MemoryGiBPerVCpu`), computed from the two facts the catalog
/// publishes rather than held as a third.
fn memory_per_vcpu_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let Some(asked) = requirements.memory_gi_b_per_v_cpu.as_ref() else {
        return true;
    };
    let per_vcpu = match (memory_mib(info), default_vcpus(info)) {
        (Some(memory), Some(vcpus)) if vcpus > 0 => {
            Some(memory as f64 / MIB_PER_GIB / f64::from(vcpus))
        }
        _ => None,
    };
    bounded_fact(per_vcpu, asked.min, asked.max, budget)
}

/// "The CPU manufacturers to include" (`InstanceRequirementsRequest$CpuManufacturers`),
/// against the manufacturer the catalog publishes for the type — read as the API word the
/// member declares ([`api_word`]). "Default: Any manufacturer".
fn cpu_manufacturer_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let wanted = requirements
        .cpu_manufacturers
        .as_deref()
        .unwrap_or_default();
    if wanted.is_empty() {
        return true;
    }
    let held: Vec<String> = info
        .processor_info
        .as_ref()
        .and_then(|processor| processor.manufacturer.clone())
        .into_iter()
        .collect();
    any_named(&held, wanted, budget)
}

/// "Indicates whether current or previous generation instance types are included"
/// (`InstanceRequirementsRequest$InstanceGenerations`). "Default: Current and previous
/// generation instance types".
fn generation_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let wanted = requirements
        .instance_generations
        .as_deref()
        .unwrap_or_default();
    if wanted.is_empty() {
        return true;
    }
    let generation = if info.current_generation == Some(true) {
        CURRENT_GENERATION
    } else {
        PREVIOUS_GENERATION
    };
    any_of(&[generation.to_string()], wanted, budget)
}

/// One three-way `included`/`required`/`excluded` attribute against whether the type HAS the
/// property: `required` keeps only the types that have it, `excluded` only the ones that do
/// not, and `included` keeps both. An attribute the request leaves out takes the default the
/// member publishes, which the caller passes as `default`.
fn three_way(asked: Option<&str>, default: &str, holds: bool, budget: &mut MatchBudget) -> bool {
    if !budget.spend() {
        return false;
    }
    match asked.unwrap_or(default) {
        REQUIRED => holds,
        EXCLUDED => !holds,
        // `included`, and any other word: the attribute admits the type either way rather than
        // selecting nothing, because a value outside the three is no narrowing EC2 states.
        _ => true,
    }
}

/// "Indicates whether bare metal instance types must be included, excluded, or required"
/// (`InstanceRequirementsRequest$BareMetal`). "Default: `excluded`".
fn bare_metal_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    three_way(
        requirements.bare_metal.as_deref(),
        EXCLUDED,
        info.bare_metal == Some(true),
        budget,
    )
}

/// "Indicates whether burstable performance T instance types are included, excluded, or
/// required" (`InstanceRequirementsRequest$BurstablePerformance`). "Default: `excluded`".
fn burstable_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    three_way(
        requirements.burstable_performance.as_deref(),
        EXCLUDED,
        info.burstable_performance_supported == Some(true),
        budget,
    )
}

/// "Indicates whether instance types must support hibernation for On-Demand Instances"
/// (`InstanceRequirementsRequest$RequireHibernateSupport`). "Default: `false`".
fn hibernation_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    if requirements.require_hibernate_support != Some(true) {
        return true;
    }
    budget.spend() && info.hibernation_supported == Some(true)
}

/// "The minimum and maximum number of network interfaces"
/// (`InstanceRequirementsRequest$NetworkInterfaceCount`), against the most interfaces the
/// catalog publishes for the type.
fn network_interfaces_match(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let Some(asked) = requirements.network_interface_count.as_ref() else {
        return true;
    };
    let interfaces = info
        .network_info
        .as_ref()
        .and_then(|network| network.maximum_network_interfaces);
    bounded_fact(interfaces, asked.min, asked.max, budget)
}

/// "Indicates whether instance types with instance store volumes are included, excluded, or
/// required" (`InstanceRequirementsRequest$LocalStorage`, default `included`), "the type of
/// local storage that is required" (`$LocalStorageTypes`, default "hdd and ssd") and "the
/// minimum and maximum amount of total local storage, in GB" (`$TotalLocalStorageGB`).
fn local_storage_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let storage = info.instance_storage_info.as_ref();
    let holds = info.instance_storage_supported == Some(true);
    if !three_way(
        requirements.local_storage.as_deref(),
        INCLUDED,
        holds,
        budget,
    ) {
        return false;
    }
    let wanted_types = requirements
        .local_storage_types
        .as_deref()
        .unwrap_or_default();
    if !wanted_types.is_empty() {
        let held: Vec<String> = storage
            .and_then(|storage| storage.disks.as_deref())
            .unwrap_or_default()
            .iter()
            .filter_map(|disk| disk.r#type.clone())
            .collect();
        if !any_of(&held, wanted_types, budget) {
            return false;
        }
    }
    match requirements.total_local_storage_gb.as_ref() {
        None => true,
        Some(asked) => bounded_fact(
            storage
                .and_then(|storage| storage.total_size_in_gb)
                .map(|size| size as f64),
            asked.min,
            asked.max,
            budget,
        ),
    }
}

/// "The minimum and maximum baseline bandwidth to Amazon EBS, in Mbps"
/// (`InstanceRequirementsRequest$BaselineEbsBandwidthMbps`), against the figure the catalog
/// publishes for an EBS-optimized type; a type with no EBS-optimized mode publishes none and
/// so satisfies no bound on it.
fn baseline_ebs_bandwidth_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let Some(asked) = requirements.baseline_ebs_bandwidth_mbps.as_ref() else {
        return true;
    };
    let baseline = info
        .ebs_info
        .as_ref()
        .and_then(|ebs| ebs.ebs_optimized_info.as_ref())
        .and_then(|optimized| optimized.baseline_bandwidth_in_mbps);
    bounded_fact(baseline, asked.min, asked.max, budget)
}

/// One accelerator the catalog publishes for a type: which KIND of accelerator it is, how many
/// there are, what it is called, who makes it and how much memory it holds.
struct Accelerator {
    /// The `AcceleratorTypes` word this device answers: `gpu`, `fpga`, `inference` or `media`.
    accelerator_type: &'static str,
    count: i32,
    /// The device's name, as the catalog PRINTS it ([`api_word`] reads it as the API word).
    name: Option<String>,
    /// Who makes it, as the catalog PRINTS it.
    manufacturer: Option<String>,
    memory_mib: i32,
}

/// Every accelerator the catalog publishes for `info`, read off the same members
/// `DescribeInstanceTypes` reports them on.
///
/// "For instance types with FPGA accelerators, specify `fpga`… with GPU accelerators, specify
/// `gpu`… with Inference accelerators, specify `inference`… with Media accelerators, specify
/// `media`" (`InstanceRequirementsRequest$AcceleratorTypes`). An Amazon Web Services Inferentia
/// or Trainium device is reported on `NeuronInfo` as well as on `InferenceAcceleratorInfo`, so
/// the neuron devices are read as inference accelerators only where the type publishes no
/// inference accelerator of its own — otherwise one device would be counted twice.
fn accelerators(info: &InstanceTypeInfo) -> Vec<Accelerator> {
    let mut found: Vec<Accelerator> = Vec::new();
    for gpu in info
        .gpu_info
        .as_ref()
        .and_then(|gpus| gpus.gpus.as_deref())
        .unwrap_or_default()
    {
        found.push(Accelerator {
            accelerator_type: "gpu",
            count: gpu.count.unwrap_or_default(),
            name: gpu.name.clone(),
            manufacturer: gpu.manufacturer.clone(),
            memory_mib: gpu
                .memory_info
                .as_ref()
                .and_then(|memory| memory.size_in_mi_b)
                .unwrap_or_default(),
        });
    }
    for fpga in info
        .fpga_info
        .as_ref()
        .and_then(|fpgas| fpgas.fpgas.as_deref())
        .unwrap_or_default()
    {
        found.push(Accelerator {
            accelerator_type: "fpga",
            count: fpga.count.unwrap_or_default(),
            name: fpga.name.clone(),
            manufacturer: fpga.manufacturer.clone(),
            memory_mib: fpga
                .memory_info
                .as_ref()
                .and_then(|memory| memory.size_in_mi_b)
                .unwrap_or_default(),
        });
    }
    let inference = info
        .inference_accelerator_info
        .as_ref()
        .and_then(|accelerators| accelerators.accelerators.as_deref())
        .unwrap_or_default();
    for accelerator in inference {
        found.push(Accelerator {
            accelerator_type: "inference",
            count: accelerator.count.unwrap_or_default(),
            name: accelerator.name.clone(),
            manufacturer: accelerator.manufacturer.clone(),
            memory_mib: accelerator
                .memory_info
                .as_ref()
                .and_then(|memory| memory.size_in_mi_b)
                .unwrap_or_default(),
        });
    }
    if inference.is_empty() {
        for device in info
            .neuron_info
            .as_ref()
            .and_then(|neuron| neuron.neuron_devices.as_deref())
            .unwrap_or_default()
        {
            found.push(Accelerator {
                accelerator_type: "inference",
                count: device.count.unwrap_or_default(),
                name: device.name.clone(),
                // `NeuronDeviceInfo` carries no manufacturer of its own; the devices AWS
                // reports there are its own, published as the catalog publishes that
                // manufacturer everywhere else.
                manufacturer: Some(PUBLISHED_AMAZON_WEB_SERVICES.to_string()),
                memory_mib: device
                    .memory_info
                    .as_ref()
                    .and_then(|memory| memory.size_in_mi_b)
                    .unwrap_or_default(),
            });
        }
    }
    for accelerator in info
        .media_accelerator_info
        .as_ref()
        .and_then(|accelerators| accelerators.accelerators.as_deref())
        .unwrap_or_default()
    {
        found.push(Accelerator {
            accelerator_type: "media",
            count: accelerator.count.unwrap_or_default(),
            name: accelerator.name.clone(),
            manufacturer: accelerator.manufacturer.clone(),
            memory_mib: accelerator
                .memory_info
                .as_ref()
                .and_then(|memory| memory.size_in_mi_b)
                .unwrap_or_default(),
        });
    }
    found
}

/// Every accelerator attribute at once: the types that must be on the instance, how many
/// accelerators it has, who makes them, what they are called and how much memory they hold
/// together (`InstanceRequirementsRequest$AcceleratorTypes`, `$AcceleratorCount`,
/// `$AcceleratorManufacturers`, `$AcceleratorNames`, `$AcceleratorTotalMemoryMiB`).
///
/// They are read together because each is about the same devices: "to exclude
/// accelerator-enabled instance types, set `Max` to `0`" (`$AcceleratorCount`) is the one that
/// decides for a type with none. The manufacturers and the names are matched as the API words
/// their members declare ([`api_word`]).
fn accelerators_match(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let asks_about_accelerators = requirements.accelerator_types.is_some()
        || requirements.accelerator_count.is_some()
        || requirements.accelerator_manufacturers.is_some()
        || requirements.accelerator_names.is_some()
        || requirements.accelerator_total_memory_mi_b.is_some();
    if !asks_about_accelerators {
        return true;
    }
    if !budget.spend() {
        return false;
    }
    let devices = accelerators(info);
    let total: i32 = devices.iter().map(|device| device.count).sum();
    if let Some(asked) = requirements.accelerator_count.as_ref() {
        if !within(total, asked.min, asked.max) {
            return false;
        }
    } else if total == 0 {
        // An attribute about accelerators, asked of a type with none: only a count that
        // admits zero keeps such a type, and no count was stated.
        return false;
    }
    let held_types: Vec<String> = devices
        .iter()
        .map(|device| device.accelerator_type.to_string())
        .collect();
    if !any_of(
        &held_types,
        requirements.accelerator_types.as_deref().unwrap_or_default(),
        budget,
    ) {
        return false;
    }
    let held_manufacturers: Vec<String> = devices
        .iter()
        .filter_map(|device| device.manufacturer.clone())
        .collect();
    if !any_named(
        &held_manufacturers,
        requirements
            .accelerator_manufacturers
            .as_deref()
            .unwrap_or_default(),
        budget,
    ) {
        return false;
    }
    let held_names: Vec<String> = devices
        .iter()
        .filter_map(|device| device.name.clone())
        .collect();
    if !any_named(
        &held_names,
        requirements.accelerator_names.as_deref().unwrap_or_default(),
        budget,
    ) {
        return false;
    }
    match requirements.accelerator_total_memory_mi_b.as_ref() {
        None => true,
        Some(asked) => {
            let memory: i32 = devices
                .iter()
                .map(|device| device.count.saturating_mul(device.memory_mib))
                .sum();
            budget.spend() && within(memory, asked.min, asked.max)
        }
    }
}

/// "The minimum and maximum amount of baseline network bandwidth, in gigabits per second
/// (Gbps)" (`InstanceRequirementsRequest$NetworkBandwidthGbps`), against the baseline the
/// catalog publishes for the type's network cards — the instance's bandwidth is what its cards
/// carry together.
fn network_bandwidth_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    let Some(asked) = requirements.network_bandwidth_gbps.as_ref() else {
        return true;
    };
    let cards = info
        .network_info
        .as_ref()
        .and_then(|network| network.network_cards.as_deref())
        .unwrap_or_default();
    let baseline: Option<f64> = cards
        .iter()
        .filter_map(|card| card.baseline_bandwidth_in_gbps)
        .map(Some)
        .reduce(|total, card| match (total, card) {
            (Some(total), Some(card)) => Some(total + card),
            (held, None) => held,
            (None, card) => card,
        })
        .flatten();
    bounded_fact(baseline, asked.min, asked.max, budget)
}

/// "Specifies whether instance types must support encrypting in-transit traffic between
/// instances" (`InstanceRequirementsRequest$RequireEncryptionInTransit`). "Default: `false`".
fn encryption_in_transit_matches(
    info: &InstanceTypeInfo,
    requirements: &InstanceRequirementsRequest,
    budget: &mut MatchBudget,
) -> bool {
    if requirements.require_encryption_in_transit != Some(true) {
        return true;
    }
    budget.spend()
        && info
            .network_info
            .as_ref()
            .and_then(|network| network.encryption_in_transit_supported)
            == Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        MemoryMiBRequest, VCpuCountRangeRequest, ACCELERATOR_MANUFACTURER_VALUES,
        CPU_MANUFACTURER_VALUES,
    };

    /// A requirement set that bounds nothing but the two required ranges, which admit every
    /// type: "to specify no minimum limit, specify 0" and "to specify no maximum limit, omit
    /// this parameter".
    fn unbounded() -> InstanceRequirementsRequest {
        InstanceRequirementsRequest {
            v_cpu_count: VCpuCountRangeRequest { min: 0, max: None },
            memory_mi_b: MemoryMiBRequest { min: 0, max: None },
            ..InstanceRequirementsRequest::default()
        }
    }

    /// `architectures`, `virtualizations` and `requirements` against one instance type, with a
    /// budget no case here can exhaust.
    fn matches(
        instance_type: &str,
        architectures: &[&str],
        virtualizations: &[&str],
        requirements: &InstanceRequirementsRequest,
    ) -> bool {
        let info = super::super::instance_type_info(instance_type)
            .unwrap_or_else(|| panic!("case {instance_type:?}: the catalog must hold it"));
        let architectures: Vec<String> = architectures.iter().map(|w| w.to_string()).collect();
        let virtualizations: Vec<String> = virtualizations.iter().map(|w| w.to_string()).collect();
        let matcher = RequirementMatcher::new(&architectures, &virtualizations, requirements);
        let mut budget = MatchBudget::new(super::super::MAX_FILTER_MATCH_STEPS);
        let matched = matcher.matches(&info, &mut budget);
        assert!(
            !budget.exhausted(),
            "case {instance_type:?}: one comparison must not spend the request's whole budget"
        );
        matched
    }

    /// RULE: the catalog's PRINTED spelling of a manufacturer or a device and the API word a
    /// requirement member declares for it are one name, so the two are matched through one
    /// mapping.
    #[test]
    fn a_published_spelling_reads_as_the_api_word_its_member_declares() {
        // (the spelling the catalog publishes, the word a requirement member declares)
        let rows: [(&str, &str); 11] = [
            ("Intel", "intel"),
            ("AMD", "amd"),
            ("Apple", "apple"),
            // The one name published as an acronym rather than printed in full.
            ("AWS", "amazon-web-services"),
            ("NVIDIA", "nvidia"),
            ("Xilinx", "xilinx"),
            ("Habana", "habana"),
            ("Gaudi HL-205", "gaudi-hl-205"),
            ("Radeon Pro V520", "radeon-pro-v520"),
            ("Inferentia2", "inferentia2"),
            ("L4", "l4"),
        ];
        for (published, expected) in rows {
            let actual = api_word(published);
            assert_eq!(
                actual, expected,
                "case {published:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE, over the whole catalog rather than a table: every processor manufacturer the
    /// catalog publishes reads as a word `CpuManufacturers` declares, and every accelerator
    /// manufacturer it publishes for a device of a kind the member names does too — so no
    /// request stating a manufacturer can narrow to nothing because of a spelling.
    #[test]
    fn every_published_manufacturer_reads_as_a_declared_word() {
        for instance_type in super::super::offered_instance_types() {
            let Some(info) = super::super::instance_type_info(instance_type) else {
                continue;
            };
            if let Some(manufacturer) = info
                .processor_info
                .as_ref()
                .and_then(|processor| processor.manufacturer.as_deref())
            {
                let word = api_word(manufacturer);
                assert!(
                    CPU_MANUFACTURER_VALUES.contains(&word.as_str()),
                    "case {instance_type:?}: the published processor manufacturer \
                     {manufacturer:?} reads as {word:?}, which CpuManufacturers does not declare"
                );
            }
            for device in accelerators(&info) {
                let Some(manufacturer) = device.manufacturer.as_deref() else {
                    continue;
                };
                let word = api_word(manufacturer);
                // A manufacturer the member does not declare at all (a vendor AWS added to the
                // catalog after this model snapshot) is not a spelling fault: the member cannot
                // carry it, so it narrows nothing either way.
                if ACCELERATOR_MANUFACTURER_VALUES.contains(&manufacturer) {
                    assert!(
                        ACCELERATOR_MANUFACTURER_VALUES.contains(&word.as_str()),
                        "case {instance_type:?}: the published accelerator manufacturer \
                         {manufacturer:?} reads as {word:?}, which AcceleratorManufacturers does \
                         not declare"
                    );
                }
            }
        }
    }

    /// RULE: a manufacturer a request states narrows the catalog by the processor the catalog
    /// publishes for the type.
    #[test]
    fn a_requested_cpu_manufacturer_narrows_by_the_published_processor() {
        // (case, the manufacturers asked for, the type, whether it answers them)
        let rows: [(&str, &[&str], &str, bool); 6] = [
            ("the type's own manufacturer", &["intel"], "m5.large", true),
            ("another manufacturer", &["amd"], "m5.large", false),
            ("both, as alternatives", &["amd", "intel"], "m5.large", true),
            ("the AMD families", &["amd"], "m5a.large", true),
            // Graviton: the catalog publishes `AWS`, the member declares the name in full.
            (
                "Amazon Web Services' own silicon",
                &["amazon-web-services"],
                "m6g.large",
                true,
            ),
            (
                "an Intel requirement against Graviton",
                &["intel"],
                "m6g.large",
                false,
            ),
        ];
        for (case, manufacturers, instance_type, expected) in rows {
            let requirements = InstanceRequirementsRequest {
                cpu_manufacturers: Some(manufacturers.iter().map(|w| w.to_string()).collect()),
                ..unbounded()
            };
            let architecture = if instance_type.starts_with("m6g") {
                "arm64"
            } else {
                "x86_64"
            };
            let actual = matches(instance_type, &[architecture], &["hvm"], &requirements);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected matched = {expected}, got {actual}"
            );
        }
    }

    /// RULE: an attribute the request leaves out takes the default its member publishes, so a
    /// burstable or bare metal type is left out of a set that says nothing about either.
    #[test]
    fn the_published_defaults_decide_for_an_attribute_the_request_leaves_out() {
        // (the type, whether an unbounded requirement set names it)
        let rows: [(&str, bool); 4] = [
            ("m5.large", true),
            // "Default: excluded" (`BurstablePerformance`).
            ("t3.micro", false),
            // "Default: excluded" (`BareMetal`).
            ("m5.metal", false),
            ("c5.xlarge", true),
        ];
        for (instance_type, expected) in rows {
            let actual = matches(instance_type, &["x86_64"], &["hvm"], &unbounded());
            assert_eq!(
                actual, expected,
                "case {instance_type:?}: expected matched = {expected}, got {actual}"
            );
        }
    }

    /// RULE: every attribute the request states has to hold, and a value outside the catalog
    /// matches nothing rather than everything.
    #[test]
    fn an_attribute_no_type_answers_names_no_instance_type() {
        // (case, the architectures asked for, whether m5.large answers them)
        let rows: [(&str, &[&str], bool); 4] = [
            ("the type's own architecture", &["x86_64"], true),
            ("another architecture", &["arm64"], false),
            ("both, as alternatives", &["arm64", "x86_64"], true),
            (
                "a word the catalog publishes for nothing",
                &["sim2real"],
                false,
            ),
        ];
        for (case, architectures, expected) in rows {
            let actual = matches("m5.large", architectures, &["hvm"], &unbounded());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected matched = {expected}, got {actual}"
            );
        }
    }

    /// RULE: a range narrows by the figure the catalog publishes for the type, at both of its
    /// published bounds and one past each.
    #[test]
    fn a_range_narrows_by_the_published_figure() {
        let info = super::super::instance_type_info("m5.large").expect("the catalog holds m5.large");
        let vcpus = default_vcpus(&info).expect("the catalog publishes m5.large's vCPUs");
        // (case, the vCPU minimum, the vCPU maximum, whether m5.large answers)
        let rows: [(&str, i32, Option<i32>, bool); 5] = [
            ("the type's own count, both bounds", vcpus, Some(vcpus), true),
            ("one past the floor", vcpus + 1, None, false),
            ("one below the ceiling", 0, Some(vcpus - 1), false),
            ("no bounds at all", 0, None, true),
            ("the count as the ceiling alone", 0, Some(vcpus), true),
        ];
        for (case, min, max, expected) in rows {
            let requirements = InstanceRequirementsRequest {
                v_cpu_count: VCpuCountRangeRequest { min, max },
                ..unbounded()
            };
            let actual = matches("m5.large", &["x86_64"], &["hvm"], &requirements);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected matched = {expected}, got {actual}"
            );
        }
    }

    /// RULE: one request's narrowing pass is bounded — a budget that cannot cover the
    /// comparisons is spent and reported as spent rather than read as "nothing matched".
    #[test]
    fn a_pass_that_cannot_be_afforded_is_reported_as_spent() {
        let info = super::super::instance_type_info("m5.large").expect("the catalog holds m5.large");
        let architectures = vec!["x86_64".to_string()];
        let virtualizations = vec!["hvm".to_string()];
        let requirements = InstanceRequirementsRequest {
            allowed_instance_types: Some(vec!["m5.*".to_string()]),
            ..unbounded()
        };
        let matcher = RequirementMatcher::new(&architectures, &virtualizations, &requirements);
        let mut budget = MatchBudget::new(1);
        let matched = matcher.matches(&info, &mut budget);
        assert!(
            budget.exhausted(),
            "a one-step budget cannot cover a whole requirement set, so it must be spent"
        );
        assert!(
            !matched,
            "a pass that ran out of budget answers no match, and the caller reads the budget"
        );
    }
}
