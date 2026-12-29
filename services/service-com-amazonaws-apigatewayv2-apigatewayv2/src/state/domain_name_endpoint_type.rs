// SPDX-License-Identifier: CC0-1.0

//! Which `EndpointType` a custom domain name of this api type is served through, and the
//! sentence a configuration naming any other is refused with.
//!
//! A module of its own under [`crate::state`], because both writers of a domain name —
//! `CreateDomainName` and `UpdateDomainName` — resolve every entry of
//! `DomainNameConfigurations` through the one resolver they share
//! ([`crate::state::resolve_domain_name_endpoint`]), so the two cannot disagree about which
//! endpoint this service can actually serve a domain name through, nor about the words a
//! refusal carries. [`crate::state`] re-exports every public item here.
//!
//! # What the member may say
//!
//! `DomainNameConfiguration$EndpointType` is modelled as the enum `EDGE | REGIONAL`, the
//! catalog both API Gateway control planes share. This one serves a domain name through a
//! REGIONAL endpoint alone: every api it creates is published on a regional
//! `{api-id}.execute-api.{region}.amazonaws.com` host (`CreateApiResponse$ApiEndpoint`), and
//! the edge-optimized form belongs to the other control plane's REST APIs — so a request
//! asking for it asks for an endpoint this api type has no implementation of, and is refused
//! rather than stored as a domain name nothing could front
//! ([`unsupported_endpoint_type_message`]).
//!
//! This is the same reading [`crate::state::ENFORCED_SECURITY_POLICY`] gives the sibling
//! member of the same shape: a value the modelled catalog carries but this api type does not
//! serve a domain name under is refused in the service's own words for that value.

use super::*;

/// The one `EndpointType` this service serves a custom domain name through, out of
/// `ENDPOINT_TYPE_VALUES` (`EDGE | REGIONAL`) — see the module header. It is the type an
/// entry naming none gets ([`DEFAULT_ENDPOINT_TYPE`]), so an entry that names it and one that
/// leaves it out describe the same endpoint.
pub const SUPPORTED_ENDPOINT_TYPE: &str = DEFAULT_ENDPOINT_TYPE;

/// The sentence a `DomainNameConfigurations` entry naming an `EndpointType` other than
/// [`SUPPORTED_ENDPOINT_TYPE`] is refused with.
///
/// API Gateway states this refusal in terms of the TYPE that was asked for and the api type
/// that does not serve it, naming neither the member's path nor the domain name; the endpoint
/// type is the one variable part and comes from the request. The sibling member of the same
/// shape is refused in the same terms ([`unsupported_security_policy_message`]).
pub fn unsupported_endpoint_type_message(endpoint_type: &str) -> String {
    format!("{endpoint_type} endpoint type is not supported for APIGatewayV2 domainName")
}

/// `Ok(())`, or the sentence the `EndpointType` this entry names is refused with — the
/// message for the operation's `BadRequestException`.
///
/// Weighed against the value the entry RESOLVED to, so an entry that named none is weighed
/// against the type it was defaulted to and is accepted.
pub fn validate_endpoint_type(endpoint_type: &str) -> Result<(), String> {
    if endpoint_type == SUPPORTED_ENDPOINT_TYPE {
        return Ok(());
    }
    Err(unsupported_endpoint_type_message(endpoint_type))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a domain name of this api type is served through a regional endpoint alone, so
    /// every other value of the modelled catalog is refused in that value's own words.
    #[test]
    fn only_the_endpoint_type_this_service_serves_is_admitted() {
        // The rows are the whole modelled `ENDPOINT_TYPE_VALUES` catalog
        // (`crate::ops::types::ENDPOINT_TYPE_VALUES`), each weighed as the resolver hands it
        // over.
        for endpoint_type in crate::ops::types::ENDPOINT_TYPE_VALUES {
            let weighed = validate_endpoint_type(endpoint_type);
            let expected = *endpoint_type == SUPPORTED_ENDPOINT_TYPE;
            assert_eq!(
                weighed.is_ok(),
                expected,
                "case {endpoint_type:?}: expected accepted {expected}, got {weighed:?}"
            );
            if !expected {
                assert_eq!(
                    weighed,
                    Err(format!(
                        "{endpoint_type} endpoint type is not supported for APIGatewayV2 \
                         domainName"
                    )),
                    "case {endpoint_type:?}: expected the value's own refusal, got {weighed:?}"
                );
            }
        }
        // The catalog carries the edge-optimized type, so the row above is a real refusal
        // rather than a vacuous pass.
        assert!(
            crate::ops::types::ENDPOINT_TYPE_VALUES.contains(&EDGE_ENDPOINT_TYPE),
            "expected the modelled catalog to carry {EDGE_ENDPOINT_TYPE:?}, got {:?}",
            crate::ops::types::ENDPOINT_TYPE_VALUES
        );
    }
}
