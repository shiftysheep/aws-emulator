// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 COMPUTE a capacity provider manages: the managed instance it launches in its
//! own VPC configuration, the resources that launch creates with it, and the tags it propagates
//! onto all three.
//!
//! # The rule
//!
//! `CreateCapacityProvider` "creates a capacity provider that manages compute resources for
//! Lambda Event Functions", and the configuration it is handed says where that compute goes and
//! what it is: `CapacityProviderVpcConfig` is "the network settings for compute instances
//! managed by the capacity provider", whose `SubnetIds` are "a list of subnet IDs where the
//! capacity provider launches compute instances" and whose `SecurityGroupIds` "control network
//! access for compute instances managed by the capacity provider", while `InstanceRequirements`
//! are "specifications that define the characteristics and constraints for compute instances
//! used by the capacity provider" (`smithy_query(query="shape",
//! shape="CapacityProviderVpcConfig,InstanceRequirements")`). So a provider that has been
//! created HOLDS compute: machines of the account, in that subnet, of a type those requirements
//! admit.
//!
//! Those machines are not records of this service that merely mention an instance — they are
//! instances of the ACCOUNT's own Amazon EC2 inventory, the one `DescribeInstances`,
//! `DescribeVolumes` and `DescribeNetworkInterfaces` answer from — so they are written there,
//! through that service's own launch writer
//! ([`ec2::ComAmazonawsEc2Amazonec2State::insert_launched_instance`]), exactly as the
//! interfaces of a function's VPC attachment are written into the same inventory
//! ([`crate::state::vpc_interfaces`]). That writer mints the instance, its Amazon EBS root
//! volume and its primary network interface together, so nothing here derives any of the three
//! a second time.
//!
//! # What the provider propagates
//!
//! `PropagateTags$Mode` is "the tag propagation mode. Set to `Explicit` to propagate the tags
//! specified in `ExplicitTags` to managed resources" and `ExplicitTags` is "a list of tags to
//! apply to managed resources when `Mode` is set to `Explicit`"
//! (`smithy_query(query="shape", shape="PropagateTags")`) — and the resources a launch creates
//! are the instance, the volumes and the network interfaces of it, which is exactly what Amazon
//! EC2's own tag specification covers ("the tags to apply to the resources that are created
//! during instance launch", `RunInstancesRequest$TagSpecifications`). So the propagated tags
//! travel on the launch for all three resource types
//! ([`ec2::InstanceRecord::launched_volume_tags`],
//! [`ec2::InstanceRecord::launched_interface_tags`]), and a provider whose mode is `None` — or
//! that states no propagation at all — propagates nothing.
//!
//! # Nothing is claimed that is not there
//!
//! The launch answers the instance ids Amazon EC2 minted and nothing else: an engine with no
//! EC2 inventory mounted, a configuration whose subnets that inventory holds none of, a subnet
//! with no address left, requirements no offered instance type satisfies and an inventory at one
//! of its own ceilings all launch NOTHING, so a provider reports no machine a describe of the
//! account cannot report.
//!
//! LOCKING. The EC2 store's guard is taken for one launch or one termination and dropped before
//! returning; the caller may hold this service's own store, so the order is always this service
//! and then EC2, the order [`crate::state::vpc_interfaces`] states. Nothing awaits while a guard
//! is held.

use ::std::collections::BTreeMap;
use ::std::time::SystemTime;

use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::ops::types::{CapacityProviderVpcConfig, InstanceRequirements, PropagateTags};

/// How many managed instances a provider stands up when it is created.
///
/// A capacity provider "manages compute resources", and the compute it is holding the moment it
/// has been created is its baseline: one machine of the type its requirements admit. Growing
/// beyond that follows the demand its scaling configuration answers
/// ("`CapacityProviderScalingConfig` … defines how the capacity provider scales compute
/// instances based on demand"), which nothing of this emulator meters — so this is the count a
/// provider holds, and it is this service's OWN bound on the records one provider adds to
/// another service's store.
pub const MANAGED_INSTANCES_PER_PROVIDER: usize = 1;

