// SPDX-License-Identifier: CC0-1.0

//! The capacity an Amazon EC2 instance LAUNCHED INTO A CLUSTER gives that cluster: the
//! registration the container agent running on the instance makes for it.
//!
//! # The rule this module implements
//!
//! "The EC2 launch type runs your tasks on Amazon EC2 instances registered to your
//! cluster", and `RegisterContainerInstance` — "this action is only used by the Amazon ECS
//! agent, and it is not intended for use outside of the agent" — is how an instance becomes
//! one of them. The agent is not a client: it runs ON the instance, reads the cluster it is
//! to join from the configuration its platform keeps ([`AGENT_CONFIG_PATH`] on Linux), and
//! registers itself once the instance is up. That configuration is what the instance's own
//! user-data program writes, in the documented form for the platform the launch booted — the
//! agent's `ECS_CLUSTER` variable, which the documented way of joining a cluster appends to
//! the file, and on Windows the `-Cluster` parameter of the agent's own initialisation cmdlet
//! ([`windows_configured_cluster`]) — and Amazon EC2 RUNS that program in the instance's guest
//! when it comes up, so the file on the machine's storage is what this module reads
//! ([`joined_cluster`]), whatever the document the launch carried did to write it.
//!
//! So: an instance of the account whose user data configures the agent with a cluster of the
//! account is a registered container instance of that cluster, from the instant the LAUNCH
//! created that machine ([`machine_up_at`]) — the agent comes up WITH the guest it runs in, so a
//! machine Amazon EC2 is still bringing up is already capacity its cluster reports and nothing of
//! Amazon ECS's own is waited for after that bring-up ([`reached_state`]). It stops being
//! capacity when the instance is no longer there to run anything: a stopped instance runs no
//! agent (so its registration reports no connected agent, and nothing is placed on it), and a
//! terminated instance's registration is deregistered, which is the `INACTIVE` status a
//! deregistration leaves ("the instance then transitions to an `INACTIVE` status").
//!
//! TWO things can name the cluster a machine reports into, and the agent's own configuration is
//! only the first. The second is the CAPACITY PROVIDER: a provider is the binding onto one Auto
//! Scaling group (`AutoScalingGroupProvider$autoScalingGroupArn`), associating it with a cluster
//! is what states which cluster the capacity that group runs belongs to
//! (`CapacityProviderStrategyItem`: "capacity providers that are already associated with a
//! cluster"), and `ContainerInstance$capacityProviderName` is that same association read off the
//! registration. So a machine an associated provider's group launched is capacity of that
//! provider's cluster wherever its own launch does not put it in one of the account's
//! ([`provided_cluster`]) — the launch configured no cluster, or configured one this account
//! holds no active cluster for in the machine's Region. A machine NO such group launched is its
//! own configuration's to place, so one configured for a cluster the account does not hold
//! registers nowhere, exactly as its agent would be refused.
//!
//! The registration is owed by the CLOCK and not by any call: the agent registers on its
//! own, with no client request between the launch and the cluster reporting the capacity, so
//! the pass that materialises it ([`settle_ec2_capacity`]) is run by the operations that
//! REPORT or USE that capacity and by the clock pump — each of them materialising only what
//! was already due at the instant it looks, so two reads at one instant answer identically.
//!
//! What is NOT read here is the image the instance boots: the agent ships in the
//! ECS-optimized AMI, but which AMI id that is per Region is not a fact this emulator
//! publishes, whereas the cluster in an instance's user data is a fact the launch itself
//! carried.
//!
//! What IS read, beside the cluster, is WHOSE call the registration is: the agent makes it with
//! the credentials of the instance profile its machine runs as, so a host whose role may not
//! perform `ecs:RegisterContainerInstance` on that cluster is refused and never becomes capacity
//! ([`super::instance_registration_authorization`]).
//!
//! LOCK ORDER: no two store locks are ever held at once — each is RELEASED before the next is
//! taken, which is what keeps a lock cycle between the stores unreachable, the same contract
//! [`super::evaluate_image_pulls`] has. The pass takes them in the order it needs them: the
//! Amazon EC2 store's for what the account's instances say, that store's again for what is
//! published about the agent each of them runs ([`reported_agent_versions`]), then this
//! service's for the cluster an associated provider's group names
//! ([`provided_capacity_clusters`]), then IAM's for whose call each registration is, then this
//! service's again for the write.

use super::*;

use ::service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state as auto_scaling;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

/// The agent variable an instance's user data names its cluster with: `ECS_CLUSTER`, the
/// variable the agent's configuration file carries ("echo ECS_CLUSTER=<cluster> >>
/// /etc/ecs/ecs.config", the documented way to launch an instance into a cluster).
pub const AGENT_CLUSTER_VARIABLE: &str = "ECS_CLUSTER";

/// The agent variable the same configuration file names the memory the agent KEEPS BACK with:
/// `ECS_RESERVED_MEMORY`, "the amount of memory, in MiB, to remove from the pool that is
/// allocated to your tasks" (the container agent's configuration, Amazon ECS Developer Guide).
///
/// What the agent removes from that pool it never registers: `registeredResources` is "the
/// amount of each resource that was AVAILABLE on the container instance when the container
/// agent registered it", so the memory a host registers is the machine's less what its agent
/// withholds ([`reserved_memory_mib`]).
pub const AGENT_RESERVED_MEMORY_VARIABLE: &str = "ECS_RESERVED_MEMORY";

/// How long after the machine under a container instance stops running the agent's
/// CONNECTION to Amazon ECS times out, which is when the registration stops reporting the
/// agent connected.
///
/// EMULATOR-CHOSEN — AWS publishes no duration for the agent's connection timeout — and
/// deliberately non-zero: the connection is the agent's own, so a caller that reads the
/// registration straight after stopping the instance still sees the agent connected, exactly
/// as the real service reports it until the connection it holds times out.
pub const AGENT_CONNECTION_TIMEOUT: Duration = Duration::from_secs(3);

/// The ports the agent reports as already in use on the instance it registers, in the order
/// its own configuration lists them.
///
/// `PortMapping$hostPort` names them: "the default reserved ports are 22 for SSH, the Docker
/// ports 2375 and 2376, and the Amazon ECS container agent ports 51678-51680" — the agent's
/// own `ECS_RESERVED_PORTS` default, which is why a mapping may not name one of them (such a
/// port is not free on any host the agent registered). The set is the agent's: SSH, the Docker
/// daemon's two ports, and the two ports the agent itself listens on out of the range above —
/// reported in the order the agent's configuration holds them, which is the order the
/// registration carries them in.
const AGENT_RESERVED_PORTS: [&str; 5] = ["22", "2376", "2375", "51678", "51679"];

/// The UDP ports it reports in use: none. The agent reserves its own ports over TCP, so the
/// resource it registers for the other protocol is an EMPTY set rather than no resource at all
/// — an agent reports both port resources it has ("the name of the resource, such as `CPU`,
/// `MEMORY`, `PORTS`, `PORTS_UDP`").
const AGENT_RESERVED_UDP_PORTS: [&str; 0] = [];

/// The CPU units one vCPU is: Amazon ECS expresses CPU in units of which "1024 CPU units
/// is the equivalent of 1 vCPU" (`TaskDefinition$cpu`).
const CPU_UNITS_PER_VCPU: i32 = 1024;

/// The built-in attribute naming the instance type the agent runs on.
pub const ATTRIBUTE_INSTANCE_TYPE: &str = "ecs.instance-type";

/// The built-in attribute naming the AMI the instance booted.
const ATTRIBUTE_AMI_ID: &str = "ecs.ami-id";

/// The built-in attribute naming the OPERATING SYSTEM the agent runs on, which is what a
/// placement constraint selecting hosts of one platform is written over (`ListAttributes`: "see
/// which container instances in a cluster are running a Linux AMI (`ecs.os-type=linux`)").
pub const ATTRIBUTE_OS_TYPE: &str = "ecs.os-type";

/// The two values that attribute carries, as the Amazon ECS Developer Guide spells them
/// ("Amazon ECS container agent configuration": `ecs.os-type` is `linux` or `windows`) — the
/// same two the `OSFamily` of a revision's `runtimePlatform` is read in.
pub const OS_TYPE_LINUX: &str = "linux";
pub const OS_TYPE_WINDOWS: &str = "windows";

