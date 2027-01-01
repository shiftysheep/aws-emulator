// SPDX-License-Identifier: CC0-1.0

//! The answers this front door gives a request the emulator's authentication layer refused.
//!
//! The emulator verifies every signature and a service never checks one itself, so what reaches
//! a service here is ONE structural verdict — authentication refused the caller — carrying the
//! generic code the layer names it with. Those codes are the layer's own
//! (`AccessDenied`, `SignatureDoesNotMatch`, `RequestTimeTooSkewed`), and the status the
//! framework's renderers give the verdict is the `403` an authorization denial carries; neither
//! is what this API answers a caller whose credentials it would not validate.
//!
//! EC2 answers these as its OWN query errors, in two classes, and which one a request falls in
//! turns on whether it presented an ACCESS KEY ID at all:
//!
//! * a call that presented none — neither of SigV4's two presentations, or a presentation whose
//!   credential component is absent — never named a caller to look up. This API is an AWS Query
//!   API, whose caller's key id is a PARAMETER of the request as far as its front door is
//!   concerned, so such a call is refused for the parameter it did not carry: HTTP 400, the
//!   missing-parameter code, and the sentence naming that parameter
//!   ([`MISSING_CREDENTIAL_CODE`], [`MISSING_CREDENTIAL_MESSAGE`]);
//! * every other refused call DID name one, and what failed is the credential itself — a key id
//!   that resolves to nothing, a signature that does not verify under its secret, a request
//!   dated too far from this clock. EC2 answers all of those with the one code it reports a
//!   credential it will not validate with, at the status that class carries
//!   ([`crate::state::AUTH_FAILURE`], [`CREDENTIAL_REFUSAL_STATUS`]) and in the fixed sentence
//!   it states for it ([`UNVALIDATED_CREDENTIALS`], the sentence EC2 answers
//!   whenever it will not validate the credentials a request was signed with, which is why the
//!   Region gate states it too).
//!
//! Recorded behaviour, since this model declares no error shape at all
//! (`smithy_query(query="operation", …)` reports `errors: []` for every operation of it). The
//! shared rule for the missing-credential class states the split the emulator's layer cannot
//! make — a request that presented NOTHING is the missing-credential class and never the
//! unknown-credential one — and leaves the class's words and status to the service whose front
//! door answers it (`service_common::authentication_refusal`, whose `missing_credential` this
//! service names none of because it answers that class here, at its own status).
//!
//! Why both are answered here rather than through
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal): that seam
//! chooses a refusal's CODE and SENTENCE, while the status and the envelope stay with the
//! protocol that owns them — and the status is part of what each class answers. The one seam
//! handed the whole verdict and asked for the whole response is the service's own definition
//! ([`ErasedServiceDefinition::refusal_response`]), so [`UnsignedRequestDefinition`] wraps the
//! generated definition there.
//!
//! Every refusal rendered here gains what every other error of this service carries: the media
//! type EC2 declares and the `<RequestID>` its error envelope closes with
//! ([`super::super::stamp_envelope`]). That is the one framework response this service's
//! protocol seam cannot reach, which is why it is finished here.
//!
//! Nothing here reads a credential, a secret or any state, and nothing the caller sent is echoed
//! back: the request is read only for WHICH presentation it carries, WHETHER that presentation
//! names a key id and WHEN it says it was signed — never for the value of a credential — and both
//! sentences are fixed text.
//!
//! The same credential class answers one refusal this front door makes for itself: a
//! header-signed request whose own instant is too far from the service clock
//! ([`stale_request_refusal`]). The signature over such a request VERIFIES — it was signed for
//! the instant it states — so the authentication layer admits it and nothing but the service
//! that reads the request can tell that the instant is stale.

use super::*;

/// The code EC2 answers a call that presents no credential at all — a call missing the
/// parameter its front door reads a caller's credential from. Recorded behaviour: the API
/// declares no error shapes, so the answer is a CODE.
pub const MISSING_CREDENTIAL_CODE: &str = "MissingParameter";

