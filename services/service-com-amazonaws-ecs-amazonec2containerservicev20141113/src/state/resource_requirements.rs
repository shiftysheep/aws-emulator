// SPDX-License-Identifier: CC0-1.0

//! The DEVICES a container reserves: what `resourceRequirements` may ask for, per kind of
//! resource.
//!
//! # The rule this module implements
//!
//! `ResourceRequirement` is "the type and amount of a resource to assign to a container", and
//! its `value` means something different for each `ResourceType` the member takes — the
//! member's own documentation states one requirement per kind:
//!
//! * `GPU` — "the value is the number of physical `GPUs` the Amazon ECS container agent
//!   reserves for the container ... You can also specify `ALL` to allocate all available GPUs
//!   on the instance to the container";
//! * `NeuronDevice` — "the value must be `ALL`. This allocates all available Neuron devices on
//!   the instance to the container. Only one container in a task can specify `NeuronDevice`
//!   resources";
//! * `InferenceAccelerator` — "the `value` matches the `deviceName` for an
//!   `InferenceAccelerator` specified in a task definition", which is a name rather than an
//!   amount, so WHICH device it names is weighed against the revision's own accelerators
//!   ([`super::task_overrides`]) and not here.
//!
//! RULE: a `resourceRequirements` entry whose `value` is outside what its own `type` admits is
//! refused `400` with nothing registered or placed ([`resource_requirement_violation`]), and a
//! task may reserve Neuron devices in at most one of its containers
//! ([`neuron_device_container_violation`]) — so a stored revision only ever asks for devices
//! Amazon ECS could really assign, rather than failing when a placement is attempted.
//!
//! A `value` the request left EMPTY is not this rule's: `ResourceRequirement$value` has its own
//! sentence for that one ("You must specify this parameter unless the type is `GPU` and you
//! specify `sharingStrategy`"), so an entry that states no amount at all is left to it.

use super::*;

use crate::ops::types::ResourceRequirement;

/// The `ResourceType` naming the Neuron devices a Managed Instances container reserves — the
/// third value that enum carries (`crate::ops::types::RESOURCE_TYPE_VALUES`).
pub const RESOURCE_TYPE_NEURON_DEVICE: &str = "NeuronDevice";

/// The `ResourceRequirement$value` that reserves EVERY device of a kind the instance has: "you
/// can also specify `ALL` to allocate all available GPUs on the instance to the container", and
/// the one value a Neuron device requirement may carry.
pub const RESOURCE_REQUIREMENT_VALUE_ALL: &str = "ALL";

/// `ClientException$message` for a `resourceRequirements` entry whose `value` is outside what
/// its own `type` admits.
///
/// RECORDED wording for the Neuron devices: the kind of resource the entry named, that only
/// the value its own documentation states is supported, and that value quoted — terse, and
/// carrying none of the request beside the kind. The same sentence states the rule for every
/// kind, with the value each kind admits taken from that kind's own documentation of `value`.
pub fn resource_requirement_value_message(kind: &str, supported: &str) -> String {
    format!("{kind} resource only supports value {supported}.")
}

/// `ClientException$message` for a task whose containers reserve Neuron devices more than once
/// — `ResourceRequirement$value`'s own sentence for that rule, which names neither the
/// containers that did nor how many of them there were.
pub const NEURON_DEVICE_SINGLE_CONTAINER_MESSAGE: &str =
    "Only one container in a task can specify NeuronDevice resources.";

/// `ClientException$message` for a revision reserving Neuron devices that is not validated
/// against the capacity those devices are attached to.
///
/// `ResourceRequirement$value`: "This resource type is only supported on Managed Instances" —
/// the devices are the instance's, and only that capacity presents them, so a revision
/// `requiresCompatibilities` does not validate against it could never be placed where its
/// containers' devices are. Amazon ECS words the refusal about the LAUNCH TYPE that does not
/// present them rather than about the one that does: the fixed text states what tasks of a
/// launch type do not support, and the launch type itself is the one variable part, taken from
/// the `requiresCompatibilities` the request sent.
pub fn neuron_device_launch_type_message(launch_type: &str) -> String {
    format!(
        "Tasks using the {launch_type} launch type do not support {RESOURCE_TYPE_NEURON_DEVICE} \
         resource requirements."
    )
}

