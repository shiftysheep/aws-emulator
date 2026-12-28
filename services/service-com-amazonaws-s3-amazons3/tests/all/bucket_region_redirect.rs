// SPDX-License-Identifier: CC0-1.0

//! The Region a bucket is in, judged against the Region of the endpoint a request for it
//! reached.
//!
//! RULE: a bucket is created in one Region (`CreateBucketConfiguration$LocationConstraint`) and
//! "the AWS Region where the bucket resides" is what `GetBucketLocation` reports — Amazon S3
//! serves that bucket through the endpoint of that Region and through no other one. So a
//! request addressing it at ANY other Region's endpoint is not served there at all, whatever it
//! asks for and whatever it stores: the answer is the permanent redirect, HTTP 301
//! `PermanentRedirect`, whose sentence, whose `<Region>` element and whose
//! `x-amz-bucket-region` field all name the Region the bucket IS in, so the caller can retry
//! the call there. The same request made at the bucket's own Region's endpoint is served.
//!
//! That is a statement about the ADDRESS the request reached and not about its authorization
//! header: a request that reaches the bucket's own Region's endpoint signed for another Region
//! is refused `AuthorizationHeaderMalformed` instead, which
//! [`super::credential_scope_region_refusal`] pins.
//!
//! Why it matters: a client keying on the code decides what to do next from it — a redirect
//! says "retry in the bucket's Region", a malformed header says "re-sign for this endpoint" —
//! and every AWS SDK's own cross-Region handling reads the Region out of this answer.
//!
//! The rows differ along what the rule generalises over: the Region the bucket lives in, the
//! Region whose endpoint the request reaches, the operation (a bucket-level metadata read, a
//! bucket-level document read, an object read, an object write), and whether the answer carries
//! a body at all.

use super::bucket_lifecycle::Answer;
use super::credential_scope_region_refusal::{element, signed_in};
use super::signature_refusal_wording::Emulator;

/// The code and status a request for a bucket another Region's endpoint serves earns.
const REDIRECT_CODE: &str = "PermanentRedirect";
/// See [`REDIRECT_CODE`].
const REDIRECT_STATUS: u16 = 301;

/// The field S3 reports a bucket's own Region in.
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// The key the staged object is stored at, and the bytes it holds.
const KEY: &str = "ledgers/2026.bin";
const BODY: &[u8] = b"bucket-region-redirect-subject";

/// The bytes the SERVED write of a row stores, and the different bytes the write made at the
/// WRONG endpoint carries — so the read-back below tells a redirected write that stored
/// nothing from one that happened to store the same thing.
const OVERWRITE: &[u8] = b"written-at-the-buckets-own-endpoint";
/// See [`OVERWRITE`].
const REDIRECTED_WRITE: &[u8] = b"written-through-the-wrong-endpoint";

/// The XML namespace an Amazon S3 request payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The Region a bucket created with no location constraint is in: "buckets in Region us-east-1
/// have a LocationConstraint of null" (`GetBucketLocationOutput$LocationConstraint`).
const DEFAULT_LOCATION_REGION: &str = "us-east-1";

/// The sentence Amazon S3 answers that redirect with: fixed text around the Region the bucket
/// resides in, spelled out here rather than taken from the emulator's own constants so this
/// suite pins AWS's wording and not the implementation's.
fn redirect_sentence(bucket_region: &str) -> String {
    format!(
        "The bucket is in this region: {bucket_region}. Please use this region to retry the \
         request"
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

/// The text of the bucket's own `<LocationConstraint>` element, whatever attributes that
/// element carries — the empty text for a bucket of the Region whose constraint is null, and
/// for an answer carrying no such element at all.
fn location_constraint(body: &[u8]) -> String {
    let body = String::from_utf8_lossy(body).into_owned();
    body.split_once("<LocationConstraint")
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(_, rest)| rest.split_once("</LocationConstraint>"))
        .map(|(text, _)| text.to_string())
        .unwrap_or_default()
}

/// One call a row drives twice: once at the endpoint of the Region its bucket is in, and once
/// at another Region's.
struct Call<'a> {
    /// What the call is, named in every assertion.
    case: &'a str,
    /// The method and the path-style address it addresses the bucket by.
    method: &'a str,
    path: &'a str,
    /// The body the call made at the bucket's own endpoint carries.
    served_body: &'a [u8],
    /// The body the call made at the WRONG endpoint carries — different from the served one for
    /// a write, so the read-back tells the two apart (see [`OVERWRITE`]).
    redirected_body: &'a [u8],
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
            served_body: b"",
            redirected_body: b"",
            carries_document,
        }
    }
}

/// Whether the answer `answer` is the redirect naming `bucket_region`, asserted in every place
/// that answer states the Region: the status, the code, the sentence, the document's own
/// element and the field a body-less answer carries it in.
fn assert_redirected(case: &str, answer: &Answer, bucket_region: &str, carries_document: bool) {
    assert_eq!(
        answer.status, REDIRECT_STATUS,
        "case {case:?}: expected HTTP {REDIRECT_STATUS}, got {} with body {:?}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        answer.header(BUCKET_REGION_HEADER).as_deref(),
        Some(bucket_region),
        "case {case:?}: the redirect must report the bucket's own Region, got {:?}",
        answer.header(BUCKET_REGION_HEADER)
    );
    if !carries_document {
        return;
    }
    assert_eq!(
        element(&answer.body, "Code").as_deref(),
        Some(REDIRECT_CODE),
        "case {case:?}: expected the {REDIRECT_CODE:?} code, got body {:?}",
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        element(&answer.body, "Message"),
        Some(redirect_sentence(bucket_region)),
        "case {case:?}: expected the sentence naming the bucket's Region, got body {:?}",
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        element(&answer.body, "Region").as_deref(),
        Some(bucket_region),
        "case {case:?}: expected the document to name the bucket's Region, got body {:?}",
        String::from_utf8_lossy(&answer.body)
    );
}