/// What ONE running instance's agent reports when it registers the instance.
#[derive(Debug, Clone)]
struct AgentRegistration {
    /// The instance the agent runs on: "For Amazon EC2 instances, this value is the Amazon
    /// EC2 instance ID" (`ContainerInstance$ec2InstanceId`).
    ec2_instance_id: String,
    /// The cluster the agent on this machine checks into: the one the instance's user data
    /// configured it with, and — for a machine whose launch configured none — the cluster the
    /// capacity provider binding the machine's Auto Scaling group is associated with
    /// ([`provided_cluster`]). `None` while neither has named one, which is a machine that is
    /// capacity of no cluster and registers nowhere.
    cluster_name: Option<String>,
    /// The Auto Scaling group the machine belongs to, as Amazon EC2 holds it on the instance:
    /// the group tags every instance it launches with its own name
    /// ([`auto_scaling_group_of`]). `None` for a machine no group launched.
    auto_scaling_group_name: Option<String>,
    /// The instance profile the machine RUNS AS, as Amazon EC2 holds the association: the
    /// credentials the agent on it makes the registration with, and therefore what the IAM
    /// decision about that registration is taken on
    /// ([`super::instance_registration_authorization`]). `None` for a machine running as no
    /// profile at all, which is a machine nothing can be shown about.
    instance_profile_arn: Option<String>,
    /// The private IPv4 address of the machine, as Amazon EC2 holds it — the address a task
    /// of this instance that shares its network is reached at
    /// ([`ContainerInstanceRecord::private_ipv4_address`]).
    private_ipv4_address: Option<String>,
    /// The Region the instance runs in, read off its Availability Zone — the Region the
    /// container instance's own ARN is in.
    region: String,
    /// The instant the registration was DUE at, which is the instant it happened at: the
    /// pass that materialises it reports that instant rather than its own.
    registered_at: SystemTime,
    /// `totalResources`, as the agent reports them for this instance type.
    resources: Vec<Resource>,
    /// The image the machine BOOTED, which is what the agent facts it reports are published
    /// about. `None` for a machine whose record names none, which reports the release this
    /// emulator recommends.
    image_id: Option<String>,
    /// What the agent reports about ITSELF and the Docker daemon beside it: the release the
    /// image this machine booted ships ([`super::published_agent_catalog`]). `None` where
    /// nothing is published about the agent of such a host, which leaves the instance with no
    /// version recorded at all.
    ///
    /// Resolved AFTER the instances have been read ([`reported_agent_versions`]), because the
    /// publication it comes out of is read once per publication rather than once per pass.
    version_info: Option<VersionInfo>,
    /// The built-in attributes the agent reports about the instance it runs on.
    attributes: Vec<Attribute>,
}

/// An instance this account holds that is NOT running, and so is not capacity: the value is
/// `true` for one that is terminating or terminated, which never comes back.
type DepartedInstances = HashMap<String, bool>;

/// Materialise every container-instance registration the account's Amazon EC2 instances
/// owe, as of `now`, and take the registration back off the instances that are no longer
/// capacity.
///
/// Safe to call from a REPORTING operation: it applies only what the clock had already made
/// due at `now` — the agent on an instance whose machine has come up registered it then
/// ([`machine_up_at`]), whether or not anybody called — and
/// nothing it does depends on the request that happens to be in flight.
///
/// Called with NO guard of this service's store held (see the module's LOCK ORDER note). An
/// engine carrying no Amazon EC2 store holds no instances, so nothing is owed.
pub fn settle_ec2_capacity<Eng: Send + Sync + 'static>(engine: &Eng, now: SystemTime) {
    let Some(ec2_state) = ec2::service_state(engine) else {
        return;
    };
    // Under the Amazon EC2 store's lock alone, and in one pass: every instance of the
    // account is read once however many clusters they join, and only owned values leave it.
    let (registrations, departed) = {
        let store = ec2_state.lock();
        read_launched_capacity(&store, now)
    };
    if registrations.is_empty() && departed.is_empty() {
        return;
    }
    // What each reporting agent says about ITSELF, read out of the publication the Amazon EC2
    // service renders about its images — once per publication rather than once per pass
    // ([`reported_agent_versions`]). Taken with the Amazon EC2 store's lock released and this
    // store's not yet held, like every other step of this pass.
    let registrations = reported_agent_versions(engine, registrations);
    // Which cluster a machine whose launch configured the agent with none is capacity of is this
    // store's own fact — the capacity provider binding its group, and the cluster that provider
    // is associated with ([`provided_capacity_clusters`]) — so it is resolved before the
    // registration can be judged or written. Read under this store's lock alone, with the
    // Amazon EC2 store's already released.
    let registrations = provided_capacity_clusters(engine, registrations);
    // The registration is an Amazon ECS call the agent makes AS the role its machine runs as, so
    // a host whose role the account's IAM shows may not make it never becomes capacity
    // ([`authorized_registrations`]). Decided under the IAM store's lock alone, with neither of
    // the other two held.
    let registrations = authorized_registrations(engine, registrations);
    let Some(state) = service_state(engine) else {
        return;
    };
    let mut guard = state.lock();
    apply_departures(&mut guard, &departed, now);
    apply_registrations(&mut guard, &registrations, now);
}

/// The registrations of `registrations` the account's IAM does not withhold: the ones whose host
/// runs as a role that may perform `ecs:RegisterContainerInstance` on the cluster the agent
/// registers into, plus every one this emulator can show nothing about
/// ([`super::instance_registration_authorization`]).
///
/// The IAM store's lock is taken ONCE however many hosts are reporting in, and nothing of it
/// leaves this function.
fn authorized_registrations<Eng: Send + Sync + 'static>(
    engine: &Eng,
    mut registrations: Vec<AgentRegistration>,
) -> Vec<AgentRegistration> {
    let Some(iam_state) =
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(engine)
    else {
        return registrations;
    };
    let store = iam_state.lock();
    registrations.retain(|registration| {
        let Some(cluster_name) = registration.cluster_name.as_deref() else {
            // A registration that still names no cluster addresses nothing for IAM to judge;
            // the write is what drops it ([`apply_registrations`]).
            return true;
        };
        registration
            .instance_profile_arn
            .as_deref()
            .is_none_or(|profile_arn| {
                !registration_withheld(
                    &store,
                    profile_arn,
                    // The resource a registration is judged against: the cluster it addresses,
                    // in the Region the machine runs in.
                    &cluster_arn(&registration.region, cluster_name),
                )
            })
    });
    registrations
}

/// The registrations of `registrations` that name a cluster the account HOLDS, with the ones
/// whose launch named none — or named one this account holds no active cluster for in the
/// machine's Region — resolved against the capacity provider their machine's Auto Scaling group
/// is bound by ([`provided_cluster`]).
///
/// A machine that is capacity of no cluster at all — one no provider's group launched, or one
/// whose provider is associated with no cluster of its Region — reports in nowhere, so a
/// registration left naming nothing this account holds is carried on unchanged and dropped by
/// the write that cannot resolve it ([`apply_registrations`]).
///
/// LOCK ORDER: takes THIS store's lock and holds no other while it does, and hands back owned
/// values — the same contract every cross-store step of this pass has (see the module's note).
/// An engine carrying no store of this service holds no provider to resolve against.
fn provided_capacity_clusters<Eng: Send + Sync + 'static>(
    engine: &Eng,
    mut registrations: Vec<AgentRegistration>,
) -> Vec<AgentRegistration> {
    if !registrations
        .iter()
        .any(|registration| registration.auto_scaling_group_name.is_some())
    {
        return registrations;
    }
    if let Some(state) = service_state(engine) {
        let store = state.lock();
        for registration in &mut registrations {
            // The agent's own configuration stands wherever it names a cluster this account
            // holds in the machine's Region: that is the cluster it checks into, and nothing of
            // the group it came up in overrules it.
            if registration
                .cluster_name
                .as_deref()
                .is_some_and(|named| store.has_active_cluster(&registration.region, named))
            {
                continue;
            }
            let Some(group_name) = registration.auto_scaling_group_name.as_deref() else {
                continue;
            };
            if let Some(provided) = provided_cluster(&store, &registration.region, group_name) {
                registration.cluster_name = Some(provided);
            }
        }
    }
    registrations.retain(|registration| registration.cluster_name.is_some());
    registrations
}