/// The launch type a revision validated against `requires_compatibilities` is refused the Neuron
/// devices FOR.
///
/// `TaskDefinition$requiresCompatibilities` is "the task launch type that Amazon ECS validates
/// the task definition against", so the launch type named is the first one the revision is
/// validated against that does not present those devices — the first entry the caller has to
/// change. A registration that names none is validated against the account's own container
/// instances, the same launch type a PLACEMENT naming none runs on ([`DEFAULT_LAUNCH_TYPE`]).
fn neuron_device_launch_type(requires_compatibilities: &[String]) -> &str {
    requires_compatibilities
        .iter()
        .map(String::as_str)
        .find(|compatibility| *compatibility != LAUNCH_TYPE_MANAGED_INSTANCES)
        .unwrap_or(DEFAULT_LAUNCH_TYPE)
}

/// `ClientException$message` for a `sharingStrategy` on an entry of a kind that has none.
///
/// `ResourceRequirement$sharingStrategy` is "the strategy that the container uses to share a
/// GPU with other containers. Specify a sharing strategy only when the type is `GPU`" — a
/// device of any other kind is allocated whole, so there is nothing to share. The sentence
/// names the member and the one kind it belongs to, and carries nothing of the request.
pub const SHARING_STRATEGY_GPU_ONLY_MESSAGE: &str =
    "sharingStrategy is only supported for GPU resources.";

/// ONE `ResourceType` and what its `value` may carry: the type as the member spells it, the
/// reading that answers whether a stated value is one of them, and the value the refusal states
/// that kind supports.
///
/// The three entries below are the whole of `ResourceType`
/// (`crate::ops::types::RESOURCE_TYPE_VALUES`), each paired with the sentence its own
/// documentation states, so a kind added to the model cannot be read as another kind's.
type ResourceValueRule = (&'static str, fn(&str) -> bool, &'static str);

/// What each `ResourceType`'s `value` may carry, in the order the enum declares them.
///
/// `GPU` takes a count of devices or every device on the instance; `InferenceAccelerator`
/// takes the NAME of one of the revision's accelerators, which is any name a device may be
/// called (whether it names one of THIS revision's devices is decided where the revision is
/// known); `NeuronDevice` takes the one value its own sentence allows.
const RESOURCE_VALUE_RULES: [ResourceValueRule; 3] = [
    (
        RESOURCE_TYPE_GPU,
        |value: &str| value == RESOURCE_REQUIREMENT_VALUE_ALL || reserves_a_count(value),
        "a number of GPUs or 'ALL'",
    ),
    (
        RESOURCE_TYPE_INFERENCE_ACCELERATOR,
        |_: &str| true,
        "the device name of an inference accelerator",
    ),
    (
        RESOURCE_TYPE_NEURON_DEVICE,
        |value: &str| value == RESOURCE_REQUIREMENT_VALUE_ALL,
        "'ALL'",
    ),
];

/// Whether a stated `value` is a COUNT of devices: a whole number of them, which is what "the
/// number of physical `GPUs` the Amazon ECS container agent reserves for the container" is.
///
/// A count is read from the digits alone — a sign, a decimal point or a space makes it no
/// count of devices — and a value no count fits is not one either.
fn reserves_a_count(value: &str) -> bool {
    value.parse::<u32>().is_ok()
}