#[tokio::test]
async fn a_request_for_a_bucket_of_another_region_is_redirected_to_that_region() {
    // The rows differ along the Region the bucket lives in and the Region whose endpoint the
    // request reaches: the default Region, another one, and a third — so nothing here turns on
    // one pair.
    let placements: [(&str, &str, &str); 3] = [
        ("a bucket of the default Region addressed at another's endpoint", "us-east-1", "us-west-2"),
        ("a bucket of another Region addressed at the default's endpoint", "eu-west-1", "us-east-1"),
        ("a bucket of another Region addressed at a third's endpoint", "ap-south-1", "sa-east-1"),
    ];

    for (index, (placement_case, held_in, reached)) in placements.into_iter().enumerate() {
        let mut emulator = Emulator::new();
        let bucket = format!("bucket-region-redirect-{index}");

        // Every request here presents the key pair this process published, and the signature
        // itself is not what any row is about, so the harness does not verify one.
        emulator.enforce_signatures(false);
        let created = signed_in(
            &emulator,
            held_in,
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
            "case {placement_case:?}: the object must be stored first, got {} with body {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );

        // The calls each row drives, at the bucket's own endpoint and then at another
        // Region's.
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
                served_body: OVERWRITE,
                redirected_body: REDIRECTED_WRITE,
                carries_document: true,
            },
        ];

        for call in calls {
            let path = call.path;
            let uri = match path.starts_with('/') {
                true => path.to_string(),
                false => format!("/{path}"),
            };
            let case = format!("{placement_case}: {}", call.case);

            // Made at the endpoint of the Region the bucket is in: served, which is what makes
            // the redirect below about WHERE the call was made.
            let served = signed_in(
                &emulator,
                held_in,
                held_in,
                call.method,
                &uri,
                call.served_body,
            )
            .await;
            assert!(
                (200..300).contains(&served.status),
                "case {case:?}: the same request made at {held_in} must be served, got {} with \
                 body {:?}",
                served.status,
                String::from_utf8_lossy(&served.body)
            );

            // Made at another Region's endpoint: redirected to the Region the bucket is in.
            let redirected = signed_in(
                &emulator,
                reached,
                reached,
                call.method,
                &uri,
                call.redirected_body,
            )
            .await;
            assert_redirected(&case, &redirected, held_in, call.carries_document);
        }

        // And the write that was redirected stored NOTHING: the object holds the bytes the
        // served write put there, read back at the bucket's own endpoint.
        let read_back = signed_in(&emulator, held_in, held_in, "GET", &object, b"").await;
        assert_eq!(
            read_back.body.as_ref(),
            OVERWRITE,
            "case {placement_case:?}: the object must hold what the write at its own endpoint \
             stored, got {:?}",
            String::from_utf8_lossy(&read_back.body)
        );

        // And the write that was redirected stored nothing: the object still holds the bytes
        // the served write put there, read back at the bucket's own endpoint. (The served
        // control of the write row stored `OVERWRITE`, so what the redirect must not have done
        // is store it a second time — the read below shows the bucket's own endpoint is the
        // only address that ever wrote to it.)
        let read_back = signed_in(&emulator, held_in, held_in, "GET", &object, b"").await;
        assert_eq!(
            read_back.body.as_ref(),
            OVERWRITE,
            "case {placement_case:?}: the object must hold what the served write stored, got {:?}",
            String::from_utf8_lossy(&read_back.body)
        );
    }
}

#[tokio::test]
async fn a_bucket_no_endpoint_of_another_region_holds_is_served_wherever_it_is_addressed() {
    // The control for the rule: a request earns the redirect for the Region of the BUCKET it
    // addressed, so a bucket created at each of these endpoints is served at its own.
    let regions: [&str; 4] = ["us-east-1", "us-west-2", "eu-central-1", "ap-southeast-7"];
    let mut emulator = Emulator::new();
    emulator.enforce_signatures(false);

    for (index, region) in regions.into_iter().enumerate() {
        let bucket = format!("home-region-bucket-{index}");
        let created = signed_in(
            &emulator,
            region,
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
        let located = signed_in(
            &emulator,
            region,
            region,
            "GET",
            &format!("/{bucket}?location"),
            b"",
        )
        .await;
        assert_eq!(
            located.status, 200,
            "case {region:?}: the bucket's own endpoint must serve it, got {} with body {:?}",
            located.status,
            String::from_utf8_lossy(&located.body)
        );
        // And what it reports is the Region it was created in, which is the Region every
        // redirect above names.
        let reported = location_constraint(&located.body);
        let expected = match region == DEFAULT_LOCATION_REGION {
            // "Buckets in Region us-east-1 have a LocationConstraint of null."
            true => String::new(),
            false => region.to_string(),
        };
        assert_eq!(
            reported, expected,
            "case {region:?}: expected the location constraint {expected:?}, got {reported:?}"
        );
    }
}
