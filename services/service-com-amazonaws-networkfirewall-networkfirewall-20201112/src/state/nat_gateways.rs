// SPDX-License-Identifier: CC0-1.0

//! The NAT gateways a PROXY MODE firewall sends inspected traffic out through, created in
//! the service that OWNS them.
//!
//! "A NAT gateway that Network Firewall creates for a proxy mode firewall in one
//! Availability Zone" (`smithy_query(query="shape",shape="NatGatewayCreateMapping")`), and
//! "the NAT gateway is a resource in your account. To change its IP addresses, use Amazon
//! EC2 NAT gateway actions" — so a NAT gateway is Amazon EC2's resource, not this service's:
//! this module asks EC2 to create one per mapping and reports the id EC2 minted
//! (`NatGatewayAttachment$NatGatewayId`, which a caller then reads with the EC2
//! `DescribeNatGateways` action), and asks EC2 to delete those gateways when a cascade
//! delete takes them away.
//!
//! The ask goes over the same in-process callback, under the same per-request budget and
//! with the same discipline as the firewall endpoints beside them
//! ([`super::firewall_endpoints`]): nothing here holds this service's store across a hop, an
//! ask EC2 does not answer resolves nothing and refuses nothing, and a gateway EC2 created
//! none for leaves its attachment carrying an id this service minted, traced at `warn`.
//!
//! What this module does NOT decide is which Availability Zone a mapping sits in: that is a
//! fact of the subnet, which is EC2's answer too ([`super::firewall_endpoints::resolve`]),
//! and [`mapped_zones`] holds the mappings to the one rule the model states about those
//! zones.

use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use crate::ops::types::{NatGatewayAttachment, NatGatewayCreateMapping};

use super::firewall_endpoints::{ec2_client, SubnetPlacement};

/// `NatGatewayAttachmentStatus` members
/// (`smithy_query(query="shape",shape="NatGatewayAttachmentStatus")`): the status a gateway
/// attachment is created in, and the one it reaches once the gateway can take traffic
/// ("`READY` means that the NAT gateway is attached and the firewall can send traffic
/// through it. Other values are `CREATING`, `UPDATING`, `DELETING`, and `FAILED`").
pub const NAT_GATEWAY_CREATING: &str = "CREATING";
/// See [`NAT_GATEWAY_CREATING`].
pub const NAT_GATEWAY_READY: &str = "READY";
/// See [`NAT_GATEWAY_CREATING`].
pub const NAT_GATEWAY_DELETING: &str = "DELETING";

/// `TransparentFilteringNatScope` members
/// (`smithy_query(query="shape",shape="TransparentFilteringNatScope")`), and the one an
/// omitted member asks for: "how a proxy mode firewall handles traffic that isn't sent to
/// its proxy listener. If you don't specify a value, the firewall uses `NAT_ALL`"
/// (`smithy_query(query="doc",shape="CreateFirewallRequest",member="TransparentFilteringNatScope")`).
pub const NAT_SCOPE_ALL: &str = "NAT_ALL";

/// The `State` Amazon EC2 reports a NAT gateway in once it can take traffic
/// (`com.amazonaws.ec2#NatGateway$State`: "available: the NAT gateway is able to process
/// traffic"), which is what lets this service report the attachment `READY`.
const NAT_GATEWAY_AVAILABLE: &str = "available";

/// The id prefix of an Amazon EC2 NAT gateway (`nat-…`).
const NAT_GATEWAY_ID_PREFIX: &str = "nat";

/// A NAT gateway id (`nat-` plus 17 hex digits, the shape an EC2 NAT gateway id takes).
///
/// The FALLBACK id of an attachment, minted the way every other server-generated id of this
/// service is: a NAT gateway is a resource Amazon EC2 holds and reports the id of
/// ([`create`]), so this is only reached where there was no EC2 in this process to create
/// one in — the id then names no gateway at all (see the module docs).
pub fn new_nat_gateway_id() -> String {
    let digits = ::hex::encode(super::fresh_bytes());
    format!("{NAT_GATEWAY_ID_PREFIX}-{}", &digits[..17])
}

