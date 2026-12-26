// SPDX-License-Identifier: CC0-1.0

//! The ELASTIC NETWORK INTERFACES this service holds in a connection's subnet while a job run
//! or an interactive session backed by that connection is running.
//!
//! A connection may state WHERE in the account's network the compute that uses it has to sit:
//! `PhysicalConnectionRequirements` carries "the subnet ID used by the connection"
//! (`$SubnetId`) and "the security group ID list used by the connection"
//! (`$SecurityGroupIdList`). Compute that uses such a connection is placed in that subnet, and
//! what places it there is an elastic network interface: the service puts one in the subnet,
//! behind the connection's own security groups, for as long as the run or session lives, and
//! gives it up once that run or session has ENDED. So, while the work is in flight,
//! `ec2:DescribeNetworkInterfaces` lists an interface in the subnet, `ec2:DeleteSecurityGroup`
//! on a group it holds is refused as a dependency violation, and the subnet's addresses are
//! spent; once the work is over, all three are as they were.
//!
//! A subnet, a security group and a network interface are all Amazon EC2's resources, so
//! nothing of them is minted or stored here: the interface is written into the ACCOUNT's own
//! EC2 inventory — the one `ec2:DescribeNetworkInterfaces` answers from — exactly as the
//! interfaces of a Lambda function's VPC attachment are
//! (`service_com_amazonaws_lambda_awsgirapiservice::state::vpc_interfaces`, the worked example
//! this follows), and this store keeps only the ids against the run or session holding them
//! ([`ComAmazonawsGlueAwsglueState::held_network_interfaces`]).
//! `services/common/src/network.rs` states that contract for every service placing a resource
//! in a subnet: this one keeps nothing of a placement it did not resolve and refuses no
//! create on silence, because a run is not gated on the network its connection names.
//!
//! Such an interface is ATTACHED to the service rather than to an instance of the account:
//! `NetworkInterface$Attachment` carries no `InstanceId` and names the owner AWS reports for an
//! attachment no instance holds, which is why the interface is `in-use` while the run or
//! session holds it — and why a client cannot detach or delete it, and the security groups it
//! carries cannot be deleted either. `NetworkInterface$RequesterId` names the Glue service
//! principal, because the interface was created by GLUE acting for the run and not by whoever
//! made the call.
//!
//! WHEN each half happens follows the record's own lifecycle, never a sleep:
//!
//! * the interface is created where the work BEGINS — the task that performs a job run's
//!   script ([`super::job_script`]) and the create of a session — because that is when the
//!   compute is placed;
//! * it is released once the holder has ENDED: the record's terminal state is the clock's to
//!   materialise, so the release is performed by whichever pass observes that state
//!   ([`ComAmazonawsGlueAwsglueState::release_ended_network_interfaces`]), which is the clock
//!   pump's wake-up ([`super::clock_pump`]).
//!
//! LOCKING. The EC2 inventory's lock is taken for one placement or release and dropped before
//! returning. The caller may hold this service's own store, so the order is always this service
//! and then EC2; EC2 never reaches this service, so no cycle exists — the order
//! `service_com_amazonaws_lambda_awsgirapiservice::state::vpc_interfaces` declares.

use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use super::*;

/// The account's EC2 inventory: where the interfaces a run or session is placed on live, and
/// the one `ec2:DescribeNetworkInterfaces` answers from.
pub type Ec2Inventory = ::engine::ServiceState<ec2::ComAmazonawsEc2Amazonec2State>;

/// The shared directory recording which credentials' AWS calls are made from INSIDE a VPC, which
/// is what the service serving such a call answers the VPC-path condition keys from
/// ([`::service_common::vpc_attributed_calls`]).
pub type VpcAttributionDirectory =
    ::engine::ServiceState<::service_common::vpc_attributed_calls::VpcAttributedCalls>;

/// That directory out of the SAME shared engine, or `None` for an engine carrying none.
#[must_use]
pub fn vpc_attribution_directory<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
) -> Option<VpcAttributionDirectory> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::vpc_attributed_calls::VpcAttributedCalls,
            >,
        )
}

