// SPDX-License-Identifier: CC0-1.0

//! The firewall endpoint a firewall subnet carries, instantiated in the service that
//! OWNS it.
//!
//! "In each configured subnet, Network Firewall instantiates a firewall endpoint to handle
//! network traffic" (`smithy_query(query="shape",shape="Attachment")`), and what that
//! endpoint IS is a Gateway Load Balancer VPC endpoint in the caller's own VPC: the id the
//! attachment reports is "the identifier of the firewall endpoint that Network Firewall has
//! instantiated in the subnet. You use this to identify the firewall endpoint in the VPC
//! route tables, when you redirect traffic to it" (`Attachment$EndpointId`). A VPC endpoint
//! is Amazon EC2's resource, and a route target has to be one EC2 holds — EC2 resolves
//! `CreateRoute`'s `VpcEndpointId` against its own endpoints — so this service does not mint
//! a firewall endpoint id of its own: it asks EC2 to create the endpoint and reports the id
//! EC2 answered, and it asks EC2 to delete that endpoint when the attachment holding it goes
//! away.
//!
//! What a deleted firewall takes with it is every endpoint EC2 holds for THAT firewall's
//! endpoint service ([`removable`]), not only the ids this service's attachments named: every
//! firewall endpoint of a firewall is an endpoint to the one endpoint service that firewall is
//! reached through, so the service name identifies them in EC2 without this service having to
//! have recorded each id — and an endpoint whose id never reached the record (see the
//! unanswered-ask paragraph below) would otherwise be named by nothing again and keep holding
//! the VPC the firewall filtered in.
//!
//! The ask goes over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), the seam every service of this
//! emulator reaches another one through: this crate names no other service's crate, no
//! socket is opened, no host name is resolved and nothing leaves the process. The
//! credentials are the callback's own, which sign the hop and never appear in a response.
//!
//! Whether a placement EXISTS is EC2's answer too: a firewall endpoint can only be
//! instantiated in a VPC and subnets the calling account holds, so the ids a request carries
//! are resolved against EC2 ([`resolve`]) before anything is stored, and the operation that
//! asked refuses a request naming one this account cannot reach. Whether an endpoint is still
//! IN USE is EC2's answer for the same reason — the route tables that send traffic to it are
//! EC2's resource ([`still_routed`]) — so deleting a firewall whose endpoints a route table
//! still names is refused rather than leaving that route pointing at nothing.
//!
//! An ask EC2 does not answer at all is an ask this emulator could not make: there was no EC2
//! in this process (the assembled emulator mounts every service, so this is a process running
//! Network Firewall alone), or the call failed for a reason that is not "this account has no
//! such resource". Nothing is resolved then, and nothing is refused — a refusal of this
//! service's is grounded in what EC2 ANSWERED, and an ask that went unanswered grounds none.
//! An endpoint EC2 creates none for leaves its attachment carrying an id this service mints,
//! which no EC2 holds and no route can resolve, and the attempt is traced at `warn`.
//!
//! Nothing here holds this service's store: every function takes the values it needs and is
//! awaited with no guard held, so an endpoint can never be created or deleted behind a lock.
//! Every ask below is awaited on the one budget this crate gives the request that made it
//! ([`crate::state::peer_answers::Budget`], created once by the handler and passed in here),
//! so an ask that does not come back is read as the unanswered ask it is and the operation
//! that made it still answers its own caller — after one bound however many asks it makes,
//! because one request's asks share that budget rather than each getting a bound of its own.
//! A pass that asks about one resource after another ([`instantiate_all`],
//! [`settle_placements`]) therefore cannot multiply that bound by the number of Availability
//! Zones a firewall spans: it stops once the budget is spent.

/// The `VpcEndpointType` a firewall endpoint is created as: a Gateway Load Balancer
/// endpoint, the one type a route can name as its `VpcEndpointId` target ("The ID of a VPC
/// endpoint. Supported for Gateway Load Balancer endpoints only",
/// `com.amazonaws.ec2#CreateRouteRequest$VpcEndpointId`).
const FIREWALL_ENDPOINT_TYPE: ::aws_sdk_ec2::types::VpcEndpointType =
    ::aws_sdk_ec2::types::VpcEndpointType::GatewayLoadBalancer;

/// The id prefix of an endpoint service of an account (`vpce-svc-…`), which is what the
/// endpoint service behind a firewall's endpoints is named by.
const ENDPOINT_SERVICE_ID_PREFIX: &str = "vpce-svc";

/// The endpoint service id behind ONE firewall's endpoints (`vpce-svc-` plus 17 hex digits,
/// the shape an endpoint service id takes).
///
/// Every firewall endpoint of a firewall is an endpoint TO the one Gateway Load Balancer
/// endpoint service that firewall is reached through, so the id is minted once per firewall
/// and kept on its record; `vpce-svc-` ids are minted the way every other server-generated
/// id of this service is ([`crate::state::new_endpoint_id`]).
pub fn new_endpoint_service_id() -> String {
    let digits = ::hex::encode(super::fresh_bytes());
    format!("{ENDPOINT_SERVICE_ID_PREFIX}-{}", &digits[..17])
}

