// SPDX-License-Identifier: CC0-1.0

//! WHICH `execute-api` names of this account's REST APIs exist in PUBLIC DNS, and which do not.
//!
//! "Clients can invoke your API with the default
//! `https://{api_id}.execute-api.{region}.amazonaws.com` endpoint"
//! (`RestApi$disableExecuteApiEndpoint`) — that is the name a client resolves to reach an API,
//! and it is a name of the `execute-api` endpoint zone rather than of a zone this service owns.
//! A PRIVATE API has no such endpoint at all: `EndpointConfiguration$types` names `PRIVATE` for
//! "a private API", one reached through the interface VPC endpoints
//! `EndpointConfiguration$vpcEndpointIds` names, whose own private hosted zone is what answers
//! the API's name — inside the VPC that holds the endpoint and nowhere else. So the API's name
//! is a name that DOES NOT EXIST for a client asking anywhere else, which is what this answers.
//! The same holds of a name of that zone no API of the account is reached at: the zone publishes
//! one name per API endpoint, so a label naming no API — and one naming an API created in
//! another Region — is a name that does not exist rather than one a resolver could not decide.
//!
//! This is the DNS half of the same fact the data plane serves: a request that did reach this
//! emulator on a private API's own endpoint host is refused there, because no endpoint of the
//! API answers it (`crate::service::invoke`). A resolver asking BEFORE any request is sent is
//! answered here, so a client outside the VPC never reaches the API at all rather than being
//! told it may not use it.
//!
//! The ONE name of that zone this service does publish ADDRESSES for is the ENDPOINT-SPECIFIC
//! name of an API at an interface VPC endpoint,
//! `{api-id}-{vpce-id}.execute-api.{region}.amazonaws.com`: "a list of VpcEndpointIds of an API
//! (RestApi) against which to create Route53 ALIASes" (`EndpointConfiguration$vpcEndpointIds`)
//! is the record behind it, so the name exists exactly while the API's own endpoint
//! configuration carries that endpoint and stands for the endpoint's own network interfaces
//! ([`PublishedExecuteApiNames::endpoint_specific_answer`]).
//!
//! The names are answered through the register the owning service records itself in
//! ([`::service_common::published_resource_names`]), which is what the resolvers of this
//! emulator ask: this service is recorded when it is mounted
//! ([`register_published_execute_api_names`]) and every question is answered out of this
//! service's own store, so an API whose endpoint configuration has just been created, updated
//! or deleted is answered out of what the store holds NOW and nothing is duplicated anywhere.
//!
//! What this says nothing about is every OTHER name: a name that is not an `execute-api`
//! endpoint host at all — the endpoint-specific name of an interface VPC endpoint, the zone
//! itself, another service's endpoint — is left to the resolver that asked, which goes on with
//! its own reading of it; this register "decides nothing itself" for a name no service covers.
//!
//! LOCK ORDER: only this service's own store is taken, for the one reading, and no other lock
//! is held while it is.

use ::std::net::IpAddr;
use ::std::sync::Arc;

use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames, ZoneAuthority,
};

use super::ComAmazonawsApigatewayBackplanecontrolserviceState;

/// The signing name this service's published names are recorded under: the name of the surface
/// that SERVES them, which is the `execute-api` data plane the host addresses rather than the
/// control plane that holds the records.
const EXECUTE_API_SIGNING_NAME: &str = "execute-api";

/// The label that follows the API id in an `execute-api` endpoint host:
/// `{api-id}.execute-api.{region}.amazonaws.com`.
const EXECUTE_API_LABEL: &str = "execute-api";

/// What separates the API id from the VPC endpoint id in the ENDPOINT-SPECIFIC name of a private
/// API: `{api-id}-{vpce-id}.execute-api.{region}.amazonaws.com`, the endpoint id carrying the
/// prefix Amazon EC2 mints one under.
const ENDPOINT_SPECIFIC_SEPARATOR: &str = "-vpce-";

/// The prefix a VPC endpoint id carries ([`ENDPOINT_SPECIFIC_SEPARATOR`] holds it too).
const VPC_ENDPOINT_ID_PREFIX: &str = "vpce-";

