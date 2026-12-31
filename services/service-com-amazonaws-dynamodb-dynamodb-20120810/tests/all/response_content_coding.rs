// SPDX-License-Identifier: CC0-1.0

//! The CONTENT CODING an answer of this endpoint travels under.
//!
//! RULE: a DynamoDB endpoint honours the content codings the request says it accepts. A
//! request whose `Accept-Encoding` asks for `gzip` is answered with the SAME document
//! compressed — `Content-Encoding: gzip` beside the media type the request named the API
//! under, a body that is the gzip stream of the bytes the renderer wrote, and `x-amz-crc32`
//! over the bytes ON THE WIRE, which is what an SDK's CRC-32 validator reads them as. A
//! request that accepts no coding this endpoint serves is answered with the bytes as they
//! are, no `Content-Encoding`, and the checksum over those plain bytes. Decoding the
//! compressed answer yields byte for byte the document the same request is answered with
//! under `identity`, and nothing else about the answer — the status, the error class, the
//! media type — differs.
//!
//! The rows span what the rule generalises over:
//!
//! * the `Accept-Encoding` VALUE, read as RFC 9110 reads it: the coding alone, beside
//!   another, in either order, weighted, upper-cased, the wildcard, refused with `q=0`,
//!   `identity`, a coding this endpoint does not serve, and no header at all;
//! * the LAYER that answered and the STATUS it answered with: a served read, a transaction a
//!   condition check cancelled (whose refusal carries the stored item it rejected), a request
//!   the constraint walk refused ahead of the handler, and a target the front door binds
//!   nothing for.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok, REGION};
use crate::table_items::create_active_table;

/// The media type the `awsJson1_0` protocol this service speaks travels in.
const PROTOCOL_MEDIA_TYPE: &str = "application/x-amz-json-1.0";

/// The response header stating which coding the body travels under, and the coding this
/// endpoint compresses an answer with.
const CONTENT_ENCODING: &str = "content-encoding";
/// See [`CONTENT_ENCODING`].
const GZIP: &str = "gzip";

/// The header a response reports the checksum of its own body in.
const CHECKSUM: &str = "x-amz-crc32";

/// The partition key every row's table is read by, and the value its items stand under.
const SENSOR: &str = "north";

/// One answer, as a client reads it off the wire.
struct Answer {
    status: u16,
    content_type: Option<String>,
    content_encoding: Option<String>,
    checksum: Option<String>,
    /// The bytes as they arrived, before any coding is undone.
    wire: Vec<u8>,
}

impl Answer {
    /// The document the answer carries: the bytes with the coding it states undone.
    fn document(&self, case: &str) -> Vec<u8> {
        match self.content_encoding.as_deref() {
            Some(GZIP) => {
                let mut decoded = Vec::new();
                let mut decoder = flate2::read::GzDecoder::new(&self.wire[..]);
                ::std::io::Read::read_to_end(&mut decoder, &mut decoded).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: an answer stated as gzip must be a gzip stream, got \
                         {error} over {} bytes",
                        self.wire.len()
                    )
                });
                decoded
            }
            _ => self.wire.clone(),
        }
    }
}

/// The CRC-32 of `bytes` as the unsigned decimal integer the header carries. Computed here
/// over the bytes the client received, so the assertion reads the wire rather than the
/// implementation.
fn crc32_of(bytes: &[u8]) -> String {
    let mut digest = crc32fast::Hasher::new();
    digest.update(bytes);
    digest.finalize().to_string()
}

/// Send `target` with `body`, stating `accepted` as the codings the client accepts, and read
/// back the whole answer without undoing any coding.
async fn answered(
    router: &MultiServiceRouter,
    accepted: Option<&str>,
    target: &str,
    body: &Value,
) -> Answer {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "dynamodb.us-east-1.amazonaws.com")
        .header("content-type", PROTOCOL_MEDIA_TYPE)
        .header("x-amz-target", target)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/dynamodb/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        );
    if let Some(accepted) = accepted {
        request = request.header("accept-encoding", accepted);
    }
    let request = request
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let read = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    let status = response.status().as_u16();
    let content_type = read("content-type");
    let content_encoding = read(CONTENT_ENCODING);
    let checksum = read(CHECKSUM);
    Answer {
        status,
        content_type,
        content_encoding,
        checksum,
        wire: response.into_body().to_vec(),
    }
}