/// The two SHARED stores a run's VPC placement is made in: the account's EC2 inventory the
/// interfaces live in, and the directory the credentials' calls are attributed through.
///
/// They are handles out of the same shared engine, resolved where that engine is reachable and
/// carried from there into the task a run's script is performed on — which holds nothing of the
/// request. `None` in either half is an engine carrying that store not at all, where a run is
/// placed in no VPC and attributed to none.
#[derive(Clone, Default)]
pub struct VpcPlacementStores {
    /// Where the interfaces are written ([`Ec2Inventory`]).
    pub inventory: Option<Ec2Inventory>,
    /// Where the run's credential is recorded as calling from inside the VPC
    /// ([`VpcAttributionDirectory`]).
    pub attribution: Option<VpcAttributionDirectory>,
}

impl VpcPlacementStores {
    /// Both handles out of `engine`.
    #[must_use]
    pub fn of<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(engine: &Eng) -> Self {
        Self {
            inventory: ec2_inventory(engine),
            attribution: vpc_attribution_directory(engine),
        }
    }
}

/// Record that every AWS call signed with `access_key_id` is made from inside the VPC the
/// interfaces `held` sit in, until `expires_at` — and answer whether anything was recorded.
///
/// A run placed in a VPC reaches every other service THROUGH its interfaces there, so the
/// service serving one of its calls decides it as a call made from that VPC
/// ([`::service_common::vpc_attributed_calls`], where the whole contract is). The VPC and the
/// address are EC2's own record of the interface, never a value built here: a placement that
/// resolved no VPC records nothing, exactly as a run in no VPC does.
pub fn remember_vpc_attribution(
    directory: Option<&VpcAttributionDirectory>,
    access_key_id: &str,
    held: &[HeldInterface],
    expires_at: SystemTime,
) -> bool {
    let Some(directory) = directory else {
        return false;
    };
    let Some(interface) = held.iter().find(|interface| interface.vpc_id.is_some()) else {
        return false;
    };
    let Some(vpc_id) = interface.vpc_id.clone() else {
        return false;
    };
    directory.lock().remember(
        access_key_id,
        ::service_common::vpc_attributed_calls::VpcAttributedCall {
            vpc_id,
            // "The IP address from which a request is made": the private address of the
            // interface the run's traffic leaves on, as EC2 recorded it.
            source_address: interface.private_ip_address.clone(),
            expires_at,
        },
        SystemTime::now(),
    )
}

/// Forget the credential `access_key_id`: the run it was recorded for is over, so its calls are
/// made from no VPC any more.
pub fn forget_vpc_attribution(directory: Option<&VpcAttributionDirectory>, access_key_id: &str) {
    if let Some(directory) = directory {
        directory.lock().forget(access_key_id);
    }
}

/// That inventory out of the SAME shared engine, or `None` for an engine carrying none — a
/// deployment with no EC2 to place anything in, where a run holds no interface at all.
#[must_use]
pub fn ec2_inventory<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
) -> Option<Ec2Inventory> {
    ec2::service_state(engine)
}

/// "The Amazon Web Services account ID of the owner of the instance"
/// (`NetworkInterfaceAttachment$InstanceOwnerId`) for an attachment AWS itself made, which is
/// what an interface a service attached carries in place of an account id: no instance of the
/// account holds it.
const SERVICE_ATTACHMENT_OWNER: &str = "amazon-aws";

/// "The index of the device for the network interface attachment"
/// (`NetworkInterfaceAttachment$DeviceIndex`) of an interface a service attached, which is never
/// the primary device of an instance.
const SERVICE_ATTACHMENT_DEVICE_INDEX: i32 = 1;

/// The `NetworkInterfaceType` of such an interface: the modelled EC2 enum's default member
/// ("the default is interface", `CreateNetworkInterfaceRequest$InterfaceType`), which is what a
/// Glue-managed interface is reported as — the enum carries a member for a Lambda function's
/// interfaces but none for Glue's.
const INTERFACE_TYPE: &str = "interface";

/// How many interfaces ONE run or session is placed on.
///
/// A holder takes one interface per DISTINCT subnet its connections name, and `Job$Connections`
/// carries no `@length`, so this bounds the work one start does and the addresses one run takes
/// out of the account's subnets. Well past the connections one job usefully carries.
pub const MAX_CONNECTION_INTERFACES: usize = 8;