/// The cluster an instance of the Auto Scaling group `group_name` is capacity OF: the cluster
/// the capacity provider that binds that group is ASSOCIATED WITH, in `region`.
///
/// `CapacityProviderStrategyItem` is about "capacity providers that are already associated with
/// a cluster", and `AutoScalingGroupProvider` is the binding onto the group that runs that
/// capacity: creating the provider is what makes the group Amazon ECS's to manage
/// ([`MANAGED_GROUP_TAG_KEY`]), and associating the provider with a cluster is what states
/// WHICH cluster the capacity it holds belongs to. So a machine that group launched is capacity
/// of that cluster wherever its own launch does not put it in one of the account's — the launch
/// configured the agent with no cluster, or with one this account holds none of in the
/// machine's Region — which is the registration this resolves. A launch that named a cluster of
/// the account is not resolved here at all: the agent checks into the cluster its own
/// configuration names.
///
/// `None` for a group no live provider binds ([`capacity_provider_of_group`]) and for a
/// provider no cluster of the Region has associated, since neither names a cluster the machine
/// could be capacity of. A provider associated with more than one cluster of the Region is read
/// by name order, so two passes answer identically.
fn provided_cluster(
    store: &ComAmazonawsEcsAmazonec2containerservicev20141113State,
    region: &str,
    group_name: &str,
) -> Option<String> {
    let provider = capacity_provider_of_group(store, group_name)?;
    store
        .clusters_of_region(region)
        .filter(|cluster| cluster.status != CLUSTER_INACTIVE)
        .filter(|cluster| cluster.capacity_providers.contains(&provider))
        .min_by(|left, right| left.name.cmp(&right.name))
        .map(|cluster| cluster.name.clone())
}

/// The registrations of `registrations` with what each reporting agent says about ITSELF filled
/// in: the container-agent and runtime releases published about the image its machine booted
/// ([`super::published_agent_catalog`]).
///
/// The publication those facts come out of is rendered from the WHOLE published image catalogue
/// of the Amazon EC2 service, so it is read ONCE PER PUBLICATION rather than once per pass
/// ([`super::memoised_agent_catalog`]): this pass runs on every reporting call of this service
/// and on every wake-up of its clock, and re-rendering that catalogue each time would make each
/// of those cost a walk of another service's whole catalogue — and hold that service's lock for
/// it, so its own callers would queue behind this service's clock. Nothing of WHAT is reported
/// changes with it: the same publication yields the same facts whether it was just read or read
/// for an earlier pass, and a publication that has changed has a fingerprint of its own.
///
/// A pass with no registration to report reads nothing at all, which is every account holding no
/// running instance that joins a cluster.
///
/// LOCK ORDER: takes the Amazon EC2 store's lock and holds no other while it does, and hands back
/// owned values — the same contract every cross-store step of this pass has (see the module's
/// note).
fn reported_agent_versions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    mut registrations: Vec<AgentRegistration>,
) -> Vec<AgentRegistration> {
    if registrations.is_empty() {
        return registrations;
    }
    let Some(ec2_state) = ec2::service_state(engine) else {
        return registrations;
    };
    let agents = {
        let store = ec2_state.lock();
        let fingerprint = agent_publication_fingerprint(&store);
        super::memoised_agent_catalog(fingerprint, || {
            store.public_ssm_parameter_values(::engine::emulator_account_id())
        })
    };
    for registration in &mut registrations {
        registration.version_info = agents.reported_version_info(registration.image_id.as_deref());
    }
    registrations
}

/// A key for the PUBLICATION the agent catalogue is read from: a hash of the members of the
/// Amazon EC2 image catalogue that publication is rendered from.
///
/// What the publication resolves to is rendered from the images this account can see — the
/// parameter name each one is published under, the id, name and creation date it publishes, and
/// whether it is still an image the account resolves at all — so a catalogue read under this key
/// answers for exactly that publication: an image registered, deregistered or republished since
/// gives a different key, and the catalogue is read again for it
/// ([`super::AgentCatalogMemo`]). It is a key and nothing else: no value of it is ever reported.
///
/// Cheap by design — a walk of the catalogue's own members, with nothing rendered and nothing
/// allocated — which is the whole point of reading it instead of the publication itself.
fn agent_publication_fingerprint(
    store: &::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State,
) -> u64 {
    use ::std::hash::{Hash as _, Hasher as _};

    let mut hasher = ::std::collections::hash_map::DefaultHasher::new();
    for (held_under, image) in &store.images {
        // Only an image a public parameter resolves to is part of the publication; every other
        // image of the account leaves it untouched.
        let Some(parameter) = image.public_ssm_parameter_name.as_deref() else {
            continue;
        };
        held_under.hash(&mut hasher);
        parameter.hash(&mut hasher);
        image.image_id.hash(&mut hasher);
        image.name.hash(&mut hasher);
        image.creation_date.hash(&mut hasher);
        image.state.hash(&mut hasher);
        image.public.hash(&mut hasher);
        image.owner_id.hash(&mut hasher);
    }
    hasher.finish()
}

/// Read what the account's instances say about the clusters' capacity: the registrations
/// the agents on the RUNNING ones have made, and the instances that are no longer running.
///
/// A RUNNING instance reports in where its launch configured the agent, and — for a launch that
/// configured no cluster — where the capacity provider binding its Auto Scaling group says it
/// is capacity ([`provided_capacity_clusters`], which resolves that half against this service's
/// own store). An instance that names no cluster and belongs to no group is not one the agent
/// joins anywhere, and one whose registration is not due yet is not capacity yet — neither is
/// reported.
fn read_launched_capacity(
    store: &::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State,
    now: SystemTime,
) -> (Vec<AgentRegistration>, DepartedInstances) {
    let mut registrations = Vec::new();
    let mut departed = DepartedInstances::new();
    for instance in store.instances.values() {
        match reached_state(instance) {
            ReachedState::Running => {
                // A zone's name is its Region's with a letter appended, and the service
                // that owns zones is the one that reads it that way
                // ([`ec2::region_of_zone_name`]), so this is its reading rather than a
                // second one. Read before the cluster, which an ARN-form reference resolves
                // against this Region.
                let region = ec2::region_of_zone_name(&instance.placement_az).to_string();
                let cluster_name = joined_cluster(store, instance, &region);
                // Which group brought the machine up, which is the other thing that can name
                // the cluster it is capacity of ([`provided_cluster`]): a machine whose launch
                // configured no cluster and that belongs to no group reports in nowhere, so it
                // is left out here rather than carried through the pass.
                let auto_scaling_group_name = auto_scaling_group_of(instance);
                if cluster_name.is_none() && auto_scaling_group_name.is_none() {
                    continue;
                }
                let registered_at = machine_up_at(instance);
                if registered_at > now {
                    continue;
                }
                registrations.push(AgentRegistration {
                    ec2_instance_id: instance.instance_id.clone(),
                    cluster_name,
                    auto_scaling_group_name,
                    // Which profile the machine runs as is Amazon EC2's own record of the
                    // association, read here beside the rest of the instance so this store's
                    // lock is taken once for it.
                    instance_profile_arn: store
                        .iam_instance_profile_of_instance(&instance.instance_id)
                        .and_then(|profile| profile.arn),
                    private_ipv4_address: (!instance.private_ip.is_empty())
                        .then(|| instance.private_ip.clone()),
                    region,
                    registered_at,
                    resources: reported_resources(store, instance),
                    attributes: reported_attributes(store, instance),
                    image_id: instance.image_id.clone(),
                    // Filled in once the instances have been read, out of the publication read
                    // once per publication ([`reported_agent_versions`]).
                    version_info: None,
                });
            }
            ReachedState::Stopped => {
                departed.insert(instance.instance_id.clone(), false);
            }
            ReachedState::Gone => {
                departed.insert(instance.instance_id.clone(), true);
            }
        }
    }
    (registrations, departed)
}

/// Where one instance has got to, as far as the agent on it is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReachedState {
    /// Up, or on its way up, so the agent that registers it is up or coming up with it.
    Running,
    /// Stopping, or stopped, so no agent of it runs.
    Stopped,
    /// Terminating or terminated: the instance is gone for good.
    Gone,
}

