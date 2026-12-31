// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a pod of a cluster holds, which is an address of the VPC the
//! cluster's nodes run in.
//!
//! A pod of an Amazon EKS cluster is addressed by the cluster's networking plugin,
//! and that plugin gives a pod an address OF THE SUBNET its node sits in: the
//! address is taken out of that subnet's IPv4 CIDR block and recorded as a
//! SECONDARY private address on an elastic network interface the PLUGIN attached to
//! the node — one named after the node's instance
//! ([`cni_interface_description`]) — which is why a client that reads the pod's
//! `status.podIP` finds that same address among the `PrivateIpAddresses` Amazon EC2
//! reports for an interface of that node. Nothing about the address is a value this
//! service invents: the interface, the subnet and the pool the address comes out of
//! are Amazon EC2's records
//! ([`ec2::ComAmazonawsEc2Amazonec2State::mint_private_ip_in_cidr`] and
//! [`ec2::ComAmazonawsEc2Amazonec2State::assign_secondary_private_ips`], the same
//! two writers `AssignPrivateIpAddresses` goes through), so no other resource of
//! the account can be handed the address a pod is reachable at.
//!
//! A pod the cluster has placed on no node is addressed by nothing and reports no
//! address, and a pod that LEAVES its node gives its address back TO THE PLUGIN rather
//! than to the subnet: the plugin keeps what it took in its warm pool
//! ([`pooled_address`]), so the address stays on the node's interface and is what the
//! next pod of that node is given.
//!
//! The addresses of a cluster whose NODES are gone need no release here: a node is
//! an Amazon EC2 instance, and the instance's interface — with every address
//! recorded on it — is deleted by Amazon EC2 when the instance is terminated, which
//! is what releasing a node group's capacity does.
//!
//! LOCK ORDER: the pass below takes this service's store, releases it, takes the
//! Amazon EC2 store's, releases that, and then takes this one's again to record what
//! the plugin was given — so no two store locks are ever held at once, the same
//! contract [`super::kubernetes_image_pull::settle_due_pulls`] has.

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use super::ComAmazonawsEksAwswesleyfrontendState as ServiceStore;

/// The address one pod holds, and the node interface it was taken on.
///
/// Recorded on the pod ([`super::kubernetes_objects::PodObject::address`]), so
/// every read of that pod reports the same address, and the release that gives it
/// back names the very interface it was assigned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodAddress {
    /// The private IPv4 address itself, which is what `Pod$status.podIP` reports.
    pub address: String,
    /// The node's elastic network interface the address is a secondary address of.
    pub network_interface_id: String,
}

/// How many pod addresses one request to a cluster's API server settles.
///
/// CHOSEN, not published: the pods a cluster owes an address accumulate while
/// nobody calls — a cluster holds up to
/// [`super::kubernetes_objects::MAX_PODS_PER_NAMESPACE`] pods per namespace — and
/// each one asks the Amazon EC2 store for an address of its node's subnet, so one
/// request must not drain an arbitrary backlog of them. The rest stay due and are
/// settled by the next request, which is what a plugin working through the pods of
/// its node does anyway: nothing is lost, and no address changes, because an
/// address once taken is recorded on the pod.
const MAX_ADDRESSES_PER_REQUEST: usize = 16;

/// The Amazon EC2 records a cluster's networking plugin takes its pod addresses
/// out of.
///
/// Taken once, when the cluster's API address is opened, and held for as long as
/// that address is — the way the registries a kubelet pulls from are
/// ([`super::kubernetes_image_pull::PullRegistries`]): a pod is addressed when the
/// cluster places it on a node, which is an instant no call of this service is
/// holding the engine at.
#[derive(Clone)]
pub struct PodAddressPlane {
    /// The store the account's network interfaces, subnets and addresses live in;
    /// `None` for an emulator with no Amazon EC2 mounted, which holds no interface
    /// for any node and therefore no address for any pod.
    ec2: Option<::engine::ServiceState<ec2::ComAmazonawsEc2Amazonec2State>>,
}

/// Written by hand rather than derived: a store handle does not render, and what is
/// diagnosable is whether the records are reachable at all.
impl ::std::fmt::Debug for PodAddressPlane {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("PodAddressPlane")
            .field("ec2", &self.ec2.is_some())
            .finish()
    }
}

impl PodAddressPlane {
    /// The Amazon EC2 records in `engine`.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Self {
        Self {
            ec2: ec2::service_state(engine),
        }
    }
}

