// SPDX-License-Identifier: CC0-1.0

//! The REGION a request's SigV4 credential scope names, judged when the host it was addressed
//! to names no Regional endpoint of Amazon S3 at all.
//!
//! RULE: Amazon S3 serves a bucket only at the endpoint of the Region it was created in, so the
//! Region a call for that bucket had to be signed for is that bucket's own Region. Where the
//! request's host names one of S3's Regional endpoints, that host is what the credential scope
//! is held against and a bucket of another Region earns the permanent redirect
//! ([`super::bucket_region_redirect`] pins that); where the host names NO Region — the local
//! name this emulator is reached under — the request states no endpoint to be redirected away
//! from, and the one Region it states is its scope, so a scope naming another Region than the
//! addressed bucket's is refused for the AUTHORIZATION HEADER: HTTP 400
//! `AuthorizationHeaderMalformed`, a sentence naming the Region signed for and the Region
//! expected, the `<Region>` element naming the latter and the `x-amz-bucket-region` field
//! carrying it for an answer with no body. The same request scoped to the bucket's own Region is
//! served.
//!
//! Why it matters: every client of this emulator reaches it under a local name, so this is the
//! answer a cross-Region call of a real SDK earns here — and a client keying on the code decides
//! what to do next from it, where a redirect sends it round a loop it cannot leave.
//!
//! The rows differ along what the rule generalises over: the Region the bucket lives in, the
//! Region the scope names, the operation (a bucket-level metadata read, a bucket-level document
//! read, an object read, an object write), whether the answer carries a body at all, and the
//! form of the local host (a loopback address with a port, and a bare name).

use super::bucket_lifecycle::Answer;
use super::credential_scope_region_refusal::element;
use super::signature_refusal_wording::Emulator;

/// The signing name S3 verifies under.
const SIGNING_NAME: &str = "s3";

/// The code and status a request signed for another Region than the addressed bucket's earns.
const MALFORMED_CODE: &str = "AuthorizationHeaderMalformed";
/// See [`MALFORMED_CODE`].
const MALFORMED_STATUS: u16 = 400;

/// The code a request earns for an ADDRESS another Region's endpoint serves, which is the
/// answer no request here may earn: a local host names no such address.
const REDIRECT_STATUS: u16 = 301;

/// The field S3 reports a bucket's own Region in.
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// The XML namespace an Amazon S3 request payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The Region a bucket created with no location constraint is in: "buckets in Region us-east-1
/// have a LocationConstraint of null" (`GetBucketLocationOutput$LocationConstraint`).
const DEFAULT_LOCATION_REGION: &str = "us-east-1";

/// The key the staged object is stored at and the bytes it holds.
const KEY: &str = "ledgers/2027.bin";
const BODY: &[u8] = b"scope-region-without-a-regional-host";

/// The bytes a write made under the WRONG scope carries, so the read-back tells a refused write
/// that stored nothing from one that happened to store the same thing.
const REFUSED_WRITE: &[u8] = b"written-under-another-regions-scope";

/// The sentence S3 words that refusal with, spelled out here rather than taken from the
/// emulator's own constants so this suite pins AWS's wording and not the implementation's.
fn expected_message(signed_for: &str, expected: &str) -> String {
    format!(
        "The authorization header is malformed; the region '{signed_for}' is wrong; expecting \
         '{expected}'"
    )
}