/// The endpoint service NAME an endpoint to the service `service_id` names it by:
/// `com.amazonaws.vpce.<region>.<service-id>`, the form an endpoint service that Amazon Web
/// Services itself does not publish is named by (`com.amazonaws.ec2#ServiceDetail$ServiceName`
/// — "the name of the service", whose `vpce` label carries the owner's own service id).
pub fn endpoint_service_name(region: &str, service_id: &str) -> String {
    format!("com.amazonaws.vpce.{region}.{service_id}")
}

/// The idempotency token the create of ONE firewall endpoint carries: the endpoint service's
/// own id label and the subnet the endpoint sits in, which is the pair that names the ONE
/// endpoint this firewall has in that subnet — so an ask repeated for one subnet replays
/// Amazon EC2's own create instead of standing up a second endpoint.
///
/// The service NAME is not carried whole: Amazon EC2's `ClientToken` is "up to 64 ASCII
/// characters" (its "Ensuring idempotency" guide), and the name adds the
/// `com.amazonaws.vpce.<region>.` prefix on top of the id, which together with a subnet id runs
/// past that bound. The id label alone identifies the service just as exactly, since it is what
/// the name is built from ([`endpoint_service_name`]).
fn endpoint_client_token(service_name: &str, subnet_id: &str) -> String {
    let service_id = service_name.split('.').next_back().unwrap_or(service_name);
    format!("{service_id}-{subnet_id}")
}

/// The error code Amazon EC2 answers a read naming a VPC id no VPC of the account has with
/// (`InvalidVpcID.NotFound`), which is what says the VPC is not one this account can reach
/// rather than that the ask failed.
const VPC_NOT_FOUND_CODE: &str = "InvalidVpcID.NotFound";

/// The same for a subnet id no subnet of the account has (`InvalidSubnetID.NotFound`).
const SUBNET_NOT_FOUND_CODE: &str = "InvalidSubnetID.NotFound";

/// What Amazon EC2 holds about ONE subnet a firewall endpoint would sit in: the VPC that
/// subnet is a resource of and the Availability Zone it belongs to.
///
/// Both are EC2's answer rather than this service's: a subnet "is a range of IP addresses in
/// your VPC" and belongs to exactly one Availability Zone, and those are facts of the subnet
/// record EC2 holds (`com.amazonaws.ec2#Subnet$VpcId`, `Subnet$AvailabilityZone`). Either is
/// `None` where EC2 reported no value for it, which resolves nothing about that subnet — the
/// same discipline the module docs state for an ask EC2 does not answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubnetPlacement {
    /// The subnet the row is about, as the request named it.
    pub subnet_id: String,
    /// `Subnet$VpcId`: the VPC the subnet is in.
    pub vpc_id: Option<String>,
    /// `Subnet$AvailabilityZone`: the zone the subnet belongs to.
    pub availability_zone: Option<String>,
}

/// What Amazon EC2 answered about the placement a firewall's endpoints would be instantiated
/// in — the VPC the firewall filters in and the subnets each endpoint sits in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    /// EC2 holds every resource the placement names for this account in this Region, and
    /// answered the row it holds for each subnet, in the order they were asked about.
    Reachable(Vec<SubnetPlacement>),
    /// EC2 holds no VPC of this account with the id the request named.
    VpcUnreachable,
    /// EC2 holds no subnet of this account for at least one of the ids the request named.
    SubnetsUnreachable,
    /// EC2 answered nothing about the placement, so it is resolved neither way (see the
    /// module docs).
    Unanswered,
}