/// How many holders this store keeps interfaces for at once.
///
/// An EMULATOR ceiling, not an AWS quota: a record is written per run or session placed in a
/// VPC, so the directory needs a declared cap. At the cap a further placement is not made at
/// all, which leaves that run holding no interface rather than taking one off a run in flight.
pub const MAX_INTERFACE_HOLDERS: usize = 256;

/// WHAT holds a set of interfaces: one run of a job, or one interactive session.
///
/// Keyed by the Region as well, because a job name and a session id address a record of ONE
/// Region's endpoint ([`ComAmazonawsGlueAwsglueState::sessions`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum InterfaceHolder {
    /// `JobRun$Id`, under the job it is a run of.
    JobRun {
        region: String,
        job_name: String,
        run_id: String,
    },
    /// `Session$Id`.
    Session { region: String, session_id: String },
}

/// ONE interface this service holds, as EC2's own answer to the create reports it.
///
/// Every member is EC2's: the id the delete names it by, the VPC that subnet belongs to and the
/// private address the interface holds in it. The VPC and the address are what attribute the
/// run's own AWS calls to the network they leave from ([`super::vpc_attribution`]).
#[derive(Debug, Clone)]
pub struct HeldInterface {
    /// `NetworkInterface$NetworkInterfaceId`.
    pub interface_id: String,
    /// `NetworkInterface$VpcId`, as EC2 reported it for the subnet the interface was placed in.
    pub vpc_id: Option<String>,
    /// `NetworkInterface$PrivateIpAddress`, the address inside the subnet this interface holds.
    pub private_ip_address: Option<String>,
}

/// WHERE one connection asks for the compute that uses it to sit: the subnet it names and the
/// security groups that compute is placed behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionPlacement {
    /// The connection the placement is read off, which is what the interface's description
    /// names.
    pub connection_name: String,
    /// `PhysicalConnectionRequirements$SubnetId`.
    pub subnet_id: String,
    /// `PhysicalConnectionRequirements$SecurityGroupIdList`.
    pub security_group_ids: Vec<String>,
}

impl ComAmazonawsGlueAwsglueState {
    /// Where the connections `connections` name ask for their compute to sit, in the order they
    /// are named and at most [`MAX_CONNECTION_INTERFACES`] of them — one placement per DISTINCT
    /// subnet, because a holder takes ONE interface per subnet however many of its connections
    /// name that subnet.
    ///
    /// A name this catalog holds no connection under, and a connection that states no subnet,
    /// place nothing: such a connection asks for no interface at all, which is the position
    /// every connection outside a VPC is in.
    #[must_use]
    pub fn connection_placements(&self, connections: Option<&ConnectionsList>) -> Vec<ConnectionPlacement> {
        let catalog_id = resolve_catalog_id(None);
        let named = connections
            .and_then(|list| list.connections.as_ref())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut placements: Vec<ConnectionPlacement> = Vec::new();
        for name in named {
            if placements.len() >= MAX_CONNECTION_INTERFACES {
                break;
            }
            let Some(entry) = self.connection(&catalog_id, name) else {
                continue;
            };
            let Some(requirements) = entry.definition.physical_connection_requirements.as_ref()
            else {
                continue;
            };
            let Some(subnet_id) = requirements
                .subnet_id
                .as_deref()
                .map(str::trim)
                .filter(|subnet_id| !subnet_id.is_empty())
            else {
                continue;
            };
            if placements
                .iter()
                .any(|placed| placed.subnet_id == subnet_id)
            {
                continue;
            }
            placements.push(ConnectionPlacement {
                connection_name: name.clone(),
                subnet_id: subnet_id.to_string(),
                security_group_ids: requirements
                    .security_group_id_list
                    .clone()
                    .unwrap_or_default(),
            });
        }
        placements
    }

