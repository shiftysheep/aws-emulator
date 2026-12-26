// SPDX-License-Identifier: CC0-1.0

//! WHICH SigV4 presentation this API endpoint authenticates a request by, and how it answers
//! one that presents its credential the other way.
//!
//! SigV4 has two presentations: the `Authorization` header a signing client writes, and the
//! `X-Amz-*` query parameters a PRESIGNED request carries
//! ([`::service_common::sigv4_presentation`] holds the one reading of both). An AWS API
//! endpoint accepts the query presentation only where the service hands out presigned URLs for
//! it; this service's modelled API is not such a surface, so a request that presents its
//! credential in the query ALONE has presented the endpoint nothing it authenticates by — it
//! is answered `403` with the sentence AWS's front door gives a caller that presented no
//! authentication at all ([`MISSING_AUTHENTICATION_TOKEN_MESSAGE`]), before the request is
//! resolved to a resource.
//!
//! Why the distinction matters to a caller: answering such a request out of the store reports
//! on a RESOURCE — that a function is missing, say — to a caller the endpoint never
//! authenticated, so a client that retries a 404 by creating the resource does the wrong
//! thing, and whether a resource exists is told to a caller whose credential this endpoint
//! does not read. A caller told its request carries no authentication token signs it the way
//! the endpoint accepts instead.
//!
//! What this does NOT reach is every surface this service DOES hand presigned URLs out for,
//! because those are not the modelled API: the download locations `GetFunction` and
//! `GetLayerVersion` announce (`crate::state::download_location`, served by
//! [`crate::service::Downloads`]) and the function URL endpoints
//! ([`crate::service::function_url`]). A request addressed to either is claimed and served
//! before this reading is reached ([`crate::service::EmulatedService::override_operation`]),
//! so a URL this service minted keeps working exactly as it did.
//!
//! Nothing here reads a credential, a secret, a signature value or any stored state: the
//! request is read for WHICH presentation it carries and for nothing in either, the sentence
//! is fixed text, and the emulator's own verifier still decides every signature — the modelled
//! operation the routing key names is what the front door reads this request's auth schemes
//! off, which this reading does not touch.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The exception shape an AWS front door names a request it reads no authentication of, as the
/// `x-amzn-errortype` header and the body's shape member carry it.
pub const MISSING_AUTHENTICATION_TOKEN_CLASS: &str = "MissingAuthenticationTokenException";

/// How that front door words it: entirely fixed text, with no part taken from the request and
/// nothing of this account's state, so a caller it turned away learns only that it presented no
/// authentication the endpoint reads.
pub const MISSING_AUTHENTICATION_TOKEN_MESSAGE: &str = "Missing Authentication Token";

/// Whether `req` presents a SigV4 credential in the QUERY and in no `Authorization` header —
/// the presentation this endpoint reads none of (see the module docs).
///
/// Both halves are read through the tree's one reading of a SigV4 presentation
/// ([`::service_common::sigv4_presentation`]), so what counts as a presentation here and what
/// the emulator routes and verifies a request by cannot disagree. A request presenting BOTH is
/// not this: the header it carries is the presentation the endpoint authenticates by, whatever
/// else travels beside it.
#[must_use]
pub fn presents_its_credential_in_the_query_alone(req: &RtRequest) -> bool {
    if ::service_common::sigv4_presentation::presenting_authorization(
        req.headers().get(::http::header::AUTHORIZATION.as_str()),
    )
    .is_some()
    {
        return false;
    }
    let query = req.uri().split_once('?').map(|(_, query)| query);
    ::service_common::sigv4_presentation::query_presents_a_credential(query)
}

/// Serves the request that presented its credential in the query alone: the refusal above, for
/// every modelled operation of this API alike.
///
/// It is ONE dispatch rather than a wrapper per operation because the decision is a fact of the
/// ENDPOINT the request reached and of how it was signed, not of the operation it named — a
/// read, a create, a delete and an invocation are refused alike, and the request is refused
/// before anything of it is read, so there is no inner dispatch to hand it to.
#[derive(Debug, Default)]
pub struct QuerySignedRequests;

impl ErasedOperation for QuerySignedRequests {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The service's model-derived half is read inside this block and not held past
            // it: `&dyn ErasedServiceDefinition` is not `Sync`, and the future returned here
            // is `Send`.
            missing_authentication_token_response(svc, req)
        })
    }
}