/// Record this service as the publisher of its APIs' `execute-api` names on `engine`, so every
/// resolver of this emulator answers them out of this service's own store.
///
/// Called when the service is mounted; mounting it again records the same reading over the same
/// store. Nothing is recorded on an engine that vends no register or no store of this service,
/// where such a name is simply one no service covers, as it was before one existed.
pub fn register_published_execute_api_names<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
) {
    let Some(register) = PublishedResourceNameRegister::of(engine) else {
        return;
    };
    let Some(state) = super::service_state(engine) else {
        return;
    };
    register.registering(
        EXECUTE_API_SIGNING_NAME,
        Arc::new(PublishedExecuteApiNames {
            state,
            // The interfaces of an endpoint a record of this service POINTS AT are Amazon EC2's
            // records, read off the same shared engine; an engine that mounts no EC2 answers no
            // endpoint-specific name, there being no endpoint of the account at all.
            endpoints: ::service_com_amazonaws_ec2_amazonec2::state::service_state(engine),
        }),
    );
}

/// The `execute-api` names this service answers for, read off the store that holds the APIs.
struct PublishedExecuteApiNames {
    /// The ONE shared store the control plane writes, so a name is answered out of the API a
    /// create, an update or a delete has just persisted.
    state: ::engine::ServiceState<ComAmazonawsApigatewayBackplanecontrolserviceState>,
    /// The store that holds the account's VPC ENDPOINTS and the interfaces they are served
    /// through, which is what an endpoint-specific name of an API stands for.
    endpoints: Option<
        ::engine::ServiceState<
            ::service_com_amazonaws_ec2_amazonec2::state::ComAmazonawsEc2Amazonec2State,
        >,
    >,
}

impl PublishedResourceNames for PublishedExecuteApiNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let host = execute_api_endpoint_host(name)?;
        // The ENDPOINT-SPECIFIC name of an API at one interface VPC endpoint, which is a record
        // of ITS OWN rather than the API's default endpoint host.
        if let Some((api_id, vpc_endpoint_id)) = endpoint_specific_labels(&host.api_id) {
            return Some(self.endpoint_specific_answer(&host, &api_id, &vpc_endpoint_id));
        }
        let store = self.state.lock();
        // Which API of this account, if any, SERVES this endpoint host: one held under that id,
        // created in the Region the host carries — the same id under another Region's endpoint
        // zone addresses no API of this account — and reached on its own `execute-api` endpoint,
        // which a PRIVATE API has none of (`EndpointConfiguration$types` names `PRIVATE` for "a
        // private API", reached through the interface VPC endpoints whose own private hosted
        // zone answers the name, inside the VPC that holds the endpoint and nowhere else).
        let served = store.rest_apis.get(&host.api_id).is_some_and(|api| {
            api.arn_region().eq_ignore_ascii_case(&host.region) && !super::is_private_api(api)
        });
        // A name of this zone that NO endpoint serves does not exist: the endpoint zone is
        // published by AWS and holds a name per API endpoint, so a label naming no API of the
        // account — and the host of an API whose endpoint is somewhere else entirely — is a name
        // the zone's own authority says nothing is published under, which is what lets a client
        // tell "no such API" from "resolution broke".
        (!served).then(|| PublishedNameAnswer::Nonexistent(endpoint_zone(&host.zone)))
    }
}

impl PublishedExecuteApiNames {
    /// What the ENDPOINT-SPECIFIC name of the API `api_id` at the VPC endpoint `vpc_endpoint_id`
    /// stands for: the addresses of that endpoint's own network interfaces where the API is
    /// ASSOCIATED with it, and the name that does not exist where it is not.
    ///
    /// "A list of VpcEndpointIds of an API (RestApi) against which to create Route53 ALIASes"
    /// (`EndpointConfiguration$vpcEndpointIds`): the record behind this name is created for the
    /// endpoints the API's own endpoint configuration names, so the name EXISTS exactly while
    /// that list carries the endpoint — a `CreateRestApi` or an `UpdateRestApi` that adds the
    /// endpoint publishes it and one that takes it away withdraws it. An alias points AT the
    /// endpoint, so what it resolves to is the endpoint's own interfaces, read off the service
    /// that owns them ([`::service_com_amazonaws_ec2_amazonec2::state::vpc_endpoint_interface_addresses`])
    /// rather than out of a second reading kept here.
    ///
    /// An endpoint the account no longer has, and one not in service yet, resolves to no address:
    /// the name is then published over nothing, which is the name that does not exist.
    fn endpoint_specific_answer(
        &self,
        host: &EndpointHost,
        api_id: &str,
        vpc_endpoint_id: &str,
    ) -> PublishedNameAnswer {
        let associated = {
            let store = self.state.lock();
            store.rest_apis.get(api_id).is_some_and(|api| {
                api.arn_region().eq_ignore_ascii_case(&host.region)
                    && api.endpoint_configuration.as_ref().is_some_and(|configuration| {
                        configuration
                            .vpc_endpoint_ids
                            .iter()
                            .flatten()
                            .any(|held| held.eq_ignore_ascii_case(vpc_endpoint_id))
                    })
            })
        };
        let addresses: Vec<IpAddr> = if associated {
            self.endpoints.as_ref().map_or_else(Vec::new, |endpoints| {
                let store = endpoints.lock();
                ::service_com_amazonaws_ec2_amazonec2::state::vpc_endpoint_interface_addresses(
                    &store,
                    vpc_endpoint_id,
                )
                .iter()
                .filter_map(|address| address.parse::<IpAddr>().ok())
                .collect()
            })
        } else {
            Vec::new()
        };
        if addresses.is_empty() {
            return PublishedNameAnswer::Nonexistent(endpoint_zone(&host.zone));
        }
        PublishedNameAnswer::Addresses(addresses)
    }
}

