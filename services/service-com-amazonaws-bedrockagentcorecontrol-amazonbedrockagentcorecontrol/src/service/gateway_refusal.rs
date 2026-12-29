// SPDX-License-Identifier: CC0-1.0

//! How a request to a GATEWAY DATA-PLANE address that the emulator's authentication layer
//! turned away is worded.
//!
//! # Which layer answers, and with what
//!
//! A gateway publishes an endpoint of its own ([`crate::state::published_gateway_url`]) and
//! decides every request to it with its own inbound AUTHORIZER: a gateway created with the
//! IAM flavours of `authorizerType` admits the AUTHENTICATED caller and refuses a request
//! that presents no credential at all, which is the 401 that authorizer states
//! ([`super::mcp::unauthenticated`]) — "not authenticated", the refusal a client acts on by
//! acquiring or re-signing a credential, rather than the 403 it acts on by asking for
//! permission. WHICH ENVELOPE words it is that refusal's own reading of the address: the
//! JSON-RPC error object on the transport path the gateway's MCP protocol speaks, the service's
//! modelled envelope on every address of the endpoint that speaks no JSON-RPC.
//!
//! This emulator verifies every signature centrally and a service never checks one itself, so
//! a request to that endpoint carrying NO SigV4 presentation is turned away by the
//! authentication layer before the gateway's own authorizer is reached — and that layer words
//! its verdict as an API error of the service's modelled envelope, at the status an
//! authorization failure carries. For this address space that is the wrong layer's answer:
//! the gateway words the refusal itself, and the only seam handed the layer's verdict for one
//! request is the service's own definition, where `refusal_response` renders it. So this
//! module wraps the generated definition there and restates that ONE refusal, for the ONE
//! address space it belongs to.
//!
//! # What is restated and what is not
//!
//! Only the request that PRESENTED nothing: a request presenting a credential the layer did
//! judge — a key id it does not hold, a signature that does not verify — was refused ABOUT
//! that credential, which is the authentication layer's own verdict and keeps the words and
//! the status it was given. What the request presented is read through the tree's one reading
//! of a SigV4 presentation ([`super::mcp::presents_a_sigv4_credential`]), so this seam and the
//! gateway's own authorizer cannot disagree about what a request offered.
//!
//! WHICH addresses those are is read the way the surface CLAIMS them — the gateway endpoint
//! addresses this emulator answers, and the path of a passthrough target a gateway of the
//! shared store publishes ([`super::mcp::addresses_gateway_endpoint`],
//! [`super::mcp::addresses_a_published_target_path`]) — so the endpoint that announced the
//! address and the seam that refuses its caller cannot disagree about which requests belong to
//! it.
//!
//! One refusal that arrives here looking the same is NOT this one, and keeps the words it was
//! given: the emulator's refusal of a request whose browser-set headers say a browser sent it
//! from another site. That guard is a property of this emulator, which serves a developer's
//! machine, rather than of the service it emulates, so a caller it turned away is told so
//! rather than being given a gateway's own sentence. Which of the two a refusal is, is read
//! with the CORE's own classification of those headers
//! ([`::emulator_server::classify_browser_request`]), so the two cannot disagree.
//!
//! Every other refusal, of every other request — every refusal of this service's modelled
//! control plane above all — passes through exactly as the generated definition words it: the
//! identity, the protocol, the routing table and every other rendering are that definition's
//! and are restated nowhere here. Nothing here reads a credential, a secret or any state
//! beyond which gateways the account holds, and nothing a caller sent is echoed into the
//! answer.

use ::std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{
    ErasedServiceDefinition, OperationRoutingTable, Refused, ServerHttpProtocol, ServiceIdentity,
    WireProtocol,
};

/// This service's generated definition with the refusal above stated in the words the gateway
/// endpoint it belongs to answers.
pub struct GatewayEndpointRefusals<Eng: Send + Sync + 'static> {
    /// The model-derived half of this service, which every other question is answered from.
    inner: crate::ServiceDefinition<Eng>,
    /// The ONE shared engine, so the gateways a request's address is read against are the ones
    /// the control plane persisted.
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> GatewayEndpointRefusals<Eng> {
    /// Wrap the generated definition built on `engine`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            inner: crate::ServiceDefinition::new(Arc::clone(&engine)),
            engine,
        }
    }

    /// Whether `req` addresses a gateway's own DATA PLANE, by the same reading the surface
    /// serving it claims one with.
    fn addresses_a_gateway_data_plane(&self, req: &RtRequest) -> bool {
        super::mcp::addresses_gateway_endpoint(req)
            || super::mcp::addresses_a_published_target_path(
                &*self.engine,
                ::service_common::uri_path(req.uri()),
            )
    }
}

impl<Eng: Send + Sync + 'static> ErasedServiceDefinition for GatewayEndpointRefusals<Eng> {
    fn identity(&self) -> &ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
        self.inner.routing_table()
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        self.inner.routing_error_response(req)
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        self.inner.framework_error_response(error, req)
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        // ONE refusal is restated, for the one address space it belongs to: the caller that
        // presented no credential at all to a gateway's own data plane, which that gateway's
        // authorizer answers as unauthenticated. Everything else — a credential the layer
        // judged, this emulator's own cross-site guard, every refusal of the modelled control
        // plane, and every refusal this service worded itself — is the generated definition's.
        if matches!(error, ProtocolError::Unauthenticated { .. })
            && !super::mcp::presents_a_sigv4_credential(req)
            && !sent_cross_site_by_a_browser(req)
            && self.addresses_a_gateway_data_plane(req)
        {
            return super::mcp::unauthenticated(req);
        }
        self.inner.refusal_response(error, chosen, req)
    }

    fn wire_protocol(&self, req: &RtRequest) -> WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}

/// Whether `req` is a request the emulator's own cross-site guard turns away: one whose
/// browser-set headers say a browser sent it from another site.
///
/// The CORE's own classification of those headers, under the operator default that serves
/// same-origin and non-browser callers only — so this reading and the guard in front of every
/// endpoint this emulator serves cannot disagree about which requests it refuses.
fn sent_cross_site_by_a_browser(req: &RtRequest) -> bool {
    let header = |name: &str| req.headers().get(name);
    matches!(
        ::emulator_server::classify_browser_request(
            header("origin"),
            header("sec-fetch-site"),
            &::emulator_server::RemoteOrigins::SameOriginOnly,
            false,
        ),
        ::emulator_server::BrowserVerdict::Forbid(_)
    )
}