/// The state `instance` has REACHED as of this instant: the state it is recorded in, or the
/// one the clock has already moved it to.
///
/// The Amazon EC2 service materialises an instance's own state moves on its own clock, and
/// a move whose instant has passed happened then whether or not anybody called that service
/// — so an instance whose move to `running` is due is running, which is what its agent sees
/// from inside the instance. Nothing is written here: the other service's records are read,
/// never changed.
///
/// A machine Amazon EC2 is still BRINGING UP is read the same way as one that is up: the
/// container agent is part of the guest, so it comes up with the machine and registers it as
/// that machine is created rather than at the end of a bring-up Amazon ECS would then add a step
/// of its own after ([`machine_up_at`]). A client that reads the cluster straight after its
/// launch therefore finds the host, and one that waited for Amazon EC2 to report the machine
/// `running` finds it too — the capacity is never behind the machine. A `stopping` or `stopped`
/// machine is the other direction and runs no agent at all; the asymmetry is the agent's own:
/// coming up is a machine whose agent is on its way in, while stopping is one whose agent is
/// already gone, and a task placed on a machine that is coming up waits out its own launch
/// ([`TRANSITION_SPAN`] per step) before anything of it runs, which is the same wait the
/// bring-up is.
///
/// That instant is read off the MONOTONIC clock rather than off the `now` the pass was asked
/// about: the due instant Amazon EC2 records for an instance's own move is a
/// [`::std::time::Instant`] ([`ec2::PendingTransition`]), which no `SystemTime` can be
/// turned into — so this is the only clock the comparison can be made against.
fn reached_state(
    instance: &::service_com_amazonaws_ec2_amazonec2::state::InstanceRecord,
) -> ReachedState {
    let due = ::std::time::Instant::now();
    let state = instance
        .pending_transition
        .as_ref()
        .filter(|pending| due >= pending.due_at)
        .map_or(instance.state, |pending| pending.to);
    match state {
        ec2::InstanceStateName::Running | ec2::InstanceStateName::Pending => ReachedState::Running,
        ec2::InstanceStateName::ShuttingDown | ec2::InstanceStateName::Terminated => {
            ReachedState::Gone
        }
        _ => ReachedState::Stopped,
    }
}

/// The instant the MACHINE under `instance` came up, which is the instant the agent on it
/// registered it.
///
/// The agent is part of the guest: it comes up WITH the machine, so the registration is owed
/// from the instant the launch created that machine and never from a span Amazon ECS measures
/// from the launch on top of Amazon EC2's own bring-up. That instant is Amazon EC2's own fact,
/// so it is read off the instance's own record: the guest's FIRST boot once that boot has
/// happened, and otherwise the launch that created the machine — the instant it was stamped
/// with, so two reads answer identically.
///
/// What a caller waits out between a launch and the capacity is therefore nothing of this
/// service's: a cluster read straight after a launch already reports the host, a machine another
/// service of this emulator brought up INSIDE the call that asked for it — an Auto Scaling
/// group's member, which that group holds in service by the time its capacity change answers
/// ([`auto_scaling::LAUNCH_TRANSITION`]) — is capacity from that instant, and a client chaining
/// the steps of a capacity-provider flow never waits once more for a span of Amazon ECS's own
/// after each machine.
///
/// A running machine whose record holds no boot — a guest rebooted past the boots Amazon EC2
/// retains — is up either way, and its launch is the earliest instant it can have come up at.
fn machine_up_at(
    instance: &::service_com_amazonaws_ec2_amazonec2::state::InstanceRecord,
) -> SystemTime {
    instance
        .boots
        .first()
        .map(|boot| boot.booted_at)
        .unwrap_or(instance.launch_time)
}

/// The file the container agent reads its configuration out of ON the instance it runs on:
/// `/etc/ecs/ecs.config`, the file the documented way of joining a cluster appends the
/// [`AGENT_CLUSTER_VARIABLE`] assignment to ("echo ECS_CLUSTER=<cluster> >>
/// /etc/ecs/ecs.config").
pub const AGENT_CONFIG_PATH: &str = "/etc/ecs/ecs.config";

/// The cluster the agent on `instance` is configured with, or `None` when nothing on the
/// instance configures one — which is every instance that was not launched into a cluster.
///
/// The agent reads ITS OWN CONFIGURATION FILE on the machine it runs on
/// ([`AGENT_CONFIG_PATH`]), so that file is what this reads too: the one the instance's own
/// user-data program WROTE, whatever that program did to write it. Amazon EC2 runs that
/// program in the instance's guest when it comes up and keeps the storage it left behind, so
/// a launch that appends the assignment with a shell line, writes the file from a heredoc or
/// assembles it from values of its own all leave the same file, read the same way.
///
/// Before that file exists — an instance whose guest has not come up yet, or one whose user
/// data Amazon EC2 runs nothing for — the cluster is the one the LAUNCH configured
/// ([`launched_cluster`]): the document the user data carries is read for it rather than the
/// machine's storage.
///
/// What the configuration carries is a cluster REFERENCE, not a name: the agent passes the
/// value straight through as `RegisterContainerInstanceRequest$cluster`, "the short name or
/// full Amazon Resource Name (ARN) of the cluster to register your container instance with"
/// — so it is resolved to the cluster it names exactly as that member is
/// ([`cluster_name_from_reference`]), and either form of the reference joins the same
/// cluster.
///
/// An ARN is a WHOLE identifier, so the rest of its segments are weighed before it is
/// reduced to a name, exactly as they are for the reference a request supplies
/// ([`names_another_region`], [`names_another_account`]): the agent reaches the endpoint of
/// its OWN Region with its own account's credentials, and such an endpoint resolves no other
/// Region's and no other account's cluster — so an agent configured with one registers
/// nowhere rather than into the same-named cluster of the Region the machine happens to be
/// in.
fn joined_cluster(
    store: &::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State,
    instance: &::service_com_amazonaws_ec2_amazonec2::state::InstanceRecord,
    region: &str,
) -> Option<String> {
    let reference = agent_setting(store, instance, AGENT_CLUSTER_VARIABLE)?;
    if names_another_region(&reference, region) || names_another_account(&reference) {
        return None;
    }
    Some(cluster_name_from_reference(Some(&reference)))
}

/// The value the agent on `instance` is configured with for `variable`, or `None` when nothing
/// on the instance configures it.
///
/// ONE reading for every setting the agent's configuration carries — the cluster it joins
/// ([`AGENT_CLUSTER_VARIABLE`]) and the memory it withholds
/// ([`AGENT_RESERVED_MEMORY_VARIABLE`]) — so a launch configures either of them the same ways:
/// the agent's own configuration file on the machine's storage first ([`AGENT_CONFIG_PATH`],
/// which is what the guest's user-data program wrote), and, for a setting that file does not
/// carry, the document the LAUNCH carried ([`launched_value`]) — the only word on the agent's
/// configuration before the guest has come up, and the word on a setting the guest's program
/// never wrote into the file.
fn agent_setting(
    store: &::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State,
    instance: &::service_com_amazonaws_ec2_amazonec2::state::InstanceRecord,
    variable: &str,
) -> Option<String> {
    store
        .read_in_instance_guest(&instance.instance_id, AGENT_CONFIG_PATH)
        .as_deref()
        .and_then(|configuration| assigned_value_in(configuration, variable))
        .or_else(|| launched_value(instance.user_data.as_deref(), variable))
}

/// The MiB of memory the agent on `instance` KEEPS BACK from the pool it registers, which is
/// zero for a machine whose configuration names none — the agent's own default — and for one
/// naming a value that is not a number of MiB at all.
///
/// "The amount of memory, in MiB, to remove from the pool that is allocated to your tasks"
/// ([`AGENT_RESERVED_MEMORY_VARIABLE`]): a negative value removes nothing, since the pool is
/// what the machine HAS and no setting adds memory to a host.
fn reserved_memory_mib(
    store: &::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State,
    instance: &::service_com_amazonaws_ec2_amazonec2::state::InstanceRecord,
) -> i64 {
    agent_setting(store, instance, AGENT_RESERVED_MEMORY_VARIABLE)
        .and_then(|reserved| reserved.parse::<i64>().ok())
        .unwrap_or_default()
        .max(0)
}