/// One pod of a cluster that is owed an address: which pod, and the instance its
/// node is.
#[derive(Debug)]
struct DueAddress {
    namespace: String,
    pod_name: String,
    /// The pod's own uid, so the address is recorded on the very pod it was taken
    /// for and not on a later pod of the same name.
    pod_uid: String,
    /// The Amazon EC2 instance the node is, whose interface the address is taken
    /// on.
    instance_id: String,
}

/// Give every pod of the cluster keyed `key` that the cluster has placed on a node
/// the address its node's networking plugin owes it, and give back the addresses of
/// the pods that have left their node.
///
/// Called with NO store of this service held (see the module docs), and idempotent:
/// a pod that already holds an address is left exactly as it is, so running this
/// again — which every later request does — changes nothing a caller sees.
pub fn settle_due_pod_addresses(
    state: &::engine::ServiceState<ServiceStore>,
    plane: &PodAddressPlane,
    key: &(String, String),
) {
    // An emulator with no Amazon EC2 has no interface to take an address on, and
    // no pod of it can be holding one — so nothing is taken and nothing is given
    // back, rather than a cluster's records being drained against a store that
    // cannot answer for them.
    let Some(ec2_state) = plane.ec2.as_ref() else {
        return;
    };
    let (due, mut held_by_pods) = {
        let mut store = state.lock();
        let nodes = store.scheduler_nodes(&key.0, &key.1);
        let Some(plane) = store.kubernetes_api.get_mut(key) else {
            return;
        };
        // The addresses of pods that have LEFT their node stay with the plugin: it keeps
        // them in its warm pool for the pods that come next, so there is nothing to give
        // back to Amazon EC2 here and the record is only cleared.
        plane.objects.released_addresses.clear();
        // The addresses the cluster's pods already HOLD: what is left on the node's
        // interfaces beside them is the plugin's warm pool, which is where the next pod's
        // address comes from.
        let held_by_pods: ::std::collections::BTreeSet<String> = plane
            .objects
            .namespaces
            .values()
            .flat_map(|namespace| namespace.pods.values())
            .filter_map(|pod| pod.address.as_ref().map(|held| held.address.clone()))
            .collect();
        let mut due: Vec<DueAddress> = Vec::new();
        'walk: for (namespace, held) in &plane.objects.namespaces {
            for (pod_name, pod) in &held.pods {
                if due.len() >= MAX_ADDRESSES_PER_REQUEST {
                    break 'walk;
                }
                if pod.address.is_some() {
                    continue;
                }
                // A pod the cluster has placed on NO node is addressed by nothing:
                // there is no node interface for its address to be a secondary
                // address of.
                let Some(node) = pod.node_name.as_deref() else {
                    continue;
                };
                let Some(instance_id) = nodes
                    .iter()
                    .find(|held| held.name == node)
                    .map(|held| held.instance_id.clone())
                    .filter(|instance_id| !instance_id.is_empty())
                else {
                    continue;
                };
                due.push(DueAddress {
                    namespace: namespace.clone(),
                    pod_name: pod_name.clone(),
                    pod_uid: pod.uid.clone(),
                    instance_id,
                });
            }
        }
        (due, held_by_pods)
    };
    if due.is_empty() {
        return;
    }
    let taken: Vec<(DueAddress, PodAddress)> = {
        let mut ec2_store = ec2_state.lock();
        due.into_iter()
            .filter_map(|wanted| {
                let address =
                    take_node_address(&mut ec2_store, &wanted.instance_id, &key.0, &held_by_pods)?;
                // Two pods of one pass never take one address: what this pass hands out
                // is held from here, exactly as a pod that already holds one is.
                held_by_pods.insert(address.address.clone());
                Some((wanted, address))
            })
            .collect()
    };
    if taken.is_empty() {
        return;
    }
    let mut store = state.lock();
    let Some(plane) = store.kubernetes_api.get_mut(key) else {
        return;
    };
    for (wanted, address) in taken {
        let Some(pod) = plane
            .objects
            .namespaces
            .get_mut(&wanted.namespace)
            .and_then(|namespace| namespace.pods.get_mut(&wanted.pod_name))
        else {
            // The pod was removed while this pass was asking Amazon EC2 for its
            // address: the address goes back rather than being held by nothing.
            plane.objects.released_addresses.push(address);
            continue;
        };
        if pod.uid != wanted.pod_uid || pod.address.is_some() {
            plane.objects.released_addresses.push(address);
            continue;
        }
        pod.address = Some(address);
    }
}