    /// Record the interfaces `holder` has been placed on, so the release knows what to give
    /// back and the run's own calls can be attributed to the network they leave from.
    ///
    /// Writing again for a holder already recorded REPLACES the record, so a holder never
    /// accumulates interfaces; past [`MAX_INTERFACE_HOLDERS`] live holders nothing is recorded,
    /// which leaves the ids to be released by the caller rather than held for ever.
    pub fn hold_network_interfaces(
        &mut self,
        holder: InterfaceHolder,
        interfaces: Vec<HeldInterface>,
    ) -> bool {
        if self.held_network_interfaces.len() >= MAX_INTERFACE_HOLDERS
            && !self.held_network_interfaces.contains_key(&holder)
        {
            return false;
        }
        self.held_network_interfaces.insert(holder, interfaces);
        true
    }

    /// The interfaces `holder` holds, for a holder this store placed any for.
    #[must_use]
    pub fn network_interfaces_of(&self, holder: &InterfaceHolder) -> Vec<HeldInterface> {
        self.held_network_interfaces
            .get(holder)
            .cloned()
            .unwrap_or_default()
    }

    /// Give up the interfaces of every holder that has ENDED, and forget those holders.
    ///
    /// A run that has reached a terminal `JobRunState` ([`TERMINAL_JOB_RUN_STATES`]) and a
    /// session in one of the statuses a session has ended in ([`ENDED_SESSION_STATUSES`]) run
    /// nothing further, so the interface placing them in the subnet is given back; so is one
    /// whose holder this store no longer holds at all — a deleted job, run or session leaves
    /// nothing to place. A holder still in flight keeps its interfaces, which is what makes them
    /// observable for as long as the work lives.
    ///
    /// `inventory` is the account's EC2 inventory the interfaces live in, and `None` for an
    /// engine carrying none: the holders are then forgotten all the same, because a store with
    /// no inventory placed no interface in one.
    pub fn release_ended_network_interfaces(&mut self, inventory: Option<&Ec2Inventory>) {
        let ended: Vec<InterfaceHolder> = self
            .held_network_interfaces
            .keys()
            .filter(|holder| self.holder_has_ended(holder))
            .cloned()
            .collect();
        for holder in ended {
            let Some(interfaces) = self.held_network_interfaces.remove(&holder) else {
                continue;
            };
            let Some(inventory) = inventory else {
                continue;
            };
            let interface_ids: Vec<String> = interfaces
                .into_iter()
                .map(|interface| interface.interface_id)
                .collect();
            release_network_interfaces(inventory, &interface_ids);
        }
    }

    /// Whether the run or session `holder` names has ended — or is a record this store does not
    /// hold any more, which runs nothing either.
    fn holder_has_ended(&self, holder: &InterfaceHolder) -> bool {
        match holder {
            InterfaceHolder::JobRun {
                region,
                job_name,
                run_id,
            } => self
                .job(region, job_name)
                .and_then(|job| job.run(run_id))
                .is_none_or(JobRunEntry::is_terminal),
            InterfaceHolder::Session { region, session_id } => self
                .session(region, session_id)
                .is_none_or(|session| session_has_ended(&session.status)),
        }
    }

    /// The earliest instant at which this store owes a SESSION its next status, if any — one of
    /// the instants the clock pump waits for.
    ///
    /// Only the statuses a session is being MOVED between by the service itself are waited for
    /// ([`SessionEntry::settles_at`]): a session resting in `READY` is owed nothing until its
    /// own timeout, which is hours out and is materialised by whichever call reads it.
    pub(super) fn next_session_due_at(&self) -> Option<SystemTime> {
        self.sessions
            .values()
            .flat_map(BTreeMap::values)
            .filter_map(|session| session.settles_at)
            .min()
    }

    /// Give every session the status the CLOCK already owed it at `now`.
    ///
    /// What the clock pump applies on a wake-up: the same [`SessionEntry::settle_if_due`] every
    /// reading door applies, over the whole store rather than over one session, because the pump
    /// is not serving a request about one of them. It moves nothing that was not already due.
    pub fn settle_due_sessions(&mut self, now: SystemTime) {
        for sessions in self.sessions.values_mut() {
            for session in sessions.values_mut() {
                session.settle_if_due(now);
            }
        }
    }
}

impl InterfaceHolder {
    /// The Region whose EC2 holds this holder's interfaces.
    #[must_use]
    pub fn region(&self) -> &str {
        match self {
            Self::JobRun { region, .. } | Self::Session { region, .. } => region,
        }
    }

