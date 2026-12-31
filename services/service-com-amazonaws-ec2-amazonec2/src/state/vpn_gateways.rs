// SPDX-License-Identifier: CC0-1.0

//! The virtual private gateway store: the record one is held as, the catalogs its members are
//! drawn from, what storing one charges, the refusals a request naming one is answered with, and
//! the writers every create, report and delete of one goes through.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and re-exported
//! from it, so a handler reaches these as `crate::state::<item>` like every other primitive there.

use super::*;

/// The id prefix EC2 gives a virtual private gateway (`vgw-0123456789abcdef0`), which
/// [`ComAmazonawsEc2Amazonec2State::next_id`] mints the long form of.
pub const VPN_GATEWAY_ID_PREFIX: &str = "vgw";

/// `VpnState`'s `pending` member: a gateway a create has just minted, which is not usable
/// yet. The generated catalog of the four states is
/// [`crate::ops::types::VPN_STATE_VALUES`].
pub const VPN_GATEWAY_STATE_PENDING: &str = "pending";

/// `VpnState`'s `available` member: a gateway that has finished coming up.
pub const VPN_GATEWAY_STATE_AVAILABLE: &str = "available";

/// `VpnState`'s `deleting` member: a gateway a delete has started on, which is not gone yet.
pub const VPN_GATEWAY_STATE_DELETING: &str = "deleting";

/// `VpnState`'s `deleted` member: a gateway whose deletion has finished. The enum carries
/// this state, so a deleted gateway is still a gateway `DescribeVpnGateways` reports rather
/// than a record that vanished.
pub const VPN_GATEWAY_STATE_DELETED: &str = "deleted";

/// `GatewayType`'s only member: "Currently the only supported type is `ipsec.1`"
/// (`DescribeVpnGatewaysRequest$Filters`). The generated catalog is
/// [`crate::ops::types::GATEWAY_TYPE_VALUES`].
pub const GATEWAY_TYPE_IPSEC_1: &str = "ipsec.1";

/// The `ResourceType` a `CreateVpnGateway` tag specification may name: the virtual private
/// gateway it creates ("The tags to apply to the virtual private gateway",
/// `CreateVpnGatewayRequest$TagSpecifications`).
pub const RESOURCE_TYPE_VPN_GATEWAY: &str = "vpn-gateway";

/// EC2's error code for a request naming a virtual private gateway id this account holds no
/// gateway for.
pub const INVALID_VPN_GATEWAY_ID_NOT_FOUND: &str = "InvalidVpnGatewayID.NotFound";

/// EC2's error code for a request naming something that is not a virtual private gateway id
/// at all, so there is nothing to look up.
pub const INVALID_VPN_GATEWAY_ID_MALFORMED: &str = "InvalidVpnGatewayID.Malformed";

/// EC2's error code for a create that would take the account past its virtual private
/// gateway quota.
pub const VPN_GATEWAY_LIMIT_EXCEEDED: &str = "VpnGatewayLimitExceeded";

/// The largest number of virtual private gateways this in-memory store holds.
///
/// A capacity bound in the same style as [`MAX_TRANSIT_GATEWAYS`], not an AWS quota: each
/// gateway is a record in this process's memory, so the number a caller can create has to be
/// finite. [`ComAmazonawsEc2Amazonec2State::has_vpn_gateway_capacity`] is the predicate a
/// writer asks before inserting; a create past it refuses with
/// [`vpn_gateway_limit_exceeded`].
pub const MAX_VPN_GATEWAYS: usize = 1_000;

/// One stored virtual private gateway: what every operation that reports one answers with,
/// plus the move the clock owes it.
#[derive(Debug, Clone)]
pub struct VpnGatewayRecord {
    /// The gateway as `CreateVpnGateway` and `DescribeVpnGateways` report it.
    pub view: VpnGateway,
    /// The state this gateway is due to move to, while it is in a non-terminal one:
    /// `available` after a create, `deleted` after a delete. `None` once nothing is owed.
    pub pending: Option<PendingStateMove>,
}