/// The description the Amazon VPC CNI gives every elastic network interface it
/// attaches to a node, up to the instance it attached it to.
///
/// The plugin creates the interfaces a node's pods are addressed on itself and names
/// each one after that node's instance, which is what tells an interface the plugin
/// attached from the instance's own: a client reading Amazon EC2 finds the pod's
/// address among the private addresses of an interface described this way.
pub const CNI_INTERFACE_DESCRIPTION_PREFIX: &str = "aws-K8S-";

/// The description the plugin gives the interfaces it attaches to the instance
/// `instance_id` ([`CNI_INTERFACE_DESCRIPTION_PREFIX`]).
#[must_use]
pub fn cni_interface_description(instance_id: &str) -> String {
    format!("{CNI_INTERFACE_DESCRIPTION_PREFIX}{instance_id}")
}

/// Take one address of the subnet the node's interfaces sit in and record it as a
/// SECONDARY private address of an interface the cluster's networking plugin holds on
/// that node — the assignment the plugin makes for a pod it places there.
///
/// The interface is one the PLUGIN attached ([`cni_interface_description`]), created
/// here when the node has none with room left: the plugin attaches an interface of the
/// node's own subnet, carrying the node's security groups and its own primary address,
/// and that interface goes when the instance does. Each interface holds one pod address
/// per address beside its own primary one, which is the figure the node reports as the
/// pods it takes ([`super::kubernetes_node_capacity::max_pods`]), and a node holds as
/// many interfaces as its instance type can have attached.
///
/// `None` — and nothing taken — when the instance holds no attached interface this store
/// knows, when the store holds no CIDR block for its subnet, when every interface of the
/// node is full and it can take no more, or when the subnet has no free address left: the
/// pod then reports no address rather than one nothing holds.
///
/// `held_by_pods` is every address the cluster's pods already hold, so what the node's
/// interfaces hold BESIDE them is the plugin's warm pool
/// ([`pooled_address`]) and this pod is given one of those rather than a newly assigned
/// address: the plugin takes addresses from Amazon EC2 ahead of the pods that need them
/// and hands out what it is already holding, which is why a node's interfaces hold more
/// addresses than its pods do.
fn take_node_address(
    ec2_store: &mut ec2::ComAmazonawsEc2Amazonec2State,
    instance_id: &str,
    region: &str,
    held_by_pods: &::std::collections::BTreeSet<String>,
) -> Option<PodAddress> {
    // An address the plugin is ALREADY holding on this node for the next pod.
    if let Some(pooled) = pooled_address(ec2_store, instance_id, held_by_pods) {
        return Some(pooled);
    }
    // Where the node's traffic is is Amazon EC2's own question, and it answers it in one
    // place ([`ec2::ComAmazonawsEc2Amazonec2State::primary_network_interface_of_instance`]):
    // the plugin's interfaces go in the subnet the node itself is in, with the groups the
    // node is in.
    let node_interface = ec2_store.primary_network_interface_of_instance(instance_id)?;
    let node_interface_id = node_interface.network_interface_id.clone()?;
    let node_interface_held = node_interface.private_ip_addresses.iter().flatten().count();
    let subnet_id = node_interface.subnet_id.clone()?;
    // The address comes out of the interface's own VPC, the scope a private address is
    // unique in.
    let vpc_id = node_interface.vpc_id.clone().unwrap_or_default();
    let availability_zone = node_interface.availability_zone.clone().unwrap_or_default();
    let availability_zone_id = node_interface
        .availability_zone_id
        .clone()
        .unwrap_or_default();
    let groups = node_interface.groups.clone().unwrap_or_default();
    let cidr_block = ec2_store.subnets.get(&subnet_id)?.cidr_block.clone()?;
    let (plugin_interfaces, addresses_per_interface) = node_interface_facts(ec2_store, instance_id);

    // An interface the plugin already holds on this node with room for one more
    // address, or a new one attached to the node for this pod.
    let description = cni_interface_description(instance_id);
    let held = ec2_store.attached_network_interface_records(instance_id);
    let attached = held.len();
    let plugin_count = held
        .iter()
        .filter(|interface| interface.description.as_deref() == Some(description.as_str()))
        .count();
    let network_interface_id = held
        .iter()
        .filter(|interface| interface.description.as_deref() == Some(description.as_str()))
        .find(|interface| {
            interface.private_ip_addresses.iter().flatten().count() < addresses_per_interface
        })
        .and_then(|interface| interface.network_interface_id.clone());
    drop(held);
    let network_interface_id = match network_interface_id {
        Some(network_interface_id) => network_interface_id,
        None => {
            let attached = attach_node_interface(
                ec2_store,
                NodeInterface {
                    instance_id,
                    region,
                    subnet_id: &subnet_id,
                    vpc_id: &vpc_id,
                    availability_zone,
                    availability_zone_id,
                    groups,
                    cidr_block: &cidr_block,
                    device_index: i32::try_from(attached).unwrap_or(i32::MAX),
                },
                plugin_count < plugin_interfaces,
            );
            match attached {
                Some(network_interface_id) => network_interface_id,
                // The plugin's own interfaces are full and the node can hold no more of
                // them, so what is left is the addresses the NODE's interface holds
                // beside its own: the plugin manages that interface too, which is what
                // makes the whole of the pod capacity the node advertises
                // ([`super::kubernetes_node_capacity::max_pods`], the interfaces the type
                // takes times the addresses each holds beside its first) reachable.
                None if node_interface_held < addresses_per_interface => node_interface_id,
                None => return None,
            }
        }
    };

    // The plugin takes a WARM POOL rather than one address: it fills the interface it is
    // topping up to the addresses that interface may hold, and the pod is given the first
    // of them, so the next pods of the node are addressed out of what the plugin already
    // holds and the node's interfaces always hold more addresses than its pods do.
    let room = addresses_per_interface.saturating_sub(interface_held(ec2_store, &network_interface_id));
    let mut pool: Vec<String> = Vec::new();
    for _ in 0..room.max(1) {
        let Some(address) = ec2_store.mint_private_ip_in_cidr(&vpc_id, &cidr_block) else {
            break;
        };
        pool.push(address);
    }
    let address = pool.first().cloned()?;
    if !ec2_store.assign_secondary_private_ips(&network_interface_id, &pool) {
        // The interface was read a moment ago under this same lock, so this is the
        // store losing it between two reads: the addresses go back to the pool.
        ec2_store.release_private_ips(&vpc_id, &pool);
        return None;
    }
    Some(PodAddress {
        address,
        network_interface_id,
    })
}

