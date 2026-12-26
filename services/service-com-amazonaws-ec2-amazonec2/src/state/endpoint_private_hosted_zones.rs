// SPDX-License-Identifier: CC0-1.0

//! The PRIVATE HOSTED ZONES an interface VPC endpoint with private DNS gives its VPC: when they
//! are published, when they are released, and how the DNS service that lists a VPC's hosted zones
//! reaches them.
//!
//! "(Interface endpoint) Indicates whether to associate a private hosted zone with the specified
//! VPC. The private hosted zone contains a record set for the default public DNS name for the
//! service for the Region" (`CreateVpcEndpointRequest$PrivateDnsEnabled`): an endpoint created
//! with private DNS on has ONE private hosted zone per name the service publishes
//! ([`intercepted_private_dns_names`]), and that zone belongs to the Amazon Web Services SERVICE
//! the endpoint reaches rather than to the account that created the endpoint.
//!
//! The zones are the ENDPOINT's, not its announced names': an endpoint serving no interface
//! announces no DNS name at all ([`crate::ops::create_vpc_endpoint::dns_entries`]) and still has
//! the zones its setting asked for, since what the setting associates with the VPC is the zone.
//! So they are recorded against the endpoint
//! ([`ComAmazonawsEc2Amazonec2State::vpc_endpoint_private_dns_zones`]) and the entry an endpoint
//! reports for one of those names carries the id recorded here — one home for the fact, which is
//! why a listing of a VPC's zones and an endpoint's own `DnsEntries` cannot disagree.
//!
//! They follow the endpoint's own `PrivateDnsEnabled` setting: published when the endpoint comes
//! into service, which is when its names are answered at all
//! ([`ComAmazonawsEc2Amazonec2State::publish_endpoint_private_hosted_zones`]), released the
//! moment private DNS is turned off and when the endpoint is deleted
//! ([`ComAmazonawsEc2Amazonec2State::forget_endpoint_private_hosted_zones`]).
//!
//! The reading is for the DNS service that reports the hosted zones a VPC is associated with and
//! refuses reads of the ones the account does not own; that service reaches it through the shared
//! engine, with this store as the single home of the fact.

use ::std::collections::BTreeMap;

use super::*;

/// One private hosted zone an interface VPC endpoint gives its VPC, which an Amazon Web
/// Services service owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointPrivateHostedZone {
    /// The hosted zone's id, as the endpoint's own DNS entry for the name carries it
    /// (`DnsEntry$HostedZoneId`).
    pub hosted_zone_id: String,
    /// The domain the zone answers: the name the SERVICE publishes, which is the one name the
    /// zone holds a record set for.
    pub name: String,
    /// The service principal of the Amazon Web Services service that owns the zone
    /// ([`endpoint_service_principal`]).
    pub owning_service: String,
    /// The VPC the zone is associated with: the VPC the endpoint was created in.
    pub vpc_id: String,
    /// The endpoint the zone was created for, which is the resource it belongs to.
    pub vpc_endpoint_id: String,
}

/// The private hosted zones the interface endpoints of this store give their VPCs, in endpoint
/// id order and, within one endpoint, in the order the names sort.
///
/// `vpc_id` narrows the answer to one VPC — the question a listing of a VPC's hosted zones asks —
/// and `None` asks about every VPC of the store, which is the question a reader holding only a
/// zone id has.
///
/// A zone is reported while the endpoint HOLDS it: an endpoint whose private DNS is off holds
/// none, and one whose zones are not published yet — an endpoint still coming into service — has
/// none to report.
#[must_use]
pub fn endpoint_private_hosted_zones(
    store: &ComAmazonawsEc2Amazonec2State,
    vpc_id: Option<&str>,
) -> Vec<EndpointPrivateHostedZone> {
    let mut zones = Vec::new();
    for (endpoint_id, published) in &store.vpc_endpoint_private_dns_zones {
        let Some(endpoint) = store.vpc_endpoints.get(endpoint_id) else {
            continue;
        };
        if endpoint.private_dns_enabled != Some(true) {
            continue;
        }
        let Some(endpoint_vpc_id) = endpoint.vpc_id.as_deref() else {
            continue;
        };
        if vpc_id.is_some_and(|asked| asked != endpoint_vpc_id) {
            continue;
        }
        let Some(owning_service) = endpoint
            .service_name
            .as_deref()
            .and_then(endpoint_service_principal)
        else {
            continue;
        };
        for (name, hosted_zone_id) in published {
            zones.push(EndpointPrivateHostedZone {
                hosted_zone_id: hosted_zone_id.clone(),
                name: name.clone(),
                owning_service: owning_service.clone(),
                vpc_id: endpoint_vpc_id.to_string(),
                vpc_endpoint_id: endpoint_id.clone(),
            });
        }
    }
    zones
}