/// Everything [`ComAmazonawsEc2Amazonec2State::insert_vpn_gateway`] needs that it does not
/// derive itself: what the REQUEST said.
#[derive(Debug, Clone)]
pub struct VpnGatewaySpec {
    /// "The type of VPN connection this virtual private gateway supports"
    /// (`CreateVpnGatewayRequest$Type`) — the modelled `GatewayType`, which the boundary
    /// validator has already held to [`GATEWAY_TYPE_IPSEC_1`].
    pub gateway_type: String,
    /// The Availability Zone the gateway REPORTS
    /// (`VpnGateway$AvailabilityZone`) — "This field may be empty or not returned", and a
    /// virtual private gateway is a regional object, so `CreateVpnGateway` leaves it absent
    /// whatever `CreateVpnGatewayRequest$AvailabilityZone` named.
    pub availability_zone: Option<String>,
    /// The resolved Amazon-side ASN ([`private_amazon_side_asn`]).
    pub amazon_side_asn: i64,
    /// The tags of a `vpn-gateway` tag specification.
    pub tags: Vec<Tag>,
}

/// The caller-chosen bytes one stored virtual private gateway holds: its tags and the
/// Availability Zone name the request named. Everything else on the record — the id, the
/// state, the type, the ASN — is derived by this module or bounded by the model, so it is
/// fixed-size.
///
/// The ONE definition of that charge: `CreateVpnGateway` asks it before the write and
/// [`ComAmazonawsEc2Amazonec2State::insert_vpn_gateway`] charges exactly it.
pub fn vpn_gateway_payload_bytes(spec: &VpnGatewaySpec) -> usize {
    tag_list_bytes(&spec.tags)
        .saturating_add(spec.availability_zone.as_deref().map_or(0, str::len))
}

/// Refuse a request that named a virtual private gateway id this account holds no gateway
/// for: HTTP 400 [`INVALID_VPN_GATEWAY_ID_NOT_FOUND`], worded by the one place this module
/// words a missing resource id ([`id_not_found`]).
pub fn invalid_vpn_gateway_id_not_found<E>(vpn_gateway_id: &str) -> Scaffolded<E> {
    id_not_found(
        INVALID_VPN_GATEWAY_ID_NOT_FOUND,
        "vpnGateway ID",
        vpn_gateway_id,
    )
}

/// Refuse a create that would take the store past [`MAX_VPN_GATEWAYS`]: HTTP 400
/// [`VPN_GATEWAY_LIMIT_EXCEEDED`].
pub fn vpn_gateway_limit_exceeded<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        VPN_GATEWAY_LIMIT_EXCEEDED,
        400,
        format!(
            "The maximum number of virtual private gateways has been reached \
             ({MAX_VPN_GATEWAYS})"
        ),
    )
}

/// EC2's error code for an attach that would give one virtual private gateway a second VPC,
/// which is one more VPC than a gateway may be attached to.
///
/// "You can attach one virtual private gateway to a VPC at a time" (Amazon VPC User Guide,
/// "Site-to-Site VPN"), so a gateway already attached to a VPC is at its attachment limit: the
/// refusal is about that LIMIT, not about a conflict with the other side of an association,
/// which is why it is this code rather than the association one.
pub const VPN_GATEWAY_ATTACHMENT_LIMIT_EXCEEDED: &str = "VpnGatewayAttachmentLimitExceeded";

/// Refuse an attach of a gateway that already attaches a VPC: HTTP 400
/// [`VPN_GATEWAY_ATTACHMENT_LIMIT_EXCEEDED`], in EC2's published sentence for that code — it
/// names neither the gateway nor the VPC, so nothing of the request is interpolated into it.
pub fn vpn_gateway_attachment_limit_exceeded<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        VPN_GATEWAY_ATTACHMENT_LIMIT_EXCEEDED,
        400,
        "You've reached the limit on the number of VPCs that can be attached to the specified \
         virtual private gateway.",
    )
}

impl ComAmazonawsEc2Amazonec2State {
    /// Whether another virtual private gateway fits inside the store's ceiling
    /// ([`MAX_VPN_GATEWAYS`]).
    ///
    /// The same contract as [`Self::has_transit_gateway_capacity`]: a create asks first and
    /// refuses with [`vpn_gateway_limit_exceeded`] when it answers `false`.
    pub fn has_vpn_gateway_capacity(&self) -> bool {
        self.vpn_gateways.len() < MAX_VPN_GATEWAYS
    }