/// The public Systems Manager parameter the image a managed instance boots is published under,
/// per `InstanceRequirements$Architectures` entry.
///
/// The compute a capacity provider manages runs the Lambda runtimes, which Lambda documents as
/// Amazon Linux 2023 based, and the published alias of that family's current build is what the
/// account resolves an AMI id through
/// ([`ec2::ComAmazonawsEc2Amazonec2State::public_ssm_parameter_image_ids`]) — so the launch
/// names a parameter Amazon publishes and Amazon EC2 answers which AMI it is, rather than this
/// service naming an image id `DescribeImages` holds no record of. One entry per value
/// `Architectures` admits ("valid values include `x86_64` and `arm64`").
const MANAGED_INSTANCE_IMAGE_PARAMETERS: &[(&str, &str)] = &[
    (
        "x86_64",
        "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64",
    ),
    (
        "arm64",
        "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64",
    ),
];

/// The service principal a managed instance of a capacity provider names as its OPERATOR.
///
/// "Describes whether the resource is managed by a service provider and, if so, describes the
/// service provider that manages it" (`OperatorResponse`): the compute of a capacity provider is
/// managed by the part of Lambda that SCALES that compute, which is a principal of its own rather
/// than the one a function's execution role admits
/// ([`crate::state::EXECUTION_ROLE_PRINCIPAL`], which is what invokes a function).
///
/// RECORDED behaviour: the model says nothing about the EC2 side effect, so the principal is the
/// one AWS reports on the instances a Lambda capacity provider launches.
pub const MANAGED_INSTANCE_OPERATOR_PRINCIPAL: &str = "scaler.lambda.amazonaws.com";

/// What one capacity provider's compute is launched FROM: the configuration the provider was
/// created with, read off its record.
#[derive(Debug, Clone, Copy)]
pub struct ManagedCapacity<'a> {
    /// The Region the provider was created in, which is the Region its compute is placed in.
    pub region: &'a str,
    /// `VpcConfig`: the subnets its instances are launched in and the groups they come up
    /// behind.
    pub vpc_config: &'a CapacityProviderVpcConfig,
    /// `InstanceRequirements`, as the provider is RUNNING under them — the architecture
    /// defaulted where the request named none
    /// ([`crate::state::capacity_provider_configuration::reported_instance_requirements`]).
    pub instance_requirements: &'a InstanceRequirements,
    /// `PropagateTags`: what the provider applies to the resources it launches.
    pub propagate_tags: Option<&'a PropagateTags>,
}

/// The tags a provider propagates to the resources it launches: the `ExplicitTags` of a
/// propagation whose mode is the explicit one, and none for every other propagation
/// configuration.
///
/// "Set to `Explicit` to propagate the tags specified in `ExplicitTags` to managed resources.
/// Set to `None` to disable tag propagation" (`PropagateTags$Mode`), so the mode is what decides
/// whether the map travels at all, and the map is what travels.
#[must_use]
pub fn propagated_tags(propagate_tags: Option<&PropagateTags>) -> BTreeMap<String, String> {
    let Some(propagate_tags) = propagate_tags else {
        return BTreeMap::new();
    };
    if propagate_tags.mode.as_deref() != Some(super::PROPAGATE_TAGS_MODE_EXPLICIT) {
        return BTreeMap::new();
    }
    propagate_tags
        .explicit_tags
        .clone()
        .unwrap_or_default()
        .into_iter()
        .collect()
}

/// Launch the compute `capacity` describes in the account's own Amazon EC2 inventory, and answer
/// the instance ids that service minted.
///
/// Empty — nothing launched, so the provider claims no machine — in every case the module docs
/// list.
pub fn launch_managed_instances<Eng: Send + Sync + 'static>(
    engine: &Eng,
    capacity: &ManagedCapacity<'_>,
) -> Vec<String> {
    let Some(state) = ec2::service_state(engine) else {
        return Vec::new();
    };
    let tags = propagated_tags(capacity.propagate_tags);
    let mut store = state.lock();
    // The ambient default network of this Region, materialised exactly as Amazon EC2's own
    // reads materialise it, so the subnets this launch resolves are the ones
    // `DescribeSubnets` reports.
    store.ensure_default_network(capacity.region);
    let mut launched = Vec::with_capacity(MANAGED_INSTANCES_PER_PROVIDER);
    for _ in 0..MANAGED_INSTANCES_PER_PROVIDER {
        match launch_one(&mut store, capacity, &tags) {
            Some(instance_id) => launched.push(instance_id),
            None => break,
        }
    }
    launched
}

