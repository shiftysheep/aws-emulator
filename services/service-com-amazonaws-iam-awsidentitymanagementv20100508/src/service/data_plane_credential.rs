// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request presenting a credential ANOTHER service vended
//! for its own data plane.
//!
//! Such a credential is minted for one resource of the vending service's own plane and
//! authenticates that service's calls on that resource and nothing else
//! (`::service_common::data_plane_session_credentials`). No token service issued it, so there
//! is no principal of this account behind it: the request fails at CREDENTIAL RESOLUTION —
//! before any identity is resolved and before any document is read — and is answered with this
//! service's unknown-credential class ([`super::UNUSABLE_CREDENTIAL_CODE`]) and the 403 every
//! authentication refusal of this envelope carries.
//!
//! WHICH sentence that refusal carries is the stage of AWS's front door the request failed at:
//! resolving the KEY ID it presented, not resolving the security token presented beside it. So
//! the sentence is the one AWS's credential-resolution stage produces
//! ([`::service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE`]).
//!
//! The refusal is rendered HERE rather than handed to the wrapped definition for the reason the
//! token service's sibling refusal is (`withdrawn_credential` there): that definition restates
//! a refusal the emulator's own authentication LAYER named, keyed on the code it carries, and
//! this service's unresolvable-credential code is the same name that layer reports its TOKEN
//! stage by — so a refusal this service worded itself would come out in the other stage's
//! sentence whenever the request also presented a token. It is passed through the same two
//! writers every other error of this service passes through (the `<RequestId>` of the
//! `awsQuery` envelope, and the serialization the request asked for), so nothing but the
//! sentence differs from the refusal the layer renders.
//!
//! A READ: the decision was taken before this operation ran, and answering it reads nothing and
//! writes nothing, so a refused request changes nothing a later caller sees.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, PreDispatchProtocol, Service,
};

/// The envelope this refusal renders in: this service speaks `awsQuery` (not the EC2 dialect),
/// the same value every other pre-dispatch failure of its operations renders in.
const QUERY_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Query { ec2: false };

/// Answers a request presenting a credential vended for another service's data plane.
///
/// Shaped as an operation because the pre-dispatch seam hands one back; it deserializes no
/// input, reaches no store and writes nothing — the decision was taken before it ran.
#[derive(Debug, Clone, Copy)]
pub(super) struct DataPlaneCredentialRefused;

impl ErasedOperation for DataPlaneCredentialRefused {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let _ = ctx;
        Box::pin(async move { refusal_response(req) })
    }

    /// `None` is "defer to the schemes the model names for the operation the request's routing
    /// key resolves", so routing a request here never weakens what must sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// That refusal as this service answers it (see the [module docs](self)).
fn refusal_response(req: &RtRequest) -> RtResponse {
    let rendered = ::smithy_server_runtime::protocol_error_response_with(
        QUERY_ENVELOPE,
        ProtocolError::Unauthenticated {
            code: super::UNUSABLE_CREDENTIAL_CODE,
            message: ::service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE,
        },
        None,
    );
    ::service_common::negotiated_json_document::as_negotiated(
        req,
        ::service_common::query_error_envelope::with_request_id(rendered),
    )
}
