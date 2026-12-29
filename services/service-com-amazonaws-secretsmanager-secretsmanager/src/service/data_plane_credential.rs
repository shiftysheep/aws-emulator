// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request presenting a credential ANOTHER service vended
//! for its own data plane.
//!
//! Such a credential is minted for one resource of the vending service's own plane and
//! authenticates that service's calls on that resource and nothing else
//! (`::service_common::data_plane_session_credentials`). No token service issued it, so there
//! is no principal of this account behind it: the request fails at CREDENTIAL RESOLUTION,
//! before any secret is read and before any resource policy is consulted, and it is answered
//! with this service's unknown-credential class ([`super::UNUSABLE_CREDENTIAL_CODE`]) carrying
//! the fixed sentence AWS's credential-resolution stage produces.
//!
//! WHY this refusal is rendered here rather than through the shared pre-dispatch refusal the
//! account's own withheld credentials take ([`::service_common::unusable_credential`]): the
//! STATUS. AWS answers a security token that is not a credential of this service at all with
//! HTTP 400 on this endpoint, while the framework's one renderer answers every authentication
//! refusal with 403 — the status this endpoint's other credential refusals carry, each pinned
//! by its own recorded answer. So the document is rendered by that one renderer, in this
//! service's own envelope and with its own class, and only the status is restated
//! ([`INVALID_SECURITY_TOKEN_STATUS`]).
//!
//! A READ: the decision was taken before this operation ran, and answering it reads nothing and
//! writes nothing, so a refused request changes nothing a later caller sees.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The status this endpoint answers a security token it resolves to nothing with.
const INVALID_SECURITY_TOKEN_STATUS: u16 = 400;

/// Answers a request presenting a credential vended for another service's data plane.
///
/// Shaped as an operation because the pre-dispatch seam hands one back; it deserializes no
/// input and reaches no store.
#[derive(Debug, Clone, Copy)]
pub(super) struct DataPlaneCredentialRefused;

impl ErasedOperation for DataPlaneCredentialRefused {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let _ = ctx;
        Box::pin(async move {
            let mut rendered = svc.definition().refusal_response(
                ProtocolError::Unauthenticated {
                    code: super::UNUSABLE_CREDENTIAL_CODE,
                    message:
                        ::service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE,
                },
                None,
                req,
            );
            // The class stays named in the body and in the header whatever happens here: a
            // status HTTP states no code for could not be built, and the answer then keeps the
            // one the renderer wrote.
            if let Ok(restated) =
                ::aws_smithy_runtime_api::http::StatusCode::try_from(INVALID_SECURITY_TOKEN_STATUS)
            {
                *rendered.status_mut() = restated;
            }
            rendered
        })
    }

    /// `None` is "defer to the schemes the model names for the operation the request's routing
    /// key resolves", so routing a request here never weakens what must sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}
