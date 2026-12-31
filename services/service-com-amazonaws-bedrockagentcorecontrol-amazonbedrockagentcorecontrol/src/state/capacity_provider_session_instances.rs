// SPDX-License-Identifier: CC0-1.0

//! The COMPUTE an AgentCore Instances capacity provider runs one runtime session on: the
//! managed Amazon EC2 instance a session is provisioned, launched in and terminated from the
//! account's own EC2 store.
//!
//! A capacity provider's `ec2Configuration` names where that compute goes and what it is —
//! `vpcConfiguration` names "the subnets and security groups" of it and
//! `instanceRequirements.allowedInstanceTypes` the instance types it may run on
//! (`smithy_query query="shape" shape="Ec2Configuration,VpcConfiguration,InstanceRequirements"`)
//! — and the operator role of the provider is the role "that AgentCore assumes to manage the
//! capacity provider, including launching, tagging, and terminating instances and their
//! network interfaces" (`smithy_query shape=PermissionsConfiguration
//! member=capacityProviderOperatorRoleArn`). So an instance launched for a session is not a
//! record of this service that merely mentions an instance: it is an instance of the ACCOUNT's
//! own Amazon EC2 store, the one `DescribeInstances` answers from, and it is written there
//! through that service's own state API — exactly as an Amazon EVS host's bare metal instance
//! is (`service-com-amazonaws-evs-amazonelasticvmwareservice/src/state/ec2_resources.rs`).
//!
//! What makes it a MANAGED instance is the operator it carries: "describes whether the
//! resource is managed by a service provider and, if so, describes the service provider that
//! manages it" (`OperatorResponse`), so the instance names this service's own principal
//! ([`super::SERVICE_PRINCIPAL`]) and is `$HiddenByDefault` — which is what keeps it out of a
//! `DescribeInstances` that did not ask for managed resources and puts it in one that did
//! (`DescribeInstancesRequest$IncludeManagedResources`). Amazon EC2 decides both; nothing here
//! restates that rule.
//!
//! LOCKING. [`launch_capacity_provider_session_instance`] takes this service's own store (to
//! read the provider it launches for) and then Amazon EC2's, which is the one direction either
//! pair is ever taken in: Amazon EC2's handlers read neither AgentCore store, so no cycle
//! exists. Neither function awaits while holding a lock, and the work under each is bounded by
//! one provider's configuration and one pass over the EC2 subnet store.

use std::time::SystemTime;

use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::ops::types::ComputeConfiguration;

/// The tag key the capacity provider a managed instance belongs to is recorded under.
///
/// Recorded behaviour: AWS tags the instance it launches for a session with the provider's
/// own id, which is what lets a caller find "every instance of my capacity provider" with one
/// `tag:` filter. The model says nothing about the EC2 side effect, so the key is the one the
/// recording carries.
pub const CAPACITY_PROVIDER_ID_TAG: &str = "bedrock-agentcore:capacity-provider-id";

/// The tag key the runtime session a managed instance hosts is recorded under, carried for
/// the same reason [`CAPACITY_PROVIDER_ID_TAG`] is: one instance hosts one runtime session, so
/// the session it belongs to is readable off the instance itself.
pub const RUNTIME_SESSION_ID_TAG: &str = "bedrock-agentcore:runtime-session-id";

/// What one managed instance was launched FOR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInstanceLaunch<'a> {
    /// The Region the request that provisions the session was made in.
    pub region: &'a str,
    /// The capacity provider whose `ec2Configuration` the instance is launched under.
    pub capacity_provider_id: &'a str,
    /// The `runtimeSessionId` of the session the instance hosts.
    pub runtime_session_id: &'a str,
}