    /// What the interface's `Description` says about the work it was placed for: the kind of
    /// holder and its own id, so an operator reading EC2's inventory can tell which run or
    /// session an interface belongs to.
    #[must_use]
    pub fn describes(&self, connection_name: &str) -> String {
        match self {
            Self::JobRun { run_id, .. } => {
                format!("Glue job run {run_id} for connection {connection_name}")
            }
            Self::Session { session_id, .. } => {
                format!("Glue session {session_id} for connection {connection_name}")
            }
        }
    }
}

/// Place `holder` on one interface per placement, in the account's own EC2 inventory, and
/// answer the interfaces placed.
///
/// Each interface is created in the connection's own subnet, behind the connection's own
/// security groups, attached to the SERVICE rather than to an instance — so it is `in-use`
/// while the holder lives (see the module docs). Each takes a private address out of its own
/// subnet's range through the EC2 store's one choice-and-take, so no two resources of a subnet
/// are handed the same address.
///
/// A subnet that inventory holds no record of, one with no CIDR block to take an address out
/// of, one whose range has no free address left and a full inventory all place NOTHING rather
/// than an interface carrying an invented address: a run is not gated on the network its
/// connection names, so what could not be placed is traced at `warn` and the run goes on.
#[must_use]
pub fn place_connection_interfaces(
    inventory: &Ec2Inventory,
    region: &str,
    holder: &InterfaceHolder,
    placements: &[ConnectionPlacement],
) -> Vec<HeldInterface> {
    if placements.is_empty() {
        return Vec::new();
    }
    let mut store = inventory.lock();
    let mut held: Vec<HeldInterface> = Vec::new();
    for placement in placements.iter().take(MAX_CONNECTION_INTERFACES) {
        if !store.has_network_interface_capacity() {
            unplaced("the account's network interface inventory is full");
            break;
        }
        let Some(subnet) = store.subnets.get(placement.subnet_id.as_str()) else {
            unplaced("the account holds no subnet by the id the connection names");
            continue;
        };
        let (vpc_id, availability_zone, availability_zone_id, cidr_block) = (
            subnet.vpc_id.clone().unwrap_or_default(),
            subnet.availability_zone.clone().unwrap_or_default(),
            subnet.availability_zone_id.clone().unwrap_or_default(),
            subnet.cidr_block.clone(),
        );
        let Some(cidr_block) = cidr_block else {
            unplaced("the subnet the connection names carries no address range");
            continue;
        };
        let Some(address) = store.mint_private_ip_in_cidr(&vpc_id, &cidr_block) else {
            unplaced("the subnet the connection names has no free address left");
            continue;
        };
        // The attachment: the run or session holds the interface, and no instance of the
        // account does — so it names the owner AWS reports for one a service attached and
        // carries no instance, which is what makes the interface `in-use` rather than
        // `available`. The id is minted by the store that mints every other id of this
        // inventory, under the SERVICE-MANAGED form, so a caller reading the inventory can tell
        // the attachment is not one it may take down.
        let attachment = ec2_types::NetworkInterfaceAttachment {
            attach_time: Some(ec2::system_time_to_date_time(SystemTime::now())),
            attachment_id: Some(
                store.next_id(ec2::SERVICE_NETWORK_INTERFACE_ATTACHMENT_ID_PREFIX),
            ),
            // "Indicates whether the network interface is deleted when the instance is
            // terminated": no instance terminates this one — it is given back when the run or
            // session that asked for it has ended.
            delete_on_termination: Some(false),
            device_index: Some(SERVICE_ATTACHMENT_DEVICE_INDEX),
            network_card_index: Some(0),
            instance_id: None,
            instance_owner_id: Some(SERVICE_ATTACHMENT_OWNER.to_string()),
            status: Some(ec2::ATTACHMENT_STATUS_ATTACHED.to_string()),
            // ENA Express is a setting of an attachment something asked for; this asks for none.
            ena_srd_specification: None,
            ena_queue_count: None,
        };
        let groups = group_identifiers(&store, &placement.security_group_ids);
        let spec = ec2::NetworkInterfaceSpec {
            subnet_id: placement.subnet_id.clone(),
            vpc_id: vpc_id.clone(),
            availability_zone,
            availability_zone_id,
            region: region.to_string(),
            description: holder.describes(&placement.connection_name),
            interface_type: INTERFACE_TYPE.to_string(),
            private_ip_addresses: vec![address.clone()],
            groups,
            attachment: Some(attachment),
            // The interface is created IN this account, by Glue acting for the run, so it is
            // managed by no service of its own: `RequesterManaged` is false. WHICH principal
            // created it is named below, because this seam attributes an unmanaged interface to
            // the ambient caller and this one was not created by whoever made the call.
            requester: None,
            // The run or session carries the start's tags; its interfaces are not the resource
            // the request tagged.
            tags: Vec::new(),
            // A connection's interface is reached over IPv4 alone, so it asks for no IPv6 space.
            ..Default::default()
        };
        match store.insert_network_interface(spec) {
            Some(interface_id) => {
                // "The alias or Amazon Web Services account ID of the principal or service that
                // created the network interface" (`NetworkInterface$RequesterId`): this one was
                // created by GLUE, acting for the run — the service principal a job's role lets
                // assume it ([`GLUE_SERVICE_PRINCIPAL`]) — and not by the caller whose request
                // happened to start it.
                if let Some(interface) = store.network_interfaces.get_mut(&interface_id) {
                    interface.requester_id = Some(GLUE_SERVICE_PRINCIPAL.to_string());
                }
                held.push(HeldInterface {
                    interface_id,
                    vpc_id: (!vpc_id.is_empty()).then(|| vpc_id.clone()),
                    private_ip_address: Some(address.clone()),
                });
            }
            None => {
                // The inventory holds no more interfaces, so the address this one would have
                // held goes back to the subnet it came out of.
                store.release_private_ip(&vpc_id, &address);
                unplaced("the account's network interface inventory is full");
            }
        }
    }
    held
}