/// The SERVICE PRINCIPAL of the Amazon Web Services service the endpoint service `service_name`
/// reaches — `sqs.amazonaws.com` for `com.amazonaws.<region>.sqs` — or `None` for a value that is
/// no endpoint service name at all.
///
/// A service principal is the service's own label under the Amazon Web Services domain
/// ([`SERVICE_DNS_SUFFIX`]), which is how every Amazon Web Services service is named as an actor:
/// the service label comes from the endpoint service name itself
/// ([`parse_endpoint_service_name`]), so a service of ANY Region is named the one way, the
/// principal of a service being global while its endpoint services are per Region.
#[must_use]
pub fn endpoint_service_principal(service_name: &str) -> Option<String> {
    let parsed = parse_endpoint_service_name(service_name)?;
    Some(format!("{}.{SERVICE_DNS_SUFFIX}", parsed.service))
}

impl ComAmazonawsEc2Amazonec2State {
    /// Publish the private hosted zone of every name the endpoint `endpoint_id` intercepts, and
    /// answer the zone of each of those names.
    ///
    /// One zone per published name of the service ([`intercepted_private_dns_names`]), minted
    /// through this store's own hosted-zone id mint ([`Self::mint_hosted_zone_id`]) — and a name
    /// that already has one KEEPS it, so a call that finds the zones published answers the same
    /// ids and nothing moves under a client that has already read one.
    ///
    /// An endpoint with private DNS off, and one of a type or a service that has no private hosted
    /// zone at all, publishes none: the answer is then empty and nothing is recorded.
    pub fn publish_endpoint_private_hosted_zones(
        &mut self,
        endpoint_id: &str,
    ) -> BTreeMap<String, String> {
        let Some(endpoint) = self.vpc_endpoints.get(endpoint_id) else {
            return BTreeMap::new();
        };
        if endpoint.vpc_endpoint_type.as_deref() != Some(VPC_ENDPOINT_TYPE_INTERFACE)
            || endpoint.private_dns_enabled != Some(true)
        {
            return BTreeMap::new();
        }
        let Some(service_name) = endpoint.service_name.clone() else {
            return BTreeMap::new();
        };
        let intercepted = intercepted_private_dns_names(self, &service_name);
        let mut published = self
            .vpc_endpoint_private_dns_zones
            .get(endpoint_id)
            .cloned()
            .unwrap_or_default();
        // A name the service no longer publishes has no zone of this endpoint's any more, and a
        // name it publishes that has none yet is given one.
        published.retain(|name, _| intercepted.iter().any(|published| published == name));
        for name in intercepted {
            published
                .entry(name)
                .or_insert_with(|| self.mint_hosted_zone_id());
        }
        if published.is_empty() {
            self.vpc_endpoint_private_dns_zones.remove(endpoint_id);
        } else {
            self.vpc_endpoint_private_dns_zones
                .insert(endpoint_id.to_string(), published.clone());
        }
        published
    }

    /// Release the private hosted zones the endpoint `endpoint_id` holds: the zones go with the
    /// setting that asked for them, so an endpoint whose private DNS is turned off — and one that
    /// is deleted — leaves none associated with its VPC.
    pub fn forget_endpoint_private_hosted_zones(&mut self, endpoint_id: &str) {
        self.vpc_endpoint_private_dns_zones.remove(endpoint_id);
    }

    /// Give each DNS entry of the endpoint `endpoint_id` whose name has a published private hosted
    /// zone that zone's id, leaving every other entry as it stands.
    ///
    /// The entry for a private DNS name carries the zone that ANSWERS that name
    /// (`DnsEntry$HostedZoneId`), which is the zone recorded against the endpoint — matched BY
    /// NAME, so an endpoint that announces its names in any order reports each one's own zone, and
    /// a name whose zone is not published yet keeps the sentinel the create left on it
    /// ([`HOSTED_ZONE_ID_PENDING`]).
    pub fn apply_endpoint_private_hosted_zones(&mut self, endpoint_id: &str) {
        let Some(published) = self.vpc_endpoint_private_dns_zones.get(endpoint_id).cloned() else {
            return;
        };
        let Some(endpoint) = self.vpc_endpoints.get_mut(endpoint_id) else {
            return;
        };
        for entry in endpoint.dns_entries.iter_mut().flatten() {
            let Some(name) = entry.dns_name.clone() else {
                continue;
            };
            if let Some(hosted_zone_id) = published.get(&name) {
                entry.hosted_zone_id = Some(hosted_zone_id.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a service principal is the endpoint service's own label under the Amazon Web
    /// Services domain, whichever Region or family the endpoint service name belongs to.
    #[test]
    fn the_owning_service_is_the_services_label_under_the_amazon_domain() {
        // (case, the endpoint service name, the principal it names)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a Region's own service",
                "com.amazonaws.us-west-2.sqs",
                Some("sqs.amazonaws.com"),
            ),
            (
                "a service of another Region",
                "com.amazonaws.eu-central-1.execute-api",
                Some("execute-api.amazonaws.com"),
            ),
            (
                "a service published under the api.aws label",
                "aws.api.us-east-1.s3",
                Some("s3.amazonaws.com"),
            ),
            ("a value that names no service", "sqs", None),
        ];
        for (case, service_name, expected) in rows {
            let principal = endpoint_service_principal(service_name);
            assert_eq!(
                principal.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?} for {service_name:?}, got {principal:?}"
            );
        }
    }
}
