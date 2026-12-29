// SPDX-License-Identifier: CC0-1.0

//! The refusal a request earns for the REGION its SigV4 credential scope names, when that is
//! not the Region whose endpoint the request reached.
//!
//! A SigV4 credential scope is `<access key id>/<date>/<region>/<service>/aws4_request`, and
//! the Region in it is part of the signing key the signature was derived under — so it says
//! which Region's endpoint the request was built for. A request that arrives at an endpoint
//! signed for another Region than that endpoint's own is refused for the authorization header
//! rather than served: the scope it names is not the scope that endpoint signs under, so the
//! signature could not have been computed for this endpoint at all. The answer is HTTP 400
//! with the code [`MALFORMED_AUTHORIZATION_HEADER_CODE`], a statement about the request's HEAD
//! rather than an authorization decision — a client reads it as "re-sign for the right
//! Region", where a `403` would send it looking for a missing grant.
//!
//! This is NOT the answer a request for a bucket of another Region earns when its address
//! states WHICH Region's endpoint it reached: a bucket is served only at the endpoint of the
//! Region it was created in, so a request whose host names any other Region's endpoint is
//! REDIRECTED to the bucket's own Region ([`super::bucket_region_redirect`]) whatever it
//! signed for — nothing about its authorization header is wrong. What is judged here is the
//! scope against the Region the request had to be signed for: the Region its host names where
//! it names one, and otherwise — a host naming no endpoint of this service states no endpoint
//! Region, and so no address to redirect away from — the Region of the BUCKET the request
//! addressed, which is the only Region whose endpoint serves that bucket.
//!
//! A request addressing no bucket this emulator holds is not judged here, and one carrying no
//! readable credential scope at all — an anonymous caller — names no Region either, so neither
//! is judged. Neither is a request whose credential travels in its QUERY: a presigned URL is
//! handed to its holder already built, so the Region in it is the Region of the call that
//! minted the URL rather than a choice its fetcher made.
//!
//! The message states both Regions, because neither alone tells the caller what to change:
//! the one the request signed for and the one the endpoint expects
//! ([`wrong_region_message`]), with the expected Region also in the document's own `<Region>`
//! element so a client reads it without parsing the sentence.
//!
//! Every operation of this service that addresses a bucket is refused the same way, so the
//! rule lives in ONE place: this operation, which
//! [`super::EmulatedService::override_operation`] routes such a request to instead of the
//! operation its address names — the same way the bucket-name refusal stands in front of every
//! operation that addresses a bucket ([`super::invalid_bucket_name`]). WHICH two Regions the
//! refusal names is read by that seam, which is the one that has the request and the store,
//! and travels to this operation as a request-scoped note ([`remember`]) the way the signing
//! presentation does ([`super::sigv4::remember`]).

use ::std::cell::RefCell;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::protocol::ServerProtocol;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use super::wire::UnwrappedXmlRestXml;

/// The routing key this refusal is held in this service's own table under, carrying the `@`
/// sigil no modelled operation name holds — so nothing but
/// [`super::EmulatedService::override_operation`] ever looks it up.
pub const REFUSE_CREDENTIAL_SCOPE_REGION: &str = "@refuse-credential-scope-region";

/// The code Amazon S3 answers a request whose `Authorization` header states something the
/// endpoint cannot use — here, a credential scope naming another Region.
pub const MALFORMED_AUTHORIZATION_HEADER_CODE: &str = "AuthorizationHeaderMalformed";

/// The status that code is answered with: a header the endpoint cannot use is a BAD REQUEST,
/// not an authorization failure.
pub const MALFORMED_AUTHORIZATION_HEADER_STATUS: u16 = 400;

/// The header Amazon S3 reports a bucket's own Region in — the modelled binding of
/// `HeadBucketOutput$BucketRegion` (`smithy_query(query="operation",operation="HeadBucket")`
/// reports `BucketRegion: {httpHeader: "x-amz-bucket-region"}`), which is what tells a client
/// which Region to address the bucket at when the answer carries no body of its own.
///
/// Read by the redirect beside this refusal too ([`super::bucket_region_redirect`]), which
/// reports the same thing about the same bucket, so the field is named ONCE.
pub(super) const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// The sentence that refusal carries: the fixed text of the class, with the Region the request
/// signed for and the Region the endpoint it reached expects, both read from the request
/// itself.
#[must_use]
pub fn wrong_region_message(signed_for: &str, expected: &str) -> String {
    format!(
        "The authorization header is malformed; the region '{signed_for}' is wrong; expecting \
         '{expected}'"
    )
}

