// SPDX-License-Identifier: CC0-1.0

//! A part write resolves the UPLOAD it addresses before it judges what the request declared
//! about its own payload.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object and multipart suites in this crate own), so what is pinned is the
//! wire behaviour a client sees: the status, the `<Code>` and `<Message>` of the refusal and
//! the members its document carries.
//!
//! The rule under test: an operation addressed to a multipart upload resolves that address —
//! the bucket, the `uploadId` and the key together, which is how every multipart operation of
//! this service addresses one — before it checks the integrity values the request declared
//! over its payload, so an address that names no upload in progress is refused `NoSuchUpload`
//! (404, with the `<UploadId>` the request addressed) whatever those values say about the
//! bytes. The two refusals are different repair paths: a caller told its digest is wrong
//! recomputes the digest and sends the part again, where a caller whose upload has been
//! aborted or completed has to start a new upload.
//!
//! The rows differ along what the rule generalises over: HOW the address misses an upload (an
//! id nothing minted, an id named under another key, an upload already aborted) and WHAT the
//! request declares about its payload beside it (a `Content-MD5` that is no digest at all, one
//! that is a digest of other bytes, and a checksum member that is a digest of other bytes) —
//! each of which, on an upload the store DOES hold, earns its own refusal, which the last rows
//! pin so the order is what is asserted and not merely the 404.

use ::md5::Digest as _;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::multipart_upload_completion::initiate;
use super::object_and_tagging_roundtrip::{bucket, text};

/// The code and sentence S3 answers an upload id that names no upload in progress with, on a
/// general purpose bucket — fixed text for the class, with nothing of the request in it.
const NO_SUCH_UPLOAD: &str = "NoSuchUpload";
/// See [`NO_SUCH_UPLOAD`].
const NO_SUCH_UPLOAD_MESSAGE: &str = "The specified upload does not exist. The upload ID may \
                                      be invalid, or the upload may have been aborted or \
                                      completed.";

/// The codes the integrity values a part declares earn when the upload DOES exist: a
/// `Content-MD5` that is no digest at all, and a digest that does not describe the bytes.
const INVALID_DIGEST: &str = "InvalidDigest";
/// See [`INVALID_DIGEST`].
const BAD_DIGEST: &str = "BadDigest";

/// The bytes every part in this suite carries.
const BODY: &[u8] = b"the bytes of one part";

/// What a row declares about its payload beside the address it sends: the case, the
/// `Content-MD5` it states (when any), the checksum member it states (when any), and the code
/// that declaration earns on an upload the store really holds.
struct Declared {
    case: &'static str,
    content_md5: Option<String>,
    checksum_crc32: Option<&'static str>,
    code: &'static str,
}

/// The declarations the rows are driven over: a value that is no digest, a well-formed digest
/// of other bytes, and a checksum of other bytes under an algorithm S3 computes.
fn declarations() -> Vec<Declared> {
    let other = ::aws_smithy_types::base64::encode(::md5::Md5::digest(b"other bytes").as_slice());
    vec![
        Declared {
            case: "a Content-MD5 that is no digest at all",
            content_md5: Some("not a digest!".to_string()),
            checksum_crc32: None,
            code: INVALID_DIGEST,
        },
        Declared {
            case: "a Content-MD5 that is the digest of other bytes",
            content_md5: Some(other),
            checksum_crc32: None,
            code: BAD_DIGEST,
        },
        Declared {
            case: "a CRC32 checksum of other bytes",
            content_md5: None,
            // The Base64 CRC32 of bytes this part does not carry.
            checksum_crc32: Some("AAAAAA=="),
            code: BAD_DIGEST,
        },
    ]
}

