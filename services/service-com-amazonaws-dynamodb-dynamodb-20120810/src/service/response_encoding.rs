// SPDX-License-Identifier: CC0-1.0

//! The CONTENT CODING an answer of this endpoint travels under.
//!
//! A DynamoDB endpoint honours the content codings a client says it accepts. A request that
//! accepts `gzip` is answered with the SAME document compressed, under `Content-Encoding:
//! gzip`; a request that accepts no coding this endpoint serves is answered with the bytes
//! the renderer wrote and no `Content-Encoding` at all. A client that negotiates gzip — the
//! default for several AWS SDKs on large result sets — otherwise reads an identity body
//! where the service sends a compressed one, so the answer it decodes, the bytes it counts
//! and the checksum it verifies are all a different wire than the service's.
//!
//! Three things follow from the coding being a property of the TRANSFER rather than of the
//! document:
//!
//! * The bytes are really compressed: what the response carries is what the gzip encoder
//!   produced from the renderer's own body (RFC 1952), so decoding it yields byte for byte
//!   the document the same request is answered with under `identity`. Nothing is relabelled.
//! * Nothing else about the answer changes: the status, the error class, the media type and
//!   every other header stay as the layer that produced them wrote them. A success and a
//!   refusal are encoded under the one rule, because both are answers of this endpoint.
//! * The checksum the response reports its own body under covers the bytes ON THE WIRE
//!   (`super::body_checksum`), which is what an SDK's CRC-32 validator reads them as, so a
//!   response whose body this layer replaced reports the checksum of the ENCODED bytes
//!   ([`super::body_checksum::restated_over_the_body`]).
//!
//! # Every response, whichever layer produced it
//!
//! Like the request id, the body checksum and what a browser is told about an answer, this is
//! a statement about the HTTP ANSWER rather than about an operation, so it is made at the two
//! layers every response of this service passes through: `super::answering`, for every
//! response an operation produced and for the front door's refusal of a target it binds
//! nothing for, and [`EncodedDefinition`], for a response NO operation produced — a refusal
//! decided before the dispatch, a routing failure and a transport failure detected up front.
//! A response that already states a coding keeps the bytes and the coding it has, so the two
//! layers cannot encode one body twice.
//!
//! # Why the request decides it
//!
//! The model says nothing about transfer encoding — no output and no error shape of it
//! declares a `Content-Encoding` member, so no handler can set one — which is why this is
//! stamped here rather than by any one operation. Which coding an answer travels under is
//! HTTP's own negotiation rather than anything of this API, so the `Accept-Encoding` value is
//! read by the tree's one reading of it
//! ([`service_common::response_content_coding::accepts_gzip`]) and this module is the LAYER
//! alone: where the coding is applied, and what it leaves the response reporting.

use std::io::Write;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{
    ErasedServiceDefinition, OperationRoutingTable, Refused, ServerHttpProtocol, ServiceIdentity,
    WireProtocol,
};

/// The request header a client names the content codings it accepts in.
const ACCEPT_ENCODING: &str = "accept-encoding";

/// The response header stating which coding the body travels under.
const CONTENT_ENCODING: &str = "content-encoding";

/// The response header stating how many bytes of the body travel, which is the length of the
/// body as ENCODED where a response declares one at all.
const CONTENT_LENGTH: &str = "content-length";

/// The one coding this endpoint compresses an answer with, as the token it travels under.
const GZIP: &str = "gzip";

/// How well the bytes are compressed: the middle of the encoder's range, so one request
/// cannot ask this process for the work the highest setting does.
const COMPRESSION_QUALITY: u32 = 5;

/// The largest body this endpoint encodes: the 16 MB a single `BatchGetItem` returns, which
/// is the largest answer any operation of this API renders. A larger body is answered exactly
/// as the renderer wrote it, so the encoding work one request can ask of this process is
/// bounded above by this ceiling rather than by whatever the body turned out to be.
const MAX_ENCODED_BYTES: usize = 16 * 1024 * 1024;