/// Terminate the managed instances `instance_ids` names, and answer how many this call moved.
///
/// The counterpart of [`launch_managed_instances`], and owed for the same reason: the machines
/// ARE the provider's compute, so a provider the account no longer holds cannot leave them
/// running — `DescribeInstances` would report compute of a provider nothing holds, and the
/// account would keep paying for it. The move is written through Amazon EC2's OWN termination
/// writer, the one every path that terminates an instance goes through, so a released machine is
/// indistinguishable from one `TerminateInstances` stopped; what that record looks like, and
/// that a termination is idempotent, stay that service's rule to state.
///
/// The release is CARRIED THROUGH in this call
/// ([`ec2::ComAmazonawsEc2Amazonec2State::complete_instance_termination_for`]) rather than left
/// sitting in the span a caller-asked termination waits out: these machines are this service's,
/// placed in the caller's own subnet and carrying the caller's own security groups, and the
/// caller — who never launched them and is not the one terminating them — must be able to take
/// that network away as soon as the provider holding it is gone. So nothing of the provider's
/// compute holds a subnet, a security group or an address of the account once the delete that
/// released it has answered.
pub fn terminate_managed_instances<Eng: Send + Sync + 'static>(
    engine: &Eng,
    instance_ids: &[String],
) -> usize {
    if instance_ids.is_empty() {
        return 0;
    }
    let Some(state) = ec2::service_state(engine) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut store = state.lock();
    instance_ids
        .iter()
        .filter(|instance_id| {
            store
                .complete_instance_termination_for(
                    instance_id,
                    now,
                    ec2::INSTANCE_STATE_REASON_USER_INITIATED_SHUTDOWN,
                    ec2::INSTANCE_STATE_REASON_MESSAGE_USER_INITIATED_SHUTDOWN,
                )
                .is_some_and(|previous| !previous.is_terminating())
        })
        .count()
}