/// The Auto Scaling group the machine belongs to, read off the instance's own Amazon EC2
/// record: Amazon EC2 Auto Scaling tags every instance it launches with the group's name
/// ([`auto_scaling::ec2_instances::GROUP_NAME_TAG`]), so the tag on the instance is that
/// service's own statement of which group brought the machine up.
///
/// `None` for a machine carrying no such tag, which is every instance a caller launched
/// itself — one that belongs to no group, and so to no capacity provider.
fn auto_scaling_group_of(
    instance: &::service_com_amazonaws_ec2_amazonec2::state::InstanceRecord,
) -> Option<String> {
    instance
        .tags
        .get(auto_scaling::ec2_instances::GROUP_NAME_TAG)
        .filter(|name| !name.is_empty())
        .cloned()
}

/// The value the user data a launch carried configures `variable` with, or `None` when it
/// configures none.
///
/// Read through Amazon EC2's OWN reading of user data
/// ([`::service_com_amazonaws_ec2_amazonec2::state::guest_program`]), which is what decides
/// what the instance's guest does with the document: that reading decompresses user data that
/// arrived compressed, unpacks an archive of documents and resolves a cloud-config module, so
/// a launch that configures the agent through any of those forms names its setting here as
/// plainly as one carrying a shell script does. What is read of the program is what WRITES
/// the agent's configuration — the files it puts at [`AGENT_CONFIG_PATH`], then the commands
/// it runs — and, for user data that gives the guest no program at all, the document's own
/// text ([`configured_value`]), since a file of `NAME=value` lines configures the agent
/// without running anything.
///
/// The CLUSTER is the one setting a launch can also name in another documented form: a Windows
/// launch configures the agent by invoking its initialisation cmdlet with the cluster as a
/// parameter rather than by assigning a variable ([`windows_configured_cluster`]), so that form
/// is read for that setting — the setting is the same one, named the documented way for the
/// platform the launch booted.
fn launched_value(user_data: Option<&str>, variable: &str) -> Option<String> {
    let program = ::service_com_amazonaws_ec2_amazonec2::state::guest_program(user_data);
    program
        .written_files
        .iter()
        .rev()
        .filter(|file| names_agent_config(&file.path))
        .find_map(|file| assigned_value_in(&file.content, variable))
        .or_else(|| {
            program
                .commands_for_boot(1)
                .iter()
                .rev()
                .find_map(|command| assigned_value_in(command, variable))
        })
        .or_else(|| configured_value(user_data, variable))
        // And the WINDOWS form of the same configuration, which names the cluster as a
        // parameter of the agent's own initialisation rather than as a variable
        // ([`windows_configured_cluster`]).
        .or_else(|| {
            (variable == AGENT_CLUSTER_VARIABLE)
                .then(|| windows_configured_cluster(user_data))
                .flatten()
        })
}

/// The cmdlet the documented WINDOWS launch initialises the container agent with, as the Amazon
/// ECS Developer Guide spells it ("Launching an Amazon ECS Windows container instance": the
/// instance's user data imports `ECSTools` and calls `Initialize-ECSAgent -Cluster <cluster>
/// -EnableTaskIAMRole").
const INITIALIZE_AGENT_CMDLET: &str = "initialize-ecsagent";

/// The parameter that invocation names the cluster with, in the same spelling.
const INITIALIZE_AGENT_CLUSTER_PARAMETER: &str = "-cluster";

/// The cluster a WINDOWS launch configures the agent with, or `None` when its user data
/// configures none.
///
/// A Windows container instance joins its cluster the way that platform documents: the launch's
/// user data runs the agent's own initialisation cmdlet and names the cluster as a PARAMETER of
/// it ([`INITIALIZE_AGENT_CMDLET`]), rather than appending the agent's configuration variable to
/// a file as a Linux launch does — so a launch configured the documented way for its platform
/// names its cluster either way. The LAST such invocation is the one in force, as the last
/// assignment of the variable is ([`assigned_value_in`]).
///
/// The invocation is read case-insensitively: PowerShell resolves a cmdlet and its parameters
/// without regard to case, so `initialize-ecsagent -cluster` names the same thing as
/// `Initialize-ECSAgent -Cluster`.
fn windows_configured_cluster(user_data: Option<&str>) -> Option<String> {
    let text = decoded_user_data(user_data?);
    text.lines()
        .rev()
        .find_map(initialize_ecs_agent_cluster)
}

/// The cluster ONE line invoking that cmdlet names, or `None` for a line that invokes it with
/// no cluster — and for a line that does not invoke it at all.
///
/// The line is read as the WORDS PowerShell parses it into: the cmdlet and the parameter are
/// matched as whole words, so a line that merely mentions the cmdlet's name inside another word
/// invokes nothing, and a parameter whose name only begins the same way (`-ClusterName`) names
/// no cluster. The value is the word after the parameter, with either quoting form stripped,
/// exactly as a configuration variable's value is ([`assigned_value`]); a parameter followed by
/// another parameter names nothing.
fn initialize_ecs_agent_cluster(line: &str) -> Option<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let lowered = |word: &str| word.to_ascii_lowercase();
    if !words
        .iter()
        .any(|word| lowered(word) == INITIALIZE_AGENT_CMDLET)
    {
        return None;
    }
    let at = words
        .iter()
        .position(|word| lowered(word) == INITIALIZE_AGENT_CLUSTER_PARAMETER)?;
    let named = words
        .get(at + 1)?
        .trim_matches(|value| value == '"' || value == '\'');
    (!named.is_empty() && !named.starts_with('-')).then(|| named.to_string())
}

/// Whether `path` names the agent's configuration file ([`AGENT_CONFIG_PATH`]), resolved the
/// way the tree a guest program runs in resolves a path, so the file a document names and the
/// file the agent reads are one file however the document spelled it.
fn names_agent_config(path: &str) -> bool {
    ::service_common::posix_shell_volume::resolved_path(path).as_deref() == Some(AGENT_CONFIG_PATH)
}

/// The value `text` assigns `variable`, reading it as the agent reads its configuration: lines
/// of `NAME=value`, of which the LAST assignment of that variable is the one in force — a line
/// appended after another is what the file ends up saying.
fn assigned_value_in(text: &str, variable: &str) -> Option<String> {
    text.lines()
        .rev()
        .find_map(|line| assigned_value(line, variable))
}

/// The value the agent on an instance with this `user_data` is configured with for `variable`,
/// or `None` when the user data configures none — which is every instance whose launch
/// configured nothing about the agent.
///
/// The value is the one the LAST assignment of that variable in the user data names: the
/// configuration is a file of `NAME=value` lines the agent reads, and a line appended after
/// another is the one in force.
fn configured_value(user_data: Option<&str>, variable: &str) -> Option<String> {
    let raw = user_data?;
    let text = decoded_user_data(raw);
    assigned_value_in(&text, variable)
}

/// The user data as the INSTANCE sees it: "user data must be base64-encoded"
/// (`RunInstancesRequest$UserData`), so the stored text is decoded here. Text that is not
/// base64 of valid UTF-8 is read as it stands, because that is what an instance launched
/// with plain text carries.
fn decoded_user_data(raw: &str) -> String {
    use ::base64::Engine as _;

    let packed: String = raw.chars().filter(|value| !value.is_whitespace()).collect();
    match ::base64::engine::general_purpose::STANDARD.decode(packed.as_bytes()) {
        Ok(bytes) => String::from_utf8(bytes).unwrap_or_else(|_| raw.to_string()),
        Err(_) => raw.to_string(),
    }
}

/// The value ONE line of the agent's configuration assigns `variable`, or `None` when it
/// assigns it nothing.
///
/// The variable has to stand on its own — a longer name that merely ENDS in it assigns
/// something else — and the value ends where the line's next space does, so the shell line
/// that appends the assignment to the configuration file ("echo ECS_CLUSTER=<cluster> >>
/// /etc/ecs/ecs.config") names the same value as the bare assignment. Either quoting form
/// is stripped: a quoted value is the value, not the quotes.
fn assigned_value(line: &str, variable: &str) -> Option<String> {
    let start = line.find(variable)?;
    if line[..start]
        .chars()
        .next_back()
        .is_some_and(|value| value.is_ascii_alphanumeric() || value == '_')
    {
        return None;
    }
    let assignment = line[start + variable.len()..].trim_start();
    let value = assignment.strip_prefix('=')?.trim_start();
    let value = value
        .split_whitespace()
        .next()?
        .trim_matches(|value| value == '"' || value == '\'');
    (!value.is_empty()).then(|| value.to_string())
}