/// The managed instance Amazon EC2 holds for one runtime session, as the launch left it.
///
/// Every value is read back out of the EC2 record rather than predicted here, so what this
/// service reports about a session's host and what `DescribeInstances` answers for it cannot
/// disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInstance {
    /// The `i-` id Amazon EC2 minted for the instance.
    pub instance_id: String,
    /// "The private DNS hostname name assigned to the instance" (`Instance$PrivateDnsName`),
    /// which is the host name the session's own processes run under.
    pub private_dns_name: String,
    /// The instance type the provider's `allowedInstanceTypes` put it on.
    pub instance_type: String,
    /// The subnet of the provider's `vpcConfiguration` it was launched in, and that subnet's
    /// VPC.
    pub subnet_id: String,
    pub vpc_id: String,
}

/// Launch the managed EC2 instance one runtime session of a capacity provider runs on, and
/// report what Amazon EC2 made of it.
///
/// The placement is the PROVIDER's own, read off its stored `ec2Configuration` under this
/// service's lock: the first subnet of its `vpcConfiguration` the account still holds, the
/// security groups that configuration names, and the first of its `allowedInstanceTypes`
/// Amazon EC2 publishes a record for. The instance goes in through Amazon EC2's own launch
/// writer ([`ec2::ComAmazonawsEc2Amazonec2State::insert_launched_instance`]) — the one body
/// every launch path of that service stores an instance and its interfaces through — so it is
/// minted, addressed, placed and moved to `running` by that service exactly as one
/// `RunInstances` launched, and it carries the two tags a caller finds it by.
///
/// `None` — nothing launched, so the session reports no host rather than naming an instance
/// no describe of the account can report — when either store cannot be read, when this
/// account holds no such capacity provider, when the provider's configuration names no subnet
/// this account holds, when no address is free in that subnet, or when the EC2 store is at a
/// ceiling of its own.
pub fn launch_capacity_provider_session_instance<Eng: Send + Sync + 'static>(
    engine: &Eng,
    launch: &SessionInstanceLaunch<'_>,
) -> Option<SessionInstance> {
    // The provider's own configuration first, copied out from under this service's lock, so
    // the EC2 store is never taken while this one is held for anything but this read.
    let placement = {
        let state = super::service_state(engine)?;
        let store = state.lock();
        let record = store.capacity_providers.get(launch.capacity_provider_id)?;
        match &record.compute_configuration {
            ComputeConfiguration::ec2Configuration(configuration) => {
                let crate::ops::types::LaunchTemplateSource::launchParameters(parameters) =
                    &configuration.launch_template_source;
                SessionPlacement {
                    subnets: configuration.vpc_configuration.subnets.clone(),
                    security_groups: configuration.vpc_configuration.security_groups.clone(),
                    allowed_instance_types: parameters
                        .instance_requirements
                        .allowed_instance_types
                        .clone(),
                }
            }
        }
    };

    let state = ec2::service_state(engine)?;
    let mut store = state.lock();

    // WHERE the instance goes: the first subnet of the provider's `vpcConfiguration` the
    // account still holds. A configuration naming only subnets this store no longer holds has
    // nowhere to put an instance, so nothing is launched rather than an instance being stored
    // in a subnet no `DescribeSubnets` reports.
    let subnet_id = placement
        .subnets
        .iter()
        .find(|subnet_id| store.subnets.contains_key(*subnet_id))?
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

    // WHAT it runs on: "the instance types that the capacity provider can use"
    // (`InstanceRequirements$allowedInstanceTypes`) — the first of them Amazon EC2 publishes a
    // record for, so the type an instance reports is one `DescribeInstanceTypes` offers, and
    // the first named one when that catalogue knows none of them.
    let instance_type = placement
        .allowed_instance_types
        .iter()
        .find(|instance_type| ec2::instance_type_record(instance_type).is_some())
        .or_else(|| placement.allowed_instance_types.first())?
        .clone();

    // The EC2 store's own ceilings, asked BEFORE anything is minted: this writer is bound by
    // them exactly as that service's own launch paths are.
    let payload_bytes = instance_type.len()
        + subnet_id.len()
        + availability_zone.len()
        + CAPACITY_PROVIDER_ID_TAG.len()
        + launch.capacity_provider_id.len()
        + RUNTIME_SESSION_ID_TAG.len()
        + launch.runtime_session_id.len();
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

    // The instance's primary private address, out of its own subnet's block and through the
    // one search every subnet address of that store comes out of, so the address a session's
    // host holds is one no other resource of the VPC holds.
    let private_ip = store.mint_private_ip_in_cidr(&vpc_id, &cidr_block)?;
    let private_dns_name = ec2::private_dns_name(&private_ip, launch.region);

    // One session is one instance, so it is its own reservation.
    let reservation_id = store.mint_reservation_id();
    store.insert_reservation(ec2::ReservationRecord {
        reservation_id: reservation_id.clone(),
        owner_id: ::engine::emulator_account_id().to_string(),
        requester_id: None,
        instance_ids: Vec::new(),
    });
    let instance_id = store.mint_instance_id();
    let cpu_credits = store.launched_cpu_credits(launch.region, &instance_type, None);
    let groups: Vec<ec2_types::GroupIdentifier> = placement
        .security_groups
        .iter()
        .map(|group_id| store.group_identifier_of(Some(&vpc_id), Some(group_id), None))
        .collect();
    let launched = ec2::InstanceRecord {
        instance_id: instance_id.clone(),
        reservation_id,
        // The image AgentCore boots a session host from is published by AgentCore, and this
        // emulator's AMI catalogue holds no such image: an `ami-` id invented here would name
        // an image `DescribeImages` cannot report, so none is claimed.
        image_id: None,
        instance_type: instance_type.clone(),
        // No key pair reaches a host AgentCore manages: the caller does not log in to it.
        key_name: None,
        subnet_id: Some(subnet_id.clone()),
        // The groups the provider's own `vpcConfiguration` names, completed to id AND name by
        // Amazon EC2's one reading of a half-named group, so the instance reports the groups
        // `DescribeSecurityGroups` holds.
        security_groups: groups
            .iter()
            .map(|group| (group.group_id.clone(), group.group_name.clone()))
            .collect(),
        private_dns_name: private_dns_name.clone(),
        private_ip: private_ip.clone(),
        // A session host is reached over the provider's own subnets, never over a public
        // address, so Amazon maps none to it when it starts either.
        public_ip: None,
        mapped_public_ipv4: false,
        // Just launched: `pending`, with the move to `running` the clock owes it on Amazon
        // EC2's own span.
        state: ec2::InstanceStateName::Pending,
        pending_transition: Some(ec2::PendingTransition::starting_now(
            ec2::InstanceStateName::Running,
        )),
        state_transition_reason: None,
        state_reason: None,
        // Nobody has asked to reboot a host that has just been launched, and nobody has sent
        // it a diagnostic interrupt either.
        queued_reboots: 0,
        last_reboot_queued_at: None,
        diagnostic_interrupts: 0,
        last_diagnostic_interrupt_at: None,
        boots: Vec::new(),
        // The guest's own storage starts empty, it holds nothing on its local devices, and it
        // runs nothing of its own: what a session's processes leave is held with the SESSION,
        // which is what a later call of that session reads.
        guest_files: ::std::collections::BTreeMap::new(),
        instance_store_data: ::std::collections::BTreeMap::new(),
        guest_runtime: ec2::GuestRuntime::default(),
        // And no key has been pushed at it: a pushed key lands on a machine through EC2
        // Instance Connect's own push, which nothing of a launch performs.
        managed_ssh_keys: Vec::new(),
        boot_due: Some(SystemTime::now() + ec2::TRANSITION_DELAY),
        guest_program_waits: 0,
        launch_time: SystemTime::now(),
        ami_launch_index: 0,
        // Nothing passes user data to a host AgentCore manages.
        user_data: None,
        placement_az: availability_zone.clone(),
        monitoring_state: ec2::MONITORING_STATE_DISABLED.to_string(),
        monitoring_transition: None,
        detail: ec2::InstanceDetail {
            // "Describes whether the resource is managed by a service provider and, if so,
            // describes the service provider that manages it" (`OperatorResponse`): this
            // instance is managed by THIS service, so it names this service's own principal
            // and is hidden from a describe that did not ask for managed resources.
            operator: Some(ec2_types::OperatorResponse {
                managed: Some(true),
                principal: Some(super::SERVICE_PRINCIPAL.to_string()),
                hidden_by_default: Some(true),
            }),
            ..ec2::InstanceDetail::default()
        },
        architecture: ec2::architecture_for(&instance_type),
        // A session host boots the image AgentCore publishes, not a kernel or RAM disk image a
        // launch names, so it carries neither; source/destination checking starts at the
        // default every EC2 instance starts at.
        kernel_id: None,
        ramdisk_id: None,
        source_dest_check: ec2::DEFAULT_SOURCE_DEST_CHECK,
        ebs_optimized: false,
        // It carries no enhanced networking of its own: it reports the value its image carries
        // until `ModifyInstanceAttribute` gives it one.
        sriov_net_support: None,
        ena_support: None,
        hibernation_configured: false,
        hibernated: false,
        // The launch names no block device mapping, so the host's root device is the one its
        // image carries and it creates no volume beside that root one.
        root_block_device: None,
        data_block_devices: Vec::new(),
        disable_api_termination: false,
        // The two tags AWS records a managed session host by, so a caller finds the compute of
        // its own capacity provider — and the session that host serves — with one `tag:`
        // filter.
        tags: [
            (
                CAPACITY_PROVIDER_ID_TAG.to_string(),
                launch.capacity_provider_id.to_string(),
            ),
            (
                RUNTIME_SESSION_ID_TAG.to_string(),
                launch.runtime_session_id.to_string(),
            ),
        ]
        .into_iter()
        .collect(),
        // Nothing tags the resources the launch creates with it: AgentCore names no tag
        // specification for a session host's volumes or interfaces.
        launched_volume_tags: Vec::new(),
        launched_interface_tags: Vec::new(),
        client_token: None,
        // Not a Spot Instance: a session host is launched on demand.
        spot_instance_request_id: None,
        cpu_credits,
    };
    // The one interface the host is given, in the provider's own subnet and in the groups that
    // provider names: "a primary network interface has a device index of 0"
    // (`InstanceNetworkInterfaceSpecification$DeviceIndex`), and it is deleted with the
    // instance it belongs to, nothing of a session host outliving the instance it runs on.
    let interfaces = vec![ec2::LaunchedInterface {
        device_index: ec2::PRIMARY_NETWORK_INTERFACE_DEVICE_INDEX,
        network_card_index: 0,
        network_interface_id: None,
        subnet_id: subnet_id.clone(),
        vpc_id: vpc_id.clone(),
        availability_zone,
        availability_zone_id,
        region: launch.region.to_string(),
        // AWS reports an empty description for an interface nothing described.
        description: String::new(),
        interface_type: ec2::NETWORK_INTERFACE_TYPE_INTERFACE.to_string(),
        groups,
        private_ip_addresses: vec![private_ip],
        delete_on_termination: true,
        associate_public_ip_address: false,
        // ENA Express and a queue count are settings a launch asks for; this one asks for
        // neither.
        ena_srd_specification: None,
        ena_queue_count: None,
    }];
    store.insert_launched_instance(launched, &interfaces);

    Some(SessionInstance {
        instance_id,
        private_dns_name,
        instance_type,
        subnet_id,
        vpc_id,
    })
}

