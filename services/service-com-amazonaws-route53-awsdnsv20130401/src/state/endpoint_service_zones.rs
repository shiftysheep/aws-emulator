// SPDX-License-Identifier: CC0-1.0

//! The private hosted zones an Amazon Web Services SERVICE owns in a VPC — the zones an
//! interface VPC endpoint with private DNS gives the VPC it was created in — as this service
//! reports and refuses them.
//!
//! "Lists all the private hosted zones that a specified VPC is associated with, regardless of
//! which Amazon Web Services account or Amazon Web Services service owns the hosted zones. The
//! HostedZoneOwner structure in the response contains one of the following values: An
//! OwningAccount element … An OwningService element, which identifies the Amazon Web Services
//! service that created and owns the hosted zone" (`ListHostedZonesByVPC`). An interface VPC
//! endpoint created with private DNS is the standing case: Amazon VPC gives the VPC one private
//! hosted zone per private DNS name of the endpoint's service, holding the record set that makes
//! the service's public name resolve to the endpoint inside the VPC, and that zone belongs to the
//! SERVICE rather than to the account that created the endpoint.
//!
//! Two things follow for this service, and both are read here rather than recorded a second time:
//!
//! * a VPC's listing reports those zones beside the account's own, each with the service that
//!   owns it ([`service_owned_zones_of_vpc`]);
//! * a zone the account does not own is a zone it cannot READ: `GetHostedZone` and
//!   `ListResourceRecordSets` addressed at one are refused `AccessDenied`
//!   ([`service_owned_zone`], [`service_owned_zone_denial`]) while the caller's own private zone
//!   in the same VPC reads back as it always did.
//!
//! WHICH zones those are is a fact of the ENDPOINT that has them: the endpoint is an Amazon EC2
//! resource, its `PrivateDnsEnabled` setting decides whether its service's zones are associated
//! with the VPC at all, and the zone of each name it intercepts is carried on the endpoint's own
//! DNS entries. So the set is read out of that store through the shared engine, exactly as the
//! account's VPC inventory is ([`super::account_vpcs`]) — turning private DNS off takes the zones
//! out of the VPC's listing because it takes them off the endpoint, and nothing here can drift
//! from it.
//!
//! A pure read of this service's own state: the only write it makes is in the Amazon EC2 store,
//! and it is the one that store already OWED — the endpoint's `pending` -> `available` move and
//! the private hosted zone each intercepted name is published under, both due at the instant the
//! clock passed them whether or not anybody called
//! ([`ec2::state::ComAmazonawsEc2Amazonec2State::materialize_due_transitions`]). Without it a
//! client that only ever asks Route 53 would never see the zone the endpoint already has. That
//! store's lock is taken for one pass and released before returning, and a handler calls this with
//! no lock of its own held, so the two stores are never locked at once.

use ::service_com_amazonaws_ec2_amazonec2 as ec2;

/// One private hosted zone of a VPC that an Amazon Web Services service owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceOwnedZone {
    /// The zone's id, as this service reports one: the bare id, which is also what
    /// `HostedZoneSummary$HostedZoneId` carries.
    pub id: String,
    /// The zone's domain name, in the canonical form this service stores and returns every name
    /// in ([`super::canonical_dns_name`]).
    pub name: String,
    /// "An OwningService element, which identifies the Amazon Web Services service that created
    /// and owns the hosted zone" (`HostedZoneOwner$OwningService`): the service principal of the
    /// service the endpoint reaches.
    pub owning_service: String,
}

/// The service-owned private hosted zones the VPC `vpc_id` is associated with, in zone-id order.
///
/// Empty for a VPC no interface endpoint with private DNS was created in, and on an engine
/// carrying no Amazon EC2 store — with no endpoint inventory to read, no service has given the
/// VPC a zone.
pub fn service_owned_zones_of_vpc<Eng: Send + Sync + 'static>(
    engine: &Eng,
    vpc_id: &str,
) -> Vec<ServiceOwnedZone> {
    let Some(state) = ec2::state::service_state(engine) else {
        return Vec::new();
    };
    let held = {
        let mut store = state.lock();
        // The move the endpoint store already owed, applied before it is read: an endpoint comes
        // into service, and the zone of each name it intercepts is published, at the instant the
        // clock passed them.
        store.materialize_due_transitions();
        ec2::state::endpoint_private_hosted_zones(&store, Some(vpc_id))
    };
    let mut zones: Vec<ServiceOwnedZone> = held.into_iter().map(of_endpoint_zone).collect();
    zones.sort_by(|left, right| left.id.cmp(&right.id));
    zones.dedup_by(|left, right| left.id == right.id);
    zones
}

/// The service-owned private hosted zone `zone_id` names, whichever VPC it belongs to, or `None`
/// for an id no service owns a zone under.
///
/// What a read addressed at a bare zone id asks: the caller holds the id out of a listing and
/// nothing else, so the question is whether that id names a zone of a service rather than one of
/// this account's own.
pub fn service_owned_zone<Eng: Send + Sync + 'static>(
    engine: &Eng,
    zone_id: &str,
) -> Option<ServiceOwnedZone> {
    let state = ec2::state::service_state(engine)?;
    let held = {
        let mut store = state.lock();
        // The same move the listing applies, for the same reason: the zone a read is addressed at
        // was published the instant the clock passed it.
        store.materialize_due_transitions();
        ec2::state::endpoint_private_hosted_zones(&store, None)
    };
    held.into_iter()
        .find(|zone| zone.hosted_zone_id == zone_id)
        .map(of_endpoint_zone)
}

/// One endpoint-owned zone as this service reports one: the endpoint's own hosted zone id, the
/// name it answers in this service's canonical spelling, and the service that owns it.
fn of_endpoint_zone(zone: ec2::state::EndpointPrivateHostedZone) -> ServiceOwnedZone {
    ServiceOwnedZone {
        id: zone.hosted_zone_id,
        name: super::canonical_dns_name(&zone.name),
        owning_service: zone.owning_service,
    }
}

/// The sentence a read of the service-owned zone `zone_id` is refused with (`AccessDenied`,
/// HTTP 403).
///
/// Built wholly from the request and the caller's identity, through the ONE wording this service
/// refuses a caller that may not reach what a request named with
/// ([`super::vpc_association_authority::not_authorized_for_resource`]): the principal that signed
/// the request, the action it performs — `operation` is the operation's own name, so the action is
/// the one a policy would have to allow — and the hosted zone it addressed, as the ARN that zone
/// is addressed by. The zone belongs to an Amazon Web Services service, so no policy of this
/// account can grant it and the caller is told which resource it was denied.
pub fn service_owned_zone_denial(caller_arn: &str, operation: &str, zone_id: &str) -> String {
    super::vpc_association_authority::not_authorized_for_resource(
        caller_arn,
        operation,
        &super::hosted_zone_arn(zone_id),
    )
}