/// Resolve a placement against Amazon EC2: whether this account can reach `vpc_id` (when the
/// request named one) and every subnet of `subnet_ids`.
///
/// The VPC is resolved FIRST and answered on its own, because a subnet is a resource OF a VPC:
/// a request whose VPC this account cannot reach has named no subnet of its own either, so
/// what is wrong with it is the VPC. Only then are the subnets resolved, together in one read.
///
/// A read naming an id the account has no such resource for is REFUSED by EC2 rather than
/// given an absent row ([`VPC_NOT_FOUND_CODE`], [`SUBNET_NOT_FOUND_CODE`]), so that code is
/// what says "unreachable"; any other failure, and no EC2 to ask at all, is
/// [`Placement::Unanswered`] and resolves nothing. `subnet_ids` is bounded by the callers,
/// which hold a request to one subnet per Availability Zone before they reach here.
pub async fn resolve(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    vpc_id: Option<&str>,
    subnet_ids: &[String],
) -> Placement {
    let Some(client) = ec2_client(ctx, region) else {
        unresolved("there is no Amazon EC2 in this process to ask");
        return Placement::Unanswered;
    };
    if let Some(vpc_id) = vpc_id {
        let Some(answer) = budget.answered(
            "the VPC a firewall's endpoints would be instantiated in",
            client.describe_vpcs().vpc_ids(vpc_id).send(),
        )
        .await else {
            unresolved("Amazon EC2 did not answer within the bound");
            return Placement::Unanswered;
        };
        match answer {
            // EC2 refuses a read naming a VPC it holds none of, so an answer with no row for
            // the id asked about is the same answer as that refusal.
            Ok(output) => {
                if !output.vpcs().iter().any(|vpc| vpc.vpc_id() == Some(vpc_id)) {
                    return Placement::VpcUnreachable;
                }
            }
            Err(error) => {
                return answered_not_found(&error, VPC_NOT_FOUND_CODE, Placement::VpcUnreachable)
            }
        }
    }
    if subnet_ids.is_empty() {
        return Placement::Reachable(Vec::new());
    }
    let Some(answer) = budget.answered(
        "the subnets a firewall's endpoints would be instantiated in",
        client
            .describe_subnets()
            .set_subnet_ids(Some(subnet_ids.to_vec()))
            .send(),
    )
    .await
    else {
        unresolved("Amazon EC2 did not answer within the bound");
        return Placement::Unanswered;
    };
    match answer {
        Ok(output) => {
            let held: ::std::collections::HashMap<&str, &::aws_sdk_ec2::types::Subnet> = output
                .subnets()
                .iter()
                .filter_map(|subnet| subnet.subnet_id().map(|id| (id, subnet)))
                .collect();
            if subnet_ids.iter().any(|id| !held.contains_key(id.as_str())) {
                return Placement::SubnetsUnreachable;
            }
            // Answered in the order the request named the subnets, so the caller reads the
            // row of the subnet its own mapping list is at.
            Placement::Reachable(
                subnet_ids
                    .iter()
                    .map(|subnet_id| {
                        let held = held.get(subnet_id.as_str());
                        SubnetPlacement {
                            subnet_id: subnet_id.clone(),
                            vpc_id: held
                                .and_then(|subnet| subnet.vpc_id())
                                .map(str::to_string),
                            availability_zone: held
                                .and_then(|subnet| subnet.availability_zone())
                                .map(str::to_string),
                        }
                    })
                    .collect(),
            )
        }
        Err(error) => {
            answered_not_found(&error, SUBNET_NOT_FOUND_CODE, Placement::SubnetsUnreachable)
        }
    }
}

/// Read one failed placement read: `unreachable` where EC2 answered `not_found_code` — the
/// code it refuses a read naming a resource this account does not have with — and
/// [`Placement::Unanswered`] for anything else, which resolves nothing and is traced.
fn answered_not_found<E: ::aws_sdk_ec2::error::ProvideErrorMetadata>(
    error: &E,
    not_found_code: &str,
    unreachable: Placement,
) -> Placement {
    if error.code() == Some(not_found_code) {
        return unreachable;
    }
    unresolved(&format!("Amazon EC2 answered {:?}", error.code()));
    Placement::Unanswered
}

/// Trace a placement Amazon EC2 answered nothing about, which is a placement this service
/// resolves neither way (see the module docs).
///
/// At `warn`: a deployment where this ask does not answer is one where no placement can be
/// resolved, which is worth seeing. `why` is this service's own text, never a caller value.
fn unresolved(why: &str) {
    ::tracing::warn!(
        why = %why,
        "the VPC and subnets a firewall's endpoints would be instantiated in were not resolved \
         in Amazon EC2"
    );
}

/// Why a placement cannot carry the firewall endpoints a request asks for, even though
/// Amazon EC2 holds every subnet it names.
///
/// Both cases are the one documented invariant of a firewall's subnet mappings: "the public
/// subnets to use for your Network Firewall firewalls. Each subnet must belong to a different
/// Availability Zone IN THE VPC" (`CreateFirewallRequest$SubnetMappings`,
/// `Firewall$SubnetMappings`). A subnet that breaks it is a resource "that isn't valid in the
/// context of the request", which the model classes `InvalidRequestException`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacementBreach {
    /// A subnet is a resource of another VPC than the firewall's own, so no endpoint of this
    /// firewall can be attached in it.
    ForeignVpc,
    /// Two subnets would hold a firewall endpoint in one Availability Zone, which would give
    /// that zone two endpoints. Both are carried, the one already holding the zone first, so
    /// the refusal can name them ([`crate::state::duplicate_zone_message`]).
    ZoneTaken(Vec<String>),
    /// Every Availability Zone this emulator names is already held, so the subnet has no zone
    /// left to take ([`crate::state::MAX_AVAILABILITY_ZONES`]).
    NoFreeZone,
}