/// Terminate the managed EC2 instance a runtime session ran on, and report whether this call
/// moved one.
///
/// The counterpart of [`launch_capacity_provider_session_instance`], and owed for the same
/// reason: the instance IS the session's host, so a session that has been deprovisioned cannot
/// leave it running in the account — `DescribeInstances` would report an instance of a session
/// nothing holds, and the account would keep paying for it. The change is written through
/// Amazon EC2's OWN termination writer, the one every path that terminates an instance goes
/// through, so a deprovisioned session's host is indistinguishable from one
/// `TerminateInstances` stopped: the terminated record kept, and the resources the launch
/// created with it released. What that record looks like, and that a termination is idempotent,
/// stay Amazon EC2's rule to state rather than being restated here.
///
/// The release is CARRIED THROUGH in this call
/// ([`ec2::ComAmazonawsEc2Amazonec2State::complete_instance_termination_for`]) rather than left
/// sitting in the span a caller-asked termination waits out: the host is this service's machine,
/// placed in the caller's own subnet and carrying the caller's own security groups, and the
/// caller — who deleted a SESSION rather than an instance — must be able to take that network
/// away as soon as the session holding it is gone.
///
/// `false` when the EC2 store cannot be read at all, when it holds no instance of that id, or
/// when the instance is already on its way to `terminated` — nothing to do in any of the three.
pub fn terminate_capacity_provider_session_instance<Eng: Send + Sync + 'static>(
    engine: &Eng,
    instance_id: &str,
) -> bool {
    let Some(state) = ec2::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    store
        .complete_instance_termination_for(
            instance_id,
            SystemTime::now(),
            ec2::INSTANCE_STATE_REASON_USER_INITIATED_SHUTDOWN,
            ec2::INSTANCE_STATE_REASON_MESSAGE_USER_INITIATED_SHUTDOWN,
        )
        .is_some_and(|previous| !previous.is_terminating())
}