/// One NAT gateway attached to a proxy mode firewall in one Availability Zone, as persisted.
///
/// `SyncState$NatGatewayAttachments` is "the NAT gateway that's attached to a proxy mode
/// firewall in the Availability Zone, and the status of the attachment", so the record sits
/// inside the attachment's own [`super::SyncStateRecord`] and goes away with it.
#[derive(Debug, Clone)]
pub struct NatGatewayAttachmentRecord {
    /// The subnet the gateway was asked for in (`NatGatewayCreateMapping$SubnetId`), which
    /// is NOT the firewall endpoint's subnet: "the subnet must be in the firewall's VPC and
    /// can't be one of the firewall endpoint subnets".
    pub subnet_id: String,
    /// `NatGatewayAttachment.NatGatewayId`.
    pub nat_gateway_id: String,
    /// Whether [`Self::nat_gateway_id`] names a gateway Amazon EC2 holds — one this service
    /// asked it to create and it answered — so the gateway is deleted there when a cascade
    /// delete takes it away. `false` for the minted fallback id (see the module docs).
    pub created_in_ec2: bool,
    /// Whether Amazon EC2 has reported that gateway able to process traffic, which is what
    /// `READY` promises of the attachment. Irrelevant for a gateway EC2 created none for,
    /// which has nothing to come up.
    pub available_in_ec2: bool,
    /// A `NatGatewayAttachmentStatus` member.
    pub status: String,
}

impl NatGatewayAttachmentRecord {
    /// The attachment record for the gateway of `mapping`, which starts out
    /// [`NAT_GATEWAY_CREATING`] whichever gateway it carries.
    ///
    /// `created` is the gateway Amazon EC2 created for that mapping, when it created one.
    pub fn new(subnet_id: &str, created: Option<String>) -> Self {
        let created_in_ec2 = created.is_some();
        Self {
            subnet_id: subnet_id.to_string(),
            nat_gateway_id: created.unwrap_or_else(new_nat_gateway_id),
            created_in_ec2,
            available_in_ec2: false,
            status: NAT_GATEWAY_CREATING.to_string(),
        }
    }

    /// Whether the gateway this attachment carries can take traffic as far as this service
    /// can tell: Amazon EC2 has reported it available, or there is no gateway of EC2's to
    /// come up ([`Self::created_in_ec2`]).
    pub fn in_service(&self) -> bool {
        self.available_in_ec2 || !self.created_in_ec2
    }

    /// The `NatGatewayAttachment` shape for this record.
    ///
    /// `StatusMessage` is "the reason that Network Firewall couldn't create or attach the
    /// NAT gateway, if it couldn't", and nothing went wrong, so it carries nothing; `DnsName`
    /// is "the same as the `DnsName` of the firewall's `Attachment`", which this service
    /// reports for no attachment, so it is left absent rather than filled with a guess.
    pub fn to_attachment(&self) -> NatGatewayAttachment {
        NatGatewayAttachment {
            nat_gateway_id: self.nat_gateway_id.clone(),
            status: self.status.clone(),
            ..NatGatewayAttachment::default()
        }
    }
}

/// What a request asking for a NAT gateway placement the model refuses carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NatGatewayBreach {
    /// The Availability Zones the NAT gateway mappings sit in are not the zones the
    /// firewall's endpoint subnets sit in: a mapping in a zone no endpoint subnet is in, two
    /// mappings in one zone, or an endpoint zone no mapping covers
    /// ([`ZONE_MISMATCH_MESSAGE`]).
    ZoneMismatch,
    /// A mapping names one of the firewall endpoint subnets ([`NAT_SUBNET_MESSAGE`]).
    EndpointSubnet,
    /// Two mappings name the same subnet, which cannot mean two gateways.
    RepeatedSubnet(String),
}

/// What a request whose NAT gateway mappings do not cover exactly the Availability Zones of
/// the firewall's endpoint subnets is refused with.
///
/// "Specify one subnet for each Availability Zone, and a NAT gateway mapping in each of
/// those Availability Zones" (`VpcEndpoint$SubnetMappings`), and "each mapping must be in a
/// different Availability Zone" (`NatGatewayCreateMapping$SubnetId`): the endpoint of a zone
/// sends that zone's inspected traffic out through the gateway OF that zone, so a mapping in
/// a zone with no endpoint, and an endpoint zone with no mapping, both leave a zone whose
/// traffic has nowhere to go.
///
/// Fixed text for this error class, in the same resource-agnostic family as
/// [`super::VPC_INACCESSIBLE_MESSAGE`]: it names neither the subnets nor the zones the
/// request gave.
pub const ZONE_MISMATCH_MESSAGE: &str =
    "VpcEndpoint subnet must be in the same availability zone as the NAT gateway.";