/// The sentence EC2 states for that class, naming the parameter the request must carry. Fixed
/// text with no variable part, so nothing a caller sent reaches the answer.
pub const MISSING_CREDENTIAL_MESSAGE: &str =
    "The request must contain the parameter AWSAccessKeyId";

/// The status EC2 answers it with: a request missing a parameter is a client fault, which is
/// the `400` every other refusal of a parameter on this wire carries.
pub const MISSING_CREDENTIAL_STATUS: u16 = 400;

/// The status EC2 answers a credential it will not validate with: the `401` of a request whose
/// CREDENTIALS failed, as opposed to the `403` of a known caller an action's permissions turn
/// away ([`super::super::authorization_refusal`]).
pub const CREDENTIAL_REFUSAL_STATUS: u16 = 401;

/// The sentence EC2 states for a credential it will not validate: the one it answers whenever
/// it will not validate the credentials a request was signed with, named here under the reading
/// this module makes of it rather than copied
/// ([`crate::state::REGION_NOT_ENABLED_MESSAGE`], where it is stated once; the guest-facing
/// surface of this crate aliases it the same way).
const UNVALIDATED_CREDENTIALS: &str = crate::state::REGION_NOT_ENABLED_MESSAGE;

/// The query field a PRESIGNED call states its credential scope in — the presentation's own
/// spelling of the `Credential=` component a signing client writes in its header.
const PRESIGNED_CREDENTIAL_FIELD: &str = "X-Amz-Credential";

/// The `Authorization` header component a signing client states its credential scope in.
const AUTHORIZATION_CREDENTIAL_COMPONENT: &str = "Credential";

/// Whether `req` presents an ACCESS KEY ID at all — a credential component this front door
/// could have read a caller out of, in whichever of SigV4's two presentations it carries.
///
/// A request presents one when the `Authorization` header it is signed with states a non-empty
/// credential scope, or when a presigned call's query string does. A request that presents
/// NEITHER presentation ([`::service_common::sigv4_presentation`], the tree's one reading of
/// that question, asked of the same request the layer judged) presents no key id either, and
/// neither does a presentation that names every other component and leaves that one out: the
/// parameter this API reads a caller's key id from is simply not there.
///
/// Only the PRESENCE of the component is read — never its value — and nothing of a credential,
/// a secret or any state is looked up here.
fn presents_an_access_key_id(req: &RtRequest) -> bool {
    let states_a_scope = |scope: &str| !scope.trim().is_empty();
    let from_the_header = ::service_common::sigv4_presentation::presenting_authorization(
        req.headers().get("authorization"),
    )
    .and_then(|presentation| {
        ::service_common::sigv4_sent_bytes::authorization_field(
            presentation,
            AUTHORIZATION_CREDENTIAL_COMPONENT,
        )
    })
    .is_some_and(|scope| states_a_scope(&scope));
    let from_the_query = req
        .uri()
        .split_once('?')
        .and_then(|(_path, query)| {
            ::service_common::query_parameter(query, PRESIGNED_CREDENTIAL_FIELD)
        })
        .is_some_and(states_a_scope);
    from_the_header || from_the_query
}

/// EC2's answer to a call that presented no access key id: the missing-parameter refusal above,
/// in this service's own error envelope.
///
/// Rendered through the framework's ec2Query error body, the same document every other refusal
/// of this service is stated in, and finished with this service's envelope
/// ([`super::super::stamp_envelope`]) so it carries the media type EC2 declares and the
/// `<RequestID>` the envelope closes with.
fn missing_credential_response() -> RtResponse {
    refusal_response(
        MISSING_CREDENTIAL_STATUS,
        MISSING_CREDENTIAL_CODE,
        MISSING_CREDENTIAL_MESSAGE,
    )
}

/// EC2's answer to a call whose credentials it will not validate — a key id that resolves to
/// nothing, a signature that does not verify under its secret, a request dated too far from
/// this clock — in the same envelope.
fn credential_refusal_response() -> RtResponse {
    refusal_response(
        CREDENTIAL_REFUSAL_STATUS,
        crate::state::AUTH_FAILURE,
        UNVALIDATED_CREDENTIALS,
    )
}