/// The PERSISTENT VOLUME one runtime session mounts: the Amazon EBS volume the capacity
/// provider defines under a logical name, created in the ACCOUNT's own EC2 store when the
/// session first launches and attached to the instance that session runs on.
///
/// "The service creates persistent volumes when a session first launches, and the volumes
/// survive instance termination. The volumes persist until you delete the session"
/// (`smithy_query query="shape" shape="EbsVolumeConfiguration"`), so the volume is no record of
/// this service that merely mentions one: it is a volume `DescribeVolumes` answers from,
/// created through Amazon EBS's own writer and attached through its own attachment writer,
/// carrying the two tags a session's compute carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionVolumeLaunch<'a> {
    /// The Region the request that provisions the session was made in.
    pub region: &'a str,
    /// The capacity provider whose `ec2Configuration` defines the volume.
    pub capacity_provider_id: &'a str,
    /// The `runtimeSessionId` of the session the volume belongs to.
    pub runtime_session_id: &'a str,
    /// "The logical name of the volume" (`EbsVolumeConfiguration$name`), as the runtime's own
    /// `capacityProviderVolume` filesystem configuration references it.
    pub volume_name: &'a str,
    /// The managed instance the session runs on, which the volume is attached to.
    pub instance_id: &'a str,
    /// WHICH of the session's volumes this is, which decides the device name it is exposed at.
    pub index: usize,
}