/// What a request whose NAT gateway mapping names one of the firewall's own endpoint subnets
/// is refused with: the rule the model states on that member, "the subnet must be in the
/// firewall's VPC and can't be one of the firewall endpoint subnets"
/// (`NatGatewayCreateMapping$SubnetId`). It names neither the subnet nor the firewall.
pub const NAT_SUBNET_MESSAGE: &str =
    "The NAT gateway subnet must be in the firewall's VPC and can't be one of the firewall \
     endpoint subnets.";

/// The Availability Zone each mapping of `mappings` creates its NAT gateway in, in the order
/// they were given — or why the placement is refused.
///
/// `endpoint_zones` are the zones the firewall's endpoint subnets sit in
/// ([`super::firewall_endpoints::placed_zones`]) and `resolved` is what Amazon EC2 answered
/// about every subnet this request named, which is where the zone of a NAT gateway subnet is
/// read from. The one rule enforced here is the documented pairing: exactly one mapping per
/// endpoint zone and no mapping outside them ([`ZONE_MISMATCH_MESSAGE`]), over a subnet that
/// is not an endpoint subnet itself ([`NAT_SUBNET_MESSAGE`]).
///
/// A subnet EC2 reported no zone for — and every subnet when EC2 answered nothing at all —
/// is taken to sit in the endpoint zone its own position pairs it with, the same fallback
/// `placed_zones` takes for an unanswered ask: a refusal of this service's is grounded in
/// what EC2 ANSWERED, so an unanswered ask refuses nothing.
pub fn mapped_zones(
    endpoint_zones: &[String],
    endpoint_subnets: &[String],
    mappings: &[NatGatewayCreateMapping],
    resolved: &[SubnetPlacement],
) -> Result<Vec<String>, NatGatewayBreach> {
    let answered: HashMap<&str, &str> = resolved
        .iter()
        .filter_map(|row| {
            row.availability_zone
                .as_deref()
                .map(|zone| (row.subnet_id.as_str(), zone))
        })
        .collect();
    let endpoints: HashSet<&str> = endpoint_subnets.iter().map(String::as_str).collect();
    let mut named: HashSet<&str> = HashSet::new();
    let mut taken: HashSet<String> = HashSet::new();
    let mut zones = Vec::with_capacity(mappings.len());
    for (index, mapping) in mappings.iter().enumerate() {
        if !named.insert(mapping.subnet_id.as_str()) {
            return Err(NatGatewayBreach::RepeatedSubnet(mapping.subnet_id.clone()));
        }
        if endpoints.contains(mapping.subnet_id.as_str()) {
            return Err(NatGatewayBreach::EndpointSubnet);
        }
        let zone = match answered.get(mapping.subnet_id.as_str()) {
            Some(zone) => {
                if !endpoint_zones.iter().any(|named| named == zone) {
                    return Err(NatGatewayBreach::ZoneMismatch);
                }
                (*zone).to_string()
            }
            None => endpoint_zones
                .get(index)
                .cloned()
                .ok_or(NatGatewayBreach::ZoneMismatch)?,
        };
        if !taken.insert(zone.clone()) {
            return Err(NatGatewayBreach::ZoneMismatch);
        }
        zones.push(zone);
    }
    // Every endpoint zone has to have a gateway of its own, so a placement that covers fewer
    // zones than the firewall has endpoints in is refused as the same mismatch.
    if taken.len() != endpoint_zones.len() {
        return Err(NatGatewayBreach::ZoneMismatch);
    }
    Ok(zones)
}

