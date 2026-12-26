// SPDX-License-Identifier: CC0-1.0

//! What a write's user-metadata is MEASURED by, where a page of an object's parts RESUMES, and
//! that a caller-keyed write may carry a precomputed checksum.
//!
//! The rules under test:
//!
//! 1. "Within the PUT request header, the user-defined metadata is limited to 2 KB in size",
//!    measured as "the sum of the number of bytes in the UTF-8 encoding of each key and value"
//!    (Amazon S3 User Guide, *Working with object metadata*) — and what that total is summed over
//!    is the metadata the write would STORE: its `x-amz-meta-` pairs and every other header whose
//!    value S3 keeps in the object's metadata, which the model names one of — "Amazon S3 stores
//!    the value of this header in the object metadata"
//!    (`PutObjectRequest$WebsiteRedirectLocation`). A write past the ceiling is refused 400
//!    `MetadataTooLarge` with the fixed sentence, an `application/xml` body carrying the `<Size>`
//!    / `<MaxSizeAllowed>` pair — the request's own total and the limit — and nothing is stored;
//!    a write at or below it is served and its metadata reads back. The rows differ along how the
//!    total is spread (one large pair, several pairs, one name repeated, the redirect alone, the
//!    redirect beside a pair) and which side of the ceiling it falls on.
//! 2. "When a list is truncated, this element specifies the last part in the list, as well as the
//!    value to use for the PartNumberMarker request parameter in a subsequent request"
//!    (`GetObjectAttributesParts$NextPartNumberMarker`) — so a page states the last part it
//!    LISTED, and a page that listed none has no such part: it states where its own BOUND
//!    stopped, which is `0` for a bound that admits a part at all and the bound ITSELF where it
//!    is negative, a bound no part can satisfy. The rows differ along the bound the read states
//!    (none, one part, none at all, below zero, further below zero) and the position it begins
//!    at.
//! 3. The three `x-amz-server-side-encryption-customer-*` headers a write supplies its own key in
//!    are compatible with a precomputed additional checksum: such a write is SERVED, and it
//!    echoes the algorithm, the key's digest, the entity tag, the checksum value it was given and
//!    the `FULL_OBJECT` checksum type that write computes — then the object reads back to the
//!    same key. The rows differ along WHICH checksum algorithm the value was computed under.
//! 4. "When you send this header, there must be a corresponding `x-amz-checksum` or
//!    `x-amz-trailer` header sent. Otherwise, Amazon S3 fails the request with the HTTP status
//!    code 400 Bad Request" (`PutObjectRequest$ChecksumAlgorithm`, the member bound to
//!    `x-amz-sdk-checksum-algorithm`) — the CORRESPONDING value being the one computed under the
//!    algorithm that header names. A write that sent another algorithm's checksum instead names
//!    an algorithm no value of it was computed under, so the value of that header is one S3
//!    cannot act on: 400 `InvalidRequest`, `Value for x-amz-sdk-checksum-algorithm header is
//!    invalid.`, and nothing is stored — where a write carrying the named algorithm's own value
//!    is served, and one carrying no value at all is refused for the MISSING value instead. The
//!    rows differ along the algorithm named, the algorithm supplied, and whether the two meet.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour a client sees.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::multipart_part_checksums::digest;
use super::multipart_upload_completion::{
    checksummed_completion_payload, complete, upload_part, NamedPart,
};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_customer_key_encryption::{
    bucket_permitting_customer_keys, customer_key, key_digest,
};

/// The published ceiling on one object's metadata, in UTF-8 bytes (Amazon S3 User Guide,
/// *Working with object metadata*).
const MAX_METADATA_BYTES: usize = 2048;

/// The prefix every user-defined metadata name begins with (same guide); the name a pair is
/// stored and measured under is the part BELOW it.
const METADATA_PREFIX: &str = "x-amz-meta-";

