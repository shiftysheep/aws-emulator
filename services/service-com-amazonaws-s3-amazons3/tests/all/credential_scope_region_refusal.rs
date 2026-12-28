// SPDX-License-Identifier: CC0-1.0

//! The REGION a request's SigV4 credential scope names, judged against the Region of the
//! endpoint it reached.
//!
//! RULE: the Region in a credential scope (`<key>/<date>/<region>/<service>/aws4_request`) is
//! part of the signing key the signature was derived under, so it says which Region's endpoint
//! the request was built for — and a request that arrives at an endpoint signed for ANOTHER
//! Region than that endpoint's own could not have been signed for this endpoint at all, so
//! Amazon S3 refuses it for the AUTHORIZATION HEADER rather than serving it: HTTP 400
//! `AuthorizationHeaderMalformed`, a sentence naming the Region the request signed for and the
//! Region that endpoint expects, the `<Region>` element naming the latter, and the
//! `x-amz-bucket-region` field carrying it for an answer with no body. The same request signed
//! for the endpoint's own Region is served.
//!
//! Addressing a bucket that ANOTHER Region's endpoint serves is a different answer about a
//! different thing — the permanent redirect to the Region that bucket is in, which
//! [`super::bucket_region_redirect`] pins — so every refusal here is of a request that reached
//! the endpoint serving the bucket it addressed and signed for some other Region.
//!
//! The rows differ along what the rule generalises over: the Region the endpoint serves, the
//! Region the request signed for, the operation (a bucket-level metadata read, a bucket-level
//! document read, an object read, an object write), whether the answer carries a body at all,
//! and WHERE the scope travelled — a presigned URL's query carries one its holder cannot
//! re-sign, so that presentation is served rather than refused.

use std::time::SystemTime;

use super::bucket_lifecycle::Answer;
use super::signature_refusal_wording::Emulator;

/// The signing name S3 verifies under.
const SIGNING_NAME: &str = "s3";

/// The code and status a request signed for the wrong Region earns.
const MALFORMED_CODE: &str = "AuthorizationHeaderMalformed";
/// See [`MALFORMED_CODE`].
const MALFORMED_STATUS: u16 = 400;

/// The field S3 reports a bucket's own Region in.
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// The bytes the staged object holds, and the key it is stored at.
const KEY: &str = "reports/q1.bin";
const BODY: &[u8] = b"credential-scope-region-subject";

/// The sentence S3 words that refusal with.
fn expected_message(signed_for: &str, expected: &str) -> String {
    format!(
        "The authorization header is malformed; the region '{signed_for}' is wrong; expecting \
         '{expected}'"
    )
}

/// One request addressed to the endpoint host of `endpoint_region` — the address form a client
/// of that endpoint uses — carrying a credential scope that names `signed_for`.
///
/// The two Regions are given separately, because the refusal this suite is about is exactly
/// the case in which they differ.
///
/// `pub(crate)`, like the harness it drives: the suite that pins what a request for a bucket
/// of ANOTHER Region earns ([`super::bucket_region_redirect`]) addresses its endpoints the same
/// way, and one helper for both keeps the two suites from drifting on what a client of one
/// Region's endpoint looks like.
pub(crate) async fn signed_in(
    emulator: &Emulator,
    endpoint_region: &str,
    signed_for: &str,
    method: &str,
    uri: &str,
    body: &[u8],
) -> Answer {
    let host = format!("s3.{endpoint_region}.amazonaws.com");
    let signed_at = SystemTime::now();
    let amz_date = super::signature_refusal_wording::amz_date_at(signed_at);
    let day = &amz_date[..8];
    let scope = format!(
        "{}/{day}/{signed_for}/{SIGNING_NAME}/aws4_request",
        emulator.access_key_id
    );
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={scope}, SignedHeaders=host, Signature=not-verified"
    );
    emulator
        .fetch(
            &host,
            method,
            &format!("https://{host}{uri}"),
            &[("authorization".to_string(), authorization)],
            body,
        )
        .await
}

/// The same request with its credential scope carried in the QUERY — the presentation of a
/// presigned URL, which its holder cannot re-sign — rather than in an `Authorization` header.
async fn presigned_in(
    emulator: &Emulator,
    endpoint_region: &str,
    signed_for: &str,
    method: &str,
    uri: &str,
) -> Answer {
    let host = format!("s3.{endpoint_region}.amazonaws.com");
    let amz_date = super::signature_refusal_wording::amz_date_at(SystemTime::now());
    let day = &amz_date[..8];
    let credential = format!(
        "{}%2F{day}%2F{signed_for}%2F{SIGNING_NAME}%2Faws4_request",
        emulator.access_key_id
    );
    let query = format!(
        "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential={credential}&X-Amz-Date={amz_date}\
         &X-Amz-Expires=900&X-Amz-SignedHeaders=host&X-Amz-Signature=not-verified"
    );
    let separator = match uri.contains('?') {
        true => '&',
        false => '?',
    };
    emulator
        .fetch(
            &host,
            method,
            &format!("https://{host}{uri}{separator}{query}"),
            &[],
            b"",
        )
        .await
}

