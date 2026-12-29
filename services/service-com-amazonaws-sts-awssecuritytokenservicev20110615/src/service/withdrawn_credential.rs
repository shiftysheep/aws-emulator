// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request whose credential resolves to NO principal of
//! this account.
//!
//! Two credentials are in that position. A temporary credential is minted FOR an IAM
//! principal of this account — the role an `AssumeRole` session was assumed from, the IAM user
//! a `GetSessionToken` session is of or a `GetFederationToken` session was minted by — and
//! that principal is what the credential is. Once the account stops holding it, the access key
//! id the request presented resolves to nobody at all. A credential another service vended for
//! its OWN data plane, scoped to one resource of it
//! ([`::service_common::data_plane_session_credentials`]), never stood on a principal of this
//! account to begin with: no token service issued it, so this endpoint resolves nothing from
//! it. Either way the request is refused at CREDENTIAL RESOLUTION, before any operation
//! runs and before any document is read: there is no caller to report, none to mint a further
//! session for, and no identity for even a call that needs no permissions to answer from
//! ([`crate::state::credential_principal_is_withdrawn`] is the first rule, the one every
//! service in this tree refuses such a credential by, and
//! [`super::EmulatedService::presents_a_credential_resolving_to_nobody`] is where the two are
//! asked together).
//!
//! WHICH refusal that is, is the stage of AWS's front door the request failed at: resolving
//! the KEY ID the request presented, not resolving the security token presented with it. The
//! token IS the one this service issued for that credential, so the sentence this refusal
//! carries is the one AWS's credential-resolution stage produces
//! ([`::service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE`]) under the
//! code this service names an unresolvable credential by, and the status is the 403 every
//! authentication refusal of this envelope carries.
//!
//! The refusal is rendered HERE rather than handed to the wrapped definition because that
//! definition restates a refusal the emulator's own authentication LAYER named, keyed on the
//! code it carries, and this service's unresolvable-credential code is the same name that
//! layer reports its token stage by — so a refusal this service worded itself would come out
//! in the other stage's sentence. It is passed through the two writers every error of this
//! service passes through (its `<Message>` stated as a text node
//! ([`super::message_text`]) and the `<RequestId>` the envelope carries), and then serialized
//! the way the request asked for it ([`super::negotiated_json`]), exactly as the other
//! pre-dispatch refusal this service renders does ([`super::unresolved_action`]).
//!
//! A READ: the decision consults the session registry and the account's IAM records and
//! writes nothing, so a refused request changes nothing a later caller sees — and the
//! credential is accepted again on the very next request if the principal it was minted for
//! is held once more under the id the mint read.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, PreDispatchProtocol,
    Service};

/// The envelope this refusal renders in: this service speaks `awsQuery` (not the EC2
/// dialect), the same value every other pre-dispatch failure of its operations renders in.
const QUERY_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Query { ec2: false };

/// Answers a request whose session credential speaks for a principal this account no longer
/// holds.
///
/// Shaped as an operation because the pre-dispatch seam hands back one; it deserializes no
/// input, reaches no store and writes nothing — the decision was taken before it ran.
#[derive(Debug)]
pub(super) struct WithdrawnCredential;

impl ErasedOperation for WithdrawnCredential {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let _ = ctx;
        Box::pin(async move { refusal_response(req) })
    }

    /// `None` is "defer to the schemes the model names for the operation the request's
    /// routing key resolves", so routing a request here never weakens what must sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// That refusal as this service answers it (see the [module docs](self)).
fn refusal_response(req: &RtRequest) -> RtResponse {
    let rendered = ::smithy_server_runtime::protocol_error_response_with(
        QUERY_ENVELOPE,
        ::aws_smithy_schema_server::ProtocolError::Unauthenticated {
            code: super::UNRESOLVED_CREDENTIAL_CODE,
            message: super::UNRESOLVED_CREDENTIAL_MESSAGE,
        },
        None,
    );
    super::negotiated_json::as_negotiated(
        req,
        ::service_common::query_error_envelope::with_request_id(
            super::message_text::with_literal_message_text(rendered),
        ),
    )
}