/// The header the website redirect location travels in, and the name S3 holds that value under
/// in the object's metadata (`PutObjectRequest$WebsiteRedirectLocation`).
const REDIRECT_HEADER: &str = "x-amz-website-redirect-location";

/// The prefix a website redirect location must begin with for S3 to store it at all (that same
/// member: "/", "http://" or "https://").
const REDIRECT_PREFIX: &str = "https://example.com/";

/// The code and the fixed sentence S3 refuses metadata past that ceiling with (Amazon S3 API
/// Reference, *Error responses*).
const METADATA_TOO_LARGE_CODE: &str = "MetadataTooLarge";
/// See [`METADATA_TOO_LARGE_CODE`].
const METADATA_TOO_LARGE_MESSAGE: &str =
    "Your metadata headers exceed the maximum allowed metadata size";

/// The media type S3 answers an error document in.
const XML_CONTENT_TYPE: &str = "application/xml";

/// The one algorithm a customer-provided key travels under ("`AES256` is the only supported
/// value", `PutObjectRequest$SSECustomerAlgorithm`).
const CUSTOMER_KEY_ALGORITHM: &str = "AES256";

/// The smallest a part of a multipart upload may be, except the last ("Part size: 5 MiB to
/// 5 GiB", Amazon S3 User Guide, *Multipart upload limits*).
const MIN_MULTIPART_PART_BYTES: usize = 5 * 1024 * 1024;

/// How many bytes one metadata entry carries toward the ceiling: its key — the name the value is
/// held under — and its value.
fn entry_bytes(key: &str, value: &str) -> usize {
    key.len() + value.len()
}

/// `count` metadata fields, each named `n<index>` and each carrying `value_bytes` bytes of value.
fn spread_pairs(count: usize, value_bytes: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|index| {
            (
                format!("{METADATA_PREFIX}n{index}"),
                "m".repeat(value_bytes),
            )
        })
        .collect()
}

/// What those fields measure against the ceiling, summed the way the published rule states: a
/// `x-amz-meta-` pair by the name below the prefix, and the redirect by the header's own name.
fn total_bytes(fields: &[(String, String)]) -> usize {
    fields
        .iter()
        .map(|(name, value)| match name.strip_prefix(METADATA_PREFIX) {
            Some(pair) => entry_bytes(pair, value),
            None => entry_bytes(name, value),
        })
        .sum()
}

/// One row of the metadata table: the case, the fields the write carries and whether the write
/// is served.
type MetadataRow<'a> = (&'a str, &'a Vec<(String, String)>, bool);