/// The `CreateBucket` payload that places a bucket in `region`: the location constraint, and
/// nothing at all for the Region the unspecified constraint stands for.
fn placement(region: &str) -> Vec<u8> {
    match region == DEFAULT_LOCATION_REGION {
        true => Vec::new(),
        false => format!(
            "<CreateBucketConfiguration xmlns=\"{XMLNS}\">\
             <LocationConstraint>{region}</LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    }
}

/// One request addressed to `host` — a name that is no Regional endpoint of this service —
/// carrying a credential scope that names `signed_for`.
async fn signed_at(
    emulator: &Emulator,
    host: &str,
    signed_for: &str,
    method: &str,
    uri: &str,
    body: &[u8],
) -> Answer {
    let amz_date = super::signature_refusal_wording::amz_date_now();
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
            host,
            method,
            &format!("http://{host}{uri}"),
            &[("authorization".to_string(), authorization)],
            body,
        )
        .await
}

/// One call a row drives twice: once scoped to the bucket's own Region and once to another's.
struct Call<'a> {
    /// What the call is, named in every assertion.
    case: &'a str,
    /// The method and the path-style address it addresses the bucket by.
    method: &'a str,
    path: &'a str,
    /// The body the call carries when it is REFUSED — different from the served one for a write,
    /// so the read-back below tells the two apart (see [`REFUSED_WRITE`]).
    refused_body: &'a [u8],
    /// Whether the answer carries an error document at all: a metadata request's answer carries
    /// no body, so it states the Region in its field alone.
    carries_document: bool,
}

impl<'a> Call<'a> {
    /// A call that READS, which carries no body in either form.
    fn reading(case: &'a str, method: &'a str, path: &'a str, carries_document: bool) -> Self {
        Self {
            case,
            method,
            path,
            refused_body: b"",
            carries_document,
        }
    }
}

/// Whether `answer` is the header refusal naming both Regions, asserted in every place that
/// answer states one: the status, the code, the sentence, the document's own element and the
/// field a body-less answer carries it in.
fn assert_refused(case: &str, answer: &Answer, signed_for: &str, expected: &str, document: bool) {
    assert_ne!(
        answer.status, REDIRECT_STATUS,
        "case {case:?}: a host naming no Regional endpoint must earn no redirect, got body {:?}",
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        answer.status, MALFORMED_STATUS,
        "case {case:?}: expected HTTP {MALFORMED_STATUS}, got {} with body {:?}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        answer.header(BUCKET_REGION_HEADER).as_deref(),
        Some(expected),
        "case {case:?}: the refusal must report the bucket's own Region, got {:?}",
        answer.header(BUCKET_REGION_HEADER)
    );
    if !document {
        return;
    }
    assert_eq!(
        element(&answer.body, "Code").as_deref(),
        Some(MALFORMED_CODE),
        "case {case:?}: expected the {MALFORMED_CODE:?} code, got body {:?}",
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        element(&answer.body, "Message"),
        Some(expected_message(signed_for, expected)),
        "case {case:?}: expected the sentence naming both Regions, got body {:?}",
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        element(&answer.body, "Region").as_deref(),
        Some(expected),
        "case {case:?}: expected the document to name the Region expected, got body {:?}",
        String::from_utf8_lossy(&answer.body)
    );
}

