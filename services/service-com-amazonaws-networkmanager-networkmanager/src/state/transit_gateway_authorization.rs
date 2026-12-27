// SPDX-License-Identifier: CC0-1.0

//! The AUTHORIZATION refusal the registration operations answer for a transit gateway
//! reference that resolves to no transit gateway.
//!
//! `RegisterTransitGateway` and `DeregisterTransitGateway` address ONE resource: the transit
//! gateway their `TransitGatewayArn` names (`smithy_query query="operation"
//! operation="RegisterTransitGateway,DeregisterTransitGateway"` — the member is required on
//! both, and on the deregister it is the path label the registration is addressed by). That
//! member is therefore resolved as the NAME of the resource the action is taken on, which is
//! what the request's permission to perform the action is decided against — so a value that
//! resolves to no transit gateway at all is not an ill-formed FIELD of the request but a
//! resource nothing grants the caller anything over, and the answer is the modelled
//! `AccessDeniedException` (HTTP 403, `smithy_query shape=AccessDeniedException`) rather than
//! the `ValidationException` (400) a member whose VALUE breaks a documented form is answered
//! with ([`super::malformed_transit_gateway_arn`], which still words every member that
//! SELECTS or REFERENCES a gateway rather than naming the resource the call acts on).
//!
//! Nothing is created, removed or read for such a request: the decision is a function of the
//! request alone, so it is taken before the store is reached and leaves it untouched.
//!
//! Nothing here reads the clock or the store, and no value of the request is echoed beyond
//! the reference the request itself carried.

use super::ARN_NAMESPACE;
use crate::ops::types::AccessDeniedException;

/// The IAM principal a request to this emulator speaks for, which is the identity an
/// authorization refusal names.
///
/// Read from the tree's one definition of the identity this emulator's published credential
/// belongs to and `sts:GetCallerIdentity` reports for it, so the principal this service
/// refuses in the name of is the one every other service names.
fn caller_principal() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

/// The modelled `AccessDeniedException` (HTTP 403) a registration operation answers when the
/// transit gateway `reference` names resolves to no transit gateway.
///
/// `operation` is the operation's own published name, which is what its IAM action is spelled
/// from (`<action namespace>:<ApiName>`, the namespace being this service's
/// [`ARN_NAMESPACE`]); `reference` is the string the request put in the member, carried into
/// the sentence exactly as sent, since that is the resource name the decision was taken
/// about. The principal is the caller's own ([`caller_principal`]) and the wording is the one
/// every service of this tree states an authorization refusal with
/// ([`::service_common::iam_authorization`]), so two services refusing the same request word
/// it identically.
///
/// `ReasonCode` is left out: "Only the network scope operations return this value"
/// (`smithy_query query="doc" shape="AccessDeniedException" member="ReasonCode"`), and a
/// registration is not one of them.
#[must_use]
pub fn transit_gateway_access_denied(operation: &str, reference: &str) -> AccessDeniedException {
    let principal = caller_principal();
    let action = ::service_common::iam_authorization::iam_action(ARN_NAMESPACE, operation);
    AccessDeniedException {
        message: format!(
            "{} {}",
            ::service_common::iam_authorization::not_authorized_to_perform(
                &principal, &action, reference
            ),
            ::service_common::iam_authorization::RESOURCE_POLICY_EXPLICIT_DENY
        ),
        reason_code: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence is IAM's: the caller, the qualified action and the reference exactly as
    /// the request carried it, closed with the clause of the deny it rests on — whatever the
    /// reference looks like and whichever of the two operations asked.
    #[test]
    fn the_denial_names_the_caller_the_action_and_the_reference_as_sent() {
        let principal = caller_principal();
        for (case, operation, reference) in [
            ("a bare gateway id", "RegisterTransitGateway", "tgw-0123456789abcdef1"),
            ("another service's ARN", "RegisterTransitGateway", "arn:aws:directconnect:us-west-2:111122223333:transit-gateway/tgw-0123abcd"),
            ("the empty string", "DeregisterTransitGateway", ""),
            ("a sentence of text", "DeregisterTransitGateway", "the gateway in us-west-2"),
        ] {
            let denial = transit_gateway_access_denied(operation, reference);
            let expected = format!(
                "User: {principal} is not authorized to perform: networkmanager:{operation} on \
                 resource: {reference} with an explicit deny in a resource-based policy"
            );
            assert_eq!(
                denial.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                denial.message
            );
            assert!(
                denial.reason_code.is_none(),
                "case {case:?}: a registration carries no ReasonCode, got {:?}",
                denial.reason_code
            );
        }
    }
}