/// Launch ONE managed instance inside an inventory guard the caller already holds, and answer the
/// id Amazon EC2 minted for it.
fn launch_one(
    store: &mut ec2::ComAmazonawsEc2Amazonec2State,
    capacity: &ManagedCapacity<'_>,
    tags: &BTreeMap<String, String>,
) -> Option<String> {
    // WHERE it goes: the first subnet of the provider's own `SubnetIds` the account still holds.
    // A configuration naming only subnets this inventory no longer holds has nowhere to put a
    // machine, so nothing is launched rather than an instance stored in a subnet no
    // `DescribeSubnets` reports.
    let subnet_id = capacity
        .vpc_config
        .subnet_ids
        .iter()
        .find(|subnet_id| store.subnets.contains_key(subnet_id.as_str()))?
        .clone();
    let subnet = store.subnets.get(&subnet_id)?;
    let vpc_id = subnet.vpc_id.clone().unwrap_or_default();
    let cidr_block = subnet.cidr_block.clone().unwrap_or_default();
    let availability_zone = subnet.availability_zone.clone()?;
    let availability_zone_id = subnet
        .availability_zone_id
        .clone()
        .or_else(|| ec2::zone_id_for_zone_name(&availability_zone))
        .unwrap_or_default();

    // WHAT it runs on, and WHICH image it boots: both read off the requirements the provider is
    // running under, so the type an instance reports is one `DescribeInstanceTypes` offers and
    // the image is one `DescribeImages` holds.
    let instance_type =
        managed_instance_type(capacity.region, capacity.instance_requirements)?;
    let image_id = managed_instance_image_id(store, &instance_type)?;

    // The inventory's own ceilings, asked BEFORE anything is minted: this writer is bound by them
    // exactly as that service's own launch paths are.
    let payload_bytes = instance_type.len()
        + subnet_id.len()
        + availability_zone.len()
        + tags
            .iter()
            .map(|(key, value)| key.len() + value.len())
            .sum::<usize>();
    if store.instances.len() >= ec2::MAX_STORED_INSTANCES
        || store.would_exceed_stored_bytes(payload_bytes)
    {
        return None;
    }
    if store.network_interfaces.len() + 1
        > ec2::MAX_NETWORK_INTERFACES.min(ec2::MAX_STORED_RECORDS_PER_STORE)
    {
        return None;
    }

    // The machine's primary private address, out of its own subnet's block and through the one
    // search every subnet address of that store comes out of, so the address this machine holds
    // is one no other resource of the VPC holds.
    let private_ip = store.mint_private_ip_in_cidr(&vpc_id, &cidr_block)?;
    let private_dns_name = ec2::private_dns_name(&private_ip, capacity.region);

    let reservation_id = store.mint_reservation_id();
    store.insert_reservation(ec2::ReservationRecord {
        reservation_id: reservation_id.clone(),
        owner_id: ::engine::emulator_account_id().to_string(),
        requester_id: None,
        instance_ids: Vec::new(),
    });
    let instance_id = store.mint_instance_id();
    let cpu_credits = store.launched_cpu_credits(capacity.region, &instance_type, None);
    // The groups the provider's own configuration names, completed to id AND name by Amazon
    // EC2's one reading of a half-named group, so the machine reports the groups
    // `DescribeSecurityGroups` holds.
    let groups: Vec<ec2_types::GroupIdentifier> = capacity
        .vpc_config
        .security_group_ids
        .iter()
        .map(|group_id| store.group_identifier_of(Some(&vpc_id), Some(group_id), None))
        .collect();
    let propagated = ec2::tag_list(tags);
    let launched = ec2::InstanceRecord {
        instance_id: instance_id.clone(),
        reservation_id,
        image_id: Some(image_id),
        instance_type: instance_type.clone(),
        // No key pair reaches compute Lambda manages: the caller does not log in to it.
        key_name: None,
        subnet_id: Some(subnet_id),
        security_groups: groups
            .iter()
            .map(|group| (group.group_id.clone(), group.group_name.clone()))
            .collect(),
        private_dns_name,
        private_ip,
        // Managed compute is reached over the provider's own subnets, never over a public
        // address, so Amazon maps none to it when it starts either.
        public_ip: None,
        mapped_public_ipv4: false,
        // Just launched: `pending`, with the move to `running` the clock owes it on Amazon EC2's
        // own span.
        state: ec2::InstanceStateName::Pending,
        pending_transition: Some(ec2::PendingTransition::starting_now(
            ec2::InstanceStateName::Running,
        )),
        state_transition_reason: None,
        state_reason: None,
        // Nobody has asked to reboot or interrupt a machine that has just been launched.
        queued_reboots: 0,
        last_reboot_queued_at: None,
        diagnostic_interrupts: 0,
        last_diagnostic_interrupt_at: None,
        boots: Vec::new(),
        // The guest's own storage starts empty, it holds nothing on its local devices and it runs
        // nothing of its own: what runs on this machine is the execution environments of the
        // functions placed on the provider, which this service holds.
        guest_files: BTreeMap::new(),
        instance_store_data: BTreeMap::new(),
        guest_runtime: ec2::GuestRuntime::default(),
        managed_ssh_keys: Vec::new(),
        boot_due: Some(SystemTime::now() + ec2::TRANSITION_DELAY),
        guest_program_waits: 0,
        launch_time: SystemTime::now(),
        ami_launch_index: 0,
        // Nothing passes user data to compute Lambda manages.
        user_data: None,
        placement_az: availability_zone.clone(),
        monitoring_state: ec2::MONITORING_STATE_DISABLED.to_string(),
        monitoring_transition: None,
        detail: ec2::InstanceDetail {
            // "Describes whether the resource is managed by a service provider and, if so,
            // describes the service provider that manages it" (`OperatorResponse`): this machine
            // is managed by the part of Lambda that scales a provider's compute, so it names that
            // principal ([`MANAGED_INSTANCE_OPERATOR_PRINCIPAL`]). It stays in a describe that did
            // not ask for managed resources, because it is compute the account itself provisioned
            // by creating the provider and is what a client reading its own VPC finds there.
            operator: Some(ec2_types::OperatorResponse {
                managed: Some(true),
                principal: Some(MANAGED_INSTANCE_OPERATOR_PRINCIPAL.to_string()),
                hidden_by_default: Some(false),
            }),
            ..ec2::InstanceDetail::default()
        },
        architecture: ec2::architecture_for(&instance_type),
        // The machine boots the published image above, not a kernel or RAM disk image a launch
        // names, so it carries neither; source/destination checking starts where every EC2
        // instance starts.
        kernel_id: None,
        ramdisk_id: None,
        source_dest_check: ec2::DEFAULT_SOURCE_DEST_CHECK,
        ebs_optimized: false,
        sriov_net_support: None,
        ena_support: None,
        hibernation_configured: false,
        hibernated: false,
        // The launch names no block device mapping of its own, so the root volume is created from
        // the image's own mapping and the machine holds no device beside it.
        root_block_device: None,
        data_block_devices: Vec::new(),
        disable_api_termination: false,
        // The tags the provider propagates land on all three resources this launch creates: the
        // instance itself here, and its volumes and interfaces through the two lists below, which
        // the launch writer reads as it mints them.
        tags: tags.clone(),
        launched_volume_tags: propagated.clone(),
        launched_interface_tags: propagated,
        client_token: None,
        // Not a Spot Instance: managed compute is launched on demand.
        spot_instance_request_id: None,
        cpu_credits,
    };
    // The one interface the machine is given, in the provider's own subnet and behind the groups
    // that provider names: "a primary network interface has a device index of 0"
    // (`InstanceNetworkInterfaceSpecification$DeviceIndex`), deleted with the instance it belongs
    // to, nothing of this compute outliving the machine it runs on.
    let interfaces = vec![ec2::LaunchedInterface {
        device_index: ec2::PRIMARY_NETWORK_INTERFACE_DEVICE_INDEX,
        network_card_index: 0,
        network_interface_id: None,
        subnet_id: launched.subnet_id.clone().unwrap_or_default(),
        vpc_id,
        availability_zone,
        availability_zone_id,
        region: capacity.region.to_string(),
        // AWS reports an empty description for an interface nothing described.
        description: String::new(),
        interface_type: ec2::NETWORK_INTERFACE_TYPE_INTERFACE.to_string(),
        groups,
        private_ip_addresses: vec![launched.private_ip.clone()],
        delete_on_termination: true,
        associate_public_ip_address: false,
        ena_srd_specification: None,
        ena_queue_count: None,
    }];
    store.insert_launched_instance(launched, &interfaces);
    Some(instance_id)
}