/// How many private addresses the interface `network_interface_id` holds, its own primary
/// one among them.
fn interface_held(
    ec2_store: &ec2::ComAmazonawsEc2Amazonec2State,
    network_interface_id: &str,
) -> usize {
    ec2_store
        .network_interfaces
        .get(network_interface_id)
        .map(|interface| interface.private_ip_addresses.iter().flatten().count())
        .unwrap_or_default()
}

/// An address the plugin is already HOLDING on the node `instance_id` for its next pod: a
/// secondary private address of one of the node's attached interfaces that no pod of the
/// cluster holds.
///
/// That surplus is the plugin's warm pool — it takes addresses from Amazon EC2 ahead of
/// the pods that need them ([`take_node_address`]) — so a pod placed on a node whose
/// plugin is already holding one is addressed without Amazon EC2 being asked for anything.
/// The interfaces' own PRIMARY addresses are never in it: the node's is the node's and a
/// plugin interface's is that interface's.
///
/// `None` when the plugin holds nothing spare on that node.
fn pooled_address(
    ec2_store: &ec2::ComAmazonawsEc2Amazonec2State,
    instance_id: &str,
    held_by_pods: &::std::collections::BTreeSet<String>,
) -> Option<PodAddress> {
    ec2_store
        .attached_network_interface_records(instance_id)
        .iter()
        .find_map(|interface| {
            let network_interface_id = interface.network_interface_id.clone()?;
            let address = interface
                .private_ip_addresses
                .iter()
                .flatten()
                .enumerate()
                .filter(|(index, held)| *index > 0 && held.primary != Some(true))
                .filter_map(|(_, held)| held.private_ip_address.clone())
                .find(|address| !held_by_pods.contains(address))?;
            Some(PodAddress {
                address,
                network_interface_id,
            })
        })
}