/// The Availability Zone each subnet of `subnet_ids` would hold a firewall endpoint in, in the
/// order they were named — or why the placement is refused.
///
/// The zone of a subnet is Amazon EC2's answer, read off the rows [`resolve`] collected
/// (`resolved`, which carries at most one row per subnet). Two rules are enforced here, over
/// every subnet a firewall gains an endpoint in, whichever operation places it:
///
/// 1. a subnet must be a resource of `vpc_id`, the VPC the firewall filters in, and
/// 2. its zone must be one no endpoint of that firewall holds — neither a zone of `occupied`,
///    which maps each zone the firewall's existing attachments sit in to the subnet holding
///    it, nor one an earlier entry of this same request just took.
///
/// A subnet EC2 reported no zone for, and every subnet when EC2 answered nothing at all
/// (`resolved` empty), falls back to the free zone this service names in request order
/// ([`crate::state::availability_zone_of`]): the refusals are grounded in what EC2 ANSWERED,
/// so an unanswered ask refuses nothing, and the attachment still gets a zone key of its own.
pub fn placed_zones(
    region: &str,
    vpc_id: &str,
    subnet_ids: &[String],
    resolved: &[SubnetPlacement],
    occupied: &::std::collections::HashMap<String, String>,
) -> Result<Vec<String>, PlacementBreach> {
    let answered: ::std::collections::HashMap<&str, &SubnetPlacement> = resolved
        .iter()
        .map(|row| (row.subnet_id.as_str(), row))
        .collect();
    let mut taken = occupied.clone();
    let mut zones = Vec::with_capacity(subnet_ids.len());
    for subnet_id in subnet_ids {
        let row = answered.get(subnet_id.as_str());
        if let Some(held_in) = row.and_then(|row| row.vpc_id.as_deref()) {
            if held_in != vpc_id {
                return Err(PlacementBreach::ForeignVpc);
            }
        }
        let zone = match row.and_then(|row| row.availability_zone.clone()) {
            Some(zone) => {
                if let Some(holder) = taken.get(&zone) {
                    return Err(PlacementBreach::ZoneTaken(vec![
                        holder.clone(),
                        subnet_id.clone(),
                    ]));
                }
                zone
            }
            None => (0..crate::state::MAX_AVAILABILITY_ZONES)
                .map(|index| crate::state::availability_zone_of(region, index))
                .find(|zone| !taken.contains_key(zone))
                .ok_or(PlacementBreach::NoFreeZone)?,
        };
        taken.insert(zone.clone(), subnet_id.clone());
        zones.push(zone);
    }
    Ok(zones)
}

/// Ask Amazon EC2 to create the firewall endpoint for `subnet_id`, and answer the id it
/// minted — or `None` where it created none (see the module docs).
///
/// `vpc_id` is the VPC the firewall filters in and `service_name` the endpoint service all of
/// that firewall's endpoints are endpoints to ([`endpoint_service_name`]). The endpoint is
/// created with the firewall's own service id and subnet as its client token, so an ask
/// repeated for one firewall subnet replays EC2's own create rather than standing up a second
/// endpoint.
///
/// The endpoint is created in NO subnet. "The current status of the firewall endpoint
/// INSTANTIATION in the subnet … when this value is `READY`, the endpoint is available to
/// handle network traffic. Otherwise, this value reflects its state, for example `CREATING`"
/// (`Attachment$Status`): the attachment carries its endpoint's id from the start, and the
/// endpoint is put IN the subnet — where it stands up the endpoint network interface that
/// serves it — as that instantiation completes ([`place_in_subnet`], driven by
/// [`settle_placements`]). So a subnet whose attachment is still `CREATING` carries no
/// interface of this firewall's and is still the caller's to delete, exactly as it is while
/// AWS is instantiating the endpoint there.
pub async fn instantiate(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    vpc_id: &str,
    subnet_id: &str,
    service_name: &str,
) -> Option<String> {
    let Some(client) = ec2_client(ctx, region) else {
        unasked(subnet_id, "there is no Amazon EC2 in this process to ask");
        return None;
    };
    let answer = budget.answered(
        "the firewall endpoint of a firewall subnet",
        client
            .create_vpc_endpoint()
            .vpc_endpoint_type(FIREWALL_ENDPOINT_TYPE)
            .vpc_id(vpc_id)
            .service_name(service_name)
            .client_token(endpoint_client_token(service_name, subnet_id))
            .send(),
    )
    .await;
    let Some(answer) = answer else {
        unasked(subnet_id, "Amazon EC2 did not answer within the bound");
        return None;
    };
    match answer {
        Ok(output) => {
            let created = output
                .vpc_endpoint()
                .and_then(::aws_sdk_ec2::types::VpcEndpoint::vpc_endpoint_id)
                .map(str::to_string);
            if created.is_none() {
                // EC2 answered the create but reported no endpoint, so there is no endpoint
                // id to report.
                unasked(subnet_id, "Amazon EC2 reported no endpoint for the create");
            }
            created
        }
        Err(error) => {
            unasked(
                subnet_id,
                &::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string(),
            );
            None
        }
    }
}