::std::thread_local! {
    /// The two Regions the refusal of the request this thread is serving names — `(the Region
    /// its scope named, the Region expected)` — recorded by the routing seam that decided the
    /// refusal and TAKEN by the operation that answers it.
    static REFUSED_SCOPE: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

/// Record the two Regions the refusal of this request names.
///
/// Called only from the routing seam, and only for a request it is refusing: the note is
/// request-scoped and overwrites whatever a previous request on this thread left, so no later
/// refusal can read another request's Regions.
pub fn remember(signed_for: &str, expected: &str) {
    REFUSED_SCOPE.with(|note| {
        *note.borrow_mut() = Some((signed_for.to_string(), expected.to_string()));
    });
}

/// The note the seam recorded, TAKEN: reading it is what ends it, so a later response on this
/// thread cannot be named by the Regions of an earlier request.
fn refused_scope() -> Option<(String, String)> {
    REFUSED_SCOPE.with(|note| note.borrow_mut().take())
}

/// The operation that answers the refusal, holding the codec it renders the envelope with.
pub struct RefuseCredentialScopeRegion {
    /// This service's own protocol, built ONCE (the service's constructor builds this
    /// operation): the envelope a refusal of this service goes out in — the bare `<Error>`
    /// root, and the `x-amz-request-id` / `x-amz-id-2` pair S3 names every answer by.
    protocol: UnwrappedXmlRestXml,
}

impl RefuseCredentialScopeRegion {
    /// Build the refusal operation. INFALLIBLE, and it holds no state of its own.
    #[must_use]
    pub fn new() -> Self {
        Self {
            protocol: UnwrappedXmlRestXml::new(),
        }
    }

    /// The envelope: the code, the status, the sentence naming both Regions, the `<Region>`
    /// element naming the one the endpoint expects, and the header S3 names a bucket's own
    /// Region in.
    fn refusal(&self) -> Option<RtResponse> {
        let (signed_for, expected) = refused_scope()?;
        let document = crate::scaffolded::UnmodeledWithDetail {
            message: wrong_region_message(&signed_for, &expected),
            detail: crate::scaffolded::ErrorDetail::Region(expected.clone()),
        };
        let mut response = self
            .protocol
            .serialize_error(
                &document,
                &crate::scaffolded::UNMODELED_SCHEMA,
                MALFORMED_AUTHORIZATION_HEADER_CODE,
                MALFORMED_AUTHORIZATION_HEADER_STATUS,
            )
            .ok()?;
        // "`x-amz-bucket-region`: the Region the bucket is in" (Amazon S3 API Reference, *Common
        // Response Headers*): the one element of this answer a client reads without parsing a
        // body, which is what a `HEAD` — whose answer carries no body at all — is told the right
        // Region by. A value a header map refuses is dropped rather than turning the refusal
        // into a transport failure; a Region code is a value a field always admits.
        let _ = response
            .headers_mut()
            .try_insert(BUCKET_REGION_HEADER, expected);
        Some(response)
    }
}

impl Default for RefuseCredentialScopeRegion {
    fn default() -> Self {
        Self::new()
    }
}

impl ErasedOperation for RefuseCredentialScopeRegion {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let _ = ctx;
            match self.refusal() {
                Some(response) => response,
                // The serializer cannot fail on a fixed code and a rendered sentence; if it
                // ever did, the request keeps the framework's own answer rather than panicking
                // in the request path.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// Served with NO auth scheme, for the reason every refusal this service takes BEFORE the
    /// signature boundary is: the request has already been judged — on its credential scope,
    /// which is part of what a signature covers but is readable without verifying one — so the
    /// framework must answer it with this refusal rather than with one about its signature.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        Some(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence states the Region the request signed for and the Region the endpoint
    /// expects, in that order, and interpolates nothing else. The rows differ along the pair
    /// of Regions, which is what the message generalises over.
    #[test]
    fn the_sentence_names_the_region_signed_for_and_the_one_expected() {
        let rows: [(&str, &str, &str); 3] = [
            ("the default Region signed at another's endpoint", "us-east-1", "us-west-2"),
            ("another Region signed at the default's endpoint", "ap-south-1", "us-east-1"),
            ("two Regions of other partitions' shape", "eu-central-1", "sa-east-1"),
        ];
        for (case, signed_for, expected) in rows {
            let actual = wrong_region_message(signed_for, expected);
            let wanted = format!(
                "The authorization header is malformed; the region '{signed_for}' is wrong; \
                 expecting '{expected}'"
            );
            assert_eq!(
                actual, wanted,
                "case {case:?}: expected {wanted:?}, got {actual:?}"
            );
        }
    }
}