/// One refusal of this front door, as the response a caller sees: `code` and `message` in the
/// framework's ec2Query error body at `status`, finished with this service's envelope.
///
/// The ONE place either class above is rendered, so the two cannot drift apart in anything but
/// the status, the code and the sentence that make them two classes.
fn refusal_response(status: u16, code: &str, message: &str) -> RtResponse {
    let body = ::aws_smithy_schema_server::query_error_body(true, code, message);
    let mut response = RtResponse::new(
        ::aws_smithy_runtime_api::http::StatusCode::try_from(status)
            .expect("the status is a valid constant"),
        ::aws_smithy_types::body::SdkBody::from(body),
    );
    stamp_envelope(&mut response);
    response
}

/// How far from this service's clock the instant a HEADER-SIGNED request states may be.
///
/// "The date and time must be within 5 minutes of the Amazon Web Services system time" (AWS
/// General Reference, *Elements of an AWS API request signature*): a request dated further off
/// than that is refused rather than served, which is what stops a captured request from being
/// replayed indefinitely. A caller whose clock has drifted is told its CREDENTIALS were not
/// validated — the class above — rather than that the resource it asked about is absent.
pub const MAX_REQUEST_CLOCK_SKEW: ::std::time::Duration =
    ::std::time::Duration::from_secs(5 * 60);

/// The header a SigV4 signing client states the instant it signed at in.
const SIGNING_INSTANT_HEADER: &str = "x-amz-date";

/// EC2's refusal of a request whose own instant is further from `now` than
/// [`MAX_REQUEST_CLOCK_SKEW`], or `None` for every other request.
///
/// Asked of the HEADER presentation alone: a presigned call states the window it is valid for
/// in its own query (`X-Amz-Expires`, bounded at seven days), which the emulator's verifier
/// reads, so its instant is not held to this span. A request that states no instant at all, or
/// one that is not the form SigV4 writes, is left to that verifier as well — this reads the
/// stamp through the tree's one reader of it
/// (`service_common::sigv4_presentation::presigned_signing_instant`) and nothing else about the
/// request.
///
/// The refusal is the credential class, because that is what EC2 answers here: the caller's
/// request could not be validated, and the sentence names nothing of it.
pub fn stale_request_refusal(req: &RtRequest, now: ::std::time::SystemTime) -> Option<RtResponse> {
    ::service_common::sigv4_presentation::presenting_authorization(
        req.headers().get("authorization"),
    )?;
    let stated = ::service_common::sigv4_presentation::presigned_signing_instant(
        req.headers().get(SIGNING_INSTANT_HEADER)?,
    )?;
    let skew = now
        .duration_since(stated)
        .or_else(|_| stated.duration_since(now))
        .ok()?;
    (skew > MAX_REQUEST_CLOCK_SKEW).then(credential_refusal_response)
}

/// This service's model-derived half, with every authentication refusal stated as EC2 states
/// one (see the module docs).
///
/// Identity, the routing table, the protocol and every other rendering come from the wrapped
/// definition untouched — nothing model-derived is restated here. Generic over that definition
/// rather than over an engine, so this module names no generated type.
#[derive(Debug)]
pub struct UnsignedRequestDefinition<D> {
    inner: D,
}

impl<D: ::smithy_server_runtime::ErasedServiceDefinition> UnsignedRequestDefinition<D> {
    /// Wrap `inner`, answering a call that presents no credential as this API answers one.
    pub fn new(inner: D) -> Self {
        Self { inner }
    }
}