#[tokio::test]
async fn a_scope_naming_another_region_than_the_bucket_is_refused_the_header() {
    // The rows differ along the Region the bucket lives in, the Region the scope names and the
    // form of the local host the request reached — so nothing here turns on one pair or one
    // spelling of "no Regional endpoint".
    let placements: [(&str, &str, &str, &str); 3] = [
        (
            "a bucket of the default Region, scoped to another",
            "us-east-1",
            "us-west-2",
            "127.0.0.1:9297",
        ),
        (
            "a bucket of another Region, scoped to the default",
            "eu-west-1",
            "us-east-1",
            "localhost",
        ),
        (
            "a bucket of another Region, scoped to a third",
            "ap-south-1",
            "sa-east-1",
            "127.0.0.1:9297",
        ),
    ];

    for (index, (placement_case, held_in, signed_for, host)) in
        placements.into_iter().enumerate()
    {
        let mut emulator = Emulator::new();
        let bucket = format!("local-host-scope-region-{index}");

        // Every request here presents the key pair this process published — the credential whose
        // secret it can read, which is what makes the Region in its scope a statement this
        // service judges — and the signature itself is not what any row is about, so the harness
        // does not verify one.
        emulator.enforce_signatures(false);
        let created = signed_at(
            &emulator,
            host,
            held_in,
            "PUT",
            &format!("/{bucket}"),
            &placement(held_in),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {placement_case:?}: the bucket must be created in {held_in} first, got {} with \
             body {:?}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let written = signed_at(
            &emulator,
            host,
            held_in,
            "PUT",
            &format!("/{bucket}/{KEY}"),
            BODY,
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {placement_case:?}: the object must be stored first, got {} with body {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );

        let object = format!("/{bucket}/{KEY}");
        let location = format!("/{bucket}?location");
        let calls: [Call; 5] = [
            Call::reading("the bucket's metadata", "HEAD", bucket.as_str(), false),
            Call::reading("the bucket's location", "GET", location.as_str(), true),
            Call::reading("an object read", "GET", object.as_str(), true),
            Call::reading("an object's metadata", "HEAD", object.as_str(), false),
            Call {
                case: "an object write",
                method: "PUT",
                path: object.as_str(),
                refused_body: REFUSED_WRITE,
                carries_document: true,
            },
        ];

        for call in calls {
            let uri = match call.path.starts_with('/') {
                true => call.path.to_string(),
                false => format!("/{}", call.path),
            };
            let case = format!("{placement_case}: {}", call.case);

            // Scoped to the Region the bucket is in: served, which is what makes the refusal
            // below about the SCOPE and not about the request.
            let served = signed_at(&emulator, host, held_in, call.method, &uri, BODY).await;
            assert!(
                (200..300).contains(&served.status),
                "case {case:?}: the same request scoped to {held_in} must be served, got {} with \
                 body {:?}",
                served.status,
                String::from_utf8_lossy(&served.body)
            );

            // Scoped to another Region: refused for the header, with both Regions named.
            let refused = signed_at(
                &emulator,
                host,
                signed_for,
                call.method,
                &uri,
                call.refused_body,
            )
            .await;
            assert_refused(&case, &refused, signed_for, held_in, call.carries_document);
        }

        // And the write that was refused stored NOTHING: the object holds the bytes the served
        // write put there, read back under the bucket's own Region's scope.
        let read_back = signed_at(&emulator, host, held_in, "GET", &object, b"").await;
        assert_eq!(
            read_back.body.as_ref(),
            BODY,
            "case {placement_case:?}: the object must hold what the served write stored, got {:?}",
            String::from_utf8_lossy(&read_back.body)
        );
    }
}

#[tokio::test]
async fn a_scope_naming_the_buckets_own_region_is_served_at_a_local_host() {
    // The control for the rule: what a request is held against is the Region of the BUCKET it
    // addressed, so a bucket created under each of these scopes is served under its own — and
    // the bucket of one Region is NOT reachable under another's scope at the same host.
    let regions: [&str; 4] = ["us-east-1", "us-west-2", "eu-central-1", "ap-southeast-7"];
    let host = "127.0.0.1:9297";
    let mut emulator = Emulator::new();
    emulator.enforce_signatures(false);

    for (index, region) in regions.into_iter().enumerate() {
        let bucket = format!("local-host-home-region-{index}");
        let created = signed_at(
            &emulator,
            host,
            region,
            "PUT",
            &format!("/{bucket}"),
            &placement(region),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {region:?}: the bucket must be created in {region}, got {} with body {:?}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let located = signed_at(
            &emulator,
            host,
            region,
            "GET",
            &format!("/{bucket}?location"),
            b"",
        )
        .await;
        assert_eq!(
            located.status, 200,
            "case {region:?}: its own Region's scope must serve it, got {} with body {:?}",
            located.status,
            String::from_utf8_lossy(&located.body)
        );

        // And every OTHER Region's scope earns the refusal naming this bucket's Region, at the
        // very same host — which is what makes the answer about the bucket and not the address.
        for other in regions.into_iter().filter(|other| *other != region) {
            let refused = signed_at(
                &emulator,
                host,
                other,
                "GET",
                &format!("/{bucket}?location"),
                b"",
            )
            .await;
            let case = format!("the bucket of {region} addressed under the scope of {other}");
            assert_refused(&case, &refused, other, region, true);
        }
    }
}