/// The API and the VPC ENDPOINT the first label of an endpoint-specific `execute-api` host names
/// — `{api-id}-{vpce-id}` — or `None` for a label that is an API id on its own.
///
/// The endpoint id is the LAST such identifier the label carries, an API id being minted without
/// the prefix a VPC endpoint id carries, so a label is read as the API it names and the endpoint
/// it is qualified by. A label that is nothing but an endpoint id names no API, and one whose
/// endpoint id is the prefix alone names no endpoint.
fn endpoint_specific_labels(first_label: &str) -> Option<(String, String)> {
    let (api_id, endpoint) = first_label.rsplit_once(ENDPOINT_SPECIFIC_SEPARATOR)?;
    if api_id.is_empty() || endpoint.is_empty() || !endpoint.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some((
        api_id.to_string(),
        format!("{VPC_ENDPOINT_ID_PREFIX}{endpoint}"),
    ))
}

/// One `execute-api` endpoint host taken apart: the API it names, the Region label it carries
/// and the endpoint zone it sits under.
#[derive(Debug, PartialEq, Eq)]
struct EndpointHost {
    /// The first label, which is the API's own identifier.
    api_id: String,
    /// The Region label, which is the Region the API it names was created in.
    region: String,
    /// The zone the name sits under — the Region's endpoint zone, whose own authority states
    /// that a name it publishes nothing under does not exist.
    zone: String,
}

/// An `execute-api` endpoint host taken apart — the host AWS publishes for an API's default
/// endpoint — or `None` for a name that is not one.
///
/// The shape is `{api-id}.execute-api.{region}.<endpoint zone>`: a first label naming the API,
/// the [`EXECUTE_API_LABEL`] label or one of the endpoint VARIANTS AWS spells with a suffix
/// after a hyphen (`execute-api-fips`), a Region label, and one of the zones AWS publishes its
/// endpoints in (`::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, the
/// tree's one list of them). The ENDPOINT-SPECIFIC name of an interface VPC endpoint
/// (`{vpc-endpoint-id}.execute-api.{region}.vpce.amazonaws.com`) carries a label between the
/// Region and the zone, so it is not read as an API's own endpoint host — it is the endpoint's,
/// and the endpoint answers it wherever its interfaces are.
///
/// The name is read as a DNS name is: without the root dot a resolver may hand on, and without
/// regard to case (RFC 4343). The API id is answered case-folded, which is the case API Gateway
/// mints an id in.
fn execute_api_endpoint_host(name: &str) -> Option<EndpointHost> {
    let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
    let zone = ::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES
        .iter()
        .find(|suffix| asked.ends_with(*suffix))?;
    let named = asked.strip_suffix(*zone)?;
    let labels: Vec<&str> = named.split('.').collect();
    let [api_id, execute_api, region] = labels.as_slice() else {
        return None;
    };
    let is_execute_api = *execute_api == EXECUTE_API_LABEL
        || execute_api
            .strip_prefix(EXECUTE_API_LABEL)
            .is_some_and(|variant| variant.starts_with('-') && variant.len() > 1);
    if api_id.is_empty() || region.is_empty() || !is_execute_api {
        return None;
    }
    Some(EndpointHost {
        api_id: (*api_id).to_string(),
        region: (*region).to_string(),
        // The zone the name sits under, which is the endpoint zone of the Region — the zone
        // whose own authority states that a name it publishes nothing under does not exist.
        zone: format!("{execute_api}.{region}{zone}"),
    })
}

