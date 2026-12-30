// SPDX-License-Identifier: CC0-1.0

//! ONE read this service puts to the service that OWNS a resource a request named, as a
//! SIGNED REQUEST over the emulator's own in-process transport.
//!
//! # Why the read is written out rather than driven through a generated client
//!
//! Asking another emulated service for one resource takes a request and an answer: the
//! method and path (or the RPC target) that service's model binds the read to, a SigV4
//! signature the emulator's own verifier accepts, and the error SHAPE the answer names when
//! that service holds no such resource. A generated AWS SDK client produces exactly that —
//! and brings the whole of its service's generated surface into every binary it is linked
//! into. The binary that mounts every service of this workspace is linked for each platform
//! the release is built on, and a linker has its own ceiling to stay under, so a client crate
//! that is in that binary for NOTHING BUT one existence read is code the link pays for and
//! no request needs.
//!
//! So the read is put together here, from the owning service's own model: the signing name
//! it authenticates under, the first host label its endpoints are addressed by, and where
//! that one operation is bound. Nothing about the hop changes — the transport is the
//! operation callback ([`smithy_server_runtime::OperationContext::callback`]), so no socket
//! is opened, no name is resolved and nothing leaves this process; the host is addressing
//! for that transport and never an address this process connects to; and the signature is
//! the tree's one in-process signature
//! ([`service_common::in_process_sigv4::sign_in_process_request`]), carried in the request's
//! `Authorization` and nowhere else.
//!
//! # What an answer says
//!
//! Three outcomes ([`Answer`]), because a hop that is not answered says nothing about the
//! resource: a success is the resource HELD, a failure that NAMES an error shape is that
//! shape, and anything else — a request that could not be built or signed, a transport that
//! did not answer, a failure naming no shape at all — is unanswered. WHICH shape a failure
//! names is not read here: that is
//! [`service_common::error_type_locator::answered_error_shape`], the tree's one reading of
//! the two places a JSON failure carries it. Nothing here decides what a shape MEANS either:
//! the caller states which shape is the owning service's "I hold no such resource".

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::aws_smithy_types::body::SdkBody;
use ::service_common::error_type_locator::answered_error_shape;
use ::smithy_server_runtime::OperationContext;

/// The media type a `restJson1` read accepts, as that protocol's clients send it.
const APPLICATION_JSON: &str = "application/json";

/// The media type an `awsJson1_0` request carries.
pub const AWS_JSON_1_0: &str = "application/x-amz-json-1.0";

/// The media type an `awsJson1_1` request carries.
pub const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";

/// The characters a path LABEL keeps: Smithy percent-encodes everything in a label that is
/// not an RFC 3986 unreserved character, so a value a caller supplied can never add a
/// segment to the path it is written into.
const LABEL: &::percent_encoding::AsciiSet = &::percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// `value` written into a path label, percent-encoded as Smithy encodes one.
#[must_use]
pub fn label(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, LABEL).to_string()
}

/// WHERE the owning service's model binds the read being made.
#[derive(Debug, Clone)]
pub enum Bound<'a> {
    /// An `@http`-bound read: the method and the path the model binds it to, with every
    /// label already written in through [`label`].
    Rest {
        /// The method of that binding.
        method: &'a str,
        /// Its path, labels filled.
        path: String,
    },
    /// An `awsJson` read, which names its operation out of band: the `X-Amz-Target` value
    /// (`<service shape name>.<OperationName>`), the request document, and the media type
    /// the protocol version carries.
    Rpc {
        /// The target naming the service and the operation.
        target: &'a str,
        /// The request document, as that operation's input.
        body: String,
        /// [`AWS_JSON_1_0`] or [`AWS_JSON_1_1`].
        media_type: &'a str,
    },
}

/// ONE read of the service that owns a resource.
#[derive(Debug, Clone)]
pub struct Read<'a> {
    /// The signing name that service authenticates its requests under (its model's
    /// `sigv4Name`), which is what the emulator resolves the serving service from.
    pub signing_name: &'a str,
    /// The first label of the host its endpoints are addressed by (its model's
    /// `endpointPrefix`), which can differ from the signing name.
    pub endpoint_prefix: &'a str,
    /// The Region the read is addressed in — where the resource lives.
    pub region: &'a str,
    /// Where that service's model binds the read.
    pub bound: Bound<'a>,
}

/// What one read of an owning service answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The service answered the read with the resource.
    Held,
    /// The service REFUSED the read, naming this error shape.
    Named(String),
    /// Nothing answered: the request could not be built or signed, the transport did not
    /// answer, or the failure named no error shape at all. Carries what went wrong, for the
    /// caller to trace.
    Unanswered(String),
}