/// RULE 1: the ceiling is over the metadata the write would STORE — its `x-amz-meta-` pairs and
/// the redirect location S3 keeps in that same metadata.
#[tokio::test]
async fn the_metadata_ceiling_is_over_everything_the_write_would_store() {
    let router = router();
    let name = "metadata-ceiling-entries";
    bucket(&router, name).await;

    // One pair that fills the budget by itself, on each side of the ceiling.
    let one_past: Vec<(String, String)> = vec![(
        format!("{METADATA_PREFIX}note"),
        "m".repeat(MAX_METADATA_BYTES + 1 - entry_bytes("note", "")),
    )];
    let at_the_ceiling: Vec<(String, String)> = vec![(
        format!("{METADATA_PREFIX}note"),
        "m".repeat(MAX_METADATA_BYTES - entry_bytes("note", "")),
    )];
    // The total spread over sixteen pairs, on each side of the ceiling.
    let spread_past = spread_pairs(16, 126);
    let spread_inside = spread_pairs(16, 100);
    // One name the request repeats: each FIELD it sent is measured, where the pairs the object
    // would hold keep one value per name.
    let repeated: Vec<(String, String)> = (0..3)
        .map(|index| {
            (
                format!("{METADATA_PREFIX}note"),
                char::from(b'a' + index).to_string().repeat(700),
            )
        })
        .collect();
    // The REDIRECT alone, which carries no `x-amz-meta-` pair at all: past the ceiling and, in
    // the row after it, exactly at it.
    let redirect_past: Vec<(String, String)> = vec![(
        REDIRECT_HEADER.to_string(),
        format!(
            "{REDIRECT_PREFIX}{}",
            "r".repeat(MAX_METADATA_BYTES + 1 - entry_bytes(REDIRECT_HEADER, REDIRECT_PREFIX))
        ),
    )];
    let redirect_at_the_ceiling: Vec<(String, String)> = vec![(
        REDIRECT_HEADER.to_string(),
        format!(
            "{REDIRECT_PREFIX}{}",
            "r".repeat(MAX_METADATA_BYTES - entry_bytes(REDIRECT_HEADER, REDIRECT_PREFIX))
        ),
    )];
    // And the two kinds of entry TOGETHER: each is inside the ceiling on its own, and their sum
    // is past it.
    let redirect_with_a_pair: Vec<(String, String)> = vec![
        (
            REDIRECT_HEADER.to_string(),
            format!("{REDIRECT_PREFIX}{}", "r".repeat(1_000)),
        ),
        (format!("{METADATA_PREFIX}note"), "m".repeat(1_000)),
    ];

    let rows: Vec<MetadataRow<'_>> = vec![
        ("one pair a byte past the ceiling", &one_past, false),
        ("one pair exactly at the ceiling", &at_the_ceiling, true),
        ("the total spread over sixteen pairs", &spread_past, false),
        ("sixteen pairs inside the ceiling", &spread_inside, true),
        ("one name the request repeats three times", &repeated, false),
        ("a redirect location past the ceiling", &redirect_past, false),
        (
            "a redirect location exactly at the ceiling",
            &redirect_at_the_ceiling,
            true,
        ),
        (
            "a redirect location and a pair, each inside the ceiling",
            &redirect_with_a_pair,
            false,
        ),
    ];

    for (index, (case, fields, served)) in rows.iter().enumerate() {
        let total = total_bytes(fields);
        assert_eq!(
            *served,
            total <= MAX_METADATA_BYTES,
            "case {case:?}: the row's own total {total} must agree with what it expects"
        );
        let headers: Vec<(&str, &str)> = fields
            .iter()
            .map(|(header, value)| (header.as_str(), value.as_str()))
            .collect();
        let key = format!("written/{index}.txt");
        let answer = put_object(&router, name, &key, b"payload", &headers).await;

        if *served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a total of {total} bytes is inside the ceiling, got {} with \
                 body {:?}",
                answer.status,
                text(&answer)
            );
            let read = get_object(&router, name, &key, "", &[]).await;
            for (header, value) in fields.iter() {
                assert_eq!(
                    read.header(header).as_deref(),
                    Some(value.as_str()),
                    "case {case:?}: the stored entry {header:?} must read back, got {:?}",
                    read.header(header)
                );
            }
            continue;
        }

        assert_eq!(
            answer.status, 400,
            "case {case:?}: a total of {total} bytes is past the ceiling, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            METADATA_TOO_LARGE_CODE,
            "case {case:?}: expected the code {METADATA_TOO_LARGE_CODE}, got {:?} in body {:?}",
            answer.error_code(),
            text(&answer)
        );
        assert_eq!(
            answer.error_message(),
            METADATA_TOO_LARGE_MESSAGE,
            "case {case:?}: expected the sentence {METADATA_TOO_LARGE_MESSAGE:?}, got {:?}",
            answer.error_message()
        );
        assert_eq!(
            answer.header("content-type").as_deref(),
            Some(XML_CONTENT_TYPE),
            "case {case:?}: the refusal must be an XML document, got {:?}",
            answer.header("content-type")
        );
        assert_eq!(
            answer.element("Size").as_deref(),
            Some(total.to_string().as_str()),
            "case {case:?}: expected the request's own total {total} in <Size>, got {:?} in \
             body {:?}",
            answer.element("Size"),
            text(&answer)
        );
        assert_eq!(
            answer.element("MaxSizeAllowed").as_deref(),
            Some(MAX_METADATA_BYTES.to_string().as_str()),
            "case {case:?}: expected the ceiling {MAX_METADATA_BYTES} in <MaxSizeAllowed>, got \
             {:?} in body {:?}",
            answer.element("MaxSizeAllowed"),
            text(&answer)
        );
        let read = get_object(&router, name, &key, "", &[]).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: the refused write must store nothing, got {} with body {:?}",
            read.status,
            text(&read)
        );
    }
}