/// One call a row drives: the case, the whole `X-Amz-Target`, the body, and the status this
/// endpoint answers it with.
type Call = (&'static str, String, Value, u16);

/// A table of this suite's own, holding items large enough that an answer reading them is
/// several KB — the size at which a client negotiates a coding at all.
async fn stocked_table(router: &MultiServiceRouter, name: &str) {
    create_active_table(router, name, &[("sensor", "HASH", "S"), ("minute", "RANGE", "N")]).await;
    for minute in 0..24 {
        ok(
            router,
            "PutItem",
            json!({
                "TableName": name,
                "Item": {
                    "sensor": {"S": SENSOR},
                    "minute": {"N": minute.to_string()},
                    "reading": {"S": "0123456789abcdef".repeat(32)},
                },
            }),
        )
        .await;
    }
}

/// The calls the rule is asserted over, one per layer that answers a request of this
/// endpoint.
fn calls(table: &str) -> Vec<Call> {
    vec![
        (
            "a served read of several KB",
            "DynamoDB_20120810.Query".to_string(),
            json!({
                "TableName": table,
                "KeyConditionExpression": "sensor = :s",
                "ExpressionAttributeValues": {":s": {"S": SENSOR}},
                "ConsistentRead": true,
            }),
            200,
        ),
        (
            "a transaction a condition check cancelled, carrying the item it rejected",
            "DynamoDB_20120810.TransactWriteItems".to_string(),
            json!({
                "TransactItems": [{
                    "ConditionCheck": {
                        "TableName": table,
                        "Key": {"sensor": {"S": SENSOR}, "minute": {"N": "0"}},
                        "ConditionExpression": "attribute_not_exists(sensor)",
                        "ReturnValuesOnConditionCheckFailure": "ALL_OLD",
                    },
                }],
            }),
            400,
        ),
        (
            "a request the constraint walk refused ahead of the handler",
            "DynamoDB_20120810.Scan".to_string(),
            json!({"TableName": table, "Limit": 0}),
            400,
        ),
        (
            "a target the front door binds nothing for",
            "DynamoDB_20120810.NoSuchOperation".to_string(),
            json!({}),
            400,
        ),
    ]
}

/// The `Accept-Encoding` values the rule is asserted over, each with whether gzip is what the
/// client asked for.
fn accepted_codings() -> [(&'static str, Option<&'static str>, bool); 11] {
    [
        ("gzip alone", Some("gzip"), true),
        ("gzip beside another coding", Some("gzip, deflate"), true),
        ("gzip last", Some("deflate, gzip"), true),
        ("gzip weighted", Some("gzip;q=0.5"), true),
        ("gzip upper-cased", Some("GZIP"), true),
        ("the wildcard", Some("*"), true),
        ("the wildcard beside another coding", Some("deflate, *"), true),
        ("gzip refused", Some("gzip;q=0"), false),
        ("identity", Some("identity"), false),
        ("a coding this endpoint does not serve", Some("br"), false),
        ("no header at all", None, false),
    ]
}

/// THE RULE over every layer that answers a request of this endpoint and every form an
/// `Accept-Encoding` takes: the answer travels under the coding the request accepts, it
/// decodes to the document the same request is answered with under `identity`, and the
/// checksum it reports is of the bytes on the wire.
#[tokio::test]
async fn an_answer_travels_under_the_coding_the_request_accepts() {
    let router = emulator();
    let table = "coding-negotiated";
    stocked_table(&router, table).await;

    for (call, target, body, expected_status) in calls(table) {
        // The same call under `identity`: the document every encoded answer must decode to.
        let plain = answered(&router, Some("identity"), &target, &body).await;
        assert_eq!(
            plain.status, expected_status,
            "case {call:?} under identity: expected HTTP {expected_status}, got {} with {:?}",
            plain.status,
            String::from_utf8_lossy(&plain.wire)
        );

        for (coding, accepted, encoded) in accepted_codings() {
            let case = format!("{call} accepting {coding}");
            let answer = answered(&router, accepted, &target, &body).await;
            let expected_coding = encoded.then(|| GZIP.to_string());
            assert_eq!(
                answer.content_encoding, expected_coding,
                "case {case:?}: expected the coding {expected_coding:?}, got {:?} over {} bytes",
                answer.content_encoding,
                answer.wire.len()
            );
            assert_eq!(
                answer.status, expected_status,
                "case {case:?}: the status the layer answered is untouched, expected HTTP \
                 {expected_status}, got {}",
                answer.status
            );
            assert_eq!(
                answer.content_type, plain.content_type,
                "case {case:?}: the media type the answer announces is untouched, expected \
                 {:?}, got {:?}",
                plain.content_type, answer.content_type
            );
            // The coding says how the document TRAVELLED, not what it says: decoding it
            // yields the identity answer byte for byte.
            let document = answer.document(&case);
            assert_eq!(
                String::from_utf8_lossy(&document),
                String::from_utf8_lossy(&plain.wire),
                "case {case:?}: expected the {} bytes the identity answer carries, got {} \
                 decoded bytes",
                plain.wire.len(),
                document.len()
            );
            // And the checksum is over the bytes the client actually received.
            let expected_checksum = Some(crc32_of(&answer.wire));
            assert_eq!(
                answer.checksum, expected_checksum,
                "case {case:?}: expected the CRC-32 {expected_checksum:?} of the {} bytes on \
                 the wire, got {:?}",
                answer.wire.len(),
                answer.checksum
            );
        }
    }
}

/// The compression is REAL: a gzip-accepting client receives fewer bytes than the document
/// they decode to, for an answer of the size a client negotiates a coding for.
#[tokio::test]
async fn the_bytes_a_gzip_accepting_client_receives_are_fewer_than_the_document_they_carry() {
    let router = emulator();
    let table = "coding-compressed";
    stocked_table(&router, table).await;

    let (case, target, body, _) = calls(table).swap_remove(0);
    let answer = answered(&router, Some("gzip"), &target, &body).await;
    let document = answer.document(case);
    assert!(
        answer.wire.len() < document.len(),
        "case {case:?}: expected fewer bytes on the wire than the {} the document holds, got {}",
        document.len(),
        answer.wire.len()
    );
    // And the document really is the answer the call asked for, rather than an empty one that
    // would compress to nothing.
    let parsed: Value = serde_json::from_slice(&document).unwrap_or(Value::Null);
    assert_eq!(
        parsed["Count"],
        json!(24),
        "case {case:?}: expected the 24 items the table holds, got {parsed}"
    );
}
