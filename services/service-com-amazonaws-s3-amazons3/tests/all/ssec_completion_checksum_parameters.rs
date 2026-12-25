// SPDX-License-Identifier: CC0-1.0

//! The SSE-C parameters a COMPLETION needs, and the part-scoped read of the object it
//! assembles.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object and SSE-C suites in this crate own), so what is pinned is the wire
//! behaviour a client sees: the status, the `<Code>` and `<Message>` of each refusal, and the
//! headers a served read carries.
//!
//! The rules under test:
//!
//! 1. "This parameter is required only when the object was created using a checksum algorithm
//!    or if your bucket policy requires the use of SSE-C"
//!    (`CompleteMultipartUploadRequest$SSECustomerAlgorithm`) — the word is ONLY, so a
//!    completion that needs no checksum of any part needs nothing of the caller's key: the
//!    parts it assembles are already stored, and a completion presenting NO parameters is
//!    carried out. A completion that DOES need them — of an upload initiated under a checksum
//!    algorithm, or one whose parts list states a part's own digest, the checksums being of
//!    bytes sealed under that key — and presents none is refused as a request S3 cannot carry
//!    out: 400 `InvalidRequest` with the sentence that states that reason.
//! 2. Parameters a completion DOES present are the upload's own or the request cannot be
//!    carried out: another key earns that same 400 `InvalidRequest` sentence, whether or not
//!    this completion needs a checksum of any part — never the 403 `AccessDenied` a READ of the
//!    assembled object earns, which is about serving the object's bytes to a caller and not
//!    about the parameters of an assembly.
//! 3. A refused completion assembles nothing: the upload stays in progress, so the completion
//!    that does carry the right parameters is served afterwards.
//! 4. The object such a completion assembles is readable by PART: `GET` with `partNumber`
//!    answers 206 with `Content-Range` over that part's bytes, `x-amz-mp-parts-count` and the
//!    SSE-C echo headers — the algorithm and the digest of the key, never the key.
//!
//! The rows differ along what the rules generalise over: whether the upload was created under a
//! checksum algorithm (and which), whether the PART carries a digest of its own where the upload
//! named no algorithm, and which SSE-C parameters the completion presents (none, the upload's
//! own, another key).

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{get_object, text};
use super::object_customer_key_encryption::{
    borrowed, bucket_permitting_customer_keys, customer_key, key_digest, presenting, KEY_MD5_HEADER,
};

/// The one algorithm S3 serves a customer-provided key under.
const ALGORITHM: &str = "AES256";

/// The code the refusals below carry: each is a request S3 cannot carry out.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The code S3 answers a digest that does not describe the bytes it was stated for
/// ("BadDigest", Amazon S3 "Error responses").
const BAD_DIGEST: &str = "BadDigest";

/// The sentence S3 answers a completion whose SSE-C parameters are not the upload's own —
/// fixed text, naming no value of the request.
const PARAMETERS_REQUIRED_MESSAGE: &str =
    "The object was stored using a form of Server Side Encryption. Correct SSE-C request \
     parameters are required for this request when specifying checksums for each part.";

/// The bytes the single part of each upload carries — short, so the part-scoped read's
/// `Content-Range` is easy to state.
const BODY: &[u8] = b"abcd";

/// The `CompletedPart` member and the response header the `ChecksumAlgorithm` value
/// `algorithm` travels in: `Checksum` followed by the algorithm
/// (`smithy_query(query="shape",shape="CompletedPart")`), and `x-amz-checksum-` followed by its
/// lower-case spelling (`UploadPartOutput`'s own `Checksum*` members).
fn checksum_member_and_header(algorithm: &str) -> (String, String) {
    (
        format!("Checksum{algorithm}"),
        format!("x-amz-checksum-{}", algorithm.to_ascii_lowercase()),
    )
}