/// Trace a firewall endpoint Amazon EC2 did not create, which leaves the attachment carrying
/// an id no EC2 holds (see the module docs).
///
/// At `warn`: a deployment where this ask does not answer is one where no firewall endpoint
/// can be routed to, which is worth seeing, and `why` is what the SDK reported. The subnet id
/// is the caller's own value, rendered in its escaped `Debug` form so a value carrying a
/// newline cannot forge a log line.
fn unasked(subnet_id: &str, why: &str) {
    ::tracing::warn!(
        subnet_id = ?subnet_id,
        why = %why,
        "the firewall endpoint for a firewall subnet was not instantiated in Amazon EC2"
    );
}

/// Ask Amazon EC2 to put the firewall endpoint `endpoint_id` in `subnet_id`, which is where it
/// stands up the endpoint network interface that serves it, and say whether EC2 answered that
/// it did.
///
/// The second half of instantiating a firewall endpoint: [`instantiate`] creates the endpoint
/// and this puts it in its subnet as the attachment's provisioning completes, so the subnet is
/// occupied exactly while the attachment is in service rather than from the instant the change
/// was asked for. `false` where EC2 answered nothing or refused — nothing is resolved then and
/// the attachment goes on waiting, which is traced at `warn` the way every other unanswered ask
/// of this module is.
pub async fn place_in_subnet(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    endpoint_id: &str,
    subnet_id: &str,
) -> bool {
    let Some(client) = ec2_client(ctx, region) else {
        unplaced(subnet_id, "there is no Amazon EC2 in this process to ask");
        return false;
    };
    let answer = budget.answered(
        "the subnet a firewall endpoint is instantiated in",
        client
            .modify_vpc_endpoint()
            .vpc_endpoint_id(endpoint_id)
            .add_subnet_ids(subnet_id)
            .send(),
    )
    .await;
    let Some(answer) = answer else {
        unplaced(subnet_id, "Amazon EC2 did not answer within the bound");
        return false;
    };
    match answer {
        Ok(output) => {
            if !output.r#return().unwrap_or(false) {
                unplaced(subnet_id, "Amazon EC2 did not take the change");
                return false;
            }
            true
        }
        Err(error) => {
            unplaced(
                subnet_id,
                &::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string(),
            );
            false
        }
    }
}

/// Trace a firewall endpoint Amazon EC2 did not put in its subnet, which leaves the attachment
/// waiting for the instantiation it is the status of (see the module docs).
///
/// At `warn`, and with the subnet id in its escaped `Debug` form, for the reasons [`unasked`]
/// states.
fn unplaced(subnet_id: &str, why: &str) {
    ::tracing::warn!(
        subnet_id = ?subnet_id,
        why = %why,
        "the firewall endpoint of a firewall subnet was not instantiated IN that subnet in \
         Amazon EC2"
    );
}

/// The `State` Amazon EC2 reports a VPC endpoint in once it is in service
/// (`com.amazonaws.ec2#VpcEndpoint$State`), which is what says the firewall endpoint is there
/// to handle traffic rather than still being stood up.
const ENDPOINT_AVAILABLE: &str = "available";

/// What Amazon EC2 holds about ONE firewall endpoint: the state it is in and the subnets it
/// has been put in — or `None` where EC2 answered nothing about it (see the module docs).
async fn endpoint_placement(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    endpoint_id: &str,
) -> Option<(String, Vec<String>)> {
    let client = ec2_client(ctx, region)?;
    let answer = budget.answered(
        "the state of a firewall's own endpoint",
        client
            .describe_vpc_endpoints()
            .vpc_endpoint_ids(endpoint_id)
            .send(),
    )
    .await?;
    let output = answer.ok()?;
    let endpoint = output
        .vpc_endpoints()
        .iter()
        .find(|endpoint| endpoint.vpc_endpoint_id() == Some(endpoint_id))?;
    Some((
        endpoint.state().map(|state| state.as_str().to_string())?,
        endpoint.subnet_ids().to_vec(),
    ))
}

