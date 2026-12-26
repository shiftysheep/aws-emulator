// SPDX-License-Identifier: CC0-1.0

//! The document a refusal the FRAMEWORK raised for a request of the Amazon SimpleDB
//! 2009-04-15 API is stated in.
//!
//! This endpoint serves two APIs, and a refusal belongs to the WIRE the request arrived on: a
//! client of the 2009-04-15 API parses every answer with the query/XML parser, so a refusal
//! stated in the modelled `/v2/*` surface's JSON envelope is not an error such a client can
//! read at all — it is a parse failure, and the code never reaches the client's error branch.
//! The action handlers already answer in this API's own `<Response><Errors><Error><Code>…`
//! document ([`super::envelope`]), and so does the surface that verifies the Signature
//! Version 2 this API publishes ([`super::signature_version_2`]).
//!
//! What is left is the refusal no handler of this API ever sees, because the framework raises
//! it before anything is served: the request's CREDENTIAL. A request of this API that presents
//! SigV4 in an `Authorization` header is verified by the ROUTER, exactly as every modelled
//! operation of this service is, and the router renders a credential it refuses through this
//! service's own definition ([`ErasedServiceDefinition::refusal_response`]) — which, for this
//! service, is the modelled `restJson1` envelope. [`QueryApiRefusalDefinition`] wraps that
//! definition and states such a refusal in this API's document instead, for a request
//! addressed to this API ([`super::addresses_query_api`]) and for no other request of this
//! service.
//!
//! # What the refusal says
//!
//! WHICH failure an authentication refusal is, and the fixed sentence AWS states for it, are
//! the tree's shared rule ([`::service_common::authentication_refusal`]): the layer's verdict
//! names the class, and what the request PRESENTED tells a key id that resolved to nothing
//! from a request that offered nothing to resolve. Only the VOCABULARY is this API's, and it
//! is the one its own refusals already publish ([`STATED_ON_THIS_WIRE`]) — a key id naming no
//! credential this emulator holds is `InvalidClientTokenId`, a signature that does not verify
//! under a credential that did resolve is `SignatureDoesNotMatch`, and a request presenting
//! no SigV4 credential at all is `MissingAuthenticationToken` — so one request's refusal
//! cannot be named one thing by this seam and another by the surface beside it.
//!
//! The SENTENCE such a refusal carries is the one AWS's SigV4 stage states for that class,
//! which is the stage that judged it, exactly as that shared rule states it. A request
//! carrying the Signature Version 2 this API publishes is judged by another stage — this
//! crate's own surface — and carries the sentence that stage publishes
//! ([`super::envelope`]), as AWS reports each of its front door's stages in its own words.
//!
//! Any OTHER framework-level failure of such a request — a transport-level one the router
//! detects before an operation is named — is stated in this API's document too, under the
//! catch-all class and the status the framework's own renderer gives such a failure on an AWS
//! Query API ([`INVALID_REQUEST`], which says why no other of its classes is reachable here).
//!
//! Nothing here reads a credential, a secret or any state, and nothing a caller sent is echoed
//! into the answer: a verdict is translated into this API's class, and the request is read
//! only for which API it addresses and which presentation it carries.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::authentication_refusal::StatedAuthenticationRefusal;
use ::smithy_server_runtime::{
    ErasedServiceDefinition, OperationRoutingTable, Refused, ServerHttpProtocol, ServiceIdentity,
    WireProtocol,
};

use super::envelope;

/// The codes this API states the authentication layer's verdicts in: its own, the ones the
/// refusals it publishes for the same classes already carry ([`super::envelope`]).
///
/// `missing_credential` is named as well, for the request that reaches the router presenting
/// an `Authorization` header that is no SigV4 presentation at all: nothing was presented, so
/// nothing could be unknown. A request of this API carrying NO credential header never
/// reaches the router — this crate's own surface owns it
/// ([`super::signature_version_2::owns_authentication_of`]) — so that one is answered by the
/// stage that judged it there.
const STATED_ON_THIS_WIRE: StatedAuthenticationRefusal = StatedAuthenticationRefusal {
    unresolved_credential: envelope::INVALID_CLIENT_TOKEN_ID,
    signature_mismatch: envelope::SIGNATURE_DOES_NOT_MATCH,
    missing_credential: Some(envelope::MISSING_AUTHENTICATION_TOKEN),
};