/// One row of the part-page table: the case, the pagination headers the read states, and the
/// `PartNumberMarker`, `NextPartNumberMarker` and `IsTruncated` the container must report.
type PageRow<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str, &'a str, &'a str);

/// RULE 2: a page of an object's parts states the last part it listed, and a page that listed
/// none states where its own bound stopped.
#[tokio::test]
async fn a_part_page_that_lists_no_part_states_where_its_bound_stopped() {
    let router = router();
    let name = "object-part-page-bounds";
    bucket(&router, name).await;
    let key = "assembled/object.bin";

    // A two-part upload under a checksum algorithm, so each part carries a checksum of its own
    // and a page reports the parts themselves ("if an additional checksum … isn't applied to the
    // object specified in the request, the response doesn't return the Part element",
    // `GetObjectAttributesParts$Parts`).
    let upload_id = super::multipart_part_checksums::initiate(
        &router,
        name,
        key,
        &[("x-amz-checksum-algorithm", "SHA256")],
    )
    .await;
    let bodies: [Vec<u8>; 2] = [
        vec![b'p'; MIN_MULTIPART_PART_BYTES],
        b"the tail of it".to_vec(),
    ];
    let mut named: Vec<NamedPart> = Vec::new();
    for (index, body) in bodies.iter().enumerate() {
        let number = i32::try_from(index + 1).expect("a part number fits an integer");
        let etag = upload_part(&router, name, key, &upload_id, number, body).await;
        named.push((
            number,
            etag,
            Some((String::from("ChecksumSHA256"), digest("SHA256", body))),
        ));
    }
    let completed = complete(
        &router,
        name,
        key,
        &upload_id,
        &checksummed_completion_payload(&named),
        &[],
    )
    .await;
    assert_eq!(
        completed.status, 200,
        "the upload must complete first, got {} with body {:?}",
        completed.status,
        text(&completed)
    );

    let rows: [PageRow<'_>; 7] = [
        // A page that LISTED parts resumes after the last of them.
        ("a page carrying every part", &[], "0", "2", "false"),
        (
            "a page bounded to the first part",
            &[("x-amz-max-parts", "1")],
            "0",
            "1",
            "true",
        ),
        // And a page that listed NONE states where its bound stopped: the position a listing of
        // the collection starts from for a bound that admits a part …
        (
            "a page beginning after the last part",
            &[("x-amz-part-number-marker", "2")],
            "2",
            "0",
            "false",
        ),
        (
            "a bound of no parts at all",
            &[("x-amz-max-parts", "0")],
            "0",
            "0",
            "true",
        ),
        // … and the bound itself where it is below zero, which no part can satisfy.
        (
            "a bound below zero",
            &[("x-amz-max-parts", "-1")],
            "0",
            "-1",
            "true",
        ),
        (
            "a bound further below zero",
            &[("x-amz-max-parts", "-3")],
            "0",
            "-3",
            "true",
        ),
        (
            "a bound below zero past the last part",
            &[("x-amz-max-parts", "-1"), ("x-amz-part-number-marker", "2")],
            "2",
            "-1",
            "false",
        ),
    ];

    for (case, headers, marker, next_marker, truncated) in rows {
        let read = read_object_parts(&router, name, key, headers).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the read must be served, got {} with body {:?}",
            read.status,
            text(&read)
        );
        for (element, expected) in [
            ("PartNumberMarker", marker),
            ("NextPartNumberMarker", next_marker),
            ("IsTruncated", truncated),
        ] {
            assert_eq!(
                read.element(element).as_deref(),
                Some(expected),
                "case {case:?}: expected {element} {expected:?}, got {:?} in body {:?}",
                read.element(element),
                text(&read)
            );
        }
    }
}