/// Instantiate, in Amazon EC2, the firewall endpoints of ONE firewall's attachments whose
/// instantiation the clock has already made due, and settle the attachments whose endpoint is
/// in service.
///
/// The materialisation pass of [`crate::state::SyncStateRecord::placed_in_subnet`]: an
/// attachment that has been `CREATING` for its firewall's provisioning span is owed its
/// endpoint IN its subnet at that instant whether or not anybody asked, so the operation that
/// REPORTS a firewall's attachments drives this before it answers — and reports the attachment
/// `READY` only once the endpoint it carries is in its subnet and in service there, which is
/// the one thing `Attachment$Status` `READY` promises ("the endpoint is available to handle
/// network traffic"). A firewall is the composite of its attachments, so it takes one span for
/// its own provisioning and one for its endpoints' to be in service.
///
/// `key` is the firewall the calling operation REPORTS, and the only one asked about: the
/// change being materialised here is the one that firewall's own reader was owed, and the peer
/// asks it costs are the price of answering that reader. Scoping them to it is what keeps the
/// work one call does bounded — at most two asks per attachment, so at most two per
/// Availability Zone the firewall spans ([`crate::state::MAX_AVAILABILITY_ZONES`]) — rather
/// than growing with the number of firewalls the account happens to hold, each of which would
/// add its own asks under the one bound an ask of a peer is awaited for
/// ([`crate::state::peer_answers`]). Every other firewall's reader drives its own pass, so
/// nothing is left unsettled.
///
/// Holds no store guard across a hop: what is due is read under the guard, the asks are made
/// with none held, and what EC2 answered is written back under it again. Nothing is refused
/// here — an ask EC2 does not answer leaves the attachment `CREATING`, the state it was
/// already in.
pub async fn settle_placements<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    engine: &Eng,
    region: &str,
    key: &str,
) {
    let Some(state) = crate::state::service_state(engine) else {
        return;
    };
    let now = ::std::time::SystemTime::now();
    let due: Vec<(String, String)> = {
        let state = state.lock();
        state
            .firewalls
            .get(key)
            .map(|record| record.attachments_awaiting_placement(now))
            .unwrap_or_default()
    };
    // One pass over the attachments, held as a whole to the budget this request waits on peers
    // with ([`super::peer_answers::Budget`]): a healthy pass asks about every attachment in
    // well under a millisecond, and a pass whose asks are not coming back stops instead of
    // making the caller wait that bound once per Availability Zone the firewall spans. An
    // attachment the pass did not reach is left `CREATING`, the state it was already in, and
    // the next read settles it.
    for (subnet_id, endpoint_id) in due {
        if budget.spent() {
            break;
        }
        let Some((endpoint_state, placed_in)) =
            endpoint_placement(ctx, budget, region, &endpoint_id).await
        else {
            continue;
        };
        if !placed_in.iter().any(|named| named == &subnet_id) {
            // The endpoint is not in its subnet yet: ask for it, and leave the attachment
            // `CREATING` until EC2 reports it in service there.
            place_in_subnet(ctx, budget, region, &endpoint_id, &subnet_id).await;
            continue;
        }
        if endpoint_state != ENDPOINT_AVAILABLE {
            continue;
        }
        let mut state = state.lock();
        if let Some(record) = state.firewalls.get_mut(key) {
            record.placed_in_subnet(&subnet_id);
            record.settle(::std::time::SystemTime::now());
        }
    }
}

/// Instantiate the firewall endpoint of every subnet of `subnet_ids`, and answer the
/// endpoints EC2 created, keyed by the subnet each one serves. A subnet EC2 created none for
/// is absent from the answer, and its attachment falls back to a minted id.
///
/// `subnet_ids` is bounded HERE rather than by each caller: one endpoint is asked for per
/// entry, so a list longer than the number of Availability Zones a firewall spans ("you can
/// specify one subnet for each of the Availability Zones that the VPC spans",
/// `AssociateSubnets`) has no endpoint asked for at all — both callers hold the request to
/// that ceiling and refuse past it before reaching here, so this is the bound stated at the
/// growth site rather than a second refusal.
pub async fn instantiate_all(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    vpc_id: &str,
    service_name: &str,
    subnet_ids: &[String],
) -> ::std::collections::HashMap<String, String> {
    let mut created = ::std::collections::HashMap::new();
    if subnet_ids.len() > crate::state::MAX_AVAILABILITY_ZONES {
        return created;
    }
    // One pass, held as a whole to the budget this request waits on peers with, for the reason
    // [`super::peer_answers::Budget::spent`] states: a subnet this pass stopped before is a
    // subnet no endpoint was asked for, which is the unanswered-ask case the module docs
    // already state — its attachment falls back to a minted id.
    for subnet_id in subnet_ids {
        if budget.spent() {
            unasked(subnet_id, "this request had already spent the bound it waits on peers with");
            break;
        }
        if let Some(endpoint_id) =
            instantiate(ctx, budget, region, vpc_id, subnet_id, service_name).await
        {
            created.insert(subnet_id.clone(), endpoint_id);
        }
    }
    created
}

/// The EC2 route-table filter that selects the tables holding a route whose target is one of
/// the named gateways (`route.gateway-id`).
///
/// A firewall endpoint is reported as a route's `GatewayId` — the modelled `Route` carries no
/// member of its own for a VPC endpoint — so this is the filter that answers "which route
/// tables still send traffic to these endpoints".
const ROUTE_GATEWAY_FILTER: &str = "route.gateway-id";

