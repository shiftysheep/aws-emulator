// SPDX-License-Identifier: CC0-1.0

//! WHICH endpoint configuration of a REST API may name VPC ENDPOINT IDS, and the one sentence
//! a configuration that names them without being private is refused with.
//!
//! `EndpointConfiguration$vpcEndpointIds` is "a list of VpcEndpointIds of an API (RestApi)
//! against which to create Route53 ALIASes. It is only supported for `PRIVATE` endpoint type",
//! and `EndpointConfiguration$types` is the list that decides that type ("`PRIVATE` for a
//! private API"). So the two members are not independent: an endpoint id belongs to a
//! configuration whose types name the private endpoint type, and a configuration that names
//! one without it describes an API that cannot exist — a public endpoint fronted by interface
//! VPC endpoints.
//!
//! The reading is one function because every write of a REST API's endpoint configuration
//! goes through it: the create's own member, the patches of an update, and the API-level
//! extension an imported definition carries. The endpoint TYPE is read exactly as every other
//! reader of a stored configuration reads it ([`super::is_private_api`]'s own rule, over the
//! configuration rather than over a stored record), so one configuration cannot be private for
//! one caller and public for another.
//!
//! Nothing here writes: it is a reading of the configuration a caller asked for, made BEFORE
//! anything is stored, so a refused request leaves no API behind in a combination AWS does not
//! admit.

use super::EndpointConfiguration;

/// The `BadRequestException` message for an endpoint configuration that names VPC endpoint ids
/// without naming the private endpoint type.
///
/// API Gateway's own sentence for it: entirely fixed text, naming the member class and the
/// endpoint type it belongs to, quoting back neither the ids the request sent nor the types it
/// named.
pub const VPC_ENDPOINTS_ONLY_FOR_PRIVATE_APIS: &str =
    "VPCEndpoints can only be specified with PRIVATE apis.";

/// Refuse an endpoint configuration that names VPC endpoint ids for an API that is not private.
///
/// `Ok(())` for a configuration that names no endpoint id at all — an absent member and a list
/// with no entry each name none — and for one whose types name the private endpoint type. `Err`
/// carries [`VPC_ENDPOINTS_ONLY_FOR_PRIVATE_APIS`], the message the operation answers its
/// `BadRequestException` with.
///
/// Called with the configuration as it would be STORED, so the endpoint type the API would
/// carry is the one read — the types the request set, or the type the service fills in for a
/// request that set none ([`super::defaulted_endpoint_configuration`]), which is a public one.
///
/// What it is asked about is a request that SPECIFIES endpoint ids: the sentence is about
/// specifying them ("VPCEndpoints can only be specified with PRIVATE apis"), so a call that
/// names none — one that only moves an API from one endpoint type to another — states nothing
/// to refuse, and what becomes of the ids such an API held is
/// [`without_vpc_endpoint_ids_of_a_public_api`].
pub fn require_private_api_for_vpc_endpoint_ids(
    configuration: Option<&EndpointConfiguration>,
) -> Result<(), String> {
    let Some(configuration) = configuration else {
        return Ok(());
    };
    let names_endpoint_ids = configuration
        .vpc_endpoint_ids
        .as_ref()
        .is_some_and(|ids| !ids.is_empty());
    if !names_endpoint_ids {
        return Ok(());
    }
    if names_the_private_endpoint_type(configuration) {
        return Ok(());
    }
    Err(VPC_ENDPOINTS_ONLY_FOR_PRIVATE_APIS.to_string())
}

/// Take the VPC endpoint ids off a configuration that no longer names the private endpoint
/// type, leaving one that does exactly as it stands.
///
/// `vpcEndpointIds` "is only supported for `PRIVATE` endpoint type", so the ids belong to the
/// private endpoint an API is reached through: an API MOVED to a public endpoint type is
/// reached at that endpoint instead and names no VPC endpoint at all. Dropping them is what
/// keeps a stored record out of the combination the refusal above exists to prevent — a public
/// endpoint fronted by interface VPC endpoints — however the record got there.
pub fn without_vpc_endpoint_ids_of_a_public_api(configuration: &mut EndpointConfiguration) {
    if !names_the_private_endpoint_type(configuration) {
        configuration.vpc_endpoint_ids = None;
    }
}

