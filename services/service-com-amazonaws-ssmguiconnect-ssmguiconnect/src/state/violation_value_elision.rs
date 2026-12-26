// SPDX-License-Identifier: CC0-1.0

//! The one rule for the VALUE a `@pattern` violation this service raises carries, and the
//! refusal the Update answers with while carrying it.
//!
//! The rule under test: a `Violation` record this service builds
//! ([`super::preference_violations`]) carries the submitted value itself when it fits the
//! ceiling the record may hold ([`super::MAX_ECHOED_VALUE`]), and past that the longest
//! prefix of that many bytes ending on a character boundary followed by the marker naming
//! the whole value's byte count — the tree's one elision, stated once in
//! [`::service_common::validation::quoted_echo_up_to`] and asked for here, so a value this
//! service records reads the same as one the framework's own constraint walk recorded.
//!
//! The rendering is driven through the operation that consults it,
//! `UpdateConnectionRecordingPreferences`, so the assertion covers both halves at once:
//! the record the handler's refusal path builds, and the response the handler returns —
//! which is unchanged by WHICH copy of the elision built the record, because the sentence
//! withholds the value entirely ([`super::constraint_message`]).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::{ConnectionRecordingPreferences, RecordingDestinations, S3Bucket};

use super::{preference_violations, MAX_ECHOED_VALUE};

/// This service's SigV4 signing name, which is what routes a request to it, and the
/// Region every request below is signed for.
const SIGNING_NAME: &str = "ssm-guiconnect";
const REGION: &str = "us-east-1";

/// The operation whose refusal path builds the records under test, by its modelled name.
const UPDATE: &str = "UpdateConnectionRecordingPreferences";

/// An access key id no identity store holds a record for, which resolves to the account's
/// own ambient identity — so nothing about the CALLER can refuse these calls.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// A `BucketOwner` inside its modelled `^[0-9]{12}$`, so the owner member refuses nothing.
const OWNER: &str = "123456789012";

/// A `KMSKeyArn` inside its modelled `@length(1, 2048)`, so the key member refuses
/// nothing.
const KEY_ARN: &str =
    "arn:aws:kms:us-east-1:123456789012:key/1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d";

/// The sentence a `@pattern` refusal of the bucket name is worded as, written out here
/// rather than read from the crate so the assertion does not compare the implementation
/// with itself.
const REFUSAL: &str = "The value provided for \
     ConnectionRecordingPreferences.RecordingDestinations.S3Buckets.BucketName isn't valid.";

/// The preferences a bucket named `bucket` is submitted as.
fn preferences(bucket: &str) -> ConnectionRecordingPreferences {
    ConnectionRecordingPreferences {
        recording_destinations: RecordingDestinations {
            s3_buckets: vec![S3Bucket {
                bucket_owner: OWNER.to_string(),
                bucket_name: bucket.to_string(),
            }],
        },
        kms_key_arn: KEY_ARN.to_string(),
    }
}

/// This service alone over its own engine: a `@pattern` violation is refused ahead of
/// every gate that reads another service's state, so nothing else has to be mounted.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Nothing here is signed: the `Authorization` header carries only the credential
    // scope, which is where the Region and the caller are read from.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// One Update over the restJson1 wire, reduced to `(status, error code, message)`.
async fn update(router: &MultiServiceRouter, bucket: &str) -> (u16, String, String) {
    let body = json!({
        "ConnectionRecordingPreferences": {
            "RecordingDestinations": {
                "S3Buckets": [{ "BucketOwner": OWNER, "BucketName": bucket }]
            },
            "KMSKeyArn": KEY_ARN,
        },
        "ClientToken": "violation-value-elision-case",
    });
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://{SIGNING_NAME}.{REGION}.amazonaws.com/{UPDATE}"
        ))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/\
                 {SIGNING_NAME}/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("serialize the request body"),
        ))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(&response.into_body()).to_string();
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string();
    let message = parsed
        .get("message")
        .or_else(|| parsed.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (status, code, message)
}