/// The refusal one container's `resourceRequirements` earn for an entry Amazon ECS could not
/// assign as it is stated, or `None` when every entry asks for something it can.
///
/// Two conditions per entry, each from the member that states it: an amount its own kind of
/// resource does not take, and a `sharingStrategy` on a kind that has none
/// ([`SHARING_STRATEGY_GPU_ONLY_MESSAGE`]). Entries are weighed in the order the request listed
/// them, so the refusal names the first one the caller has to change. An entry that states NO
/// amount is passed over (see the module docs), and so is one naming a kind outside
/// `ResourceType` — that is the member's own enum clause, answered by the framework's walk
/// rather than restated here.
pub fn resource_requirement_violation(requirements: &[ResourceRequirement]) -> Option<String> {
    requirements.iter().find_map(|requirement| {
        let (kind, admits, expected) = RESOURCE_VALUE_RULES
            .into_iter()
            .find(|(kind, _, _)| *kind == requirement.r#type)?;
        if requirement.sharing_strategy.is_some() && kind != RESOURCE_TYPE_GPU {
            return Some(SHARING_STRATEGY_GPU_ONLY_MESSAGE.to_string());
        }
        // And a GPU requirement states ONE of the two ways of asking for devices: "specify either
        // `value` or `sharingStrategy`, but not both" ([`GPU_REQUEST_BOTH_MESSAGE`]).
        if shares_a_gpu_requirement(requirement) && states_an_amount(requirement) {
            return Some(GPU_REQUEST_BOTH_MESSAGE.to_string());
        }
        let value = requirement.value.as_deref().filter(|value| !value.is_empty())?;
        (!admits(value)).then(|| resource_requirement_value_message(kind, expected))
    })
}

/// `ClientException$message` for a task whose containers do not all REQUEST their GPUs the same
/// way.
///
/// `ResourceRequirement$sharingStrategy`: "For a GPU resource requirement, specify either `value`
/// or `sharingStrategy`, but not both. If you don't specify a sharing strategy, the container has
/// exclusive use of each GPU that Amazon ECS assigns to it. The containers in a task that request
/// GPUs must all use the same option." The devices are assigned to the TASK, so one container
/// holding a GPU exclusively while another shares one asks the agent for two incompatible
/// assignments of the same devices.
///
/// RECORDED wording: the fixed sentence names the two members a task may not mix and nothing of
/// the request — neither the containers that mixed them nor the values they carried.
pub const GPU_REQUEST_MIX_MESSAGE: &str = "Invalid GPU resource configuration. A task cannot mix \
                                           'value' and 'sharingStrategy' across containers.";

/// `ClientException$message` for ONE GPU requirement that asks for devices both ways at once.
///
/// `ResourceRequirement$sharingStrategy`: "For a GPU resource requirement, specify either `value`
/// or `sharingStrategy`, but not both" — the amount reserves whole devices for the container's
/// exclusive use while the strategy asks for a share of one, so an entry stating both asks for
/// two different assignments of the same devices.
///
/// RECORDED wording: the fixed sentence names the two members and nothing of the request.
pub const GPU_REQUEST_BOTH_MESSAGE: &str = "Invalid GPU resource configuration. Only one of \
                                            'value' or 'sharingStrategy' can be specified.";

/// Whether a GPU requirement asks for devices of its OWN — a `value` naming an amount, which is
/// "the number of physical `GPUs` the Amazon ECS container agent reserves for the container" and
/// gives the container "exclusive use of each GPU". A requirement that states no amount asks for
/// none ([`resource_requirement_violation`] passes such an entry over), and one that names a
/// sharing strategy is asking the other way.
fn reserves_gpus_exclusively(requirement: &ResourceRequirement) -> bool {
    requirement.r#type == RESOURCE_TYPE_GPU
        && requirement.sharing_strategy.is_none()
        && states_an_amount(requirement)
}

/// Whether a requirement STATES an amount at all: a member spelling nothing states none, which is
/// the reading every rule about this member takes of it (the model gives `value` a default of the
/// empty string, so a request that omitted it carries one).
fn states_an_amount(requirement: &ResourceRequirement) -> bool {
    requirement
        .value
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
}

/// Whether a GPU requirement asks for a SHARE of a device — a sharing strategy, whichever one it
/// names. The ONE reading of that member in this crate: the capability such a container needs of
/// the instance it is placed on ([`TaskDefinitionRecord::requires_attributes`]) and the launch
/// types that container's task was validated against ([`super::shares_a_gpu`]) are both read
/// through it.
pub fn shares_a_gpu_requirement(requirement: &ResourceRequirement) -> bool {
    requirement.r#type == RESOURCE_TYPE_GPU && requirement.sharing_strategy.is_some()
}

/// The refusal a registration earns for requesting GPUs BOTH ways across its containers, or
/// `None` when the containers that request GPUs all request them the same way (and when at most
/// one of them requests any).
///
/// Read over the WHOLE container list, since the rule is about the task rather than about one
/// container: a list where some entry reserves devices exclusively and some other entry shares
/// one earns [`GPU_REQUEST_MIX_MESSAGE`], whichever positions the two sit at and whether they
/// sit on one container or on two.
pub fn gpu_request_mix_violation(containers: &[ContainerDefinition]) -> Option<&'static str> {
    let requirements = || {
        containers
            .iter()
            .flat_map(|container| container.resource_requirements.iter().flatten())
    };
    let exclusive = requirements().any(reserves_gpus_exclusively);
    let shared = requirements().any(shares_a_gpu_requirement);
    (exclusive && shared).then_some(GPU_REQUEST_MIX_MESSAGE)
}