/// `bytes` as the gzip encoder produces them, or `None` when it produced none, or when there
/// are more of them than this endpoint encodes ([`MAX_ENCODED_BYTES`]) — in which case the
/// caller answers with the body as it was rather than labelling bytes with a coding that does
/// not decode them.
fn gzipped(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > MAX_ENCODED_BYTES {
        return None;
    }
    let mut encoder =
        ::flate2::write::GzEncoder::new(Vec::new(), ::flate2::Compression::new(COMPRESSION_QUALITY));
    encoder.write_all(bytes).ok()?;
    encoder.finish().ok()
}

/// `resp` under the coding `req` accepts (see the module docs).
///
/// A pure READ of the request: no state is consulted and none is written. Idempotent — a
/// response that already states a coding is returned untouched — and lossless, because the
/// bytes it carries decode to the ones it arrived with.
#[must_use]
pub fn encoded(req: &RtRequest, resp: RtResponse) -> RtResponse {
    if resp.headers().get(CONTENT_ENCODING).is_some() {
        return resp;
    }
    if !::service_common::response_content_coding::accepts_gzip(req.headers().get(ACCEPT_ENCODING))
    {
        return resp;
    }
    // A body built in memory by its renderer is readable here, which is every body this
    // service's renderers produce; a body with nothing in it has no document to encode, and a
    // streamed one cannot be encoded over bytes nothing here has seen.
    let encoded = resp
        .body()
        .bytes()
        .filter(|body| !body.is_empty())
        .and_then(gzipped);
    let Some(encoded) = encoded else {
        return resp;
    };
    let mut resp = resp;
    let length = encoded.len();
    *resp.body_mut() = SdkBody::from(encoded);
    let _ = resp.headers_mut().try_insert(CONTENT_ENCODING, GZIP);
    // A response that declared its length declares the length of the body it now carries;
    // one that declared none leaves the framing to the transport, as it did before.
    if resp.headers().get(CONTENT_LENGTH).is_some() {
        let _ = resp
            .headers_mut()
            .try_insert(CONTENT_LENGTH, length.to_string());
    }
    // And the checksum is of the bytes on the wire, which are now these.
    super::body_checksum::restated_over_the_body(resp)
}

/// A service's model-derived half whose every rendered response travels under the coding the
/// request accepts (see the module docs) — the layer for a response NO operation produced.
///
/// Identity, the routing table, the protocol and every rendering come from the wrapped
/// definition untouched; only the body's coding changes. Generic over that definition rather
/// than over an engine, so this module names no generated type.
pub struct EncodedDefinition<D> {
    inner: D,
}

impl<D: ErasedServiceDefinition> EncodedDefinition<D> {
    /// Wrap a definition, encoding every response it renders as the request accepts.
    pub const fn new(inner: D) -> Self {
        Self { inner }
    }
}