/// `PUT /<bucket>/<key>?partNumber=1&uploadId=<id>` carrying what `declared` states.
async fn upload_part(
    router: &smithy_server_runtime::MultiServiceRouter,
    bucket: &str,
    key: &str,
    upload_id: &str,
    declared: &Declared,
) -> Answer {
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(value) = declared.content_md5.as_deref() {
        headers.push(("content-md5", value));
    }
    if let Some(value) = declared.checksum_crc32 {
        headers.push(("x-amz-checksum-crc32", value));
    }
    send_bytes(
        router,
        "PUT",
        &format!("/{bucket}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
        &headers,
        BODY,
    )
    .await
}

#[tokio::test]
async fn a_part_write_answers_for_the_upload_it_addresses_before_its_declared_digest() {
    let router = router();
    let name = "part-address-order";
    bucket(&router, name).await;
    let key = "parts/subject.bin";
    let held = initiate(&router, name, key).await;
    // A second upload, aborted, so one row addresses an id this store really minted and then
    // took away — the same condition as an id it never minted, reached the other way.
    let aborted = initiate(&router, name, "parts/aborted.bin").await;
    let gone = send(
        &router,
        "DELETE",
        &format!("/{name}/parts/aborted.bin?uploadId={aborted}"),
        &[],
        "",
    )
    .await;
    assert_eq!(
        gone.status, 204,
        "the aborted upload must be taken away first, got {} with body {:?}",
        gone.status,
        text(&gone)
    );

    // (case, the key the part is addressed under, the upload id it names)
    let addresses: Vec<(&str, &str, String)> = vec![
        (
            "an upload id nothing minted",
            key,
            "this-id-was-never-minted".to_string(),
        ),
        (
            "an upload id minted under another key",
            "parts/another.bin",
            held.clone(),
        ),
        (
            "an upload id this store took away",
            "parts/aborted.bin",
            aborted.clone(),
        ),
    ];

    for (address_case, addressed_key, upload_id) in &addresses {
        for declared in declarations() {
            let case = format!("{address_case} with {}", declared.case);
            let answer = upload_part(&router, name, addressed_key, upload_id, &declared).await;
            assert_eq!(
                answer.status, 404,
                "case {case:?}: an address that names no upload is answered first, expected \
                 HTTP 404, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            assert_eq!(
                answer.error_code(),
                NO_SUCH_UPLOAD,
                "case {case:?}: expected the {NO_SUCH_UPLOAD} code, got {:?} with body {:?}",
                answer.error_code(),
                text(&answer)
            );
            assert_eq!(
                answer.error_message(),
                NO_SUCH_UPLOAD_MESSAGE,
                "case {case:?}: expected the published sentence, got {:?}",
                answer.error_message()
            );
            assert_eq!(
                answer.element("UploadId").as_deref(),
                Some(upload_id.as_str()),
                "case {case:?}: the document names the upload the request addressed, got {:?}",
                answer.element("UploadId")
            );
        }
    }

    // And a bucket this emulator does not hold is answered for the BUCKET, before the same
    // declarations say anything.
    for declared in declarations() {
        let case = format!("a bucket this emulator does not hold with {}", declared.case);
        let answer = upload_part(&router, "part-address-order-absent", key, &held, &declared).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (404, "NoSuchBucket".to_string()),
            "case {case:?}: expected 404 NoSuchBucket, got {} / {:?} with body {:?}",
            answer.status,
            answer.error_code(),
            text(&answer)
        );
    }

    // The ORDER is what the rows above assert, so each declaration earns its own refusal on
    // the upload the store really holds — and the part is not recorded by either.
    for declared in declarations() {
        let case = format!("the upload this store holds with {}", declared.case);
        let answer = upload_part(&router, name, key, &held, &declared).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            declared.code,
            "case {case:?}: expected the {:?} code, got {:?} with body {:?}",
            declared.code,
            answer.error_code(),
            text(&answer)
        );
    }
    let listed = send(
        &router,
        "GET",
        &format!("/{name}/{key}?uploadId={held}&x-id=ListParts"),
        &[],
        "",
    )
    .await;
    assert_eq!(
        listed.elements("PartNumber"),
        Vec::<String>::new(),
        "no refused part may have been recorded, got {:?}",
        text(&listed)
    );

    // And the part the store DOES accept is recorded, so the refusals above were about the
    // address and the digest rather than about the write itself.
    let served = upload_part(
        &router,
        name,
        key,
        &held,
        &Declared {
            case: "a digest that describes the bytes",
            content_md5: Some(::aws_smithy_types::base64::encode(
                ::md5::Md5::digest(BODY).as_slice(),
            )),
            checksum_crc32: None,
            code: "",
        },
    )
    .await;
    assert_eq!(
        served.status, 200,
        "a part whose digest describes its bytes is recorded, got {} with body {:?}",
        served.status,
        text(&served)
    );
}
