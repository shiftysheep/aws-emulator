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
//!    (`CompleteMultipartUploadRequest$SSECustomerAlgorithm`) — so a completion of an upload
//!    INITIATED under a checksum algorithm needs the customer-provided key, the checksums being
//!    of the parts' own bytes, and a request whose SSE-C parameters are not the upload's own —
//!    absent, or another key — is refused as one S3 cannot carry out: 400 `InvalidRequest` with
//!    the sentence that states that reason. A completion of an upload initiated under NO
//!    checksum algorithm needs no part's checksum, so what it is told about the same
//!    parameters is what a READ of the stored object is told: another key is 403
//!    `AccessDenied` with the secret-key sentence, and no key at all is 400 `InvalidRequest`
//!    with the sentence that the object was stored under server-side encryption and the
//!    correct parameters must be provided to retrieve it.
//! 2. Either way nothing is assembled: the upload stays in progress, so the completion that
//!    DOES present the upload's key is served afterwards.
//! 3. The object such a completion assembles is readable by PART: `GET` with `partNumber`
//!    answers 206 with `Content-Range` over that part's bytes, `x-amz-mp-parts-count` and the
//!    SSE-C echo headers — the algorithm and the digest of the key, never the key.
//!
//! The rows differ along what the rules generalise over: whether the upload was created under
//! a checksum algorithm (and which), which SSE-C parameters the completion presents (none, the
//! upload's own, another key), and whether the parts list states each part's own checksum.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{get_object, text};
use super::object_customer_key_encryption::{
    borrowed, bucket_permitting_customer_keys, customer_key, key_digest, presenting, KEY_MD5_HEADER,
};

/// The one algorithm S3 serves a customer-provided key under.
const ALGORITHM: &str = "AES256";

/// The codes the refusals below carry.
const INVALID_REQUEST: &str = "InvalidRequest";
const ACCESS_DENIED: &str = "AccessDenied";

/// The sentence S3 answers a completion that needs the parameters for the checksums of its
/// parts and does not carry the upload's own — fixed text, naming no value of the request.
const PARAMETERS_REQUIRED_MESSAGE: &str =
    "The object was stored using a form of Server Side Encryption. Correct SSE-C request \
     parameters are required for this request when specifying checksums for each part.";

/// The sentence S3 answers a read of an object sealed under another customer-provided key
/// with.
const WRONG_SECRET_KEY_MESSAGE: &str =
    "Requests specifying Server Side Encryption with Customer provided keys must provide the \
     correct secret key.";

/// The sentence S3 answers a read of an object stored under a customer-provided key that
/// presents none.
const KEY_REQUIRED_MESSAGE: &str =
    "The object was stored using a form of Server Side Encryption. The correct parameters \
     must be provided to retrieve the object.";

/// The bytes the single part of each upload carries — short, so the part-scoped read's
/// `Content-Range` is easy to state.
const BODY: &[u8] = b"abcd";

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

/// One row: the checksum algorithm the upload is created under (when any), and what a
/// completion presenting ANOTHER key is refused with.
struct Row {
    case: &'static str,
    key: &'static str,
    checksum_algorithm: Option<&'static str>,
    /// The code and sentence a completion presenting NO parameters earns.
    no_key: (&'static str, &'static str),
    /// The code and sentence a completion under another key earns.
    wrong_key: (&'static str, &'static str),
}

/// The uploads the rules are asserted over: created under each of two checksum algorithms,
/// and under none at all.
const ROWS: &[Row] = &[
    Row {
        case: "an upload created under CRC32",
        key: "ssec/crc32.bin",
        checksum_algorithm: Some("CRC32"),
        no_key: (INVALID_REQUEST, PARAMETERS_REQUIRED_MESSAGE),
        wrong_key: (INVALID_REQUEST, PARAMETERS_REQUIRED_MESSAGE),
    },
    Row {
        case: "an upload created under SHA256",
        key: "ssec/sha256.bin",
        checksum_algorithm: Some("SHA256"),
        no_key: (INVALID_REQUEST, PARAMETERS_REQUIRED_MESSAGE),
        wrong_key: (INVALID_REQUEST, PARAMETERS_REQUIRED_MESSAGE),
    },
    Row {
        case: "an upload created under no checksum algorithm",
        key: "ssec/plain.bin",
        checksum_algorithm: None,
        no_key: (INVALID_REQUEST, KEY_REQUIRED_MESSAGE),
        wrong_key: (ACCESS_DENIED, WRONG_SECRET_KEY_MESSAGE),
    },
];

#[tokio::test]
async fn a_completion_that_needs_its_parts_checksums_needs_the_key_they_were_sealed_under() {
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
        // The parts list, with the part's own checksum where the upload has one: that is what
        // a client that created the upload under a checksum algorithm sends.
        let stated = row
            .checksum_algorithm
            .and_then(|algorithm| {
                let member = match algorithm {
                    "CRC32" => "ChecksumCRC32",
                    _ => "ChecksumSHA256",
                };
                let header = match algorithm {
                    "CRC32" => "x-amz-checksum-crc32",
                    _ => "x-amz-checksum-sha256",
                };
                part.header(header)
                    .map(|value| format!("<{member}>{value}</{member}>"))
            })
            .unwrap_or_default();
        let payload = format!(
            "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
             {stated}</Part></CompleteMultipartUpload>"
        );

        // RULE 1, over the parameters a completion can present: none at all, and another key.
        for (parameters_case, headers, (code, message)) in [
            ("presenting no parameters", Vec::new(), row.no_key),
            (
                "presenting another key",
                borrowed(&other),
                row.wrong_key,
            ),
        ] {
            let case = format!("{}, {parameters_case}", row.case);
            let refused =
                complete(&router, bucket, row.key, &upload_id, &headers, &payload).await;
            assert_eq!(
                refused.error_code(),
                code,
                "case {case:?}: expected the {code:?} code, got {:?} with status {} and body \
                 {:?}",
                refused.error_code(),
                refused.status,
                text(&refused)
            );
            assert_eq!(
                refused.error_message(),
                message,
                "case {case:?}: expected the sentence {message:?}, got {:?}",
                refused.error_message()
            );

            // RULE 2: nothing was assembled, so the key still holds no object.
            let read = get_object(&router, bucket, row.key, "", &borrowed(&presented)).await;
            assert_eq!(
                read.status,
                404,
                "case {case:?}: a refused completion assembles nothing, got {} with body {:?}",
                read.status,
                text(&read)
            );
        }

        // RULE 2: the upload is still in progress, so the completion presenting its own key is
        // served.
        let completed = complete(
            &router,
            bucket,
            row.key,
            &upload_id,
            &borrowed(&presented),
            &payload,
        )
        .await;
        assert_eq!(
            completed.status,
            200,
            "case {:?}: the completion presenting the upload's own key is served, got {} with \
             body {:?}",
            row.case,
            completed.status,
            text(&completed)
        );

        // RULE 3: the object it assembled reads back by part.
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