    /// Insert a virtual private gateway in `pending`, and answer the `VpnGatewayId` it was
    /// given — or `None` when the store has no room for it, which is a create that stored
    /// nothing at all.
    ///
    /// Everything the service itself owns is derived here rather than taken from the caller
    /// — the id and the state — so two writers cannot report the same gateway differently.
    /// Like [`Self::insert_transit_gateway`], BOTH ceilings are asked here before anything is
    /// minted or charged: the record count ([`Self::has_vpn_gateway_capacity`]) and the
    /// store's byte budget ([`Self::would_exceed_stored_bytes`]) over the caller-chosen bytes
    /// of the record ([`vpn_gateway_payload_bytes`]). Charging is not gating, so a writer that
    /// forgot to ask cannot take this store past either bound; the handler asks the same two
    /// questions first so it can word the refusal. The clock-owed `available` move is
    /// recorded rather than slept for.
    pub fn insert_vpn_gateway(&mut self, spec: VpnGatewaySpec) -> Option<String> {
        let charge = vpn_gateway_payload_bytes(&spec);
        if !self.has_vpn_gateway_capacity() || self.would_exceed_stored_bytes(charge) {
            return None;
        }
        let vpn_gateway_id = self.next_id(VPN_GATEWAY_ID_PREFIX);
        self.add_stored_bytes(charge);
        let view = VpnGateway {
            vpn_gateway_id: Some(vpn_gateway_id.clone()),
            state: Some(VPN_GATEWAY_STATE_PENDING.to_string()),
            r#type: Some(spec.gateway_type),
            availability_zone: spec.availability_zone,
            amazon_side_asn: Some(spec.amazon_side_asn),
            // "Any VPCs attached to the virtual private gateway"
            // (`VpnGateway$VpcAttachments`): a gateway is created detached — "You must
            // first attach the virtual private gateway to the VPC" is `AttachVpnGateway`'s
            // job — so it carries no attachment yet.
            vpc_attachments: Some(Vec::new()),
            tags: Some(spec.tags),
        };
        self.vpn_gateways.insert(
            vpn_gateway_id.clone(),
            VpnGatewayRecord {
                view,
                // What the clock now owes this gateway: `available`, one TRANSITION_DELAY
                // from now — the same span, off the same monotonic clock, as a VPC's
                // pending move.
                pending: Some(PendingStateMove::starting_now(VPN_GATEWAY_STATE_AVAILABLE)),
            },
        );
        Some(vpn_gateway_id)
    }

    /// The virtual private gateway `vpn_gateway_id` names, refusing an id that is not shaped
    /// like one with [`INVALID_VPN_GATEWAY_ID_MALFORMED`] and one the account holds no
    /// gateway for with [`INVALID_VPN_GATEWAY_ID_NOT_FOUND`] — in that order, so "not a
    /// virtual private gateway id" is never reported as "no such gateway".
    pub fn require_vpn_gateway<E>(
        &self,
        vpn_gateway_id: &str,
    ) -> Result<&VpnGatewayRecord, Scaffolded<E>> {
        require_well_formed_id(
            VPN_GATEWAY_ID_PREFIX,
            vpn_gateway_id,
            INVALID_VPN_GATEWAY_ID_MALFORMED,
        )?;
        self.vpn_gateways
            .get(vpn_gateway_id)
            .ok_or_else(|| invalid_vpn_gateway_id_not_found(vpn_gateway_id))
    }

    /// [`Self::require_vpn_gateway`], for a writer: the same two refusals in the same order,
    /// handing back the record to change.
    pub fn require_vpn_gateway_mut<E>(
        &mut self,
        vpn_gateway_id: &str,
    ) -> Result<&mut VpnGatewayRecord, Scaffolded<E>> {
        require_well_formed_id(
            VPN_GATEWAY_ID_PREFIX,
            vpn_gateway_id,
            INVALID_VPN_GATEWAY_ID_MALFORMED,
        )?;
        self.vpn_gateways
            .get_mut(vpn_gateway_id)
            .ok_or_else(|| invalid_vpn_gateway_id_not_found(vpn_gateway_id))
    }
}