/// The instance type a provider's compute runs on: the first type Amazon EC2 offers in `region`
/// that the requirements `requirements` admit, or `None` when they admit none of them.
///
/// `Architectures` is "a list of supported CPU architectures for compute instances",
/// `AllowedInstanceTypes` "a list of EC2 instance types that the capacity provider is allowed to
/// use … If not specified, all compatible instance types are allowed" and
/// `ExcludedInstanceTypes` "a list of EC2 instance types that the capacity provider should not
/// use, even if they meet other requirements" — both admitting a wildcard that names a family
/// ("you can use wildcards to specify an instance family, for example `g6.*`"). So a type is
/// admitted when it runs the architecture in force, is named by the allowed set (or the request
/// named none at all) and is named by none of the excluded set. WHICH of the admitted types a
/// provider runs is AWS's to choose; this takes the first the offered catalog carries, so one
/// configuration always launches the same type.
fn managed_instance_type(region: &str, requirements: &InstanceRequirements) -> Option<String> {
    let architecture = requirements
        .architectures
        .as_deref()
        .and_then(<[String]>::first)
        .cloned()
        .unwrap_or_else(|| crate::state::DEFAULT_ARCHITECTURE.to_string());
    let allowed = requirements.allowed_instance_types.as_deref().unwrap_or(&[]);
    let excluded = requirements
        .excluded_instance_types
        .as_deref()
        .unwrap_or(&[]);
    ec2::offered_instance_types()
        .iter()
        .copied()
        .find(|instance_type| {
            ec2::architecture_for(instance_type) == architecture
                && (allowed.is_empty() || names_instance_type(allowed, instance_type))
                && !names_instance_type(excluded, instance_type)
                && ec2::region_offers_instance_type(region, instance_type)
        })
        .map(str::to_string)
}