/// The resources the agent reports for the instance it registers — "the amount of each
/// resource that was available on the container instance when the container agent
/// registered it" (`ContainerInstance$registeredResources`).
///
/// The CPU and the memory are the instance TYPE's, as Amazon EC2 publishes them for it
/// (`::service_com_amazonaws_ec2_amazonec2::state::instance_type_record`), with the CPU
/// expressed in the units Amazon ECS counts it in ([`CPU_UNITS_PER_VCPU`]) and the memory LESS
/// what the agent's own configuration withholds from the pool ([`reserved_memory_mib`]), since
/// memory the agent removed from that pool was never available to a task; the ports are
/// the ones the agent itself holds ([`AGENT_RESERVED_PORTS`], and the empty UDP set beside
/// them). An instance type Amazon EC2
/// publishes no facts for contributes neither number: what it offers is not known, so none
/// is reported.
fn reported_resources(
    store: &::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State,
    instance: &::service_com_amazonaws_ec2_amazonec2::state::InstanceRecord,
) -> Vec<Resource> {
    let mut resources = Vec::new();
    if let Some(record) = ec2::instance_type_record(&instance.instance_type) {
        resources.push(Resource {
            name: Some(RESOURCE_CPU.to_string()),
            r#type: Some(RESOURCE_TYPE_INTEGER.to_string()),
            integer_value: record.default_vcpus.saturating_mul(CPU_UNITS_PER_VCPU),
            ..Resource::default()
        });
        let registered_memory_mib = record
            .memory_mib
            .saturating_sub(reserved_memory_mib(store, instance))
            .max(0);
        resources.push(Resource {
            name: Some(RESOURCE_MEMORY.to_string()),
            r#type: Some(RESOURCE_TYPE_INTEGER.to_string()),
            integer_value: i32::try_from(registered_memory_mib).unwrap_or(i32::MAX),
            ..Resource::default()
        });
    }
    resources.push(Resource {
        name: Some(RESOURCE_PORTS.to_string()),
        r#type: Some(RESOURCE_TYPE_STRING_SET.to_string()),
        string_set_value: Some(
            AGENT_RESERVED_PORTS
                .iter()
                .map(|port| (*port).to_string())
                .collect(),
        ),
        ..Resource::default()
    });
    resources.push(Resource {
        name: Some(RESOURCE_PORTS_UDP.to_string()),
        r#type: Some(RESOURCE_TYPE_STRING_SET.to_string()),
        string_set_value: Some(
            AGENT_RESERVED_UDP_PORTS
                .iter()
                .map(|port| (*port).to_string())
                .collect(),
        ),
        ..Resource::default()
    });
    resources
}

/// The attributes a registration of `instance` reports: the built-in ones the agent reads off
/// the machine it runs on — the instance type, the Availability Zone, the AMI it booted, its
/// processor architecture and the OPERATING SYSTEM it runs ([`ATTRIBUTE_OS_TYPE`]), each read off
/// the instance's own Amazon EC2 record, so a placement
/// constraint written over one is evaluated against what that service holds — and the
/// CAPABILITIES the agent publishes about itself beside them
/// ([`super::agent_capability_attributes`]).
fn reported_attributes(
    store: &::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State,
    instance: &::service_com_amazonaws_ec2_amazonec2::state::InstanceRecord,
) -> Vec<Attribute> {
    let mut attributes = vec![
        attribute(ATTRIBUTE_INSTANCE_TYPE, instance.instance_type.clone()),
        attribute(ATTRIBUTE_AVAILABILITY_ZONE, instance.placement_az.clone()),
        // Which OPERATING SYSTEM the machine runs, which is the image's own fact: Amazon EC2
        // publishes it as the platform of the image the instance booted
        // ([`reported_os_type`]).
        attribute(
            ATTRIBUTE_OS_TYPE,
            reported_os_type(store, instance.image_id.as_deref()),
        ),
    ];
    if let Some(image_id) = instance.image_id.clone() {
        attributes.push(attribute(ATTRIBUTE_AMI_ID, image_id));
    }
    if let Some(record) = ec2::instance_type_record(&instance.instance_type) {
        attributes.push(attribute(ATTRIBUTE_CPU_ARCHITECTURE, record.architecture));
    }
    // What the agent says about ITSELF: the capability set it registers, which is what makes a
    // revision requiring one of those capabilities placeable on this host.
    attributes.extend(super::agent_capability_attributes());
    attributes
}

/// One reported attribute: a name and the value read for it.
fn attribute(name: &str, value: String) -> Attribute {
    Attribute {
        name: name.to_string(),
        value: Some(value),
        ..Attribute::default()
    }
}

/// The operating system a machine booted from `image_id` runs, as the built-in attribute
/// [`ATTRIBUTE_OS_TYPE`] reports it.
///
/// It is the IMAGE's own fact: Amazon EC2 publishes the platform of every image it holds
/// (`Image$PlatformDetails`, which is where a Windows image is told from a Linux one), and the
/// agent on a machine reports the system it is running on, so the two cannot disagree. An image
/// Amazon EC2 holds nothing about is read the way that service reads one: as the platform its
/// own default carries.
fn reported_os_type(
    store: &::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State,
    image_id: Option<&str>,
) -> String {
    let platform = store.instance_platform_details(image_id);
    if platform == ::service_com_amazonaws_ec2_amazonec2::state::PLATFORM_DETAILS_WINDOWS {
        OS_TYPE_WINDOWS.to_string()
    } else {
        OS_TYPE_LINUX.to_string()
    }
}

/// Take the capacity back off the container instances whose Amazon EC2 instance is no
/// longer running — once the agent on it has stopped reporting in for long enough for the
/// connection it held to time out.
///
/// A stopped instance runs no agent, so its registration ends up reporting none connected —
/// "only instances connected to an agent can accept task placement requests" — and a
/// TERMINATED instance is gone for good, so its registration is deregistered, which is the
/// `INACTIVE` status a deregistration leaves. Neither is reported the instant the machine
/// stopped: what Amazon ECS holds is the agent's CONNECTION, which outlives the machine
/// until it times out ([`AGENT_CONNECTION_TIMEOUT`]), so the instant it falls due is
/// recorded on the registration and nothing moves before it. Each change bumps the
/// instance's version counter: "every time a container instance experiences a change ...
/// the version counter is incremented."
///
/// The STATUS of a registration already `INACTIVE` is left as it is: it has nothing left to
/// lose, and a caller that deregistered an instance of its own accord is not overruled here.
///
/// The TASKS placed on such an instance stop with it ([`stop_tasks_of_departed_hosts`]): the
/// containers of a task run on that machine, so a machine that is no longer running is running
/// none of them — whatever status the registration of that machine is in. A task left on a
/// host the caller deregistered is one of those: `DeregisterContainerInstance$force` leaves it
/// running "until you terminate the instance or the tasks stop through some other means", so
/// terminating the instance is exactly when it stops, and the cluster it was running in can
/// then be deleted. That stop is owed ONCE per departure of a machine
/// ([`ContainerInstanceRecord::host_departure_applied`]): a machine that stopped and was then
/// terminated took the tasks it was running down when it stopped, and the termination that
/// followed only moves the registration on.
fn apply_departures(
    store: &mut ComAmazonawsEcsAmazonec2containerservicev20141113State,
    departed: &DepartedInstances,
    now: SystemTime,
) {
    // The registrations this pass is the first to see the machine gone under, collected while
    // the instance map is borrowed and acted on once it is not.
    let mut hosts_gone: Vec<(String, String, bool)> = Vec::new();
    for instance in store.container_instances.values_mut() {
        let Some(gone) = departed.get(&instance.ec2_instance_id).copied() else {
            continue;
        };
        // The first pass that sees the machine stopped is the pass that sees the agent stop
        // reporting in, so that is when the connection starts timing out; a later pass reads
        // the instant it was already owed at rather than pushing it out.
        let due_at = *instance
            .agent_connection_lost_due_at
            .get_or_insert(now + AGENT_CONNECTION_TIMEOUT);
        if due_at > now {
            continue;
        }
        let mut changed = false;
        if instance.status != CONTAINER_INSTANCE_INACTIVE {
            if gone {
                instance.status = CONTAINER_INSTANCE_INACTIVE.to_string();
                changed = true;
            }
            if instance.agent_connected {
                instance.agent_connected = false;
                changed = true;
            }
        }
        if changed {
            instance.version += 1;
        }
        // The TASKS are stopped once per departure of a machine, whatever the registration's
        // status is and however many times the machine moves on after it: a machine that
        // stopped and was then terminated took the tasks it was running down when it stopped.
        if !instance.host_departure_applied {
            instance.host_departure_applied = true;
            hosts_gone.push((
                instance.arn.clone(),
                instance.ec2_instance_id.clone(),
                gone,
            ));
        }
    }
    stop_tasks_of_departed_hosts(store, &hosts_gone, now);
}