/// The firewall endpoints of `endpoint_ids` a VPC route table still routes traffic to, in the
/// order they were asked about.
///
/// "You can check whether a firewall is in use by reviewing the route tables for the
/// Availability Zones where you have firewall subnet mappings … When the route tables no
/// longer use the firewall endpoints, you can remove the firewall safely" (`DeleteFirewall`):
/// an endpoint a route table still points at is in use, and removing it would leave that route
/// pointing at nothing. The route tables are Amazon EC2's resource, so the question is asked
/// THERE, through the same in-process callback the rest of this module uses.
///
/// Empty where EC2 answered nothing (see the module docs) and where nothing was asked about:
/// a refusal of this service's is grounded in what EC2 answered, so an unanswered ask holds
/// nothing back. `endpoint_ids` is bounded HERE the way [`instantiate_all`] bounds its own
/// list — one endpoint per Availability Zone a firewall spans — so a longer list is asked
/// about not at all rather than turned into an unbounded filter.
pub async fn still_routed(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    endpoint_ids: &[String],
) -> Vec<String> {
    if endpoint_ids.is_empty() || endpoint_ids.len() > crate::state::MAX_AVAILABILITY_ZONES {
        return Vec::new();
    }
    let Some(client) = ec2_client(ctx, region) else {
        unrouted("there is no Amazon EC2 in this process to ask");
        return Vec::new();
    };
    let filter = ::aws_sdk_ec2::types::Filter::builder()
        .name(ROUTE_GATEWAY_FILTER)
        .set_values(Some(endpoint_ids.to_vec()))
        .build();
    let answer = budget.answered(
        "the route tables that still send traffic to a firewall's endpoints",
        client.describe_route_tables().filters(filter).send(),
    )
    .await;
    let Some(answer) = answer else {
        unrouted("Amazon EC2 did not answer within the bound");
        return Vec::new();
    };
    let tables = match answer {
        Ok(output) => output.route_tables,
        Err(error) => {
            unrouted(&::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string());
            return Vec::new();
        }
    };
    let targeted: ::std::collections::HashSet<&str> = tables
        .iter()
        .flatten()
        .flat_map(|table| table.routes())
        .filter_map(::aws_sdk_ec2::types::Route::gateway_id)
        .collect();
    endpoint_ids
        .iter()
        .filter(|endpoint_id| targeted.contains(endpoint_id.as_str()))
        .cloned()
        .collect()
}

/// Trace route tables Amazon EC2 answered nothing about, which holds no firewall endpoint back
/// (see the module docs).
///
/// At `warn`: a deployment where this ask does not answer is one where no endpoint can be found
/// to be in use, which is worth seeing. `why` is this service's own text or what the SDK
/// reported, never a caller value.
fn unrouted(why: &str) {
    ::tracing::warn!(
        why = %why,
        "the route tables that still send traffic to a firewall's endpoints were not read in \
         Amazon EC2"
    );
}

/// The refusal message for a delete that would take away firewall endpoints a VPC route table
/// still routes traffic to, naming those endpoints.
///
/// The ids are the endpoints the request's own firewall carries and the route tables still
/// point at ([`still_routed`]), in the order they were asked about, so the caller is told which
/// routes to remove first.
pub fn still_routed_message(endpoint_ids: &[String]) -> String {
    format!(
        "Unable to fulfill request because the following related VPC endpoint(s) still exist \
         in route table(s): [{endpoints}]",
        endpoints = endpoint_ids.join(", "),
    )
}

/// The firewall endpoints Amazon EC2 HOLDS for one firewall: the VPC endpoints to that
/// firewall's own endpoint service `service_name` ([`endpoint_service_name`]).
///
/// Every firewall endpoint of a firewall is an endpoint to the one endpoint service that
/// firewall is reached through, so the service name identifies that firewall's endpoints in
/// EC2 without this service having to remember an id: EC2 answers which endpoints it holds for
/// the service (`service-name`, one of the filters `DescribeVpcEndpoints` documents).
///
/// A READ of the peer, bounded like every other ask here: EC2 answering nothing names no
/// endpoint, which takes nothing away — the same discipline the module docs state.
pub async fn held_for_service(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    service_name: &str,
) -> Vec<String> {
    let Some(client) = ec2_client(ctx, region) else {
        unheld("there is no Amazon EC2 in this process to ask");
        return Vec::new();
    };
    let filter = ::aws_sdk_ec2::types::Filter::builder()
        .name(ENDPOINT_SERVICE_FILTER)
        .values(service_name)
        .build();
    let answer = budget.answered(
        "the firewall endpoints Amazon EC2 holds for a firewall",
        client.describe_vpc_endpoints().filters(filter).send(),
    )
    .await;
    let Some(answer) = answer else {
        unheld("Amazon EC2 did not answer within the bound");
        return Vec::new();
    };
    let endpoints = match answer {
        Ok(output) => output.vpc_endpoints,
        Err(error) => {
            unheld(&::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string());
            return Vec::new();
        }
    };
    endpoints
        .iter()
        .flatten()
        .filter_map(|endpoint| endpoint.vpc_endpoint_id().map(str::to_string))
        .collect()
}