/// RULE 3: a write supplying its own key may carry a precomputed checksum, and the answer echoes
/// both.
#[tokio::test]
async fn a_customer_keyed_write_carrying_a_precomputed_checksum_is_served() {
    let router = router();
    let name = "customer-key-with-checksum";
    bucket_permitting_customer_keys(&router, name).await;
    let body = b"the bytes a customer key sealed".to_vec();

    // The rows differ along the algorithm the precomputed value was computed under.
    for (index, algorithm) in ["CRC32", "CRC32C", "CRC64NVME", "SHA256"]
        .into_iter()
        .enumerate()
    {
        let case = format!("a precomputed {algorithm} checksum");
        let key_material = customer_key(u8::try_from(index + 1).expect("a small seed"));
        let key_md5 = key_digest(&key_material);
        let checksum_header = format!("x-amz-checksum-{}", algorithm.to_ascii_lowercase());
        let checksum = digest(algorithm, &body);
        let object_key = format!("sealed/{index}.bin");
        let headers: Vec<(&str, &str)> = vec![
            (
                "x-amz-server-side-encryption-customer-algorithm",
                CUSTOMER_KEY_ALGORITHM,
            ),
            (
                "x-amz-server-side-encryption-customer-key",
                key_material.as_str(),
            ),
            (
                "x-amz-server-side-encryption-customer-key-md5",
                key_md5.as_str(),
            ),
            (checksum_header.as_str(), checksum.as_str()),
        ];
        let written = put_object(&router, name, &object_key, &body, &headers).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );
        for (header, expected) in [
            (
                "x-amz-server-side-encryption-customer-algorithm",
                CUSTOMER_KEY_ALGORITHM,
            ),
            (
                "x-amz-server-side-encryption-customer-key-md5",
                key_md5.as_str(),
            ),
            (checksum_header.as_str(), checksum.as_str()),
            ("x-amz-checksum-type", "FULL_OBJECT"),
        ] {
            assert_eq!(
                written.header(header).as_deref(),
                Some(expected),
                "case {case:?}: the answer must echo {header} as {expected:?}, got {:?}",
                written.header(header)
            );
        }
        let etag = written.header("etag").unwrap_or_default();
        assert!(
            etag.starts_with('"') && etag.ends_with('"') && etag.len() > 2,
            "case {case:?}: the write must report an entity tag, got {etag:?}"
        );

        // And the object reads back to the key it was sealed with, so the write really stored it.
        let read = get_object(
            &router,
            name,
            &object_key,
            "",
            &[
                (
                    "x-amz-server-side-encryption-customer-algorithm",
                    CUSTOMER_KEY_ALGORITHM,
                ),
                (
                    "x-amz-server-side-encryption-customer-key",
                    key_material.as_str(),
                ),
                (
                    "x-amz-server-side-encryption-customer-key-md5",
                    key_md5.as_str(),
                ),
            ],
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the object must read back, got {} with body {:?}",
            read.status,
            text(&read)
        );
        assert_eq!(
            read.body.as_ref(),
            body.as_slice(),
            "case {case:?}: the bytes served must be the bytes stored"
        );
    }
}

/// One row of the algorithm-hint table: the case, the algorithm the write NAMES, the algorithm
/// it supplies a checksum under (`None` for a write that supplies none), and the code and
/// sentence it must earn (`None` for a write that is served).
type HintRow<'a> = (
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<(&'a str, &'a str)>,
);

/// The code S3 answers a request it cannot carry out as given with.
const INVALID_REQUEST_CODE: &str = "InvalidRequest";