/// RULE: the record carries the value itself up to the ceiling and, past it, a
/// character-boundary-safe prefix of exactly that many bytes plus the `... [<n> bytes]`
/// marker; whichever it is, the Update answers the one `ValidationException` sentence that
/// withholds the value.
///
/// The rows differ along what the rule generalises over: the value's byte length relative
/// to the ceiling (far under, exactly at it, one past it, far past it) and its encoding —
/// a prefix cut inside a two-byte character, one inside a four-byte character, and one
/// landing exactly on a character boundary.
#[tokio::test]
async fn a_violation_record_carries_the_submitted_value_elided_at_the_ceiling() {
    let two_byte_split = format!("{}é", "a".repeat(MAX_ECHOED_VALUE - 1));
    let four_byte_split = format!("{}🧪", "a".repeat(MAX_ECHOED_VALUE - 1));
    let all_two_byte = "é".repeat(200);
    let all_two_byte_bytes = all_two_byte.len();

    // (case, submitted bucket name, the value the record must carry).
    let rows: [(&str, String, String); 6] = [
        (
            "a short name, far under the ceiling",
            "RDP-Recordings".to_string(),
            "RDP-Recordings".to_string(),
        ),
        (
            "a name of exactly as many bytes as the ceiling",
            "a".repeat(MAX_ECHOED_VALUE),
            "a".repeat(MAX_ECHOED_VALUE),
        ),
        (
            "a single-byte name one byte past the ceiling",
            "a".repeat(MAX_ECHOED_VALUE + 1),
            format!("{}... [{} bytes]", "a".repeat(MAX_ECHOED_VALUE), MAX_ECHOED_VALUE + 1),
        ),
        (
            "a name whose two-byte last character straddles the ceiling",
            two_byte_split,
            format!(
                "{}... [{} bytes]",
                "a".repeat(MAX_ECHOED_VALUE - 1),
                MAX_ECHOED_VALUE + 1
            ),
        ),
        (
            "a name whose four-byte last character straddles the ceiling",
            four_byte_split,
            format!(
                "{}... [{} bytes]",
                "a".repeat(MAX_ECHOED_VALUE - 1),
                MAX_ECHOED_VALUE + 3
            ),
        ),
        (
            "a name of two-byte characters, the ceiling landing on a boundary",
            all_two_byte,
            format!(
                "{}... [{all_two_byte_bytes} bytes]",
                "é".repeat(MAX_ECHOED_VALUE / 2)
            ),
        ),
    ];

    for (case, bucket, expected_value) in rows {
        let violations = preference_violations(&preferences(&bucket));
        assert_eq!(
            violations.len(),
            1,
            "case {case:?}: expected one violation record, got {violations:?}"
        );
        let carried = violations[0]
            .value
            .as_deref()
            .unwrap_or_else(|| panic!("case {case:?}: the record must carry a value"));
        assert_eq!(
            carried, expected_value,
            "case {case:?}: expected the record to carry {expected_value:?}, got {carried:?}"
        );
        // The record stays bounded however much was submitted: the ceiling, plus room
        // for the `... [<n> bytes]` marker a longer value is elided with.
        assert!(
            carried.len() <= MAX_ECHOED_VALUE + 32,
            "case {case:?}: the record's value must stay bounded, got {} bytes",
            carried.len()
        );

        // The same name through the operation that consults the refusal path: the
        // response is the one sentence, and it withholds both the value and the elision.
        let router = emulator();
        let (status, code, message) = update(&router, &bucket).await;
        assert_eq!(status, 400, "case {case:?}: expected 400, got {status}");
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code:?}"
        );
        assert_eq!(
            message, REFUSAL,
            "case {case:?}: expected {REFUSAL:?}, got {message:?}"
        );
        for withheld in [bucket.as_str(), carried, "... [", "bytes]"] {
            assert!(
                !message.contains(withheld),
                "case {case:?}: the sentence must withhold {withheld:?}, got {message:?}"
            );
        }
    }
}