/// The AUTHORITY the `execute-api` endpoint zone states for a name it publishes nothing under:
/// that zone's own `SOA`, which a negative answer carries so a resolver can cache the absence
/// (RFC 2308 §3).
///
/// The PRIMARY NAME SERVER is this machine's own name
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]): the names are answered by the
/// resolvers of this emulator, which run here, and no name-server host is published for the
/// zone — so the record names where the authority really is rather than a host of AWS's own that
/// nothing here answers at. The fields that follow it, and the record's TTL, are the tree's one
/// reading of what the `SOA` of a zone Amazon Web Services operates carries
/// ([`::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL`]), so two negative answers of this
/// emulator cannot state different ones.
fn endpoint_zone(zone: &str) -> ZoneAuthority {
    ZoneAuthority {
        zone: zone.to_string(),
        start_of_authority: format!(
            "{}. {}",
            ::service_common::data_plane_addressing::LOOPBACK_ZONE,
            ::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL
        ),
        ttl: ::service_common::dns_record_wire::ZONE_SOA_TTL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a name is an API's own `execute-api` endpoint host when it carries the API id, the
    /// `execute-api` label (or one of its endpoint variants), a Region label and an endpoint
    /// zone AWS publishes — and nothing else is one.
    ///
    /// The rows span what the reading generalises over: the zones AWS publishes its endpoints in,
    /// the spellings a resolver hands a name in (the root dot, another case), the endpoint
    /// variant spelling, and the names outside the class (the endpoint-specific name of an
    /// interface VPC endpoint, the zone itself, a host carrying an extra label, another service's
    /// endpoint and a name of somebody else's zone).
    #[test]
    fn only_an_apis_own_endpoint_host_is_read_as_one() {
        // (case, the name asked about, the API id, the Region and the zone it names)
        type Row<'a> = (&'a str, &'a str, Option<(&'a str, &'a str, &'a str)>);
        let rows: &[Row<'_>] = &[
            (
                "an API's own endpoint host",
                "abc1230000.execute-api.us-west-2.amazonaws.com",
                Some((
                    "abc1230000",
                    "us-west-2",
                    "execute-api.us-west-2.amazonaws.com",
                )),
            ),
            (
                "the same name spelled with the root and in capitals",
                "ABC1230000.EXECUTE-API.US-WEST-2.AMAZONAWS.COM.",
                Some((
                    "abc1230000",
                    "us-west-2",
                    "execute-api.us-west-2.amazonaws.com",
                )),
            ),
            (
                "an endpoint host in the China partition's zone",
                "abc1230000.execute-api.cn-north-1.amazonaws.com.cn",
                Some((
                    "abc1230000",
                    "cn-north-1",
                    "execute-api.cn-north-1.amazonaws.com.cn",
                )),
            ),
            (
                "the dual-stack zone",
                "abc1230000.execute-api.eu-west-3.api.aws",
                Some(("abc1230000", "eu-west-3", "execute-api.eu-west-3.api.aws")),
            ),
            (
                "an endpoint variant AWS spells with a suffix",
                "abc1230000.execute-api-fips.us-west-2.amazonaws.com",
                Some((
                    "abc1230000",
                    "us-west-2",
                    "execute-api-fips.us-west-2.amazonaws.com",
                )),
            ),
            (
                "the endpoint-specific name of an interface VPC endpoint",
                "vpce-0123456789abcdef0.execute-api.us-west-2.vpce.amazonaws.com",
                None,
            ),
            ("the endpoint zone itself", "execute-api.us-west-2.amazonaws.com", None),
            (
                "a host carrying a label in front of the API id",
                "stage.abc1230000.execute-api.us-west-2.amazonaws.com",
                None,
            ),
            (
                "another service's endpoint host",
                "abc1230000.s3.us-west-2.amazonaws.com",
                None,
            ),
            (
                "a label that merely begins with the endpoint label",
                "abc1230000.execute-apifoo.us-west-2.amazonaws.com",
                None,
            ),
            ("a name of somebody else's zone", "api.example.com", None),
        ];
        for (case, name, expected) in rows {
            let answered = execute_api_endpoint_host(name);
            let expected = expected.map(|(api_id, region, zone)| EndpointHost {
                api_id: api_id.to_string(),
                region: region.to_string(),
                zone: zone.to_string(),
            });
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