/// `Task$stopCode` for a task whose HOST is no longer running: `TerminationNotice`, the
/// `TaskStopCode` value for a task Amazon ECS took down because the instance under it is going
/// away (`smithy_query` query="shape" shape="TaskStopCode"), rather than one the service
/// scheduler took out of a set it maintains or one whose own container exited.
pub const STOP_CODE_TERMINATION_NOTICE: &str = "TerminationNotice";

/// `Task$stoppedReason` for a task whose host machine is no longer running: Amazon ECS's own
/// sentence for that stop, naming the instance it was running on — `Host EC2 (instance
/// <id>) stopped.` while the machine is stopped and `… terminated.` once it is gone for good
/// (the `Host EC2*` class of stopped-task reason, which is what AWS Batch's own
/// `EvaluateOnExit$onStatusReason` examples match on).
///
/// The instance id is the one value the sentence carries, read off the machine the task was
/// placed on; the rest is fixed text.
fn departed_host_reason(ec2_instance_id: &str, terminated: bool) -> String {
    let ending = if terminated { "terminated" } else { "stopped" };
    format!("Host EC2 (instance {ec2_instance_id}) {ending}.")
}

/// Stop every task still wanted RUNNING on a container instance whose machine has just gone.
///
/// A task's containers run ON the machine the placement put them on, so a machine that has
/// stopped or been terminated is running none of them: Amazon ECS stops those tasks and says
/// so ([`departed_host_reason`], [`STOP_CODE_TERMINATION_NOTICE`]). Owed by the CLOCK at the
/// instant the host's departure was materialised at, like the deregistration beside it, so a
/// caller that reads a cluster after its Auto Scaling group has taken its machines away sees
/// the tasks those machines ran stopping rather than still running on nothing — and the
/// cluster can be deleted once they have stopped, which is what `ClusterContainsTasksException`
/// holds off while they have not.
///
/// A task the caller has ALREADY released (`desiredStatus` `STOPPED`) is on its way out under
/// the stop it was given and is not stopped again under another reason.
fn stop_tasks_of_departed_hosts(
    store: &mut ComAmazonawsEcsAmazonec2containerservicev20141113State,
    hosts_gone: &[(String, String, bool)],
    now: SystemTime,
) {
    for (instance_arn, ec2_instance_id, terminated) in hosts_gone {
        let reason = departed_host_reason(ec2_instance_id, *terminated);
        let placed: Vec<String> = store
            .tasks
            .values()
            .filter(|task| {
                task.container_instance_arn.as_deref() == Some(instance_arn.as_str())
                    && task.desired_status == STATUS_RUNNING
            })
            .map(|task| task.task_arn.clone())
            .collect();
        for task_arn in placed {
            store.stop_task_under(&task_arn, now, &reason, STOP_CODE_TERMINATION_NOTICE);
        }
    }
}

/// Register the instances whose agents have reported in, and place the tasks the capacity
/// they brought was being waited on for.
///
/// An instance already registered into the cluster is the SAME container instance however
/// often its agent reports: one instance is one capacity. What a repeat report does is
/// reconnect the agent of an instance that had stopped and is running again — the connection
/// it holds is good again, so nothing of it is timing out ([`AGENT_CONNECTION_TIMEOUT`]); a
/// registration a caller has deregistered stays deregistered, and a `DRAINING` one keeps
/// that status — "new tasks aren't placed on the container instance" is the caller's
/// decision, not the agent's.
fn apply_registrations(
    store: &mut ComAmazonawsEcsAmazonec2containerservicev20141113State,
    registrations: &[AgentRegistration],
    now: SystemTime,
) {
    let mut registered_into: Vec<String> = Vec::new();
    for registration in registrations {
        // An agent configured for a cluster the account does not hold in the instance's own
        // Region, and whose group names none either, registers nowhere: a cluster belongs to
        // the Region it was created in.
        let Some(cluster_name) = registration.cluster_name.as_deref() else {
            continue;
        };
        if !store.has_active_cluster(&registration.region, cluster_name) {
            continue;
        }
        register_one(store, registration, cluster_name, &mut registered_into);
    }
    // The capacity a task parked on a capacity provider was waiting for has just arrived,
    // so Amazon ECS has somewhere to place it — the same placement the agent's own
    // registration gives such a task.
    for cluster_name in registered_into {
        store.place_tasks_awaiting_capacity(&cluster_name, now);
    }
}