/// Take the interfaces `interface_ids` names back out of the account's EC2 inventory — the
/// exact reverse of [`place_connection_interfaces`], so the addresses they held can be handed
/// out again and the subnet and the security groups they held a place in can be deleted.
pub fn release_network_interfaces(inventory: &Ec2Inventory, interface_ids: &[String]) {
    if interface_ids.is_empty() {
        return;
    }
    let mut store = inventory.lock();
    for interface_id in interface_ids.iter().take(MAX_CONNECTION_INTERFACES) {
        let _removed = store.remove_network_interface(interface_id);
    }
}

/// The security groups a placement names, as the describe reports an interface's groups: the id
/// the connection gave, and the group's own name where the inventory holds it.
fn group_identifiers(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    group_ids: &[String],
) -> Vec<ec2_types::GroupIdentifier> {
    group_ids
        .iter()
        .map(|group_id| ec2_types::GroupIdentifier {
            group_id: Some(group_id.clone()),
            group_name: store
                .security_groups
                .get(group_id.as_str())
                .and_then(|group| group.group_name.clone()),
        })
        .collect()
}

/// Trace a placement that was not made, which leaves the run or session holding no interface in
/// that subnet (see the module docs).
///
/// At `warn`: a deployment where this does not answer is one where no run holds the VPC
/// placement it should, which is worth seeing. No caller-supplied value is interpolated into the
/// line.
fn unplaced(why: &str) {
    ::tracing::warn!(
        why = %why,
        "a Glue job run or session was not placed on an interface in its connection's subnet"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::PhysicalConnectionRequirements;

    /// A subnet id of the published form, numbered so a case can name as many distinct ones as
    /// it likes.
    fn subnet(index: usize) -> String {
        format!("subnet-{index:017x}")
    }

    /// One stored connection of `connection_type` whose requirements name `subnet_id` and
    /// `groups`, or no requirements at all where `subnet_id` is `None`.
    fn connection(
        name: &str,
        connection_type: &str,
        subnet_id: Option<&str>,
        groups: &[&str],
    ) -> ConnectionInput {
        ConnectionInput {
            name: name.to_string(),
            connection_type: connection_type.to_string(),
            connection_properties: HashMap::new(),
            physical_connection_requirements: subnet_id.map(|subnet_id| {
                PhysicalConnectionRequirements {
                    subnet_id: Some(subnet_id.to_string()),
                    security_group_id_list: Some(
                        groups.iter().map(|group| (*group).to_string()).collect(),
                    ),
                    availability_zone: None,
                }
            }),
            ..Default::default()
        }
    }

    /// A store holding the connections `inputs` describe.
    fn store_with(inputs: Vec<ConnectionInput>) -> ComAmazonawsGlueAwsglueState {
        let mut store = ComAmazonawsGlueAwsglueState::default();
        let catalog_id = resolve_catalog_id(None);
        for input in inputs {
            let entry = ConnectionEntry::from_input(&input, None, None, SystemTime::UNIX_EPOCH);
            if let Some(catalog) = store.catalog_mut_for_create(&catalog_id) {
                catalog.connections.insert(entry.name.clone(), entry);
            }
        }
        store
    }

    /// A list of the connection names a job or session carries.
    fn connections(names: &[&str]) -> ConnectionsList {
        ConnectionsList {
            connections: Some(names.iter().map(|name| (*name).to_string()).collect()),
        }
    }

    /// RULE: a holder is placed in the subnet each of its connections names, once per DISTINCT
    /// subnet, and a connection that names none places nothing. The rows differ along the
    /// connection kind, whether the connection states requirements at all, how many subnets are
    /// named, whether one is named twice and whether the name resolves to a connection.
    #[test]
    fn a_placement_is_read_off_each_connection_that_names_a_subnet() {
        let store = store_with(vec![
            connection("network", "NETWORK", Some(&subnet(1)), &["sg-1", "sg-2"]),
            connection("jdbc-in-vpc", "JDBC", Some(&subnet(2)), &["sg-3"]),
            connection("jdbc-outside", "JDBC", None, &[]),
            connection("kafka-same-subnet", "KAFKA", Some(&subnet(1)), &["sg-9"]),
        ]);

        // (case, the connections the holder carries, the subnets it must be placed in)
        let rows: Vec<(&str, Vec<&str>, Vec<String>)> = vec![
            ("no connection at all", vec![], Vec::new()),
            (
                "one connection of the network kind",
                vec!["network"],
                vec![subnet(1)],
            ),
            (
                "a connection of another kind that names a subnet",
                vec!["jdbc-in-vpc"],
                vec![subnet(2)],
            ),
            (
                "a connection outside any VPC",
                vec!["jdbc-outside"],
                Vec::new(),
            ),
            (
                "two connections in two subnets, in the order named",
                vec!["jdbc-in-vpc", "network"],
                vec![subnet(2), subnet(1)],
            ),
            (
                "two connections naming one subnet: one interface",
                vec!["network", "kafka-same-subnet"],
                vec![subnet(1)],
            ),
            (
                "a name the catalog holds nothing under",
                vec!["absent"],
                Vec::new(),
            ),
            (
                "a name the catalog holds nothing under beside one it does",
                vec!["absent", "network"],
                vec![subnet(1)],
            ),
        ];

        for (case, named, expected) in rows {
            let placed: Vec<String> = store
                .connection_placements(Some(&connections(&named)))
                .into_iter()
                .map(|placement| placement.subnet_id)
                .collect();
            assert_eq!(
                placed, expected,
                "case {case:?}: expected the subnets {expected:?}, got {placed:?}"
            );
        }
    }

    /// RULE: the interface is placed behind the connection's OWN security groups, whatever it
    /// names — the list the connection carries, and the empty list for one that names none.
    #[test]
    fn a_placement_carries_the_connections_own_security_groups() {
        let store = store_with(vec![
            connection("two-groups", "NETWORK", Some(&subnet(1)), &["sg-1", "sg-2"]),
            connection("no-group", "NETWORK", Some(&subnet(2)), &[]),
        ]);
        for (case, name, expected) in [
            ("two groups", "two-groups", vec!["sg-1", "sg-2"]),
            ("no group at all", "no-group", Vec::new()),
        ] {
            let placements = store.connection_placements(Some(&connections(&[name])));
            let groups: Vec<&str> = placements
                .first()
                .map(|placement| {
                    placement
                        .security_group_ids
                        .iter()
                        .map(String::as_str)
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                groups, expected,
                "case {case:?}: expected the groups {expected:?}, got {groups:?}"
            );
        }
    }

    /// RULE: no holder is placed on more interfaces than the module's own ceiling, however many
    /// subnets its connections name.
    #[test]
    fn a_holder_is_placed_on_no_more_interfaces_than_the_ceiling() {
        let inputs: Vec<ConnectionInput> = (0..=MAX_CONNECTION_INTERFACES)
            .map(|index| {
                connection(
                    &format!("c{index}"),
                    "NETWORK",
                    Some(&subnet(index + 1)),
                    &["sg-1"],
                )
            })
            .collect();
        let names: Vec<String> = (0..=MAX_CONNECTION_INTERFACES)
            .map(|index| format!("c{index}"))
            .collect();
        let store = store_with(inputs);
        let placed = store
            .connection_placements(Some(&connections(
                &names.iter().map(String::as_str).collect::<Vec<&str>>(),
            )))
            .len();
        assert_eq!(
            placed, MAX_CONNECTION_INTERFACES,
            "case \"one subnet past the ceiling\": expected {MAX_CONNECTION_INTERFACES} \
             placements, got {placed}"
        );
    }

    /// RULE: the interfaces of a holder that has ENDED are given back and the holder is
    /// forgotten, while a holder still in flight keeps its own. A holder this store does not
    /// hold at all has ended too.
    #[test]
    fn the_interfaces_of_an_ended_holder_are_given_back() {
        let mut store = ComAmazonawsGlueAwsglueState::default();
        let region = "us-west-2";
        // (case, the status the session is in, whether its interface is given back)
        let rows: [(&str, &str, bool); 4] = [
            ("a session still being provisioned", SESSION_STATUS_PROVISIONING, false),
            ("a session that is ready", SESSION_STATUS_READY, false),
            ("a session being taken down", SESSION_STATUS_STOPPING, false),
            ("a session a stop took down", SESSION_STATUS_STOPPED, true),
        ];
        for (case, status, released) in rows {
            let mut session = SessionEntry::from_create_input(
                &CreateSessionInput {
                    id: "analytics".to_string(),
                    role: "arn:aws:iam::000000000000:role/runner".to_string(),
                    command: SessionCommand::default(),
                    ..Default::default()
                },
                SystemTime::UNIX_EPOCH,
            );
            session.status = status.to_string();
            session.settles_at = None;
            store.insert_session(region, session);
            let holder = InterfaceHolder::Session {
                region: region.to_string(),
                session_id: "analytics".to_string(),
            };
            store.hold_network_interfaces(
                holder.clone(),
                vec![HeldInterface {
                    interface_id: "eni-0123456789abcdef0".to_string(),
                    vpc_id: Some("vpc-0123456789abcdef0".to_string()),
                    private_ip_address: Some("10.0.0.5".to_string()),
                }],
            );
            // No inventory: what this row is about is WHICH holders are given up, which the
            // interfaces' own removal from EC2 follows.
            store.release_ended_network_interfaces(None);
            assert_eq!(
                store.network_interfaces_of(&holder).is_empty(),
                released,
                "case {case:?}: an ended holder keeps no interface and one in flight keeps its \
                 own, got {:?}",
                store.network_interfaces_of(&holder)
            );
            store.remove_session(region, "analytics");
            store.held_network_interfaces.clear();
        }

        // A holder this store holds no record of at all.
        let holder = InterfaceHolder::Session {
            region: region.to_string(),
            session_id: "gone".to_string(),
        };
        store.hold_network_interfaces(
            holder.clone(),
            vec![HeldInterface {
                interface_id: "eni-0fedcba9876543210".to_string(),
                vpc_id: None,
                private_ip_address: None,
            }],
        );
        store.release_ended_network_interfaces(None);
        assert!(
            store.network_interfaces_of(&holder).is_empty(),
            "case \"a holder this store no longer holds\": expected its interface given back, \
             got {:?}",
            store.network_interfaces_of(&holder)
        );
    }
}
