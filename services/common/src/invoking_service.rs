// SPDX-License-Identifier: CC0-1.0

//! WHICH emulated service made the request being served, for a request one service of this
//! emulator made to another's API while carrying out a caller's own call.
//!
//! ## The rule this module implements
//!
//! Some of the API calls an account makes are not made by a client at all: a service makes
//! them for the client, while carrying out a call of its own. CloudFormation creating the
//! resources a stack's template declares is the shape — the client called `CreateStack`, and
//! the `CreateQueue` that stack needed was made by CloudFormation. CloudTrail records such a
//! call like any other management call of the account, with the `userIdentity` of the client
//! whose call needed it and `invokedBy` naming the service that made it, which is how an
//! auditor tells a call a service made for a client from one the client made itself.
//!
//! [`crate::on_behalf_of_calls`] is that record for a service that reaches another service's
//! state DIRECTLY. This module is the same fact for the other shape: a call made as a REQUEST
//! through this emulator's own front door, where the called service serves it through its own
//! handlers and records it itself ([`crate::audited_operation`]). The calling service states
//! who it is on the request ([`stamp`]), and the one recorder of the called service's own
//! calls reads it ([`invoking_service`]) — so a client's call and a call a service made for
//! that client are recorded by one code path and differ only in the one fact that tells them
//! apart.
//!
//! ## Whose call it is recorded as
//!
//! A service making a call for a caller may make it as ANOTHER identity than the one that
//! asked for the work: a CloudFormation stack that names a service role makes the calls its
//! deployment needs as a session of that role — "CloudFormation uses the role's credentials
//! to make calls on your behalf" (`CreateStack$RoleARN`) — so CloudTrail attributes those
//! calls to that session rather than to the client's own principal, with `invokedBy` naming
//! CloudFormation beside it. The calling service states that identity with its name
//! ([`InvokingService::acting_as`]), and the record carries it as the call's own
//! `userIdentity`. A service acting as the caller itself states none, and the record names
//! the principal that signed the request, which is the same thing.
//!
//! ## Why the statement cannot be made by a client
//!
//! `invokedBy`, and the identity a call was made as, are AUDIT facts: a record claiming a
//! service made a call the client made itself would be a false account of the account's
//! history. So neither travels in a header, a parameter or any other part of a request a
//! client composes. They travel as a request EXTENSION, which has no representation on the
//! wire at all: nothing a client sends — on any socket, signed with any credential — can
//! carry one, exactly as nothing a client sends carries the framework's own callback stamp
//! (`smithy_server_runtime::CallbackRecursionDepth`). The only way to put one on a request is
//! to be holding that request inside this process, which is to say to be the service making
//! the call.

use crate::management_events::RecordedSession;

/// What the emulated service that made the request carrying this extension states about the
/// call: who made it, and whose identity it was made under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvokingService {
    /// The service principal of the service that made the call, in CloudTrail's
    /// `<endpoint-prefix>.amazonaws.com` form (`cloudformation.amazonaws.com`) — the
    /// record's `userIdentity.invokedBy`.
    pub principal: String,
    /// The SESSION the calling service made the call as, for a call it makes as a role it
    /// assumed rather than as the caller that asked for the work: the record's whole
    /// `userIdentity`, exactly as it is for a call made with that session's own credential.
    /// `None` where the service acts as the caller, which leaves the record naming the
    /// principal that signed the request.
    pub acting_as: Option<RecordedSession>,
}

/// State on `request` that THIS emulated service, named by the service principal `principal`,
/// is the one making the call, as the identity `acting_as` names.
///
/// Called by a service that reaches another through the in-process callback
/// (`smithy_server_runtime::OperationContext::callback`) while carrying out a caller's own
/// call, as the last thing before the request is sent, so every wire a service reaches
/// another over carries the same statement.
pub fn stamp(
    request: &mut ::aws_smithy_runtime_api::http::Request,
    principal: &str,
    acting_as: Option<RecordedSession>,
) {
    request.add_extension(InvokingService {
        principal: principal.to_string(),
        acting_as,
    });
}