/// The answer this endpoint gives such a request: the missing-authentication refusal, rendered
/// in this service's own error envelope by the framework's own renderer, and naming the request
/// it answered as every other answer of this service does
/// ([`crate::service::request_id_header`]).
///
/// Stated as the UNAUTHENTICATED refusal it is, which is what carries the `403` AWS answers it
/// at: the endpoint read no credential of this request, so there is no principal to decide an
/// action for and nothing of any resource to report.
fn missing_authentication_token_response(svc: &dyn Service, req: &RtRequest) -> RtResponse {
    super::request_id_header::with_request_id_header(svc.definition().refusal_response(
        ProtocolError::Unauthenticated {
            code: MISSING_AUTHENTICATION_TOKEN_CLASS,
            message: MISSING_AUTHENTICATION_TOKEN_MESSAGE,
        },
        None,
        req,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One request as the reading sees it: its `Authorization` header and its query string.
    fn request(authorization: Option<&str>, query: &str) -> RtRequest {
        let target = if query.is_empty() {
            "https://lambda.us-east-1.amazonaws.com/2015-03-31/functions/fn".to_string()
        } else {
            format!("https://lambda.us-east-1.amazonaws.com/2015-03-31/functions/fn?{query}")
        };
        let mut built = RtRequest::new(::aws_smithy_types::body::SdkBody::empty());
        built.set_uri(target).expect("the request uri is well formed");
        if let Some(authorization) = authorization {
            built
                .headers_mut()
                .insert("authorization", authorization.to_string());
        }
        built
    }

    /// A complete SigV4 header presentation, whose signature nothing here reads.
    const HEADER_PRESENTATION: &str = "AWS4-HMAC-SHA256 \
         Credential=AKIDEXAMPLE/20260101/us-east-1/lambda/aws4_request, SignedHeaders=host, \
         Signature=0123456789abcdef";

    /// The query fields a presigned request carries its credential in.
    const QUERY_PRESENTATION: &str = "X-Amz-Algorithm=AWS4-HMAC-SHA256\
         &X-Amz-Credential=AKIDEXAMPLE%2F20260101%2Fus-east-1%2Flambda%2Faws4_request\
         &X-Amz-Date=20260101T000000Z&X-Amz-Expires=900&X-Amz-SignedHeaders=host\
         &X-Amz-Signature=0123456789abcdef";

    /// RULE: a request is read as presenting its credential in the query alone exactly when the
    /// query names the SigV4 algorithm and no `Authorization` header presents the AWS4 family.
    ///
    /// The rows differ along what the rule generalises over: which presentation carries the
    /// credential, whether both do, the scheme a header names, and the query strings that look
    /// like a presentation without being one (the service's own parameters, a field with no
    /// value, the signature fields without the algorithm).
    #[test]
    fn only_a_query_presentation_without_a_header_one_is_the_refused_presentation() {
        // (case, the `Authorization` header, the query string, whether it is the refused
        // presentation)
        let rows: &[(&str, Option<&str>, &str, bool)] = &[
            ("a presigned control-plane call", None, QUERY_PRESENTATION, true),
            (
                "a presigned call carrying the service's own parameters too",
                None,
                &format!("{QUERY_PRESENTATION}&Qualifier=1"),
                true,
            ),
            ("a header-signed call", Some(HEADER_PRESENTATION), "", false),
            (
                "a header-signed call with the query fields beside it",
                Some(HEADER_PRESENTATION),
                QUERY_PRESENTATION,
                false,
            ),
            ("a call presenting nothing at all", None, "", false),
            (
                "a call carrying only the service's own parameters",
                None,
                "Qualifier=1&MaxItems=50",
                false,
            ),
            (
                "the algorithm named with no value",
                None,
                "X-Amz-Algorithm=&X-Amz-Signature=0123456789abcdef",
                false,
            ),
            (
                "the signature fields without the algorithm that presents them",
                None,
                "X-Amz-Credential=AKIDEXAMPLE&X-Amz-Signature=0123456789abcdef",
                false,
            ),
            (
                "a header naming another scheme entirely",
                Some("Basic YWxpY2U6c2VjcmV0"),
                "",
                false,
            ),
        ];
        for (case, authorization, query, expected) in rows {
            let actual = presents_its_credential_in_the_query_alone(&request(*authorization, query));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the query-alone presentation == {expected}, got {actual}"
            );
        }
    }
}