/// Ask Amazon EC2 to create the NAT gateway of `mapping`, and answer the id it minted — or
/// `None` where it created none (see the module docs).
///
/// "To create a public NAT gateway, specify `AllocationIds`, and one `PrivateIps` address
/// for each Elastic IP address. To create a private NAT gateway, specify only `PrivateIps`"
/// (`NatGatewayCreateMapping`), so the mapping's own Elastic IP allocations are what decide
/// the gateway's connectivity type; the first private address is the gateway's primary one
/// ("the first address is the primary address"). The gateway is created with the firewall's
/// own token and subnet as its client token, so an ask repeated for one mapping replays EC2's
/// own create rather than standing up a second gateway.
pub async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    client_token: &str,
    mapping: &NatGatewayCreateMapping,
) -> Option<String> {
    let Some(client) = ec2_client(ctx, region) else {
        uncreated(
            &mapping.subnet_id,
            "there is no Amazon EC2 in this process to ask",
        );
        return None;
    };
    let allocation_ids: Vec<String> = mapping.allocation_ids.clone().unwrap_or_default();
    let private_ips: Vec<String> = mapping.private_ips.clone().unwrap_or_default();
    let connectivity = if allocation_ids.is_empty() {
        ::aws_sdk_ec2::types::ConnectivityType::Private
    } else {
        ::aws_sdk_ec2::types::ConnectivityType::Public
    };
    let mut ask = client
        .create_nat_gateway()
        .subnet_id(&mapping.subnet_id)
        .connectivity_type(connectivity.clone())
        .client_token(format!("{client_token}-{}", mapping.subnet_id));
    if let Some((primary, secondary)) = allocation_ids.split_first() {
        ask = ask
            .allocation_id(primary)
            .set_secondary_allocation_ids(Some(secondary.to_vec()));
    }
    if let Some((primary, secondary)) = private_ips.split_first() {
        ask = ask.private_ip_address(primary);
        // "For a private NAT gateway, specify from 1 to 8 addresses. The first address is the
        // primary address" (`NatGatewayCreateMapping$PrivateIps`): the addresses beyond the
        // first are the gateway's secondary private addresses. A public gateway's other
        // addresses are the private addresses that come with its Elastic IP addresses, one
        // each, so Amazon EC2 assigns those itself.
        if !secondary.is_empty() && connectivity == ::aws_sdk_ec2::types::ConnectivityType::Private
        {
            ask = ask.set_secondary_private_ip_addresses(Some(secondary.to_vec()));
        }
    }
    let Some(answer) = budget
        .answered("the NAT gateway of a proxy mode firewall", ask.send())
        .await
    else {
        uncreated(
            &mapping.subnet_id,
            "Amazon EC2 did not answer within the bound",
        );
        return None;
    };
    match answer {
        Ok(output) => {
            let created = output
                .nat_gateway()
                .and_then(::aws_sdk_ec2::types::NatGateway::nat_gateway_id)
                .map(str::to_string);
            if created.is_none() {
                uncreated(
                    &mapping.subnet_id,
                    "Amazon EC2 reported no NAT gateway for the create",
                );
            }
            created
        }
        Err(error) => {
            uncreated(
                &mapping.subnet_id,
                &::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string(),
            );
            None
        }
    }
}

/// Trace a NAT gateway Amazon EC2 did not create, which leaves the attachment carrying an id
/// no EC2 holds (see the module docs).
///
/// At `warn`, with the subnet id in its escaped `Debug` form so a value carrying a newline
/// cannot forge a log line — the discipline every ask of this crate's peer modules traces by.
fn uncreated(subnet_id: &str, why: &str) {
    ::tracing::warn!(
        subnet_id = ?subnet_id,
        why = %why,
        "the NAT gateway of a proxy mode firewall was not created in Amazon EC2"
    );
}

/// Create the NAT gateway of every mapping of `mappings`, and answer the gateways EC2
/// created, keyed by the subnet each one sits in. A mapping EC2 created none for is absent
/// from the answer, and its attachment falls back to a minted id.
///
/// The list is bounded by the model's own `@length(1..20)` on `NatGatewayCreateMappingsList`
/// and by the callers, which hold a proxy mode firewall to one mapping per Availability Zone
/// it has an endpoint in before reaching here; the pass stops when the request's budget for
/// waiting on peers is spent, exactly as the endpoint pass beside it does.
pub async fn create_all(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    client_token: &str,
    mappings: &[NatGatewayCreateMapping],
) -> HashMap<String, String> {
    let mut created = HashMap::new();
    if mappings.len() > super::MAX_AVAILABILITY_ZONES {
        return created;
    }
    for mapping in mappings {
        if budget.spent() {
            uncreated(
                &mapping.subnet_id,
                "this request had already spent the bound it waits on peers with",
            );
            break;
        }
        if let Some(nat_gateway_id) = create(ctx, budget, region, client_token, mapping).await {
            created.insert(mapping.subnet_id.clone(), nat_gateway_id);
        }
    }
    created
}