/// `POST /<bucket>/<key>?uploads` carrying `headers` — `CreateMultipartUpload`.
async fn initiate(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> String {
    let initiated = send_bytes(
        router,
        "POST",
        &format!("/{bucket}/{key}?uploads"),
        headers,
        b"",
    )
    .await;
    assert_eq!(
        initiated.status,
        200,
        "an initiation must answer HTTP 200, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId")
}

/// `POST /<bucket>/<key>?uploadId=<id>` carrying `headers` and the parts list `payload`.
async fn complete(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    upload_id: &str,
    headers: &[(&str, &str)],
    payload: &str,
) -> Answer {
    send(
        router,
        "POST",
        &format!("/{bucket}/{key}?uploadId={upload_id}"),
        headers,
        payload,
    )
    .await
}

/// One row: how the upload's parts come to carry a checksum (or not), whether the parts list
/// restates that digest, and what a completion presenting NO parameters is answered.
struct Row {
    case: &'static str,
    key: &'static str,
    /// The checksum algorithm the INITIATION names, when any.
    checksum_algorithm: Option<&'static str>,
    /// Whether the parts list restates the digest the part carries.
    restates_part_digest: bool,
    /// The code and sentence a completion presenting NO parameters earns, or `None` when such a
    /// completion is carried out.
    no_key: Option<(&'static str, &'static str)>,
}

/// The uploads the rules are asserted over: created under each of two checksum algorithms —
/// with the parts list restating the part's digest and without — and under none at all.
const ROWS: &[Row] = &[
    Row {
        case: "an upload created under CRC32, its digest restated",
        key: "ssec/crc32.bin",
        checksum_algorithm: Some("CRC32"),
        restates_part_digest: true,
        no_key: Some((INVALID_REQUEST, PARAMETERS_REQUIRED_MESSAGE)),
    },
    Row {
        case: "an upload created under SHA256, its digest restated",
        key: "ssec/sha256.bin",
        checksum_algorithm: Some("SHA256"),
        restates_part_digest: true,
        no_key: Some((INVALID_REQUEST, PARAMETERS_REQUIRED_MESSAGE)),
    },
    Row {
        case: "an upload created under CRC32C, its digest left out of the list",
        key: "ssec/crc32c.bin",
        checksum_algorithm: Some("CRC32C"),
        restates_part_digest: false,
        no_key: Some((INVALID_REQUEST, PARAMETERS_REQUIRED_MESSAGE)),
    },
    Row {
        case: "an upload created under no checksum algorithm",
        key: "ssec/plain.bin",
        checksum_algorithm: None,
        restates_part_digest: false,
        no_key: None,
    },
];

#[tokio::test]
async fn a_completion_needs_the_key_its_parts_were_sealed_under_only_for_their_checksums() {
    let router = router();
    let bucket = "ssec-completion-parameters";
    bucket_permitting_customer_keys(&router, bucket).await;
    let key = customer_key(41);
    let digest = key_digest(&key);
    let presented = presenting(&key);
    let other = presenting(&customer_key(42));

    for row in ROWS {
        let mut initiation = borrowed(&presented);
        if let Some(algorithm) = row.checksum_algorithm {
            initiation.push(("x-amz-checksum-algorithm", algorithm));
        }
        let upload_id = initiate(&router, bucket, row.key, &initiation).await;

        let part = send_bytes(
            &router,
            "PUT",
            &format!("/{bucket}/{}?partNumber=1&uploadId={upload_id}", row.key),
            &borrowed(&presented),
            BODY,
        )
        .await;
        assert_eq!(
            part.status,
            200,
            "case {:?}: the part must be written under the upload's key, got {} with body {:?}",
            row.case,
            part.status,
            text(&part)
        );
        let etag = part
            .header("etag")
            .expect("a part upload must report an ETag header");
        // The digest of the part, as the list restates it, for an upload created under a
        // checksum algorithm: "for each part in the list, you must provide the PartNumber value
        // and the ETag value", and the digest beside them for an upload whose object checksum is
        // composed of its parts'.
        let digest_element = row
            .checksum_algorithm
            .and_then(|algorithm| {
                let (member, header) = checksum_member_and_header(algorithm);
                part.header(&header)
                    .map(|value| format!("<{member}>{value}</{member}>"))
            })
            .unwrap_or_default();
        assert_eq!(
            digest_element.is_empty(),
            row.checksum_algorithm.is_none(),
            "case {:?}: the part carries a digest exactly when the upload named an algorithm, got \
             {digest_element:?}",
            row.case
        );
        let list = |stated: &str| {
            format!(
                "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
                 {stated}</Part></CompleteMultipartUpload>"
            )
        };
        // What the refusals below are probed with: the digest restated or left out, as this row
        // says. The completion that is SERVED always restates it, because a composed upload
        // "must include the checksum for each part" — a requirement about the list, judged well
        // after the parameters these rules are about.
        let payload = match row.restates_part_digest {
            true => list(&digest_element),
            false => list(""),
        };
        let full_payload = list(&digest_element);

        // RULE 2: parameters that are not the upload's own are refused, whatever this completion
        // needs them for — and RULE 3, nothing is assembled.
        let refused = complete(
            &router,
            bucket,
            row.key,
            &upload_id,
            &borrowed(&other),
            &payload,
        )
        .await;
        let case = format!("{}, presenting another key", row.case);
        assert_eq!(
            refused.error_code(),
            INVALID_REQUEST,
            "case {case:?}: expected the {INVALID_REQUEST:?} code, got {:?} with status {} and \
             body {:?}",
            refused.error_code(),
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            PARAMETERS_REQUIRED_MESSAGE,
            "case {case:?}: expected the sentence {PARAMETERS_REQUIRED_MESSAGE:?}, got {:?}",
            refused.error_message()
        );
        let read = get_object(&router, bucket, row.key, "", &borrowed(&presented)).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: a refused completion assembles nothing, got {} with body {:?}",
            read.status,
            text(&read)
        );

        // RULE 1: what a completion presenting NO parameters is answered — refused where the
        // parts' checksums need the key, and carried out where no checksum of any part is in
        // play.
        let keyless = complete(&router, bucket, row.key, &upload_id, &[], &payload).await;
        let case = format!("{}, presenting no parameters", row.case);
        match row.no_key {
            Some((code, message)) => {
                assert_eq!(
                    keyless.error_code(),
                    code,
                    "case {case:?}: expected the {code:?} code, got {:?} with status {} and body \
                     {:?}",
                    keyless.error_code(),
                    keyless.status,
                    text(&keyless)
                );
                assert_eq!(
                    keyless.error_message(),
                    message,
                    "case {case:?}: expected the sentence {message:?}, got {:?}",
                    keyless.error_message()
                );
                // RULE 3 again: still nothing assembled, and the upload is still in progress, so
                // the completion presenting its own key is served.
                let read = get_object(&router, bucket, row.key, "", &borrowed(&presented)).await;
                assert_eq!(
                    read.status,
                    404,
                    "case {case:?}: a refused completion assembles nothing, got {} with body {:?}",
                    read.status,
                    text(&read)
                );
                let completed = complete(
                    &router,
                    bucket,
                    row.key,
                    &upload_id,
                    &borrowed(&presented),
                    &full_payload,
                )
                .await;
                assert_eq!(
                    completed.status,
                    200,
                    "case {:?}: the completion presenting the upload's own key is served, got {} \
                     with body {:?}",
                    row.case,
                    completed.status,
                    text(&completed)
                );
            }
            None => assert_eq!(
                keyless.status,
                200,
                "case {case:?}: a completion that needs no checksum of any part is carried out \
                 without the key, got {} with body {:?}",
                keyless.status,
                text(&keyless)
            ),
        }

        // RULE 4: the object it assembled reads back by part, under the key the parts were
        // sealed with however the completion presented it.
        let served = get_object(
            &router,
            bucket,
            row.key,
            "?partNumber=1",
            &borrowed(&presented),
        )
        .await;
        assert_eq!(
            served.status,
            206,
            "case {:?}: a part-scoped read of the assembled object is partial content, got {} \
             with body {:?}",
            row.case,
            served.status,
            text(&served)
        );
        assert_eq!(
            served.body.as_ref(),
            BODY,
            "case {:?}: the part-scoped read serves that part's bytes, got {:?}",
            row.case,
            text(&served)
        );
        assert_eq!(
            (
                served.header("content-range").as_deref(),
                served.header("x-amz-mp-parts-count").as_deref(),
                served.header("accept-ranges").as_deref(),
            ),
            (
                Some(format!("bytes 0-{}/{}", BODY.len() - 1, BODY.len()).as_str()),
                Some("1"),
                Some("bytes"),
            ),
            "case {:?}: the read states the range of the part, how many parts the object has \
             and that it can be read by range, got {:?} / {:?} / {:?}",
            row.case,
            served.header("content-range"),
            served.header("x-amz-mp-parts-count"),
            served.header("accept-ranges")
        );
        assert_eq!(
            (
                served
                    .header("x-amz-server-side-encryption-customer-algorithm")
                    .as_deref(),
                served.header(KEY_MD5_HEADER).as_deref(),
            ),
            (Some(ALGORITHM), Some(digest.as_str())),
            "case {:?}: the read echoes the algorithm and the digest of the key, got {:?} / \
             {:?}",
            row.case,
            served.header("x-amz-server-side-encryption-customer-algorithm"),
            served.header(KEY_MD5_HEADER)
        );
    }
}