/// The request `read` is PUT as: the method, URI, headers and document the owning service's
/// model binds that read to, unsigned.
///
/// Split out from [`read`] because it is the whole of what this module decides — the
/// signature and the transport below are the tree's own, shared with every other in-process
/// hop — so it is the part held to the owning services' models.
pub fn request_for(read: &Read<'_>) -> Result<::http::Request<Vec<u8>>, String> {
    // The zone the host carries is the one the Region's own PARTITION publishes its endpoints
    // in, through this tree's one reading of that question — so a resource ARN of a Region
    // outside the commercial partition is addressed where that partition serves.
    let host = ::service_common::data_plane_addressing::partition_service_endpoint_host(
        read.endpoint_prefix,
        read.region,
    );
    let (method, path, body, content_type, target) = match &read.bound {
        Bound::Rest { method, path } => (*method, path.as_str(), String::new(), None, None),
        Bound::Rpc {
            target,
            body,
            media_type,
        } => ("POST", "/", body.clone(), Some(*media_type), Some(*target)),
    };
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host);
    builder = match content_type {
        // An RPC read carries its document under the media type its protocol version names.
        Some(media_type) => builder.header("content-type", media_type),
        // A REST read of this family sends no document and takes a JSON answer, which is
        // what that protocol's clients ask for.
        None => builder.header("accept", APPLICATION_JSON),
    };
    if let Some(target) = target {
        builder = builder.header(::service_common::rpc_target::TARGET_HEADER, target);
    }
    builder
        .body(body.into_bytes())
        .map_err(|error| error.to_string())
}

/// Put `read` to the service that owns the resource and report what it answered.
///
/// Call it with NO state guard held: it awaits.
pub async fn read(ctx: &OperationContext<'_>, read: &Read<'_>) -> Answer {
    let mut request = match request_for(read) {
        Ok(request) => request,
        Err(error) => return Answer::Unanswered(error),
    };
    // The emulator verifies every request signature, so this hop carries one too, as the
    // credential the framework hands this handler and under the owning service's own
    // signing name.
    if let Err(error) = ::service_common::in_process_sigv4::sign_in_process_request(
        &mut request,
        read.signing_name,
        read.region,
        ctx,
    )
    .await
    {
        return Answer::Unanswered(error);
    }
    let (parts, body) = request.into_parts();
    let request = ::http::Request::from_parts(parts, SdkBody::from(::bytes::Bytes::from(body)));
    let request = match ::aws_smithy_runtime_api::http::Request::try_from(request) {
        Ok(request) => request,
        Err(error) => return Answer::Unanswered(error.to_string()),
    };
    let connector = ctx.callback().http_connector();
    let answered = match HttpConnector::call(&connector, request).await {
        Ok(answered) => answered,
        Err(error) => return Answer::Unanswered(error.to_string()),
    };
    if answered.status().is_success() {
        return Answer::Held;
    }
    // WHICH refusal came back is read by the tree's one reading of the two places a JSON
    // failure names its shape. A failure that names none — a transport or server fault whose
    // renderer wrote neither — said nothing about the resource rather than refusing it.
    match answered_error_shape(&answered) {
        Some(shape) => Answer::Named(shape),
        None => Answer::Unanswered(format!(
            "the owning service answered {} naming no error shape",
            answered.status().as_u16()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value a caller supplied is written into a path label percent-encoded as
    /// Smithy encodes one — every character that is not RFC 3986 unreserved — so no
    /// supplied value can add a segment to the path it goes into.
    #[test]
    fn a_label_keeps_only_the_unreserved_characters() {
        // The rows differ along what the value holds: the identifier forms the owning
        // services' models declare, every unreserved character, a separator, and the
        // characters that would otherwise re-address the read.
        let rows: &[(&str, &str, &str)] = &[
            ("an Amplify app id", "d1abcdefghij", "d1abcdefghij"),
            (
                "an AgentCore gateway id",
                "my-gateway-0123456789",
                "my-gateway-0123456789",
            ),
            (
                "every unreserved character",
                "aZ09-._~",
                "aZ09-._~",
            ),
            ("a path separator", "a/b", "a%2Fb"),
            ("a parent segment", "../apps", "..%2Fapps"),
            ("a query opener", "a?b=c", "a%3Fb%3Dc"),
            ("a space", "a b", "a%20b"),
            ("a percent", "a%b", "a%25b"),
            ("an empty value", "", ""),
        ];
        for (case, value, expected) in rows {
            let actual = label(value);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the host a read is addressed at is the owning service's host label, the
    /// resource's Region, and the zone THAT REGION'S partition publishes its endpoints in.
    #[test]
    fn the_host_carries_the_partition_the_resources_region_belongs_to() {
        // The rows differ along the partition the Region names: the commercial one and the
        // two whose published zone is not `amazonaws.com`.
        let rows: &[(&str, &str, &str)] = &[
            ("a commercial Region", "us-west-2", "appsync.us-west-2.amazonaws.com"),
            (
                "a China Region",
                "cn-north-1",
                "appsync.cn-north-1.amazonaws.com.cn",
            ),
            (
                "a European Sovereign Cloud Region",
                "eusc-de-east-1",
                "appsync.eusc-de-east-1.amazonaws.eu",
            ),
        ];
        for (case, region, expected) in rows {
            let request = request_for(&Read {
                signing_name: "appsync",
                endpoint_prefix: "appsync",
                region,
                bound: Bound::Rest {
                    method: "GET",
                    path: "/v1/apis/abc".to_string(),
                },
            })
            .unwrap_or_else(|error| panic!("case {case:?}: the read must build: {error}"));
            let actual = request
                .uri()
                .authority()
                .map(ToString::to_string)
                .unwrap_or_default();
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected the host {expected:?}, got {actual:?}"
            );
        }
    }
}