impl<D: ErasedServiceDefinition> ErasedServiceDefinition for EncodedDefinition<D> {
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
        encoded(req, self.inner.routing_error_response(req))
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        encoded(req, self.inner.framework_error_response(error, req))
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        encoded(req, self.inner.refusal_response(error, chosen, req))
    }

    fn wire_protocol(&self, req: &RtRequest) -> WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_runtime_api::http::StatusCode;

    /// One request: the headers it carries.
    fn request(headers: &[(&str, &str)]) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method("POST").expect("a valid method");
        req.set_uri("/").expect("a valid URI");
        for (name, value) in headers {
            req.headers_mut()
                .append((*name).to_string(), (*value).to_string());
        }
        req
    }

    /// One response of the shape some layer of this service produces.
    fn response(status: u16, body: &str) -> RtResponse {
        RtResponse::new(
            StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(body.to_string()),
        )
    }

    /// The bytes a gzip stream carries.
    fn inflated(stream: &[u8]) -> Vec<u8> {
        let mut decoder = ::flate2::read::GzDecoder::new(stream);
        let mut decoded = Vec::new();
        ::std::io::Read::read_to_end(&mut decoder, &mut decoded).expect("a gzip stream");
        decoded
    }

    /// Which codings a client's `Accept-Encoding` asks for is the shared reading's own rule
    /// (`service_common::response_content_coding`, tested there over the forms the value
    /// takes); what this layer adds is that the answer travels under the coding that reading
    /// reports, which the rows below drive through it.
    ///
    /// The encoded body is the encoder's OWN bytes: it decodes to the document the same
    /// response carries uncompressed, whatever that document is. The rows span the status,
    /// the size and the bytes themselves.
    #[test]
    fn the_encoded_body_decodes_to_the_body_the_layer_wrote() {
        let items = format!(r#"{{"Items":[{}],"Count":64}}"#, r#"{"S":"sensor"},"#.repeat(64));
        // (case, the status answered, the body the layer wrote)
        let rows: [(&str, u16, String); 4] = [
            ("a served read", 200, items.clone()),
            ("a refusal", 400, r#"{"__type":"ValidationException"}"#.to_string()),
            ("a one-member document", 200, "{}".to_string()),
            ("a document of one long value", 200, format!(r#"{{"S":"{}"}}"#, "a".repeat(4096))),
        ];
        for (case, status, body) in rows {
            let answered = encoded(
                &request(&[("accept-encoding", "gzip")]),
                response(status, &body),
            );
            let stated = answered.headers().get(CONTENT_ENCODING);
            assert_eq!(
                stated,
                Some(GZIP),
                "case {case:?}: expected the answer stated as gzip, got {stated:?}"
            );
            let wire = answered.body().bytes().expect("a body read in memory");
            assert_eq!(
                String::from_utf8_lossy(&inflated(wire)),
                body,
                "case {case:?}: expected the encoded body to decode to the {} bytes the layer \
                 wrote, got {} encoded bytes",
                body.len(),
                wire.len()
            );
            assert_eq!(
                answered.status().as_u16(),
                status,
                "case {case:?}: the status the layer answered is untouched, got {:?}",
                answered.status()
            );
        }
    }

    /// A request that accepts no coding this endpoint serves is answered with the bytes as
    /// they were and no `Content-Encoding`, and a response that already states a coding keeps
    /// the bytes and the coding it has.
    #[test]
    fn an_answer_no_client_asked_to_have_encoded_is_left_as_it_was() {
        let body = r#"{"Count":1}"#;
        let answered = encoded(&request(&[("accept-encoding", "identity")]), response(200, body));
        assert_eq!(
            answered.headers().get(CONTENT_ENCODING),
            None,
            "case identity accepted: expected no coding stated, got {:?}",
            answered.headers().get(CONTENT_ENCODING)
        );
        assert_eq!(
            answered.body().bytes(),
            Some(body.as_bytes()),
            "case identity accepted: expected the bytes as they were, got {:?}",
            answered.body().bytes()
        );

        let once = encoded(&request(&[("accept-encoding", "gzip")]), response(200, body));
        let wire = once.body().bytes().expect("a body read in memory").to_vec();
        let twice = encoded(&request(&[("accept-encoding", "gzip")]), once);
        assert_eq!(
            twice.body().bytes(),
            Some(&wire[..]),
            "case encoded twice: expected the one encoding of the body, got {:?} bytes",
            twice.body().bytes().map(<[u8]>::len)
        );
        let stated: Vec<&str> = twice.headers().get_all(CONTENT_ENCODING).collect();
        assert_eq!(
            stated.len(),
            1,
            "case encoded twice: expected one coding stated, got {stated:?}"
        );
    }

    /// The checksum a response reports its own body under covers the bytes ON THE WIRE: a
    /// response whose body this layer encoded reports the CRC-32 of the encoded bytes.
    #[test]
    fn the_reported_checksum_covers_the_encoded_bytes() {
        let body = r#"{"Items":[],"Count":0,"ScannedCount":0}"#;
        let stamped = super::super::body_checksum::with_body_checksum_header(response(200, body));
        let answered = encoded(&request(&[("accept-encoding", "gzip")]), stamped);
        let wire = answered.body().bytes().expect("a body read in memory");
        let mut digest = ::crc32fast::Hasher::new();
        digest.update(wire);
        let expected = digest.finalize().to_string();
        let reported = answered.headers().get("x-amz-crc32").unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case an encoded answer: expected the CRC-32 {expected} of the {} bytes on the \
             wire, got {reported:?}",
            wire.len()
        );
    }
}