/// The class a framework-level failure that is NOT about the credential is stated as: the
/// CATCH-ALL class the framework's own renderer gives such a failure on every AWS Query API
/// (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, which is agent-immutable), carried
/// here in this API's own document rather than in the modelled surface's.
///
/// Only that one class is reproduced, and it is the only one such a request can draw: the
/// renderer's other arms name a codec failure, a value outside a declared constraint and an
/// unknown operation, and none of the three is reachable for a request of this wire — nothing
/// deserializes it against a modelled schema or walks a modelled constraint before it is
/// served, and [`crate::service::EmulatedService::override_operation`] names an operation for
/// every request this API addresses. What remains is a transport-level failure the router
/// detects up front, which is the arm this class belongs to.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The status, code and sentence `error` is stated with on this wire, for the credential `req`
/// presented.
///
/// An authentication refusal is restated in this API's vocabulary under the shared rule, in
/// the one precedence that rule states
/// ([`StatedAuthenticationRefusal::stating`]): a failure the layer NAMED is stated from that
/// name, ahead of a service's own wording; the layer's generic verdict is stated only where
/// the service worded nothing; and a verdict neither covers keeps the words it arrived with.
/// Any other framework-level failure keeps the catch-all class and the status the framework's
/// own renderer gives it ([`INVALID_REQUEST`]).
fn stated_on_this_wire(
    error: &ProtocolError,
    chosen: Option<Refused>,
    req: &RtRequest,
) -> (u16, String, String) {
    let ProtocolError::Unauthenticated { code, message } = error else {
        return (
            envelope::CLIENT_ERROR_STATUS,
            INVALID_REQUEST.to_string(),
            error.to_string(),
        );
    };
    let stated = STATED_ON_THIS_WIRE.stating(code, req, chosen.as_ref());
    let (code, message) = match stated.or(chosen) {
        Some(Refused { code, message }) => (code, message),
        None => ((*code).to_string(), (*message).to_string()),
    };
    (envelope::FORBIDDEN_STATUS, code, message)
}

/// `error` stated as this API's own error document, naming the request it answers as every
/// answer of this API does.
fn document(error: &ProtocolError, chosen: Option<Refused>, req: &RtRequest) -> RtResponse {
    let (status, code, message) = stated_on_this_wire(error, chosen, req);
    let request_id = ::service_common::query_error_envelope::new_request_id();
    envelope::stated_error_response(status, &code, &message, &request_id)
}

/// This service's model-derived half, with a framework-level refusal of a request of the
/// 2009-04-15 API stated in that API's own error document (see the module docs).
///
/// Identity, the routing table, the protocol and every answer to every other request of this
/// service come from the wrapped definition untouched — nothing model-derived is restated
/// here. Generic over that definition rather than over an engine, so this module names no
/// generated type.
pub struct QueryApiRefusalDefinition<D> {
    inner: D,
}

impl<D: ErasedServiceDefinition> QueryApiRefusalDefinition<D> {
    /// Wrap `inner`, refusing a request of this API in this API's own error document.
    pub fn new(inner: D) -> Self {
        Self { inner }
    }
}

