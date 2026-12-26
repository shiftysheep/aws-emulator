// SPDX-License-Identifier: CC0-1.0

//! How the refusal of a service WAF called on the caller's behalf reaches the caller.
//!
//! ## The rule
//!
//! Putting a web ACL in front of a protected resource and taking it away act on a resource
//! ANOTHER service owns, so WAF makes that change by calling that service, and the
//! permission each needs is the one that service publishes — "this call requires permissions
//! that are specific to the protected resource type" (`AssociateWebACL` and
//! `DisassociateWebACL`'s own documentation,
//! [`crate::service::association_authorization`]). When the owning service refuses that call
//! for want of the permission, what WAF answers is the refusal IT received: WAF's own
//! permissions sentence ([`REQUIRED_PERMISSIONS_SENTENCE`]), the sentence the owning service
//! refused with, and then the clause an AWS service error carries the answered call in — the
//! service that answered, the status and the error code it answered under, and the id of
//! that one call.
//!
//! That clause is how a caller learns the refusal came from the protected resource's OWNER
//! rather than from WAF, which is what lets an operator route a least-privilege failure to
//! the service that has to grant it.
//!
//! WHICH service answered, and under which code and status, is a property of the service
//! that owns the resource rather than of this call, so it is carried per catalogued resource
//! kind ([`crate::state::ProtectedResourceForm::relayed_refusal`]) — and only for a kind
//! whose owner's refusal is known, exactly as that service's ACTION is carried only where it
//! publishes one. The refusal of a kind carrying none travels as the owning service worded
//! it, with no clause naming a call this emulator cannot name.
//!
//! Only the request ID varies per call: it identifies the ONE relayed call, so it is minted
//! per refusal from the randomness every other identifier of this service draws on
//! ([`crate::state::new_uuid`]). Nothing else in the envelope comes from the request.

use super::new_uuid;

/// The sentence WAF opens a relayed permissions refusal with, before the refusal the owning
/// service worded, as recorded: WAF's own statement that the caller lacks a permission the
/// call needs, which is what makes the wrapped sentence a report of someone else's decision
/// rather than WAF's.
pub const REQUIRED_PERMISSIONS_SENTENCE: &str =
    "You don't have the permissions that are required to perform this operation.";

/// What the owning service answered the call WAF made on the caller's behalf: the pieces an
/// AWS service error names that call by.
///
/// All three are fixed for one owning service and one error class — a refusal for want of a
/// permission is answered by that service's own authorization class, under its own status —
/// so they are catalogued per protected-resource kind rather than read off a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayedRefusal {
    /// The service the `Service:` field of the clause names: the owning service as IT
    /// reports itself, which is not always its API's own name.
    pub service: &'static str,
    /// The HTTP status that service answered the relayed call under.
    pub status: u16,
    /// The error code it answered under — its own refusal class, not WAF's.
    pub error_code: &'static str,
}

impl RelayedRefusal {
    /// `refusal`, the sentence the owning service refused the relayed call with, as WAF
    /// answers it: the permissions sentence, that sentence, and the clause naming the call.
    ///
    /// The request id is minted here, per refusal, because it identifies that one relayed
    /// call ([`new_uuid`]).
    #[must_use]
    pub fn relaying(&self, refusal: &str) -> String {
        let Self {
            service,
            status,
            error_code,
        } = self;
        let request_id = new_uuid();
        format!(
            "{REQUIRED_PERMISSIONS_SENTENCE} {refusal} (Service: {service}; Status Code: \
             {status}; Error Code: {error_code}; Request ID: {request_id}; Proxy: null)"
        )
    }
}

/// What Amazon Cognito answers WAF when the caller may not make the change to one of its
/// USER POOLS, as recorded: its internal identity-provider service, refusing at 400 with its
/// own `NotAuthorizedException`.
///
/// Carried for the user pool kind ([`crate::state::PROTECTED_RESOURCE_FORMS`]), which is the
/// kind whose owner publishes the actions that decision is taken on
/// ([`crate::state::COGNITO_ASSOCIATE_WEB_ACL_ACTION`] and
/// [`crate::state::COGNITO_DISASSOCIATE_WEB_ACL_ACTION`]).
pub const COGNITO_USER_POOL_RELAY: RelayedRefusal = RelayedRefusal {
    service: "AWSCognitoIdentityProviderInternalService",
    status: 400,
    error_code: "NotAuthorizedException",
};

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the envelope is fixed text around the owning service's own sentence, carrying
    /// the service, status and code that service answered under and an id of that one call.
    #[test]
    fn a_relayed_refusal_wraps_the_owning_services_sentence() {
        // (case, what the owning service refused with, the relay carried for its kind)
        let rows: &[(&str, &str, RelayedRefusal)] = &[
            (
                "a user pool's own association refusal",
                "User: arn:aws:sts::123456789012:assumed-role/waf-only/probe is not authorized \
                 to perform: cognito-idp:AssociateWebACL on resource: \
                 arn:aws:cognito-idp:us-west-2:123456789012:userpool/us-west-2_aBcDeFgHi \
                 because no identity-based policy allows the cognito-idp:AssociateWebACL action",
                COGNITO_USER_POOL_RELAY,
            ),
            (
                "the same kind refusing the removal",
                "User: arn:aws:iam::123456789012:user/operator is not authorized to perform: \
                 cognito-idp:DisassociateWebACL on resource: \
                 arn:aws:cognito-idp:eu-west-1:123456789012:userpool/eu-west-1_jKlMnOpQr with \
                 an explicit deny in an identity-based policy",
                COGNITO_USER_POOL_RELAY,
            ),
            (
                "a service answering another class at another status",
                "User: arn:aws:iam::123456789012:user/operator is not authorized to perform: \
                 apigateway:SetWebACL",
                RelayedRefusal {
                    service: "AmazonApiGateway",
                    status: 403,
                    error_code: "AccessDeniedException",
                },
            ),
        ];
        for (case, refusal, relay) in rows {
            let relayed = relay.relaying(refusal);
            let expected_head = format!("{REQUIRED_PERMISSIONS_SENTENCE} {refusal} (Service: ");
            assert!(
                relayed.starts_with(&expected_head),
                "case {case:?}: expected the permissions sentence and {refusal:?}, got {relayed:?}"
            );
            let clause = format!(
                " (Service: {}; Status Code: {}; Error Code: {}; Request ID: ",
                relay.service, relay.status, relay.error_code
            );
            let Some((_, tail)) = relayed.split_once(&clause) else {
                panic!("case {case:?}: expected the clause {clause:?}, got {relayed:?}");
            };
            let Some(request_id) = tail.strip_suffix("; Proxy: null)") else {
                panic!("case {case:?}: expected the clause to close the message, got {relayed:?}");
            };
            assert!(
                super::super::is_uuid_shaped(request_id),
                "case {case:?}: expected an id of the relayed call, got {request_id:?}"
            );
            // The id is that ONE call's, so a second refusal names a different call.
            let again = relay.relaying(refusal);
            assert_ne!(
                relayed, again,
                "case {case:?}: expected a fresh relayed request id, got {again:?} twice"
            );
        }
    }
}