/// Register ONE instance into the cluster its agent reported into, and note the cluster a
/// registration was made in so the tasks parked on it can be placed.
///
/// The write half of [`apply_registrations`], which decides WHETHER a registration is made;
/// one instance is one container instance of one cluster, so this is where that record is
/// minted and where a repeat report of an instance already registered reconnects its agent.
fn register_one(
    store: &mut ComAmazonawsEcsAmazonec2containerservicev20141113State,
    registration: &AgentRegistration,
    cluster_name: &str,
    registered_into: &mut Vec<String>,
) {
    let existing = store
        .container_instances
        .values()
        .find(|instance| {
            instance.cluster_name == cluster_name
                && instance.ec2_instance_id == registration.ec2_instance_id
        })
        .map(|instance| instance.arn.clone());
    if let Some(arn) = existing {
        if let Some(instance) = store.container_instances.get_mut(&arn) {
            if instance.status != CONTAINER_INSTANCE_INACTIVE {
                // Which group the MACHINE belongs to is Amazon EC2 Auto Scaling's own record
                // of it, read afresh here beside the rest of what the agent reports: the
                // capacity provider the registration reports is resolved from it, and a group
                // the machine is no longer in is no association.
                instance.auto_scaling_group_name = registration.auto_scaling_group_name.clone();
                instance.private_ipv4_address = registration.private_ipv4_address.clone();
                instance.agent_connection_lost_due_at = None;
                // A machine that is running again owes a stop of its own when it next goes.
                instance.host_departure_applied = false;
                if !instance.agent_connected {
                    instance.agent_connected = true;
                    instance.version += 1;
                }
            }
        }
        return;
    }
    if !store.room_for_one_more_container_instance() {
        return;
    }
    let instance_id = store.next_container_instance_id();
    let record = ContainerInstanceRecord {
        arn: container_instance_arn(&registration.region, cluster_name, &instance_id),
        instance_id,
        cluster_name: cluster_name.to_string(),
        ec2_instance_id: registration.ec2_instance_id.clone(),
        // The group that brought the machine up, which is what the capacity provider this
        // instance belongs to is resolved from.
        auto_scaling_group_name: registration.auto_scaling_group_name.clone(),
        // The address of the machine the agent runs on, as Amazon EC2 holds it: what a
        // task of this instance that shares its network is reached at.
        private_ipv4_address: registration.private_ipv4_address.clone(),
        // The registration completes as it does for the agent's own call: the trunk
        // interface that would hold an instance in `REGISTERING` is only provisioned
        // for an account opted in to `awsvpcTrunking`, which nothing here turns on.
        status: CONTAINER_INSTANCE_ACTIVE.to_string(),
        status_reason: None,
        // The agent is what registered, so it is connected.
        agent_connected: true,
        // What the agent on this machine reports about itself and the daemon beside it: the
        // release the image it booted ships, which is published about that image rather than
        // written into this service ([`super::container_agent_versions`]).
        version_info: registration.version_info.clone(),
        // "If an update wasn't ever requested, this value is NULL."
        agent_update_status: None,
        agent_update_due_at: None,
        // The agent that registered is reporting in, so its connection is timing out
        // nowhere.
        agent_connection_lost_due_at: None,
        // A machine that has just registered has gone nowhere yet.
        host_departure_applied: false,
        registered_resources: registration.resources.clone(),
        attributes: registration.attributes.clone(),
        platform_devices: Vec::new(),
        tags: Vec::new(),
        // The instant the registration was owed at, not the instant this pass ran.
        registered_at: reported_instant(registration.registered_at),
        version: 0,
    };
    let cluster_name = record.cluster_name.clone();
    store.container_instances.insert(record.arn.clone(), record);
    registered_into.push(cluster_name);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The user data of an instance launched into `cluster` the documented way, as the
    /// launch carries it: base64 of the shell line that appends the agent's configuration.
    fn launched_into(cluster: &str) -> String {
        use ::base64::Engine as _;

        ::base64::engine::general_purpose::STANDARD.encode(format!(
            "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
        ))
    }

    #[test]
    fn the_cluster_is_read_out_of_the_agent_configuration_a_launch_carried() {
        let base64_form = launched_into("metrics");
        let rows: [(&str, Option<&str>, &str); 8] = [
            ("no user data at all", None, ""),
            (
                "the documented shell line, base64 as a launch carries it",
                Some(base64_form.as_str()),
                "metrics",
            ),
            (
                "a bare assignment in plain text",
                Some("ECS_CLUSTER=plain"),
                "plain",
            ),
            (
                "a quoted value",
                Some("echo ECS_CLUSTER=\"quoted\" >> /etc/ecs/ecs.config"),
                "quoted",
            ),
            (
                "whitespace around the assignment",
                Some("ECS_CLUSTER = spaced"),
                "spaced",
            ),
            (
                "the last assignment is the one in force",
                Some("ECS_CLUSTER=first\nECS_CLUSTER=second"),
                "second",
            ),
            (
                "a variable that merely ends in the agent's one",
                Some("MY_ECS_CLUSTER=other"),
                "",
            ),
            (
                "user data that configures nothing",
                Some("#!/bin/bash\nyum update -y\n"),
                "",
            ),
        ];
        for (case, user_data, expected) in rows {
            let read = configured_value(user_data, AGENT_CLUSTER_VARIABLE);
            let expected = (!expected.is_empty()).then(|| expected.to_string());
            assert_eq!(
                read, expected,
                "case {case:?}: expected the configured cluster {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a WINDOWS launch names its cluster as a parameter of the agent's own
    /// initialisation, so a launch configured the documented way for that platform names its
    /// cluster as plainly as a launch carrying the configuration variable does.
    #[test]
    fn the_cluster_is_read_out_of_a_windows_agent_initialisation() {
        /// The documented Windows user data for `cluster`, as the launch carries it.
        fn launched_into(cluster: &str) -> String {
            format!(
                "<powershell>\nImport-Module ECSTools\nInitialize-ECSAgent -Cluster {cluster} \
                 -EnableTaskIAMRole\n</powershell>"
            )
        }

        // The rows span what the rule generalises over: the documented invocation, a quoted
        // value, the lower-case spelling PowerShell resolves the same cmdlet under, the LAST
        // invocation winning, an invocation naming no cluster, and user data that invokes the
        // cmdlet not at all.
        let documented = launched_into("windowsfleet");
        let rows: [(&str, &str, &str); 8] = [
            ("the documented invocation", documented.as_str(), "windowsfleet"),
            (
                "a quoted cluster",
                "Initialize-ECSAgent -Cluster \"quoted\" -EnableTaskIAMRole",
                "quoted",
            ),
            (
                "the lower-case spelling of the cmdlet",
                "initialize-ecsagent -cluster lowered",
                "lowered",
            ),
            (
                "the last invocation is the one in force",
                "Initialize-ECSAgent -Cluster first\nInitialize-ECSAgent -Cluster second",
                "second",
            ),
            (
                "an invocation naming no cluster",
                "Initialize-ECSAgent -EnableTaskIAMRole",
                "",
            ),
            (
                "a parameter naming another parameter",
                "Initialize-ECSAgent -Cluster -EnableTaskIAMRole",
                "",
            ),
            (
                "a parameter whose name only begins the same way",
                "Initialize-ECSAgent -ClusterName named",
                "",
            ),
            (
                "user data that initialises nothing",
                "<powershell>\nImport-Module ECSTools\n</powershell>",
                "",
            ),
        ];
        for (case, user_data, expected) in rows {
            let read = windows_configured_cluster(Some(user_data));
            let expected = (!expected.is_empty()).then(|| expected.to_string());
            assert_eq!(
                read, expected,
                "case {case:?}: expected the configured cluster {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the key a publication's catalogue is held under identifies that publication —
    /// it moves exactly when a member the publication is rendered from moves, and stands when
    /// the catalogue the account holds changes in a way the publication does not read.
    #[test]
    fn the_publication_key_moves_with_the_publication_and_with_nothing_else() {
        use ::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State as Ec2Store;
        use ::service_com_amazonaws_ec2_amazonec2::ops::types::Image;

        /// The id of the first image the published catalogue holds under a public parameter,
        /// which is the one each row below changes.
        fn published_image(store: &Ec2Store) -> String {
            store
                .images
                .iter()
                .find(|(_, image)| image.public_ssm_parameter_name.is_some())
                .map(|(held_under, _)| held_under.clone())
                .expect("the published catalogue holds an image under a public parameter")
        }

        // The rows differ along WHICH member of the publication a change touches: each of the
        // members it is rendered from, and the changes it does not read at all.
        type Change = fn(&mut Ec2Store, &str);
        let rows: [(&str, Change, bool); 8] = [
            ("nothing changed at all", |_, _| {}, false),
            (
                "the image a published parameter resolves to",
                |store, held_under| {
                    if let Some(image) = store.images.get_mut(held_under) {
                        image.image_id = Some("ami-0ffffffffffffffff".to_string());
                    }
                },
                true,
            ),
            (
                "the parameter an image is published under",
                |store, held_under| {
                    if let Some(image) = store.images.get_mut(held_under) {
                        image.public_ssm_parameter_name =
                            Some("/aws/service/ecs/optimized-ami/elsewhere/image_id".to_string());
                    }
                },
                true,
            ),
            (
                "an image published under no parameter any longer",
                |store, held_under| {
                    if let Some(image) = store.images.get_mut(held_under) {
                        image.public_ssm_parameter_name = None;
                    }
                },
                true,
            ),
            (
                "the instant a published image was created at",
                |store, held_under| {
                    if let Some(image) = store.images.get_mut(held_under) {
                        image.creation_date = Some("2020-01-01T00:00:00.000Z".to_string());
                    }
                },
                true,
            ),
            (
                "a published image taken out of the catalogue",
                |store, held_under| {
                    store.images.remove(held_under);
                },
                true,
            ),
            (
                "an image added under a parameter of its own",
                |store, _| {
                    store.images.insert(
                        "ami-0eeeeeeeeeeeeeeee".to_string(),
                        Image {
                            image_id: Some("ami-0eeeeeeeeeeeeeeee".to_string()),
                            public_ssm_parameter_name: Some(
                                "/aws/service/ecs/optimized-ami/added/image_id".to_string(),
                            ),
                            ..Image::default()
                        },
                    );
                },
                true,
            ),
            (
                "an image of the account that no public parameter resolves to",
                |store, _| {
                    store.images.insert(
                        "ami-0dddddddddddddddd".to_string(),
                        Image {
                            image_id: Some("ami-0dddddddddddddddd".to_string()),
                            ..Image::default()
                        },
                    );
                },
                false,
            ),
        ];
        for (case, change, expected_move) in rows {
            let mut store = Ec2Store::default();
            let held_under = published_image(&store);
            let before = agent_publication_fingerprint(&store);
            change(&mut store, &held_under);
            let after = agent_publication_fingerprint(&store);
            assert_eq!(
                after != before,
                expected_move,
                "case {case:?}: expected the key to move {expected_move}, got {before} then \
                 {after}"
            );
        }
    }
}