/// RULE 1 over the LIST rather than over the upload: a parts list that states a part's digest
/// needs the key that part's bytes were sealed under even where the upload named no checksum
/// algorithm of its own — and the key is judged BEFORE that digest, so the same completion
/// presenting the upload's key is answered about the digest instead.
#[tokio::test]
async fn a_list_that_states_a_part_digest_needs_the_key_whatever_the_upload_named() {
    let router = router();
    let bucket = "ssec-completion-stated-digest";
    bucket_permitting_customer_keys(&router, bucket).await;
    let key = customer_key(44);
    let presented = presenting(&key);
    let object_key = "ssec/stated-digest.bin";

    let upload_id = initiate(&router, bucket, object_key, &borrowed(&presented)).await;
    let part = send_bytes(
        &router,
        "PUT",
        &format!("/{bucket}/{object_key}?partNumber=1&uploadId={upload_id}"),
        &borrowed(&presented),
        BODY,
    )
    .await;
    assert_eq!(
        part.status,
        200,
        "the part must be written under the upload's key, got {} with body {:?}",
        part.status,
        text(&part)
    );
    let etag = part
        .header("etag")
        .expect("a part upload must report an ETag header");
    // A well-formed CRC32 value (four Base64-encoded bytes) that is not this part's digest: the
    // list STATES a digest, which is what makes the parameters part of what the call needs,
    // whatever the value turns out to be.
    let payload = format!(
        "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
         <ChecksumCRC32>AAAAAA==</ChecksumCRC32></Part></CompleteMultipartUpload>"
    );

    let keyless = complete(&router, bucket, object_key, &upload_id, &[], &payload).await;
    assert_eq!(
        (keyless.error_code(), keyless.error_message()),
        (
            INVALID_REQUEST.to_string(),
            PARAMETERS_REQUIRED_MESSAGE.to_string()
        ),
        "case \"a list stating a digest, presenting no parameters\": expected 400 \
         {INVALID_REQUEST:?} with the SSE-C sentence, got {:?} / {:?} with status {}",
        keyless.error_code(),
        keyless.error_message(),
        keyless.status
    );

    let with_the_key = complete(
        &router,
        bucket,
        object_key,
        &upload_id,
        &borrowed(&presented),
        &payload,
    )
    .await;
    assert_eq!(
        (with_the_key.error_code(), with_the_key.error_message()),
        (
            BAD_DIGEST.to_string(),
            "The crc32 you specified for part 1 did not match what we received.".to_string()
        ),
        "case \"a list stating a digest, presenting the upload's key\": the key is judged first, \
         so what is left is the digest — expected 400 {BAD_DIGEST:?}, got {:?} / {:?} with \
         status {}",
        with_the_key.error_code(),
        with_the_key.error_message(),
        with_the_key.status
    );
}