/// The device names a volume of a session is exposed at inside its host, in order: the names
/// AWS recommends for the volumes a Linux instance has attached to it after its root one
/// ("/dev/sd[f-p]", Amazon EC2 User Guide, "Device names for volumes on Linux instances").
///
/// A session mounting more volumes than there are names here has nowhere to expose the next
/// one, so nothing is provisioned for it rather than a second volume being reported at a device
/// another of them already holds. A capacity provider defines at most five volumes
/// (`Ec2Configuration$volumes`, `@length(max: 5)`), so no configuration AWS admits reaches that.
const SESSION_VOLUME_DEVICES: [&str; 11] = [
    "/dev/sdf", "/dev/sdg", "/dev/sdh", "/dev/sdi", "/dev/sdj", "/dev/sdk", "/dev/sdl",
    "/dev/sdm", "/dev/sdn", "/dev/sdo", "/dev/sdp",
];

/// Create the persistent volume `launch` names in Amazon EBS, attach it to the session's own
/// instance, and answer the `VolumeId` that service minted for it.
///
/// EVERY member of the capacity provider's own `ebsConfiguration` is carried into the create —
/// the size, the type, the IOPS, the throughput, the encryption state and key, and the snapshot
/// the volume is initialized from — so the volume the account holds is the one the provider
/// defines, and it is created in the Availability Zone of the instance it is attached to,
/// because a volume is attached only inside its own zone.
///
/// `None` — nothing created, so the session names no volume no describe of the account can
/// report — when either store cannot be read, when this account holds no such capacity
/// provider, when that provider defines no volume under that name, when the session holds no
/// instance to attach it to, when the session already mounts as many volumes as there are
/// device names to expose one at, or when the EC2 store is at a ceiling of its own.
pub fn provision_capacity_provider_session_volume<Eng: Send + Sync + 'static>(
    engine: &Eng,
    launch: &SessionVolumeLaunch<'_>,
) -> Option<String> {
    // The provider's own definition of the volume first, copied out from under this service's
    // lock, so the EC2 store is never taken while this one is held for anything but this read.
    let defined = {
        let state = super::service_state(engine)?;
        let store = state.lock();
        let record = store.capacity_providers.get(launch.capacity_provider_id)?;
        match &record.compute_configuration {
            ComputeConfiguration::ec2Configuration(configuration) => configuration
                .volumes
                .iter()
                .flatten()
                .find_map(|volume| match volume {
                    crate::ops::types::VolumeConfiguration::ebsConfiguration(ebs)
                        if ebs.name == launch.volume_name =>
                    {
                        Some(ebs.clone())
                    }
                    _ => None,
                })?,
        }
    };

    let state = ec2::service_state(engine)?;
    let mut store = state.lock();
    // WHERE inside the host this volume is exposed, resolved BEFORE anything is created, so a
    // session with no device name left for one creates no volume rather than one it could not
    // attach.
    let device = (*SESSION_VOLUME_DEVICES.get(launch.index)?).to_string();
    // WHERE the volume goes: the zone of the instance it is attached to, read off that
    // instance's own record, because "the volume and instance must be in the same Availability
    // Zone".
    let availability_zone = store
        .instances
        .get(launch.instance_id)
        .map(|instance| instance.placement_az.clone())?;
    let volume_id = store.insert_volume(ec2::VolumeSpec {
        availability_zone,
        size: Some(defined.size_gi_b),
        volume_type: (!defined.volume_type.is_empty()).then(|| defined.volume_type.clone()),
        iops: defined.iops,
        throughput: defined.throughput,
        // "Specifies whether to encrypt the volume … The default is true"
        // (`EbsVolumeConfiguration$encrypted`), which is the one member whose default is not
        // Amazon EBS's own.
        encrypted: Some(defined.encrypted.unwrap_or(true)),
        kms_key_id: defined.kms_key_id.clone(),
        // "If provided, the volume is initialized from this snapshot the first time it is
        // created" (`EbsVolumeConfiguration$snapshotId`).
        snapshot_id: defined.snapshot_id.clone(),
        // The same two tags a session's own compute carries, so a caller finds the storage of
        // its own capacity provider — and of the session it belongs to — with one `tag:`
        // filter.
        tags: vec![
            ec2_types::Tag {
                key: Some(CAPACITY_PROVIDER_ID_TAG.to_string()),
                value: Some(launch.capacity_provider_id.to_string()),
            },
            ec2_types::Tag {
                key: Some(RUNTIME_SESSION_ID_TAG.to_string()),
                value: Some(launch.runtime_session_id.to_string()),
            },
        ],
        // A persistent volume of a session is one volume attached to one instance, it is
        // created rather than restored into a second zone, and it reports the TRIM support its
        // own type has: the provider's configuration names none of the three.
        multi_attach_enabled: None,
        multi_availability_zone_configuration: None,
        trim_on_attach: None,
        // The idempotency of the invocation that provisions the session is AgentCore's own
        // guard, not the EBS create's, so the volume is stored without a client token.
        client_token: None,
    })?;
    let volume = store
        .volumes
        .get(&volume_id)
        .map(|record| record.view.clone())
        .unwrap_or_default();
    let attachment = ec2_types::AttachVolumeOutput {
        volume_id: Some(volume_id.clone()),
        instance_id: Some(launch.instance_id.to_string()),
        device: Some(device),
        state: Some(ec2::VOLUME_ATTACHMENT_STATE_ATTACHING.to_string()),
        attach_time: Some(ec2::system_time_to_date_time(SystemTime::now())),
        // The volume "survives instance termination" (`EbsVolumeConfiguration`), so the
        // attachment does not take it down with the host: it is given up when the SESSION is
        // deleted ([`release_capacity_provider_session_volume`]).
        delete_on_termination: Some(false),
        // An attachment to an INSTANCE of the account, which names the instance and the device
        // rather than an Amazon Web Services-managed resource.
        associated_resource: None,
        instance_owning_service: None,
        ebs_card_index: Some(ec2::DEFAULT_EBS_CARD_INDEX),
        availability_zone: volume.availability_zone.clone(),
        availability_zone_id: volume.availability_zone_id.clone(),
        trim_state: volume.trim_on_attach.clone(),
    };
    store.attach_volume_to_instance(&volume_id, attachment);
    Some(volume_id)
}