impl<D: ErasedServiceDefinition> ErasedServiceDefinition for QueryApiRefusalDefinition<D> {
    fn identity(&self) -> &ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
        self.inner.routing_table()
    }

    /// Left with the wrapped definition: a request addressed to this API is named an
    /// operation by [`crate::service::EmulatedService::override_operation`] — this API's own
    /// surface, which states an `Action` it does not publish as this API's own
    /// `InvalidAction` ([`super::envelope::invalid_action`]) and a request that names no
    /// action at all as its own `MissingAction` ([`super::envelope::missing_action`]) — so
    /// this renderer is reached only by a request that is NOT this API's, and the generated
    /// rendering is that request's own.
    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        self.inner.routing_error_response(req)
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        if super::addresses_query_api(req) {
            return document(&error, None, req);
        }
        self.inner.framework_error_response(error, req)
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        if super::addresses_query_api(req) {
            return document(&error, chosen, req);
        }
        self.inner.refusal_response(error, chosen, req)
    }

    fn wire_protocol(&self, req: &RtRequest) -> WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::body::SdkBody;

    /// The access key id a request names in its SigV4 presentation, and the credential scope
    /// that presentation carries — the form a client of this wire signs with when it signs
    /// with SigV4 at all.
    fn authorization(key_id: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential={key_id}/20260101/us-west-2/sdb/aws4_request, \
             SignedHeaders=host, Signature=0000"
        )
    }

    /// One posted form of this API, with the `Authorization` header `header` when it carries
    /// one, and the security-token header a temporary credential travels with when `token`
    /// says so.
    fn posted(body: &str, header: Option<&str>, token: bool) -> RtRequest {
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "sdb.us-west-2.amazonaws.com");
        if let Some(header) = header {
            request = request.header("authorization", header);
        }
        if token {
            request = request.header("x-amz-security-token", "a-session-token");
        }
        let request = request
            .body(SdkBody::from(body.to_string()))
            .expect("a well-formed request");
        RtRequest::try_from(request).expect("a request the runtime API accepts")
    }

    /// Every verdict the emulator's authentication layer reports
    /// (`vendor/server/src/request_authentication.rs`) is stated in the code this API
    /// publishes for that class, under the sentence AWS's SigV4 stage carries for it, at the
    /// status that class carries.
    #[test]
    fn each_verdict_of_the_authentication_layer_is_stated_in_this_apis_vocabulary() {
        use ::service_common::authentication_refusal::{
            INVALID_SECURITY_TOKEN_MESSAGE, SIGNATURE_MISMATCH_MESSAGE,
            UNRESOLVED_CREDENTIAL_MESSAGE,
        };

        let sigv4 = authorization("AKIDSDBTEST");
        let another_scheme = "Basic YS1jYWxsZXI6YS1zZWNyZXQ=";
        /// One row: what the request presented, the verdict the layer reported for it, and
        /// the status, code and sentence this wire states that verdict as.
        struct Row<'r> {
            case: &'static str,
            presented: Option<&'r str>,
            /// Whether the request carries the security-token header a TEMPORARY credential
            /// travels with, which is what tells the token stage's verdict from the
            /// credential stage's.
            token: bool,
            reported: &'static str,
            reported_message: &'static str,
            status: u16,
            code: &'static str,
            message: &'static str,
        }
        let rows = [
            Row {
                case: "a key id that resolved to no credential this emulator holds",
                presented: Some(&sigv4),
                token: false,
                reported: "AccessDenied",
                reported_message: "Sign the request with the emulator credentials",
                status: 403,
                code: envelope::INVALID_CLIENT_TOKEN_ID,
                message: UNRESOLVED_CREDENTIAL_MESSAGE,
            },
            Row {
                case: "a signature that did not verify under a credential that did resolve",
                presented: Some(&sigv4),
                token: false,
                reported: "SignatureDoesNotMatch",
                reported_message: "The request signature does not match",
                status: 403,
                code: envelope::SIGNATURE_DOES_NOT_MATCH,
                message: SIGNATURE_MISMATCH_MESSAGE,
            },
            Row {
                case: "a security token PRESENTED that is not the one issued for the \
                       credential",
                presented: Some(&sigv4),
                token: true,
                reported: "InvalidClientTokenId",
                reported_message: "The security token included in the request is invalid",
                status: 403,
                code: envelope::INVALID_CLIENT_TOKEN_ID,
                message: INVALID_SECURITY_TOKEN_MESSAGE,
            },
            Row {
                case: "that same verdict for a request presenting NO token, which is a key \
                       id resolving to no usable credential",
                presented: Some(&sigv4),
                token: false,
                reported: "InvalidClientTokenId",
                reported_message: "The security token included in the request is invalid",
                status: 403,
                code: envelope::INVALID_CLIENT_TOKEN_ID,
                message: UNRESOLVED_CREDENTIAL_MESSAGE,
            },
            Row {
                case: "an Authorization header that is no SigV4 presentation at all, so \
                       nothing was presented to resolve",
                presented: Some(another_scheme),
                token: false,
                reported: "AccessDenied",
                reported_message: "Sign the request with the emulator credentials",
                status: 403,
                code: envelope::MISSING_AUTHENTICATION_TOKEN,
                message: ::service_common::sigv4_presentation::MISSING_CREDENTIAL_MESSAGE,
            },
            Row {
                case: "a verdict this API names no class for, which keeps the words it \
                       arrived with",
                presented: Some(&sigv4),
                token: false,
                reported: "RequestTimeTooSkewed",
                reported_message: "The difference between the request time and the current \
                                   time is too large",
                status: 403,
                code: "RequestTimeTooSkewed",
                message: "The difference between the request time and the current time is \
                          too large",
            },
        ];
        for row in &rows {
            let error = ProtocolError::Unauthenticated {
                code: row.reported,
                message: row.reported_message,
            };
            let request = posted(
                "Action=CreateDomain&Version=2009-04-15&DomainName=header-signed",
                row.presented,
                row.token,
            );
            let actual = stated_on_this_wire(&error, None, &request);
            let case = row.case;
            assert_eq!(
                (actual.0, actual.1.as_str(), actual.2.as_str()),
                (row.status, row.code, row.message),
                "case {case:?}: expected ({}, {}, {}), got {actual:?}",
                row.status,
                row.code,
                row.message
            );
        }
    }

    /// A framework-level failure that is not about the credential keeps the class and the
    /// status the framework's own renderer gives it, in this API's document.
    #[test]
    fn a_failure_that_is_not_about_the_credential_keeps_its_own_class() {
        let error = ProtocolError::Malformed("a body that declared a framing it has not".to_string());
        let request = posted("Action=ListDomains&Version=2009-04-15", None, false);
        let actual = stated_on_this_wire(&error, None, &request);
        assert_eq!(
            (actual.0, actual.1.as_str()),
            (envelope::CLIENT_ERROR_STATUS, INVALID_REQUEST),
            "case a malformed request: expected the framework's own class for it, got {actual:?}"
        );
        assert!(
            actual.2.contains("a body that declared a framing it has not"),
            "case a malformed request: the sentence is the failure's own, got {actual:?}"
        );
    }

    /// The document is this API's own envelope, whatever the refusal: the `<Code>` a client
    /// branches on, the sentence it shows, and the request it answers — never the modelled
    /// surface's JSON.
    #[test]
    fn the_refusal_is_rendered_in_this_apis_own_error_document() {
        let error = ProtocolError::Unauthenticated {
            code: "SignatureDoesNotMatch",
            message: "The request signature does not match",
        };
        let request = posted(
            "Action=CreateDomain&Version=2009-04-15&DomainName=header-signed",
            Some(&authorization("AKIDSDBTEST")),
            false,
        );
        let response = document(&error, None, &request);
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .unwrap_or_default()
            .to_string();
        let body = String::from_utf8_lossy(response.body().bytes().unwrap_or_default()).to_string();
        assert_eq!(
            status, 403,
            "case a refused credential: expected HTTP 403, got {status} with {body}"
        );
        assert!(
            content_type.starts_with("text/xml"),
            "case a refused credential: this wire answers text/xml, got {content_type:?}"
        );
        assert!(
            body.contains("<Response><Errors><Error>")
                && body.contains(&format!("<Code>{}</Code>", envelope::SIGNATURE_DOES_NOT_MATCH))
                && !body.contains("__type"),
            "case a refused credential: expected this API's own error document, got {body}"
        );
    }
}