/// RULE 1 over the RANGE a read asks for, rather than over a part number: the object a keyless
/// completion assembled is the parts' bytes, so a ranged `GET` presenting the upload's key
/// answers 206 with the span it asked for.
///
/// The rows differ along the span asked for: a prefix, a suffix, one byte in the middle, and the
/// whole object stated as a range.
#[tokio::test]
async fn an_object_assembled_without_the_key_serves_every_range_to_the_key() {
    let router = router();
    let bucket = "ssec-completion-ranges";
    bucket_permitting_customer_keys(&router, bucket).await;
    let key = customer_key(43);
    let digest = key_digest(&key);
    let presented = presenting(&key);
    let object_key = "ssec/ranged.bin";

    let upload_id = initiate(&router, bucket, object_key, &borrowed(&presented)).await;
    let part = send_bytes(
        &router,
        "PUT",
        &format!("/{bucket}/{object_key}?partNumber=1&uploadId={upload_id}"),
        &borrowed(&presented),
        BODY,
    )
    .await;
    assert_eq!(
        part.status,
        200,
        "the part must be written under the upload's key, got {} with body {:?}",
        part.status,
        text(&part)
    );
    let etag = part
        .header("etag")
        .expect("a part upload must report an ETag header");
    let completed = complete(
        &router,
        bucket,
        object_key,
        &upload_id,
        &[],
        &format!(
            "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
             </Part></CompleteMultipartUpload>"
        ),
    )
    .await;
    assert_eq!(
        completed.status,
        200,
        "a completion that needs no checksum of any part is carried out without the key, got {} \
         with body {:?}",
        completed.status,
        text(&completed)
    );

    let total = BODY.len();
    for (case, range, expected_bytes, expected_range) in [
        ("a prefix", "bytes=0-1", &BODY[0..2], "bytes 0-1/4"),
        ("a suffix", "bytes=2-", &BODY[2..], "bytes 2-3/4"),
        ("one byte", "bytes=1-1", &BODY[1..2], "bytes 1-1/4"),
        ("the whole object", "bytes=0-3", BODY, "bytes 0-3/4"),
    ] {
        let mut headers = borrowed(&presented);
        headers.push(("range", range));
        let served = get_object(&router, bucket, object_key, "", &headers).await;
        assert_eq!(
            served.status,
            206,
            "case {case:?}: a ranged read of the assembled object is partial content, got {} \
             with body {:?}",
            served.status,
            text(&served)
        );
        assert_eq!(
            served.body.as_ref(),
            expected_bytes,
            "case {case:?}: expected the bytes of {range:?} out of {total}, got {:?}",
            text(&served)
        );
        assert_eq!(
            (
                served.header("content-range").as_deref(),
                served.header("accept-ranges").as_deref(),
                served.header(KEY_MD5_HEADER).as_deref(),
            ),
            (
                Some(expected_range),
                Some("bytes"),
                Some(digest.as_str())
            ),
            "case {case:?}: expected the span, that ranges are served and the digest of the key, \
             got {:?} / {:?} / {:?}",
            served.header("content-range"),
            served.header("accept-ranges"),
            served.header(KEY_MD5_HEADER)
        );
    }
}