/// How many BYTES the persistent volume `volume_id` holds, read off the volume Amazon EBS
/// really holds: `Volume$Size` is "the size of the volume, in GiBs", so the filesystem a session
/// mounts it as is that many gibibytes.
///
/// `None` for a volume the account does not hold at all, so nothing is reported about storage
/// no describe of the account can find.
#[must_use]
pub fn capacity_provider_session_volume_bytes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    volume_id: &str,
) -> Option<u64> {
    let state = ec2::service_state(engine)?;
    let store = state.lock();
    let size = store.volumes.get(volume_id)?.view.size?;
    u64::try_from(size)
        .ok()
        .map(|gibibytes| gibibytes.saturating_mul(1024 * 1024 * 1024))
}

/// Give up the persistent volume `volume_id` of a session whose delete has been accepted, and
/// report whether the account still held it.
///
/// The counterpart of [`provision_capacity_provider_session_volume`], and owed for the same
/// reason the host's termination is: the volumes "persist until you delete the session"
/// (`EbsVolumeConfiguration`), so a session that has been deprovisioned cannot leave them in
/// the account — `DescribeVolumes` would report storage of a session nothing holds, and the
/// account would keep paying for it. Removed through Amazon EBS's own writer, so nothing of the
/// volume is left behind for a describe to find.
pub fn release_capacity_provider_session_volume<Eng: Send + Sync + 'static>(
    engine: &Eng,
    volume_id: &str,
) -> bool {
    let Some(state) = ec2::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    store.remove_volume(volume_id).is_some()
}

/// The part of a capacity provider's `ec2Configuration` a launch reads, copied out from under
/// this service's own lock so Amazon EC2's store is taken on its own.
#[derive(Debug, Clone)]
struct SessionPlacement {
    /// "The subnets for the capacity provider" (`VpcConfiguration$subnets`).
    subnets: Vec<String>,
    /// "The security groups for the capacity provider" (`VpcConfiguration$securityGroups`).
    security_groups: Vec<String>,
    /// "The allowed instance types" (`InstanceRequirements$allowedInstanceTypes`).
    allowed_instance_types: Vec<String>,
}