/// The `service-name` filter of `DescribeVpcEndpoints` ("the name of the service"), which is
/// what names ONE firewall's endpoints in Amazon EC2.
const ENDPOINT_SERVICE_FILTER: &str = "service-name";

/// Trace firewall endpoints Amazon EC2 answered nothing about, which names none to delete (see
/// the module docs). `why` is this service's own text or what the SDK reported.
fn unheld(why: &str) {
    ::tracing::warn!(
        why = %why,
        "the firewall endpoints Amazon EC2 holds for a firewall were not read"
    );
}

/// Every firewall endpoint to delete as a firewall goes away: the ids this service RECORDED
/// for its attachments, together with the ones Amazon EC2 itself still holds for that
/// firewall's endpoint service ([`held_for_service`]).
///
/// The record is not the only source, because it can be missing one: an endpoint EC2 created
/// whose answer never reached this service leaves its attachment carrying a minted id (see the
/// module docs), and an endpoint nothing names is never deleted — it would keep holding the VPC
/// the firewall filtered in, so that VPC could never be deleted. Asking EC2 what it holds
/// closes that gap: what goes away with the firewall is what the OWNER of these endpoints says
/// is there.
pub async fn removable(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    service_name: &str,
    recorded: Vec<String>,
) -> Vec<String> {
    let mut endpoint_ids = recorded;
    for held in held_for_service(ctx, budget, region, service_name).await {
        // The list is bounded the way every other list of endpoint ids here is — one per
        // Availability Zone a firewall can span ([`crate::state::MAX_AVAILABILITY_ZONES`]) —
        // so an answer naming more endpoints than a firewall can have asks for no more work
        // than one naming exactly that many.
        if endpoint_ids.len() >= crate::state::MAX_AVAILABILITY_ZONES {
            break;
        }
        if !endpoint_ids.contains(&held) {
            endpoint_ids.push(held);
        }
    }
    endpoint_ids
}

/// Ask Amazon EC2 to delete the firewall endpoints `endpoint_ids` names, as the attachment
/// each one belongs to goes away: "this removes the firewall endpoints from the subnets"
/// (`DisassociateSubnets`), and a deleted firewall takes its own endpoints with it.
///
/// There is nothing to report back: the attachment is gone from this service's record either
/// way, and an endpoint EC2 could not be asked about is traced at `warn` rather than failing
/// the delete that owns it.
pub async fn remove(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    endpoint_ids: Vec<String>,
) {
    if endpoint_ids.is_empty() {
        return;
    }
    let Some(client) = ec2_client(ctx, region) else {
        ::tracing::warn!(
            "there is no Amazon EC2 in this process to delete a firewall endpoint in"
        );
        return;
    };
    let answer = budget.answered(
        "the firewall endpoints of a removed attachment",
        client
            .delete_vpc_endpoints()
            .set_vpc_endpoint_ids(Some(endpoint_ids))
            .send(),
    )
    .await;
    let Some(answer) = answer else {
        ::tracing::warn!(
            "the firewall endpoints of a removed attachment were not deleted in Amazon EC2: it \
             did not answer within the bound"
        );
        return;
    };
    match answer {
        Ok(output) if output.unsuccessful().is_empty() => {}
        Ok(output) => ::tracing::warn!(
            unsuccessful = output.unsuccessful().len(),
            "Amazon EC2 did not delete every firewall endpoint it was asked to"
        ),
        Err(error) => ::tracing::warn!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the firewall endpoints of a removed attachment could not be deleted in Amazon EC2"
        ),
    }
}

/// An AWS SDK client for Amazon EC2 over the in-process callback into this same emulator, or
/// `None` when `region` is not a Region LABEL.
///
/// The callback is the framework's documented seam for calling another emulated service: it
/// dispatches IN PROCESS to a service registered in this very emulator, so no socket is
/// opened and nothing leaves the host. The endpoint URL is only the address the SDK needs to
/// name the service and the Region it is addressing — the callback's HTTP client never
/// resolves or connects to it — which is also why there is nothing to retry, time out, watch
/// for a stalled stream or cache an identity for.
///
/// The Region a request is signed for is CALLER-SUPPLIED text, and here it ends up in that
/// URL's authority, so it is read as a Region label (`service_common::arn::region_label`, the
/// one place this tree states that grammar) instead of being interpolated as given: a value
/// carrying a host or path delimiter would name an authority the caller chose rather than the
/// peer service this emulator asks.
pub(super) fn ec2_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_ec2::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    Some(::aws_sdk_ec2::Client::from_conf(config))
}