/// ONE member of a GPU SHARING strategy whose value is bounded: the segment a validation path
/// ends with, the name the refusal states it under, and the requirement that member's own
/// `@range` trait holds it to.
type GpuSharingBound = (&'static str, &'static str, GpuSharingRequirement);

/// The requirement a bounded member of a GPU sharing allocation is held to, as the refusal STATES
/// it — each carrying the bound the member's own `@range` trait declares, so the sentence cannot
/// drift from the limit the request was refused by.
#[derive(Debug, Clone, Copy)]
enum GpuSharingRequirement {
    /// The member's range states BOTH bounds, and the sentence names them.
    Between(i64, i64),
    /// The member's range states a minimum of `1` and no maximum — a positive whole number — and
    /// the sentence names the unit the member counts in.
    PositiveCountOf(&'static str),
}

impl GpuSharingRequirement {
    /// The clause the refusal states this requirement in. RECORDED wording for each form.
    fn stated(self) -> String {
        match self {
            Self::Between(min, max) => format!("must be between {min} and {max}"),
            Self::PositiveCountOf(unit) => format!("must be a positive integer ({unit})"),
        }
    }
}

/// The member a validation path steps into an NVIDIA Multi-Process Service allocation at, which
/// is also the name the refusal states that allocation's members under: the one member
/// `SharingStrategy` declares (`smithy_query(query="shape",
/// shape="com.amazonaws.ecs#SharingStrategy")`).
const NVIDIA_MPS_MEMBER: &str = "nvidiaMps";

/// The bounded members of that allocation, with the ranges the model declares for them
/// (`smithy_query(query="shape", shape="com.amazonaws.ecs#NvidiaMpsAllocation")`:
/// `maxComputePercent` is `1`-`100`, and `memory` \u2014 "the amount of GPU memory, in MiB, to
/// allocate to the container" \u2014 has a minimum of `1` and no maximum).
///
/// The model's own `@range` is what REFUSES the value; this states the same bound in the
/// sentence, so the two are held together by a registration at each published bound and one past
/// it (the crate's `task_definition_feature_capacity_and_capabilities` suite): a bound that
/// drifted from the trait would show up there as a registration refused at a value the member
/// admits, or served at one it does not.
const GPU_SHARING_BOUNDS: [GpuSharingBound; 2] = [
    (
        "maxComputePercent",
        "nvidiaMps.maxComputePercent",
        GpuSharingRequirement::Between(1, 100),
    ),
    (
        "memory",
        "nvidiaMps.memory",
        GpuSharingRequirement::PositiveCountOf("MiB"),
    ),
];

/// `ClientException$message` for a member of a GPU sharing strategy whose value is outside the
/// range that member declares, or `None` when `member_path` names no such member.
///
/// RECORDED behaviour of `RegisterTaskDefinition`: Amazon ECS words the condition about the
/// SHARING CONFIGURATION — the member named under the allocation it belongs to, and the
/// requirement it is held to — rather than in the model's generic clause, and carries nothing of
/// the value the request sent.
pub fn gpu_sharing_range_message(member_path: &str) -> Option<String> {
    let steps: Vec<&str> = member_path.split('.').collect();
    if !steps.contains(&NVIDIA_MPS_MEMBER) {
        return None;
    }
    let member = member_named(member_path);
    GPU_SHARING_BOUNDS
        .into_iter()
        .find(|(segment, _, _)| *segment == member)
        .map(|(_, named, requirement)| {
            format!(
                "Invalid GPU sharing configuration. {named} {}.",
                requirement.stated()
            )
        })
}

/// Whether one container RESERVES Neuron devices — a `resourceRequirements` entry of type
/// [`RESOURCE_TYPE_NEURON_DEVICE`], whatever amount it asks for.
fn reserves_a_neuron_device(requirements: &[ResourceRequirement]) -> bool {
    requirements
        .iter()
        .any(|requirement| requirement.r#type == RESOURCE_TYPE_NEURON_DEVICE)
}

/// The refusal a task earns for reserving Neuron devices in more than one container, or `None`
/// when at most one of them does.
///
/// `ResourceRequirement$value`: "Only one container in a task can specify `NeuronDevice`
/// resources" — the devices are allocated whole to the container that asks for them
/// ("the value must be `ALL`"), so a second container asking for them is asking for devices the
/// first already has.
pub fn neuron_device_container_violation(containers: &[ContainerDefinition]) -> Option<&'static str> {
    let reserving = containers
        .iter()
        .filter(|container| {
            reserves_a_neuron_device(
                container.resource_requirements.as_deref().unwrap_or_default(),
            )
        })
        .count();
    (reserving > 1).then_some(NEURON_DEVICE_SINGLE_CONTAINER_MESSAGE)
}

/// The refusal a registration earns for reserving Neuron devices in a revision that is not
/// validated against the capacity those devices belong to, or `None` when no container reserves
/// them (and when the revision does require that capacity).
///
/// `ResourceRequirement$value`: "This resource type is only supported on Managed Instances."
/// `TaskDefinition$requiresCompatibilities` is "the task launch type that Amazon ECS validates
/// the task definition against", so a revision reserving those devices has to name that launch
/// type there — a revision validated against anything else describes containers whose devices
/// the capacity it runs on does not present.
pub fn neuron_device_compatibility_violation(
    containers: &[ContainerDefinition],
    requires_compatibilities: &[String],
) -> Option<String> {
    let reserves = containers.iter().any(|container| {
        reserves_a_neuron_device(container.resource_requirements.as_deref().unwrap_or_default())
    });
    let validated_on_managed_instances = requires_compatibilities
        .iter()
        .any(|compatibility| compatibility == LAUNCH_TYPE_MANAGED_INSTANCES);
    (reserves && !validated_on_managed_instances).then(|| {
        neuron_device_launch_type_message(neuron_device_launch_type(requires_compatibilities))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::RESOURCE_TYPE_VALUES;

    /// One entry of the member, reserving `value` of resource `kind`.
    fn reserving(kind: &str, value: Option<&str>) -> ResourceRequirement {
        ResourceRequirement {
            r#type: kind.to_string(),
            value: value.map(str::to_string),
            sharing_strategy: None,
        }
    }

    /// RULE: every kind of resource takes the amounts ITS own documentation states, and
    /// nothing else — read over the whole of `ResourceType`.
    ///
    /// The rows pair each value with the kinds that admit it, so each published kind is
    /// exercised against an amount it takes and one it does not.
    #[test]
    fn each_resource_type_takes_the_amount_its_member_documents() {
        // (case, the stated value, the kinds that admit it)
        let rows: &[(&str, &str, &[&str])] = &[
            ("every device on the instance", "ALL", RESOURCE_TYPE_VALUES),
            ("one device", "1", &["GPU", "InferenceAccelerator"]),
            ("four devices", "4", &["GPU", "InferenceAccelerator"]),
            ("no device", "0", &["GPU", "InferenceAccelerator"]),
            ("a device name", "device1", &["InferenceAccelerator"]),
            ("the value in lower case", "all", &["InferenceAccelerator"]),
            ("a fractional count", "1.5", &["InferenceAccelerator"]),
            ("a negative count", "-1", &["InferenceAccelerator"]),
        ];
        for (case, value, admitted) in rows {
            for kind in RESOURCE_TYPE_VALUES {
                let answer = resource_requirement_violation(&[reserving(kind, Some(value))]);
                let expected = (!admitted.contains(kind)).then(|| {
                    let (_, _, requirement) = RESOURCE_VALUE_RULES
                        .into_iter()
                        .find(|(named, _, _)| named == kind)
                        .expect("every published resource type has a value rule");
                    resource_requirement_value_message(kind, requirement)
                });
                assert_eq!(
                    answer, expected,
                    "case {case:?} of {kind}: expected {expected:?}, got {answer:?}"
                );
            }
        }
    }

    /// RULE: an entry that states no amount at all is left to the member's own sentence about
    /// a missing value, and the refusal names the FIRST entry that asks for an amount its kind
    /// does not take.
    #[test]
    fn an_unstated_amount_is_not_this_refusal() {
        let rows: &[(&str, Vec<ResourceRequirement>, Option<&str>)] = &[
            ("no requirements at all", vec![], None),
            (
                "a Neuron device stating no amount",
                vec![reserving(RESOURCE_TYPE_NEURON_DEVICE, None)],
                None,
            ),
            (
                "a Neuron device whose amount is empty",
                vec![reserving(RESOURCE_TYPE_NEURON_DEVICE, Some(""))],
                None,
            ),
            (
                "a kind outside the published set",
                vec![reserving("Fpga", Some("1"))],
                None,
            ),
            (
                "a good entry before a bad one",
                vec![
                    reserving("GPU", Some("2")),
                    reserving(RESOURCE_TYPE_NEURON_DEVICE, Some("1")),
                ],
                Some(RESOURCE_TYPE_NEURON_DEVICE),
            ),
            (
                "two bad entries, the GPU first",
                vec![
                    reserving("GPU", Some("many")),
                    reserving(RESOURCE_TYPE_NEURON_DEVICE, Some("1")),
                ],
                Some("GPU"),
            ),
        ];
        for (case, requirements, named) in rows {
            let answer = resource_requirement_violation(requirements);
            let expected = named.map(|kind| {
                let (_, _, requirement) = RESOURCE_VALUE_RULES
                    .into_iter()
                    .find(|(published, _, _)| *published == kind)
                    .expect("the named kind is a published resource type");
                resource_requirement_value_message(kind, requirement)
            });
            assert_eq!(
                answer, expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }

    /// RULE: a sharing strategy belongs to the one kind of resource that is SHARED, so an entry
    /// of any other kind carrying one is refused — and a GPU entry that states the AMOUNT beside
    /// the strategy asks for devices both ways, which the member documents as the one thing it
    /// may not do ("specify either `value` or `sharingStrategy`, but not both").
    #[test]
    fn a_sharing_strategy_belongs_to_a_gpu_alone() {
        use crate::ops::types::{NvidiaMpsAllocation, SharingStrategy};

        /// An entry of `kind` sharing its device, reserving every device it has.
        fn sharing(kind: &str, shared: bool) -> ResourceRequirement {
            ResourceRequirement {
                r#type: kind.to_string(),
                value: Some(RESOURCE_REQUIREMENT_VALUE_ALL.to_string()),
                sharing_strategy: shared.then(|| {
                    SharingStrategy::nvidiaMps(NvidiaMpsAllocation {
                        ..NvidiaMpsAllocation::default()
                    })
                }),
            }
        }
        for kind in RESOURCE_TYPE_VALUES {
            for shared in [false, true] {
                let answer = resource_requirement_violation(&[sharing(kind, shared)]);
                let expected = match (shared, *kind == RESOURCE_TYPE_GPU) {
                    (false, _) => None,
                    (true, false) => Some(SHARING_STRATEGY_GPU_ONLY_MESSAGE.to_string()),
                    // Every row states an amount, so a GPU row that shares states both.
                    (true, true) => Some(GPU_REQUEST_BOTH_MESSAGE.to_string()),
                };
                assert_eq!(
                    answer, expected,
                    "case {kind} sharing {shared}: expected {expected:?}, got {answer:?}"
                );
            }
        }
    }

    /// RULE: a revision that reserves Neuron devices is validated against the capacity those
    /// devices belong to, whatever else it is validated against — and the refusal names the
    /// launch type the revision IS validated against, which does not present them.
    ///
    /// The rows span every value `requiresCompatibilities` takes
    /// (`crate::ops::types::COMPATIBILITY_VALUES`) plus a revision that names none, against a
    /// container that reserves the devices and one that does not.
    #[test]
    fn neuron_devices_are_reserved_only_on_managed_instances() {
        use crate::ops::types::COMPATIBILITY_VALUES;

        /// A container reserving every Neuron device, or nothing at all.
        fn container(reserves: bool) -> ContainerDefinition {
            ContainerDefinition {
                name: Some("infer".to_string()),
                resource_requirements: reserves.then(|| {
                    vec![reserving(
                        RESOURCE_TYPE_NEURON_DEVICE,
                        Some(RESOURCE_REQUIREMENT_VALUE_ALL),
                    )]
                }),
                ..ContainerDefinition::default()
            }
        }

        let mut compatibility_sets: Vec<Vec<String>> = vec![Vec::new()];
        compatibility_sets.extend(
            COMPATIBILITY_VALUES
                .iter()
                .map(|value| vec![(*value).to_string()]),
        );
        compatibility_sets.push(vec!["EC2".to_string(), LAUNCH_TYPE_MANAGED_INSTANCES.to_string()]);
        compatibility_sets.push(vec![
            LAUNCH_TYPE_MANAGED_INSTANCES.to_string(),
            "FARGATE".to_string(),
        ]);
        for compatibilities in &compatibility_sets {
            for reserves in [true, false] {
                let containers = [container(reserves)];
                let answer =
                    neuron_device_compatibility_violation(&containers, compatibilities);
                let validated = compatibilities
                    .iter()
                    .any(|value| value == LAUNCH_TYPE_MANAGED_INSTANCES);
                // The launch type the sentence names: the first the revision is validated
                // against that is not the capacity presenting the devices, and the default
                // for a revision validated against nothing.
                let named = compatibilities
                    .iter()
                    .map(String::as_str)
                    .find(|value| *value != LAUNCH_TYPE_MANAGED_INSTANCES)
                    .unwrap_or(DEFAULT_LAUNCH_TYPE);
                let expected = (reserves && !validated)
                    .then(|| neuron_device_launch_type_message(named));
                assert_eq!(
                    answer, expected,
                    "case reserving {reserves} on {compatibilities:?}: expected {expected:?}, \
                     got {answer:?}"
                );
            }
        }
    }

    /// RULE: at most ONE container of a task may reserve Neuron devices, whatever else its
    /// containers reserve.
    #[test]
    fn only_one_container_may_reserve_neuron_devices() {
        /// A container reserving `requirements`.
        fn container(requirements: Vec<ResourceRequirement>) -> ContainerDefinition {
            ContainerDefinition {
                name: Some("app".to_string()),
                resource_requirements: Some(requirements),
                ..ContainerDefinition::default()
            }
        }
        let neuron = || reserving(RESOURCE_TYPE_NEURON_DEVICE, Some("ALL"));
        let gpu = || reserving("GPU", Some("1"));

        // (case, the containers' requirements, refused)
        let rows: &[(&str, Vec<Vec<ResourceRequirement>>, bool)] = &[
            ("no containers", vec![], false),
            ("one container reserving nothing", vec![vec![]], false),
            ("one container reserving the devices", vec![vec![neuron()]], false),
            (
                "the devices beside a GPU in one container",
                vec![vec![neuron(), gpu()]],
                false,
            ),
            (
                "two containers, only one reserving them",
                vec![vec![neuron()], vec![gpu()]],
                false,
            ),
            (
                "two containers both reserving them",
                vec![vec![neuron()], vec![neuron()]],
                true,
            ),
            (
                "three containers, the second and third reserving them",
                vec![vec![gpu()], vec![neuron()], vec![neuron()]],
                true,
            ),
        ];
        for (case, requirements, refused) in rows {
            let containers: Vec<ContainerDefinition> =
                requirements.iter().cloned().map(container).collect();
            let answer = neuron_device_container_violation(&containers);
            let expected = refused.then_some(NEURON_DEVICE_SINGLE_CONTAINER_MESSAGE);
            assert_eq!(
                answer, expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }
}
