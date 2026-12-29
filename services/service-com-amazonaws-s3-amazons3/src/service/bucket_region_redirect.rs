// SPDX-License-Identifier: CC0-1.0

//! The answer a request earns for addressing a bucket that ANOTHER Region's endpoint serves.
//!
//! A bucket is created in one Region (`CreateBucketConfiguration$LocationConstraint`) and "the
//! AWS Region where the bucket resides" is what `GetBucketLocation` reports: Amazon S3 serves
//! that bucket through the endpoint of that Region and through no other one. So a request for
//! it that reaches a DIFFERENT Region's endpoint is not served there at all, whatever it asks
//! for — the answer is the REDIRECT, HTTP 301 with the code
//! [`PERMANENT_REDIRECT_CODE`], permanent because where a bucket lives never changes, naming
//! the Region the bucket IS in so the caller can retry the call there
//! ([`bucket_in_another_region_message`]).
//!
//! That is a statement about the ADDRESS the request reached, not about its authorization
//! header: a request that reaches the bucket's OWN Region's endpoint while its SigV4 credential
//! scope names another Region is refused for the header instead
//! ([`super::credential_scope_region`]), because what is then wrong is the signing key the
//! signature was derived under rather than where the call was sent. The two answers say
//! different things to a client — this one says "retry in the bucket's Region", that one says
//! "re-sign for this endpoint's Region" — so which one a request earns is decided by WHICH
//! Region's endpoint it reached ([`endpoint_region`]) rather than by the scope alone. A request
//! whose host names no Region of this service's endpoints reached no Region's address at all,
//! so it earns no redirect: its scope is held against the Region the bucket is in instead.
//!
//! The Region the bucket is in travels in the sentence, in the document's own `<Region>` element
//! and in the `x-amz-bucket-region` field, so a client reads it without parsing the sentence and
//! a `HEAD`, whose answer carries no body at all, is told it too.
//!
//! Every operation of this service that addresses a bucket is answered this way, so the rule
//! lives in ONE place: this operation, which
//! [`super::EmulatedService::override_operation`] routes such a request to instead of the
//! operation its address names, exactly as the header refusal beside it is routed. WHICH Region
//! the bucket is in is read by that seam, which is the one that has the request and the store,
//! and travels here as a request-scoped note ([`remember`]).

use ::std::cell::RefCell;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::protocol::ServerProtocol;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use super::credential_scope_region::BUCKET_REGION_HEADER;
use super::wire::UnwrappedXmlRestXml;

/// The routing key this answer is held in this service's own table under, carrying the `@`
/// sigil no modelled operation name holds — so nothing but
/// [`super::EmulatedService::override_operation`] ever looks it up.
pub const REDIRECT_TO_BUCKET_REGION: &str = "@redirect-to-the-buckets-region";

/// The code Amazon S3 answers a request for a bucket that is served at another Region's
/// endpoint: a redirect, permanent because a bucket never moves.
pub const PERMANENT_REDIRECT_CODE: &str = "PermanentRedirect";

/// The status that code is answered with: a redirect, which is what tells a client the call
/// has an address that serves it rather than that the call itself was bad.
pub const PERMANENT_REDIRECT_STATUS: u16 = 301;

/// The sentence that redirect carries: fixed text around the ONE thing it varies in — the
/// Region the bucket IS in, taken from the store, which is the Region the call has to be
/// retried in.
#[must_use]
pub fn bucket_in_another_region_message(bucket_region: &str) -> String {
    format!(
        "The bucket is in this region: {bucket_region}. Please use this region to retry the \
         request"
    )
}

/// The Region whose endpoint `host` addresses, or `None` for a host that names no Region of
/// this service's own endpoints.
///
/// Amazon S3 publishes a Region's endpoint as its own label in front of the Region and the
/// partition's DNS zone — `s3.<Region>.amazonaws.com`, with the dual-stack and FIPS surfaces
/// carrying a further label of their own and the legacy spelling carrying the Region in the
/// label itself (`s3-<Region>.amazonaws.com`) — and a virtual-hosted-style request puts the
/// bucket's name in FRONT of that same endpoint
/// (`<bucket>.s3.<Region>.amazonaws.com`). So the Region is read from the RIGHTMOST of this
/// service's endpoint labels ([`super::names_the_s3_endpoint_label`]) onwards: a bucket whose
/// own name is Region-shaped sits in front of that label and is never read as the endpoint's
/// Region.
///
/// A host that names no endpoint of this service — the loopback address a local client dials,
/// a name this emulator is reached under — names no Region, and so states no endpoint at all;
/// the seam then holds the request's credential scope against the Region of the BUCKET it
/// addressed ([`super::credential_scope_region`]) rather than redirecting it, because there is
/// no address to redirect away from.
#[must_use]
pub fn endpoint_region(host: &str) -> Option<&str> {
    // Any userinfo in front of the host and any `:port` behind it are no part of the name, as
    // they are not for the other host readings of this service
    // (`super::addressed_in_host`), and a trailing root dot is part of no label.
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    let host = host.strip_suffix('.').unwrap_or(host);
    // Walked label by label, left to right: the Region is the first Region-shaped label BEHIND
    // this service's endpoint label, and a further endpoint label behind that one starts the
    // reading again — so the endpoint a request reached is the rightmost of them and whatever
    // stood in FRONT of it (a bucket's own name, Region-shaped or not) names no endpoint.
    let mut reached: Option<&str> = None;
    let mut behind_the_endpoint_label = false;
    for label in host.split('.') {
        if super::names_the_s3_endpoint_label(label) {
            behind_the_endpoint_label = true;
            // The legacy spelling carries the Region inside the endpoint label itself.
            reached = label.strip_prefix("s3-").filter(|rest| names_a_region(rest));
            continue;
        }
        if behind_the_endpoint_label && reached.is_none() && names_a_region(label) {
            reached = Some(label);
        }
    }
    reached
}