/// The sentence S3 answers a value of the algorithm hint it cannot act on with: fixed text
/// naming the header, with no variable part.
const INVALID_HINT_MESSAGE: &str = "Value for x-amz-sdk-checksum-algorithm header is invalid.";

/// And the sentence for a write that named an algorithm and supplied no checksum at all, which
/// is the refusal the rule leaves in place.
const NO_CHECKSUM_VALUE_MESSAGE: &str =
    "x-amz-sdk-checksum-algorithm specified, but no corresponding x-amz-checksum-* or \
     x-amz-trailer headers were found.";

/// RULE 4: the checksum that corresponds to the algorithm hint is the one computed UNDER that
/// algorithm, so a write that sent another algorithm's value names a value of the header S3
/// cannot act on.
#[tokio::test]
async fn the_algorithm_hint_is_answered_by_the_checksum_of_that_algorithm() {
    let router = router();
    let name = "algorithm-hint-correspondence";
    bucket(&router, name).await;
    let body = b"the payload a write states a checksum of".to_vec();

    // The rows differ along the algorithm NAMED, the algorithm SUPPLIED, and whether the two
    // meet — including a write whose value is under a different algorithm each way round.
    let rows: [HintRow<'_>; 6] = [
        ("the named algorithm's own value", "CRC32", Some("CRC32"), None),
        (
            "another algorithm's value under the same hint",
            "SHA256",
            Some("CRC32"),
            Some((INVALID_REQUEST_CODE, INVALID_HINT_MESSAGE)),
        ),
        (
            "the two the other way round",
            "CRC32",
            Some("SHA256"),
            Some((INVALID_REQUEST_CODE, INVALID_HINT_MESSAGE)),
        ),
        (
            "a third algorithm's value",
            "CRC64NVME",
            Some("CRC32C"),
            Some((INVALID_REQUEST_CODE, INVALID_HINT_MESSAGE)),
        ),
        ("another named algorithm's own value", "SHA256", Some("SHA256"), None),
        (
            "no checksum value at all",
            "CRC32",
            None,
            Some((INVALID_REQUEST_CODE, NO_CHECKSUM_VALUE_MESSAGE)),
        ),
    ];

    for (index, (case, named, supplied, refusal)) in rows.into_iter().enumerate() {
        let key = format!("hinted/{index}.txt");
        let value = supplied.map(|algorithm| {
            (
                format!("x-amz-checksum-{}", algorithm.to_ascii_lowercase()),
                digest(algorithm, &body),
            )
        });
        let mut headers: Vec<(&str, &str)> = vec![("x-amz-sdk-checksum-algorithm", named)];
        if let Some((header, digest)) = value.as_ref() {
            headers.push((header.as_str(), digest.as_str()));
        }
        let answer = put_object(&router, name, &key, &body, &headers).await;

        let Some((code, message)) = refusal else {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: the write must be served, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            let read = get_object(&router, name, &key, "", &[]).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the object must read back, got {} with body {:?}",
                read.status,
                text(&read)
            );
            continue;
        };

        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            code,
            "case {case:?}: expected the code {code}, got {:?} in body {:?}",
            answer.error_code(),
            text(&answer)
        );
        assert_eq!(
            answer.error_message(),
            message,
            "case {case:?}: expected the sentence {message:?}, got {:?}",
            answer.error_message()
        );
        let read = get_object(&router, name, &key, "", &[]).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: the refused write must store nothing, got {} with body {:?}",
            read.status,
            text(&read)
        );
    }
}

/// `GET /<bucket>/<key>?attributes` asking for `ObjectParts` alone, with the pagination headers
/// a row states.
async fn read_object_parts(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let mut all: Vec<(&str, &str)> = vec![("x-amz-object-attributes", "ObjectParts")];
    all.extend_from_slice(headers);
    send_bytes(
        router,
        "GET",
        &format!("/{name}/{key}?attributes"),
        &all,
        b"",
    )
    .await
}