/// Which of the NAT gateways `nat_gateway_ids` names Amazon EC2 reports able to process
/// traffic.
///
/// Empty where EC2 answered nothing and where nothing was asked about: a gateway EC2 said
/// nothing about is one this service knows nothing new about, so its attachment is left as it
/// was. The list is bounded the way every other list of ids in this crate's peer modules is —
/// one gateway per Availability Zone a firewall spans.
pub async fn available(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    nat_gateway_ids: &[String],
) -> Vec<String> {
    if nat_gateway_ids.is_empty() || nat_gateway_ids.len() > super::MAX_AVAILABILITY_ZONES {
        return Vec::new();
    }
    let Some(client) = ec2_client(ctx, region) else {
        return Vec::new();
    };
    let answer = budget
        .answered(
            "the state of a proxy mode firewall's NAT gateways",
            client
                .describe_nat_gateways()
                .set_nat_gateway_ids(Some(nat_gateway_ids.to_vec()))
                .send(),
        )
        .await;
    let Some(Ok(output)) = answer else {
        return Vec::new();
    };
    output
        .nat_gateways()
        .iter()
        .filter(|gateway| {
            gateway
                .state()
                .is_some_and(|state| state.as_str() == NAT_GATEWAY_AVAILABLE)
        })
        .filter_map(::aws_sdk_ec2::types::NatGateway::nat_gateway_id)
        .map(str::to_string)
        .collect()
}

/// Settle the NAT gateway attachments of ONE firewall whose gateway the clock has already
/// made due, against what Amazon EC2 reports about those gateways.
///
/// The NAT gateway half of [`super::firewall_endpoints::settle_placements`], and the same
/// discipline: an attachment that has been `CREATING` for its firewall's provisioning span is
/// owed its gateway at that instant whether or not anybody asked, so the operation that
/// REPORTS a firewall's attachments drives this before it answers — and reports an attachment
/// `READY` only once EC2 says its gateway can process traffic, which is the one thing
/// `NatGatewayAttachment$Status` `READY` promises. No store guard is held across the hop, and
/// nothing is refused: an ask EC2 does not answer leaves the attachment `CREATING`, the state
/// it was already in.
pub async fn settle_attachments<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    engine: &Eng,
    region: &str,
    key: &str,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let now = SystemTime::now();
    let due: Vec<String> = {
        let state = state.lock();
        state
            .firewalls
            .get(key)
            .map(|record| record.nat_gateways_awaiting_service(now))
            .unwrap_or_default()
    };
    if due.is_empty() {
        return;
    }
    let available = available(ctx, budget, region, &due).await;
    if available.is_empty() {
        return;
    }
    let mut state = state.lock();
    if let Some(record) = state.firewalls.get_mut(key) {
        for nat_gateway_id in available {
            record.nat_gateway_in_service(&nat_gateway_id);
        }
        record.settle(SystemTime::now());
    }
}

/// Ask Amazon EC2 to delete the NAT gateways `nat_gateway_ids` names, as the firewall that
/// cascade-deletes them goes away.
///
/// There is nothing to report back: the firewall is gone from this service's record either
/// way, and a gateway EC2 could not be asked about is traced at `warn` rather than failing
/// the delete that owns it — the same discipline
/// [`super::firewall_endpoints::remove`] takes for a firewall's endpoints.
pub async fn remove(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    budget: &super::peer_answers::Budget,
    region: &str,
    nat_gateway_ids: Vec<String>,
) {
    if nat_gateway_ids.is_empty() {
        return;
    }
    let Some(client) = ec2_client(ctx, region) else {
        ::tracing::warn!("there is no Amazon EC2 in this process to delete a NAT gateway in");
        return;
    };
    for nat_gateway_id in nat_gateway_ids {
        if budget.spent() {
            ::tracing::warn!(
                "a cascade-deleted NAT gateway was not deleted in Amazon EC2: this request had \
                 already spent the bound it waits on peers with"
            );
            break;
        }
        let answer = budget
            .answered(
                "the NAT gateways a cascade delete takes away",
                client
                    .delete_nat_gateway()
                    .nat_gateway_id(&nat_gateway_id)
                    .send(),
            )
            .await;
        match answer {
            Some(Ok(_)) => {}
            Some(Err(error)) => ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a cascade-deleted NAT gateway could not be deleted in Amazon EC2"
            ),
            None => ::tracing::warn!(
                "a cascade-deleted NAT gateway was not deleted in Amazon EC2: it did not answer \
                 within the bound"
            ),
        }
    }
}