/// How many interfaces the PLUGIN may hold on a node of `instance_id` and how many
/// private addresses each of them holds, as the service that publishes those facts
/// answers for its instance type (`DescribeInstanceTypes`) — the same two figures the
/// node's reported pod capacity is computed from
/// ([`super::kubernetes_node_capacity::max_pods`]).
///
/// The plugin's are the interfaces the instance can take BESIDE its own, so the published
/// count is one more than this. An instance this store holds no record of, and an
/// instance type it publishes nothing for, leave the plugin with the one interface every
/// instance takes beside its own and the store's per-interface ceiling
/// ([`ec2::MAX_PRIVATE_IPS_PER_NETWORK_INTERFACE`], the ceiling
/// `AssignPrivateIpAddresses` itself refuses past): a pod of such a node is addressed
/// rather than left without an address over a figure nothing published.
fn node_interface_facts(
    ec2_store: &ec2::ComAmazonawsEc2Amazonec2State,
    instance_id: &str,
) -> (usize, usize) {
    let facts = ec2_store
        .instances
        .get(instance_id)
        .and_then(|instance| ec2::instance_type_record(&instance.instance_type));
    let Some(facts) = facts else {
        return (1, ec2::MAX_PRIVATE_IPS_PER_NETWORK_INTERFACE);
    };
    (
        usize::try_from(facts.maximum_network_interfaces)
            .unwrap_or(2)
            .saturating_sub(1)
            .max(1),
        usize::try_from(facts.ipv4_addresses_per_interface)
            .unwrap_or(1)
            .clamp(1, ec2::MAX_PRIVATE_IPS_PER_NETWORK_INTERFACE),
    )
}

/// What ONE interface the plugin attaches to a node is created with: where the node is,
/// and which device index of it the interface takes.
struct NodeInterface<'node> {
    instance_id: &'node str,
    region: &'node str,
    subnet_id: &'node str,
    vpc_id: &'node str,
    availability_zone: String,
    availability_zone_id: String,
    groups: Vec<::service_com_amazonaws_ec2_amazonec2::ops::types::GroupIdentifier>,
    cidr_block: &'node str,
    device_index: i32,
}

/// Create the interface `wanted` describes in Amazon EC2 and attach it to the node,
/// answering its `NetworkInterfaceId`.
///
/// The interface is the PLUGIN's: it carries the node's own subnet, zone and security
/// groups, it is named after the instance it serves ([`cni_interface_description`]), its
/// primary address is one of the node's subnet, and it is deleted with the instance —
/// "if you attach a network interface to an existing instance, the DeleteOnTermination
/// attribute is set to false by default", which is not what the plugin's own interfaces
/// are left at, because an interface that existed only to address that node's pods is
/// held by nothing once the node is gone.
///
/// `None` — and nothing created — when the node can take no more interfaces, when the
/// store is full, or when the subnet has no free address for the interface's own primary
/// one.
fn attach_node_interface(
    ec2_store: &mut ec2::ComAmazonawsEc2Amazonec2State,
    wanted: NodeInterface<'_>,
    room_on_the_node: bool,
) -> Option<String> {
    if !room_on_the_node || !ec2_store.has_network_interface_capacity() {
        return None;
    }
    let primary = ec2_store.mint_private_ip_in_cidr(wanted.vpc_id, wanted.cidr_block)?;
    let network_interface_id = ec2_store.insert_network_interface(ec2::NetworkInterfaceSpec {
        subnet_id: wanted.subnet_id.to_string(),
        vpc_id: wanted.vpc_id.to_string(),
        availability_zone: wanted.availability_zone,
        availability_zone_id: wanted.availability_zone_id,
        region: wanted.region.to_string(),
        description: cni_interface_description(wanted.instance_id),
        interface_type: ec2::NETWORK_INTERFACE_TYPE_INTERFACE.to_string(),
        private_ip_addresses: vec![primary.clone()],
        groups: wanted.groups,
        ..ec2::NetworkInterfaceSpec::default()
    });
    let Some(network_interface_id) = network_interface_id else {
        ec2_store.release_private_ips(wanted.vpc_id, &[primary]);
        return None;
    };
    let attached = ec2_store.start_network_interface_attachment(
        &network_interface_id,
        ec2::NetworkInterfaceAttachmentSpec {
            instance_id: wanted.instance_id.to_string(),
            device_index: wanted.device_index,
            ..ec2::NetworkInterfaceAttachmentSpec::default()
        },
    );
    if attached.is_none() {
        ec2_store.remove_network_interface(&network_interface_id);
        return None;
    }
    // The interface exists only to address this node's pods, so it goes when the node
    // does rather than being left behind holding addresses of the subnet.
    if let Some(attachment) = ec2_store
        .network_interfaces
        .get_mut(&network_interface_id)
        .and_then(|interface| interface.attachment.as_mut())
    {
        attachment.delete_on_termination = Some(true);
    }
    Some(network_interface_id)
}