/// Whether `label` is shaped like an AWS Region code.
///
/// Every Region AWS publishes is named `<geography>-<area>-<number>`, the geography two
/// lowercase letters and the number at the end — `us-east-1`, `eu-west-1`, `ap-southeast-7` —
/// with a partition or an isolation marker as a further area in the middle
/// (`us-gov-west-1`, `us-isob-east-1`). Which is what tells the Region label of an endpoint
/// host apart from the other labels around it (`s3`, `dualstack`, `fips`, the DNS zone), none
/// of which is of that shape.
fn names_a_region(label: &str) -> bool {
    let parts: Vec<&str> = label.split('-').collect();
    let letters =
        |part: &&str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase());
    let Some((number, areas)) = parts.split_last() else {
        return false;
    };
    let Some((geography, areas)) = areas.split_first() else {
        return false;
    };
    !areas.is_empty()
        && geography.len() == 2
        && letters(geography)
        && areas.iter().all(letters)
        && !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit())
}

::std::thread_local! {
    /// The Region the bucket the request this thread is serving addressed is in, recorded by
    /// the routing seam that decided the redirect and TAKEN by the operation that answers it.
    static REDIRECTED_TO: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Record the Region the redirect of this request names.
///
/// Called only from the routing seam, and only for a request it is redirecting: the note is
/// request-scoped and overwrites whatever a previous request on this thread left, so no later
/// answer can be named by another request's bucket.
pub fn remember(bucket_region: &str) {
    REDIRECTED_TO.with(|note| {
        *note.borrow_mut() = Some(bucket_region.to_string());
    });
}

/// The note the seam recorded, TAKEN: reading it is what ends it, so a later response on this
/// thread cannot be named by the Region of an earlier request.
fn redirected_to() -> Option<String> {
    REDIRECTED_TO.with(|note| note.borrow_mut().take())
}

/// The operation that answers the redirect, holding the codec it renders the envelope with.
pub struct RedirectToBucketRegion {
    /// This service's own protocol, built ONCE (the service's constructor builds this
    /// operation): the envelope an answer of this service goes out in — the bare `<Error>`
    /// root, and the `x-amz-request-id` / `x-amz-id-2` pair S3 names every answer by.
    protocol: UnwrappedXmlRestXml,
}

impl RedirectToBucketRegion {
    /// Build the operation. INFALLIBLE, and it holds no state of its own.
    #[must_use]
    pub fn new() -> Self {
        Self {
            protocol: UnwrappedXmlRestXml::new(),
        }
    }

    /// The envelope: the code, the status, the sentence naming the Region the bucket is in,
    /// the `<Region>` element naming it, and the header S3 names a bucket's own Region in.
    fn redirect(&self) -> Option<RtResponse> {
        let bucket_region = redirected_to()?;
        let document = crate::scaffolded::UnmodeledWithDetail {
            message: bucket_in_another_region_message(&bucket_region),
            detail: crate::scaffolded::ErrorDetail::Region(bucket_region.clone()),
        };
        let mut response = self
            .protocol
            .serialize_error(
                &document,
                &crate::scaffolded::UNMODELED_SCHEMA,
                PERMANENT_REDIRECT_CODE,
                PERMANENT_REDIRECT_STATUS,
            )
            .ok()?;
        // The one element of this answer a client reads without parsing a body, which is what
        // a `HEAD` — whose answer carries no body at all — is told the right Region by. A value
        // a header map refuses is dropped rather than turning the answer into a transport
        // failure; a Region code is a value a field always admits.
        let _ = response
            .headers_mut()
            .try_insert(BUCKET_REGION_HEADER, bucket_region);
        Some(response)
    }
}

impl Default for RedirectToBucketRegion {
    fn default() -> Self {
        Self::new()
    }
}

impl ErasedOperation for RedirectToBucketRegion {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let _ = ctx;
            match self.redirect() {
                Some(response) => response,
                // The serializer cannot fail on a fixed code and a rendered sentence; if it
                // ever did, the request keeps the framework's own answer rather than panicking
                // in the request path.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// Served with NO auth scheme, for the reason every answer this service takes BEFORE the
    /// signature boundary is: the request has already been judged — on the ADDRESS it reached,
    /// which no signature can make serveable here — so the framework must answer it with this
    /// redirect rather than with a judgement about its signature.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        Some(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence states the Region the bucket is in and interpolates nothing else.
    /// The rows differ along that Region, which is what the message generalises over.
    #[test]
    fn the_sentence_names_the_region_the_bucket_is_in() {
        let rows: [(&str, &str); 3] = [
            ("the Region the unspecified location constraint stands for", "us-east-1"),
            ("another Region of the same partition", "us-west-2"),
            ("a Region on another continent", "ap-southeast-7"),
        ];
        for (case, bucket_region) in rows {
            let actual = bucket_in_another_region_message(bucket_region);
            let wanted = format!(
                "The bucket is in this region: {bucket_region}. Please use this region to retry \
                 the request"
            );
            assert_eq!(
                actual, wanted,
                "case {case:?}: expected {wanted:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the Region of the endpoint a host addresses is the Region label of this service's
    /// own endpoint in it, read from the rightmost such endpoint label onwards — and a host
    /// that names no endpoint of this service names no Region at all.
    ///
    /// The rows differ along the address FORM (path-style, virtual-hosted, a dotted bucket
    /// name, the dual-stack and FIPS surfaces, the legacy Region-in-the-label spelling, a
    /// port, a trailing root dot), along the partition's DNS zone, and along whether the host
    /// names one of this service's endpoints at all.
    #[test]
    fn the_region_of_the_endpoint_a_host_addresses() {
        // (case, host, the Region its endpoint serves)
        let rows: [(&str, &str, Option<&str>); 15] = [
            ("the path-style endpoint of a Region", "s3.us-east-1.amazonaws.com", Some("us-east-1")),
            (
                "the virtual-hosted form of the same endpoint",
                "reports.s3.eu-west-1.amazonaws.com",
                Some("eu-west-1"),
            ),
            (
                "a bucket whose own name carries dots",
                "logs.example.com.s3.ap-southeast-7.amazonaws.com",
                Some("ap-southeast-7"),
            ),
            (
                "a bucket whose own name is Region-shaped",
                "us-east-1.s3.us-west-2.amazonaws.com",
                Some("us-west-2"),
            ),
            ("the dual-stack surface", "s3.dualstack.us-west-2.amazonaws.com", Some("us-west-2")),
            ("the FIPS surface", "s3-fips.us-gov-west-1.amazonaws.com", Some("us-gov-west-1")),
            (
                "the legacy spelling carrying the Region in the label",
                "s3-us-west-2.amazonaws.com",
                Some("us-west-2"),
            ),
            (
                "another partition's DNS zone",
                "s3.cn-north-1.amazonaws.com.cn",
                Some("cn-north-1"),
            ),
            ("an endpoint reached on a port", "s3.sa-east-1.amazonaws.com:8443", Some("sa-east-1")),
            ("a trailing root dot", "s3.eu-central-1.amazonaws.com.", Some("eu-central-1")),
            ("the global endpoint, which is no Region's", "s3.amazonaws.com", None),
            (
                "the virtual-hosted form of the global endpoint",
                "reports.s3.amazonaws.com",
                None,
            ),
            ("the accelerate endpoint, which names no Region", "s3-accelerate.amazonaws.com", None),
            ("the loopback address a local client dials", "127.0.0.1:9297", None),
            ("a host naming no endpoint of this service", "localhost", None),
        ];
        for (case, host, expected) in rows {
            let actual = endpoint_region(host);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a Region code is `<geography>-<area>-<number>`, so the other labels of an endpoint
    /// host are not Region codes. The rows differ along the number of areas, the length of the
    /// geography and which part is not of the shape.
    #[test]
    fn only_a_region_shaped_label_is_read_as_a_region() {
        // (case, label, whether it names a Region)
        let rows: [(&str, &str, bool); 12] = [
            ("the default Region", "us-east-1", true),
            ("a Region with a longer area", "ap-southeast-7", true),
            ("a Region with a partition marker", "us-gov-west-1", true),
            ("a Region with an isolation marker", "us-isob-east-1", true),
            ("a Region of another partition", "cn-northwest-1", true),
            ("this service's own endpoint label", "s3", false),
            ("the dual-stack label", "dualstack", false),
            ("the zone's own labels", "amazonaws", false),
            ("a geography of more than two letters", "usa-east-1", false),
            ("a label with no number at all", "us-east", false),
            ("a label with no area at all", "us-1", false),
            ("a label whose number is not one", "us-east-1a", false),
        ];
        for (case, label, expected) in rows {
            let actual = names_a_region(label);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }
}