/// The text of the first `<name>` element of a document, when it carries one.
///
/// `pub(crate)` for the reason [`signed_in`] is: the redirect suite reads the same elements out
/// of the same error document.
pub(crate) fn element(body: &[u8], name: &str) -> Option<String> {
    let body = String::from_utf8_lossy(body).into_owned();
    body.split_once(&format!("<{name}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{name}>")))
        .map(|(text, _)| text.replace("&apos;", "'"))
}

#[tokio::test]
async fn a_request_signed_for_another_region_than_its_endpoint_is_refused_the_header() {
    // The rows differ along the Region the endpoint serves and the Region the request signed
    // for: the default Region, another one, and a third — so nothing here turns on one pair.
    let placements: [(&str, &str, &str); 3] = [
        ("the default Region's endpoint reached with another's scope", "us-east-1", "us-west-2"),
        ("another Region's endpoint reached with the default's scope", "eu-west-1", "us-east-1"),
        ("another Region's endpoint reached with a third's scope", "ap-south-1", "sa-east-1"),
    ];

    for (index, (placement, held_in, signed_for)) in placements.into_iter().enumerate() {
        let mut emulator = Emulator::new();
        let bucket = format!("scope-region-{index}");

        // Every request here presents the key pair this process published — the credential whose
        // secret it can read, which is what makes the Region in its scope a statement this
        // service judges — and the signature itself is not what any row is about, so the
        // harness does not verify one.
        emulator.enforce_signatures(false);
        let configuration = match held_in {
            "us-east-1" => Vec::new(),
            region => format!(
                "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                 <LocationConstraint>{region}</LocationConstraint></CreateBucketConfiguration>"
            )
            .into_bytes(),
        };
        let created = signed_in(
            &emulator,
            held_in,
            held_in,
            "PUT",
            &format!("/{bucket}"),
            &configuration,
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {placement:?}: the bucket must be created in {held_in} first, got {} with body \
             {:?}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let written = signed_in(
            &emulator,
            held_in,
            held_in,
            "PUT",
            &format!("/{bucket}/{KEY}"),
            BODY,
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {placement:?}: the object must be stored first, got {} with body {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );

        // (case, method, uri, whether the answer carries a document)
        let object = format!("/{bucket}/{KEY}");
        let calls: [(&str, &str, &str, bool); 4] = [
            ("the bucket's metadata", "HEAD", bucket.as_str(), false),
            ("the bucket's location", "GET", bucket.as_str(), true),
            ("an object read", "GET", object.as_str(), true),
            ("an object's metadata", "HEAD", object.as_str(), false),
        ];

        for (call, method, path, carries_document) in calls {
            let uri = match path.starts_with('/') {
                true => path.to_string(),
                false => format!("/{path}"),
            };
            let case = format!("{placement}: {call}");

            // Signed for the Region the endpoint serves: served, which is what makes the
            // refusal below about the SCOPE and not about the request.
            let served = signed_in(&emulator, held_in, held_in, method, &uri, b"").await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: the same request signed for {held_in} must be served, got {} with \
                 body {:?}",
                served.status,
                String::from_utf8_lossy(&served.body)
            );

            // Signed for another Region than the endpoint it reached: refused for the header,
            // with both Regions named.
            let refused = signed_in(&emulator, held_in, signed_for, method, &uri, b"").await;
            assert_eq!(
                refused.status, MALFORMED_STATUS,
                "case {case:?}: expected HTTP {MALFORMED_STATUS}, got {} with body {:?}",
                refused.status,
                String::from_utf8_lossy(&refused.body)
            );
            assert_eq!(
                refused.header(BUCKET_REGION_HEADER).as_deref(),
                Some(held_in),
                "case {case:?}: the refusal must report the bucket's own Region, got {:?}",
                refused.header(BUCKET_REGION_HEADER)
            );
            if carries_document {
                assert_eq!(
                    element(&refused.body, "Code").as_deref(),
                    Some(MALFORMED_CODE),
                    "case {case:?}: expected the {MALFORMED_CODE:?} code, got body {:?}",
                    String::from_utf8_lossy(&refused.body)
                );
                assert_eq!(
                    element(&refused.body, "Message"),
                    Some(expected_message(signed_for, held_in)),
                    "case {case:?}: expected the sentence naming both Regions, got body {:?}",
                    String::from_utf8_lossy(&refused.body)
                );
                assert_eq!(
                    element(&refused.body, "Region").as_deref(),
                    Some(held_in),
                    "case {case:?}: expected the document to name the Region expected, got body \
                     {:?}",
                    String::from_utf8_lossy(&refused.body)
                );
            }

            // The same scope carried in the QUERY instead — the presentation of a presigned
            // URL, whose holder cannot re-sign it — is served: the Region in such a URL is the
            // Region of the call that minted it rather than a choice its fetcher made.
            let presigned = presigned_in(&emulator, held_in, signed_for, method, &uri).await;
            assert_eq!(
                presigned.status, 200,
                "case {case:?}: a presigned URL of {signed_for} must still be served, got {} with \
                 body {:?}",
                presigned.status,
                String::from_utf8_lossy(&presigned.body)
            );
        }
    }
}