impl<D: ::smithy_server_runtime::ErasedServiceDefinition>
    ::smithy_server_runtime::ErasedServiceDefinition for UnsignedRequestDefinition<D>
{
    fn identity(&self) -> &::smithy_server_runtime::ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn smithy_server_runtime::ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &::smithy_server_runtime::OperationRoutingTable {
        self.inner.routing_table()
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        // Already finished with this service's envelope by
        // [`Service::override_routing_error`], the seam the router asks first, which takes this
        // rendering and stamps it: left with the wrapped definition so the stamp stays in the
        // one place that applies it.
        self.inner.routing_error_response(req)
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        // The same: answered by [`Service::override_framework_error`] ahead of this renderer.
        self.inner.framework_error_response(error, req)
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        if matches!(error, ProtocolError::Unauthenticated { .. }) {
            // Whichever way the credential failed, EC2 answers one of its own two classes,
            // told apart by whether the request named a key id at all — so the layer's own
            // code is not read here, only the fact that it refused the caller.
            return if presents_an_access_key_id(req) {
                credential_refusal_response()
            } else {
                missing_credential_response()
            };
        }
        let mut response = self.inner.refusal_response(error, chosen, req);
        stamp_envelope(&mut response);
        response
    }

    fn wire_protocol(&self, req: &RtRequest) -> ::smithy_server_runtime::WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One call of this API: a `POST /` of a parameter list, with the `Authorization` header
    /// `header` when it carries one and the query string `query` when its URI carries one.
    fn call(header: Option<&str>, query: Option<&str>) -> RtRequest {
        dated_call(header, query, None)
    }

    /// The same call, stating the instant `stamp` as the one it was signed at.
    fn dated_call(header: Option<&str>, query: Option<&str>, stamp: Option<&str>) -> RtRequest {
        let target = match query {
            Some(query) => format!("/?{query}"),
            None => "/".to_string(),
        };
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri(target)
            .header("host", "ec2.us-west-2.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded");
        if let Some(header) = header {
            request = request.header("authorization", header);
        }
        if let Some(stamp) = stamp {
            request = request.header(SIGNING_INSTANT_HEADER, stamp);
        }
        let request = request
            .body(::aws_smithy_types::body::SdkBody::from(
                "Action=DescribeSecurityGroups&Version=2016-11-15",
            ))
            .expect("a well-formed request");
        RtRequest::try_from(request).expect("a request the runtime API accepts")
    }

    /// The `<Code>`, `<Message>` and `<RequestID>` of an error document, read as a client reads
    /// them.
    fn element(body: &str, name: &str) -> Option<String> {
        let open = format!("<{name}>");
        let close = format!("</{name}>");
        let start = body.find(&open)? + open.len();
        let end = body[start..].find(&close)? + start;
        Some(body[start..end].to_string())
    }

    /// RULE: a call that presents no access key id is refused for the credential parameter it
    /// did not carry — HTTP 400 `MissingParameter`, in EC2's own error envelope with its media
    /// type and the request id that envelope closes with — and never in a document a client of
    /// this wire cannot read.
    #[test]
    fn a_call_presenting_no_credential_is_refused_for_the_parameter_it_left_out() {
        let response = missing_credential_response();
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .unwrap_or_default()
            .to_string();
        let body =
            String::from_utf8_lossy(response.body().bytes().unwrap_or_default()).to_string();
        assert_eq!(
            status, MISSING_CREDENTIAL_STATUS,
            "case 'a call presenting nothing': expected HTTP {MISSING_CREDENTIAL_STATUS}, got \
             {status} with {body}"
        );
        assert_eq!(
            content_type, RESPONSE_CONTENT_TYPE,
            "case 'a call presenting nothing': expected {RESPONSE_CONTENT_TYPE:?}, got \
             {content_type:?}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some(MISSING_CREDENTIAL_CODE),
            "case 'a call presenting nothing': expected EC2's own code, got {body}"
        );
        assert_eq!(
            element(&body, "Message").as_deref(),
            Some(MISSING_CREDENTIAL_MESSAGE),
            "case 'a call presenting nothing': expected EC2's own sentence, got {body}"
        );
        assert!(
            element(&body, ERROR_REQUEST_ID_ELEMENT).is_some_and(|id| !id.is_empty()),
            "case 'a call presenting nothing': the refusal names the request it answers, got \
             {body}"
        );
        assert!(
            !body.contains("__type"),
            "case 'a call presenting nothing': this wire is never answered a JSON document, got \
             {body}"
        );
    }

    /// RULE: a call whose credentials this API will not validate is refused `AuthFailure` at
    /// the credential-refusal status, in that same envelope — the class every refused caller
    /// that DID name a key id falls in.
    #[test]
    fn a_call_whose_credentials_are_not_validated_is_refused_auth_failure() {
        let response = credential_refusal_response();
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .unwrap_or_default()
            .to_string();
        let body =
            String::from_utf8_lossy(response.body().bytes().unwrap_or_default()).to_string();
        assert_eq!(
            status, CREDENTIAL_REFUSAL_STATUS,
            "case 'a call whose credentials are not validated': expected HTTP \
             {CREDENTIAL_REFUSAL_STATUS}, got {status} with {body}"
        );
        assert_eq!(
            content_type, RESPONSE_CONTENT_TYPE,
            "case 'a call whose credentials are not validated': expected \
             {RESPONSE_CONTENT_TYPE:?}, got {content_type:?}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some(crate::state::AUTH_FAILURE),
            "case 'a call whose credentials are not validated': expected EC2's own code, got \
             {body}"
        );
        assert_eq!(
            element(&body, "Message").as_deref(),
            Some(UNVALIDATED_CREDENTIALS),
            "case 'a call whose credentials are not validated': expected EC2's own sentence, \
             got {body}"
        );
        assert!(
            element(&body, ERROR_REQUEST_ID_ELEMENT).is_some_and(|id| !id.is_empty()),
            "case 'a call whose credentials are not validated': the refusal names the request \
             it answers, got {body}"
        );
    }

    /// RULE, the other half: WHICH of the two classes a refused call falls in — whether it
    /// presented an ACCESS KEY ID at all, in either of SigV4's two presentations.
    ///
    /// The rows differ along what the rule generalises over: which presentation carries the
    /// credential scope (the header a signing client writes, the query a presigned URL
    /// carries), whether that component is there at all, and the forms that present nothing
    /// (no header, a header naming another scheme, an empty one, a query of the call's own
    /// parameters).
    #[test]
    fn the_class_follows_whether_the_call_presented_an_access_key_id() {
        let scope = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/ec2/\
                     aws4_request, SignedHeaders=host, Signature=00";
        let without_the_credential =
            "AWS4-HMAC-SHA256 SignedHeaders=host, Signature=00";
        let presigned = "Action=DescribeSecurityGroups&X-Amz-Algorithm=AWS4-HMAC-SHA256&\
                         X-Amz-Credential=AKIDEXAMPLE%2F20260101%2Fus-west-2%2Fec2%2F\
                         aws4_request&X-Amz-Signature=00";
        let presigned_without_the_credential =
            "Action=DescribeSecurityGroups&X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Signature=00";
        // (case, the `Authorization` header, the query string, whether a key id is presented)
        let rows: [(&str, Option<&str>, Option<&str>, bool); 9] = [
            ("a call carrying no credential at all", None, None, false),
            (
                "a call whose query carries only its own parameters",
                None,
                Some("Action=DescribeSecurityGroups&Version=2016-11-15"),
                false,
            ),
            (
                "a header naming another authentication scheme",
                Some("Basic YS1jYWxsZXI6YS1zZWNyZXQ="),
                None,
                false,
            ),
            ("an empty header", Some("   "), None, false),
            (
                "a header naming the signature family and nothing else",
                Some("AWS4-"),
                None,
                false,
            ),
            (
                "a signed header stating every component but the credential scope",
                Some(without_the_credential),
                None,
                false,
            ),
            (
                "a presigned query stating every field but the credential scope",
                None,
                Some(presigned_without_the_credential),
                false,
            ),
            ("a header-signed call", Some(scope), None, true),
            ("a presigned call", None, Some(presigned), true),
        ];
        for (case, header, query, expected) in rows {
            let actual = presents_an_access_key_id(&call(header, query));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the call to present an access key id == {expected}, \
                 got {actual}"
            );
        }
    }

    /// RULE: a HEADER-SIGNED request whose own instant is further from the service clock than
    /// [`MAX_REQUEST_CLOCK_SKEW`] is refused with the credential class; every other request
    /// passes this gate.
    ///
    /// The rows differ along what the rule generalises over: which direction the instant lies in
    /// (behind the clock and ahead of it), how far (inside the span, exactly at it, and past it
    /// by a minute and by years), which presentation carries the credential (a presigned call
    /// states its own validity window instead), and the forms that state no instant this reader
    /// can read at all.
    #[test]
    fn a_request_dated_too_far_from_the_clock_is_refused_with_the_credential_class() {
        let scope = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/ec2/\
                     aws4_request, SignedHeaders=host, Signature=00";
        let presigned = "Action=DescribeSecurityGroups&X-Amz-Algorithm=AWS4-HMAC-SHA256&\
                         X-Amz-Credential=AKIDEXAMPLE%2F20260101%2Fus-west-2%2Fec2%2F\
                         aws4_request&X-Amz-Signature=00";
        // The clock every row is read against, and the stamp of an instant `offset` seconds
        // before it (negative: after it), written in the form SigV4 writes and read back by the
        // same reader the gate uses.
        let now = ::service_common::sigv4_presentation::presigned_signing_instant("20260101T000000Z")
            .expect("the fixed instant reads");
        let at_the_clock = i64::try_from(
            now.duration_since(::std::time::SystemTime::UNIX_EPOCH)
                .expect("an instant after the epoch")
                .as_secs(),
        )
        .expect("an instant inside the calendar");
        let stamp = |offset: i64| -> String {
            ::chrono::DateTime::from_timestamp(at_the_clock - offset, 0)
                .expect("an instant inside the calendar")
                .format("%Y%m%dT%H%M%SZ")
                .to_string()
        };
        let span = i64::try_from(MAX_REQUEST_CLOCK_SKEW.as_secs()).expect("a span of seconds");
        /// One row: the case, the `Authorization` header, the query, the instant the request
        /// states, and whether it is refused.
        type Row = (&'static str, Option<&'static str>, Option<&'static str>, Option<String>, bool);
        let rows: [Row; 9] = [
            ("a request dated at the clock", Some(scope), None, Some(stamp(0)), false),
            (
                "a request dated a minute behind the clock",
                Some(scope),
                None,
                Some(stamp(60)),
                false,
            ),
            (
                "a request dated exactly the span behind it",
                Some(scope),
                None,
                Some(stamp(span)),
                false,
            ),
            (
                "a request dated a minute past the span",
                Some(scope),
                None,
                Some(stamp(span + 60)),
                true,
            ),
            (
                "a request dated ten minutes behind the clock",
                Some(scope),
                None,
                Some(stamp(10 * 60)),
                true,
            ),
            (
                "a request dated past the span AHEAD of the clock",
                Some(scope),
                None,
                Some(stamp(-(span + 60))),
                true,
            ),
            (
                "a presigned call, which states its own validity window",
                None,
                Some(presigned),
                Some(stamp(10 * 60)),
                false,
            ),
            (
                "a header-signed call stating no instant at all",
                Some(scope),
                None,
                None,
                false,
            ),
            (
                "a header-signed call whose stamp is not the form SigV4 writes",
                Some(scope),
                None,
                Some("the first of January".to_string()),
                false,
            ),
        ];
        for (case, header, query, stated, expected) in rows {
            let request = dated_call(header, query, stated.as_deref());
            let refusal = stale_request_refusal(&request, now);
            assert_eq!(
                refusal.is_some(),
                expected,
                "case {case:?}: expected the request to be refused == {expected}, got {:?}",
                refusal.map(|response| response.status().as_u16())
            );
            if let Some(response) = stale_request_refusal(&request, now) {
                let body = String::from_utf8_lossy(response.body().bytes().unwrap_or_default())
                    .to_string();
                assert_eq!(
                    (
                        response.status().as_u16(),
                        element(&body, "Code").unwrap_or_default().as_str(),
                        element(&body, "Message").unwrap_or_default().as_str(),
                    ),
                    (
                        CREDENTIAL_REFUSAL_STATUS,
                        crate::state::AUTH_FAILURE,
                        UNVALIDATED_CREDENTIALS,
                    ),
                    "case {case:?}: expected the credential refusal, got {body}"
                );
            }
        }
    }
}