/// Whether `configuration`'s endpoint types name the private endpoint type, read exactly as
/// every other reader of a stored configuration reads it ([`super::is_private_api`]'s own rule).
fn names_the_private_endpoint_type(configuration: &EndpointConfiguration) -> bool {
    configuration
        .types
        .as_ref()
        .is_some_and(|types| types.iter().any(|kind| kind == super::PRIVATE_ENDPOINT_TYPE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        defaulted_endpoint_configuration, DEFAULT_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE,
        REGIONAL_ENDPOINT_TYPE,
    };

    /// One endpoint configuration as a request spells it.
    fn configuration(types: Option<&[&str]>, ids: Option<&[&str]>) -> EndpointConfiguration {
        EndpointConfiguration {
            types: types.map(|types| types.iter().map(ToString::to_string).collect()),
            vpc_endpoint_ids: ids.map(|ids| ids.iter().map(ToString::to_string).collect()),
            ip_address_type: None,
        }
    }

    /// RULE: an endpoint configuration may name VPC endpoint ids only when its endpoint types
    /// name the private endpoint type; naming one otherwise is refused with the service's fixed
    /// sentence.
    ///
    /// The rows span what the rule generalises over: each endpoint type the surface offers
    /// (including the one the service fills in for a request that names none), the number of ids
    /// named (none, one, several), the forms that name no id at all (an absent member, an empty
    /// list), and a private configuration beside a public one in the same list of types.
    #[test]
    fn vpc_endpoint_ids_belong_to_a_private_endpoint_configuration() {
        let endpoint = "vpce-0123456789abcdef0";
        let second = "vpce-00000000000000001";
        // (case, the types the request named, the ids it named, whether it is refused)
        type Row<'a> = (&'a str, Option<&'a [&'a str]>, Option<&'a [&'a str]>, bool);
        let rows: &[Row<'_>] = &[
            (
                "a regional api naming one endpoint id",
                Some(&[REGIONAL_ENDPOINT_TYPE]),
                Some(&[endpoint]),
                true,
            ),
            (
                "an edge-optimized api naming one endpoint id",
                Some(&[DEFAULT_ENDPOINT_TYPE]),
                Some(&[endpoint]),
                true,
            ),
            (
                "a regional api naming several endpoint ids",
                Some(&[REGIONAL_ENDPOINT_TYPE]),
                Some(&[endpoint, second]),
                true,
            ),
            (
                "an api that named no type at all, naming an endpoint id",
                None,
                Some(&[endpoint]),
                true,
            ),
            (
                "a private api naming one endpoint id",
                Some(&[PRIVATE_ENDPOINT_TYPE]),
                Some(&[endpoint]),
                false,
            ),
            (
                "a private api naming several endpoint ids",
                Some(&[PRIVATE_ENDPOINT_TYPE]),
                Some(&[endpoint, second]),
                false,
            ),
            (
                "a configuration naming PRIVATE beside REGIONAL",
                Some(&[REGIONAL_ENDPOINT_TYPE, PRIVATE_ENDPOINT_TYPE]),
                Some(&[endpoint]),
                false,
            ),
            (
                "a regional api naming no endpoint id at all",
                Some(&[REGIONAL_ENDPOINT_TYPE]),
                None,
                false,
            ),
            (
                "a regional api whose endpoint id list is empty",
                Some(&[REGIONAL_ENDPOINT_TYPE]),
                Some(&[]),
                false,
            ),
            (
                "a private api naming no endpoint id at all",
                Some(&[PRIVATE_ENDPOINT_TYPE]),
                None,
                false,
            ),
        ];
        for (case, types, ids, refused) in rows {
            // Read as the configuration would be STORED, which is how every caller of this
            // reading asks it: a request that named no type carries the service's own.
            let stored = defaulted_endpoint_configuration(Some(configuration(*types, *ids)));
            let answered = require_private_api_for_vpc_endpoint_ids(Some(&stored));
            assert_eq!(
                answered.is_err(),
                *refused,
                "case {case:?}: expected refused={refused:?}, got {answered:?}"
            );
            if *refused {
                assert_eq!(
                    answered.as_ref().err().map(String::as_str),
                    Some(VPC_ENDPOINTS_ONLY_FOR_PRIVATE_APIS),
                    "case {case:?}: expected the service's own sentence, got {answered:?}"
                );
            }
        }

        // A request that carries no endpoint configuration at all names no endpoint id either.
        let answered = require_private_api_for_vpc_endpoint_ids(None);
        assert!(
            answered.is_ok(),
            "case \"no endpoint configuration at all\": expected it to be accepted, got \
             {answered:?}"
        );
    }
}