/// What the service that made the request being served stated about the call, or `None` for
/// a request a client made itself — which is every request that arrived over a socket.
#[must_use]
pub fn invoking_service(parts: &::http::request::Parts) -> Option<InvokingService> {
    parts.extensions.get::<InvokingService>().cloned()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::management_events::{PRINCIPAL_TYPE_ASSUMED_ROLE, SESSION_ISSUER_TYPE_ROLE};

    /// One assumed-role session a calling service states it is acting as.
    fn session(role: &str) -> RecordedSession {
        RecordedSession {
            principal_type: PRINCIPAL_TYPE_ASSUMED_ROLE.to_string(),
            principal_id: format!("AROAEXAMPLE:{role}"),
            arn: format!("arn:aws:sts::000000000000:assumed-role/{role}/AWSCloudFormation"),
            account_id: "000000000000".to_string(),
            user_name: Some("AWSCloudFormation".to_string()),
            issuer: Some(crate::management_events::RecordedSessionIssuer {
                principal_type: SESSION_ISSUER_TYPE_ROLE.to_string(),
                principal_id: "AROAEXAMPLE".to_string(),
                arn: format!("arn:aws:iam::000000000000:role/{role}"),
                account_id: "000000000000".to_string(),
                user_name: role.to_string(),
            }),
            source_identity: None,
            web_identity_federation: None,
            created_at: SystemTime::UNIX_EPOCH,
            expires_at: SystemTime::UNIX_EPOCH + Duration::from_secs(3_600),
        }
    }

    /// A client's request, however it is dressed: nothing it carries can name an invoking
    /// service, because the statement is not part of a request at all. The rows differ along
    /// what a client might try to say it with.
    #[test]
    fn nothing_a_client_sends_names_an_invoking_service() {
        for (case, header, value) in [
            (
                "a plain request",
                "content-type",
                "application/x-amz-json-1.0",
            ),
            (
                "a request naming the extension's own type",
                "invokingservice",
                "cloudformation.amazonaws.com",
            ),
            (
                "a request naming a service principal",
                "x-amz-invoked-by",
                "cloudformation.amazonaws.com",
            ),
        ] {
            let (parts, ()) = ::http::Request::builder()
                .method("POST")
                .uri("/")
                .header(header, value)
                .body(())
                .expect("a well-formed request")
                .into_parts();
            let actual = invoking_service(&parts);
            assert!(
                actual.is_none(),
                "case {case:?}: expected no invoking service, got {actual:?}"
            );
        }
    }

    /// A request a service of this emulator made names that service and the identity it is
    /// acting as, whichever they are: the statement is read back exactly as it was made. The
    /// rows differ along the principal that made the call and whether it acts as a role it
    /// assumed or as the caller itself.
    #[test]
    fn a_request_a_service_made_names_that_service_and_the_identity_it_acts_as() {
        for (case, principal, acting_as) in [
            (
                "a stack deploying under its service role",
                "cloudformation.amazonaws.com",
                Some(session("deployer")),
            ),
            (
                "a stack deploying as the caller that asked for it",
                "cloudformation.amazonaws.com",
                None,
            ),
            (
                "another service reaching one on a caller's behalf",
                "servicecatalog.amazonaws.com",
                None,
            ),
        ] {
            let (parts, ()) = ::http::Request::builder()
                .method("POST")
                .uri("/")
                .extension(InvokingService {
                    principal: principal.to_string(),
                    acting_as: acting_as.clone(),
                })
                .body(())
                .expect("a well-formed request")
                .into_parts();
            let stated = invoking_service(&parts);
            assert_eq!(
                stated.as_ref().map(|stated| stated.principal.as_str()),
                Some(principal),
                "case {case:?}: expected the principal that stamped the request, got {stated:?}"
            );
            assert_eq!(
                stated.and_then(|stated| stated.acting_as),
                acting_as,
                "case {case:?}: expected the identity the call was made as to be read back"
            );
        }
    }
}