/// Whether any entry of `patterns` names `instance_type` — an entry naming the type itself, or a
/// wildcard entry naming the family it is of.
///
/// The grammar is the ONE this tree states for a wildcard pattern
/// (`service_common::event_pattern::matches_wildcard`: `*` stands for any run of characters and
/// every other character for itself, over the whole value), so two services handed the same
/// pattern and the same value cannot disagree about whether it matches.
fn names_instance_type(patterns: &[String], instance_type: &str) -> bool {
    patterns.iter().any(|pattern| {
        ::service_common::event_pattern::matches_wildcard(pattern, instance_type)
    })
}

/// The AMI a managed instance of the type `instance_type` boots, as the account's own published
/// catalog resolves it — or `None` when that catalog publishes no image for the architecture the
/// type has.
///
/// The parameter is resolved through Amazon EC2's own reading of a published alias
/// ([`ec2::resolved_image_alias_id`] with [`ec2::AliasResolution::Unknown`], the answer "no
/// Systems Manager answered", which resolves the name against the published catalog that service
/// projects into its store) — so the id this launch carries is one `DescribeImages` reports, and
/// the root volume the launch creates is restored from that image's own root device mapping.
fn managed_instance_image_id(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    instance_type: &str,
) -> Option<String> {
    let architecture = ec2::architecture_for(instance_type);
    let parameter = MANAGED_INSTANCE_IMAGE_PARAMETERS
        .iter()
        .find(|(named, _)| *named == architecture)
        .map(|(_, parameter)| *parameter)?;
    ec2::resolved_image_alias_id::<()>(store, parameter, ec2::AliasResolution::Unknown).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a wildcard entry names every type of the family it spells, and an entry carrying no
    /// wildcard names the one type it spells.
    #[test]
    fn an_instance_type_set_names_the_types_its_entries_spell() {
        // (case, the entries, the type, whether they name it)
        let rows: Vec<(&str, Vec<&str>, &str, bool)> = vec![
            ("an exact entry naming the type", vec!["c7i.large"], "c7i.large", true),
            ("an exact entry naming another size", vec!["c7i.large"], "c7i.xlarge", false),
            ("the documented family wildcard", vec!["g6.*"], "g6.xlarge", true),
            ("a family wildcard of another family", vec!["g6.*"], "g5.xlarge", false),
            (
                "a family wildcard against the bare family name, which is no type",
                vec!["g6.*"],
                "g6",
                false,
            ),
            ("a wildcard naming every type", vec!["*"], "m6i.large", true),
            (
                "one entry of several naming the type",
                vec!["c7g.*", "m6i.large"],
                "m6i.large",
                true,
            ),
            ("no entry at all", Vec::new(), "m6i.large", false),
            (
                "a wildcard inside the entry, matching a size suffix",
                vec!["m6*.large"],
                "m6i.large",
                true,
            ),
            (
                "a wildcard inside the entry, against a type of another size",
                vec!["m6*.large"],
                "m6i.xlarge",
                false,
            ),
        ];
        for (case, entries, instance_type, expected) in rows {
            let patterns: Vec<String> = entries.iter().map(|entry| (*entry).to_string()).collect();
            let named = names_instance_type(&patterns, instance_type);
            assert_eq!(
                named, expected,
                "case {case:?}: expected {entries:?} to {} name {instance_type:?}, got {named}",
                if expected { "" } else { "not " }
            );
        }
    }

    /// One row of the propagation table: its name, the propagation configuration the provider
    /// carries, and the tags that configuration propagates.
    type PropagationRow = (&'static str, Option<PropagateTags>, Vec<(&'static str, &'static str)>);

    /// RULE: the tags a provider propagates are the `ExplicitTags` of a propagation whose mode is
    /// the explicit one, and none for every other propagation configuration.
    #[test]
    fn only_the_explicit_mode_propagates_the_tags_it_names() {
        /// One propagation configuration carrying `mode` and `tags`.
        fn propagation(mode: Option<&str>, tags: &[(&str, &str)]) -> PropagateTags {
            PropagateTags {
                mode: mode.map(str::to_string),
                explicit_tags: Some(
                    tags.iter()
                        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                        .collect(),
                ),
            }
        }

        // (case, the configuration, the tags propagated)
        let rows: Vec<PropagationRow> = vec![
            ("no propagation configuration at all", None, Vec::new()),
            (
                "the explicit mode naming one tag",
                Some(propagation(Some("Explicit"), &[("team", "payments")])),
                vec![("team", "payments")],
            ),
            (
                "the explicit mode naming several tags",
                Some(propagation(
                    Some("Explicit"),
                    &[("team", "payments"), ("stage", "prod")],
                )),
                vec![("stage", "prod"), ("team", "payments")],
            ),
            (
                "the mode that disables propagation, with tags named",
                Some(propagation(Some("None"), &[("team", "payments")])),
                Vec::new(),
            ),
            (
                "a propagation naming tags and no mode",
                Some(propagation(None, &[("team", "payments")])),
                Vec::new(),
            ),
            (
                "the explicit mode with no map at all",
                Some(PropagateTags {
                    mode: Some("Explicit".to_string()),
                    explicit_tags: None,
                }),
                Vec::new(),
            ),
        ];
        for (case, configuration, expected) in rows {
            let propagated = propagated_tags(configuration.as_ref());
            let stated: Vec<(String, String)> = expected
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            let actual: Vec<(String, String)> = propagated.into_iter().collect();
            assert_eq!(
                actual, stated,
                "case {case:?}: expected the tags {stated:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the type a provider's compute runs on is one the offered catalog carries that the
    /// requirements admit — the architecture in force, the allowed set and the excluded set.
    #[test]
    fn the_instance_type_launched_is_one_the_requirements_admit() {
        /// Requirements naming `architecture`, `allowed` and `excluded`.
        fn requirements(
            architecture: Option<&str>,
            allowed: Option<&[&str]>,
            excluded: Option<&[&str]>,
        ) -> InstanceRequirements {
            InstanceRequirements {
                architectures: architecture.map(|value| vec![value.to_string()]),
                allowed_instance_types: allowed
                    .map(|set| set.iter().map(|entry| (*entry).to_string()).collect()),
                excluded_instance_types: excluded
                    .map(|set| set.iter().map(|entry| (*entry).to_string()).collect()),
            }
        }

        // (case, the requirements, the architecture the chosen type must have)
        let rows: Vec<(&str, InstanceRequirements, &str)> = vec![
            (
                "requirements naming nothing at all, which admit every compatible type",
                requirements(None, None, None),
                crate::state::DEFAULT_ARCHITECTURE,
            ),
            (
                "requirements naming the other architecture the member admits",
                requirements(Some("arm64"), None, None),
                "arm64",
            ),
            (
                "an allowed set naming one type",
                requirements(Some("x86_64"), Some(&["m6i.large"]), None),
                "x86_64",
            ),
            (
                "an allowed set naming a family by wildcard",
                requirements(Some("arm64"), Some(&["c7g.*"]), None),
                "arm64",
            ),
            (
                "an allowed family with the first of its sizes excluded",
                requirements(Some("x86_64"), Some(&["m6i.*"]), Some(&["m6i.large"])),
                "x86_64",
            ),
        ];
        for (case, requirements, architecture) in rows {
            let chosen = managed_instance_type("us-east-1", &requirements)
                .unwrap_or_else(|| panic!("case {case:?}: the requirements admit some type"));
            assert_eq!(
                ec2::architecture_for(&chosen),
                architecture,
                "case {case:?}: expected a type of {architecture}, got {chosen}"
            );
            if let Some(allowed) = requirements.allowed_instance_types.as_deref() {
                assert!(
                    names_instance_type(allowed, &chosen),
                    "case {case:?}: expected a type the allowed set {allowed:?} names, got {chosen}"
                );
            }
            if let Some(excluded) = requirements.excluded_instance_types.as_deref() {
                assert!(
                    !names_instance_type(excluded, &chosen),
                    "case {case:?}: expected a type the excluded set {excluded:?} does not name, \
                     got {chosen}"
                );
            }
        }
        // And requirements no offered type satisfies launch nothing rather than a type the
        // provider may not use.
        let unsatisfiable = requirements(Some("x86_64"), Some(&["no-such-family.*"]), None);
        let chosen = managed_instance_type("us-east-1", &unsatisfiable);
        assert_eq!(
            chosen, None,
            "case \"an allowed set naming no offered type\": expected no type at all, got \
             {chosen:?}"
        );
    }
}
