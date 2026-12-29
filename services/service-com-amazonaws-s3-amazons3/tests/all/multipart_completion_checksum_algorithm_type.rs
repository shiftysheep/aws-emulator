// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ALGORITHM a `CompleteMultipartUpload` may state its whole-object
//! checksum under when it also states the checksum TYPE that checksum is composed as.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour (status, error code, `<Message>`, and what the bucket holds afterwards) rather than
//! any handler's internals.
//!
//! RULE: a completion that states an `x-amz-checksum-type` pairs that type with the algorithm
//! its `x-amz-checksum-*` header names, and not every pair names a checksum S3 computes — "the
//! CRC64NVME checksum is always a full object checksum"
//! (`CompleteMultipartUploadRequest$ChecksumCRC64NVME`), and a full object checksum is only
//! available for an algorithm whose parts' digests combine into the whole object's, which the
//! Amazon S3 User Guide (*Checking object integrity*) publishes for the CRC algorithms alone. A
//! pair S3 does not settle asks for a digest of a kind nothing computes, so the request is
//! refused 400 `InvalidRequest` with the sentence that names the header family —
//! `The algorithm type you specified in x-amz-checksum- header is invalid.` — and the
//! refusal comes BEFORE the parts list is matched against the upload: what the headers pair is a
//! property of the request alone, and a part refusal would send the caller to re-upload or
//! re-list parts, work that cannot fix one header.
//!
//! The rows differ along what the rule generalises over: WHICH type the completion states (each
//! of the two the enum publishes), WHICH algorithm it pairs with it (hash algorithms the model
//! publishes beside the CRC ones, including values the recorded cases do not cite), and whether
//! the pair is one S3 settles — the controls being a pair it does settle, which is judged as a
//! statement about the object's VALUE instead, and a completion that states no type at all,
//! which pairs nothing.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::multipart_part_checksums::digest;
use super::object_and_tagging_roundtrip::{bucket, text};

/// The two values `ChecksumType` publishes
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#ChecksumType")` reports `[COMPOSITE,
/// FULL_OBJECT]`).
const COMPOSITE: &str = "COMPOSITE";
/// See [`COMPOSITE`].
const FULL_OBJECT: &str = "FULL_OBJECT";

/// The code S3 answers "a parameter or header in your request isn't valid" with, at HTTP 400
/// (Amazon S3 *Error responses*, list of error codes).
const INVALID_REQUEST: &str = "InvalidRequest";

/// The sentence S3 refuses a checksum header whose algorithm type the request cannot use with:
/// FIXED text naming the header FAMILY and nothing of the suffix the request spelled. Written
/// out here from the published wording rather than read off the handler, so a wording regression
/// fails this suite.
const INVALID_ALGORITHM_TYPE_MESSAGE: &str =
    "The algorithm type you specified in x-amz-checksum- header is invalid.";

/// The bytes every upload of this suite is completed from — one part, which the published
/// minimum part size does not apply to ("There is no minimum size limit on the last part of your
/// multipart upload", Amazon S3 User Guide, *Amazon S3 multipart upload limits*).
const PART: &[u8] = b"one part, completed under a checksum type and an algorithm";

/// `POST /<bucket>/<key>?uploads` — `CreateMultipartUpload` under `algorithm`, asking for
/// `requested_type` where the row names one, and the id it minted.
async fn initiate(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    algorithm: &str,
    requested_type: Option<&str>,
) -> String {
    let mut headers: Vec<(&str, &str)> = vec![("x-amz-checksum-algorithm", algorithm)];
    if let Some(requested) = requested_type {
        headers.push(("x-amz-checksum-type", requested));
    }
    let initiated = send(router, "POST", &format!("/{name}/{key}?uploads"), &headers, "").await;
    assert_eq!(
        initiated.status,
        200,
        "the initiation of {key:?} under {algorithm} must answer HTTP 200, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    initiated
        .element("UploadId")
        .unwrap_or_else(|| panic!("the initiation of {key:?} must report an UploadId"))
}

/// `PUT /<bucket>/<key>?partNumber=1&uploadId=<id>` — `UploadPart`, answering the entity tag
/// the store recorded for [`PART`].
async fn upload_part(router: &MultiServiceRouter, name: &str, key: &str, upload_id: &str) -> String {
    let uploaded = send_bytes(
        router,
        "PUT",
        &format!("/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        PART,
    )
    .await;
    assert_eq!(
        uploaded.status,
        200,
        "uploading the part of {key:?} must answer HTTP 200, got {} with body {:?}",
        uploaded.status,
        text(&uploaded)
    );
    uploaded
        .header("etag")
        .unwrap_or_else(|| panic!("the part upload of {key:?} must report an ETag header"))
}

/// What a completion STATES beside the upload it addresses: the checksum type, the
/// whole-object digest its header carries as `(header, value)`, and the per-part digest its
/// manifest carries as `(element, value)` — each absent where the row states none.
struct Stated<'a> {
    mode: Option<&'a str>,
    object_digest: Option<(String, String)>,
    part_element: Option<(String, String)>,
}

/// `POST /<bucket>/<key>?uploadId=<id>` — `CompleteMultipartUpload` stating what `stated`
/// describes and naming part 1 by `etag`.
async fn complete(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    stated: Stated<'_>,
    etag: &str,
) -> Answer {
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(mode) = stated.mode {
        headers.push(("x-amz-checksum-type", mode));
    }
    if let Some((header, value)) = &stated.object_digest {
        headers.push((header.as_str(), value.as_str()));
    }
    let part_checksum = stated
        .part_element
        .map(|(element, value)| format!("<{element}>{value}</{element}>"))
        .unwrap_or_default();
    let payload = format!(
        "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>\
         {part_checksum}</Part></CompleteMultipartUpload>"
    );
    send(
        router,
        "POST",
        &format!("/{name}/{key}?uploadId={upload_id}"),
        &headers,
        &payload,
    )
    .await
}

/// The `x-amz-checksum-*` header one `ChecksumAlgorithm` value's digest arrives on: every
/// `Checksum*` member of this model binds `x-amz-checksum-` followed by the algorithm in lower
/// case (`smithy_query(query="operation",operation="CompleteMultipartUpload")` reports
/// `ChecksumCRC32 -> x-amz-checksum-crc32` and so on for all ten).
fn checksum_header(algorithm: &str) -> String {
    format!("x-amz-checksum-{}", algorithm.to_ascii_lowercase())
}

/// One row: the pair of (algorithm the upload is created under, type the completion states,
/// algorithm the completion's whole-object header names) and whether S3 settles that pair.
struct Row {
    case: &'static str,
    /// The algorithm the INITIATION names, which settles the mode the completion has to state:
    /// a completion stating the other mode is refused for the MODE instead, which
    /// [`super::multipart_complete_checksum_mode`] pins.
    created_algorithm: &'static str,
    /// The `x-amz-checksum-type` the initiation asks for, if any.
    created_type: Option<&'static str>,
    /// The `x-amz-checksum-type` the completion states, which is the mode the upload carries.
    stated_type: &'static str,
    /// The algorithm the completion's whole-object checksum header names.
    named_algorithm: &'static str,
}

/// The pairs S3 does NOT settle: a type and an algorithm that has no checksum of that type.
///
/// `FULL_OBJECT` is available for the CRC algorithms alone, so every hash algorithm the model
/// publishes pairs with it impossibly; `COMPOSITE` is impossible for the one algorithm whose
/// checksum "is always a full object checksum".
fn unsettled_pairs() -> Vec<Row> {
    vec![
        Row {
            case: "a full-object type under SHA256",
            created_algorithm: "CRC32",
            created_type: Some(FULL_OBJECT),
            stated_type: FULL_OBJECT,
            named_algorithm: "SHA256",
        },
        Row {
            case: "a full-object type under SHA1",
            created_algorithm: "CRC32C",
            created_type: Some(FULL_OBJECT),
            stated_type: FULL_OBJECT,
            named_algorithm: "SHA1",
        },
        Row {
            case: "a full-object type under SHA512",
            created_algorithm: "CRC64NVME",
            created_type: None,
            stated_type: FULL_OBJECT,
            named_algorithm: "SHA512",
        },
        Row {
            case: "a full-object type under MD5",
            created_algorithm: "CRC32",
            created_type: Some(FULL_OBJECT),
            stated_type: FULL_OBJECT,
            named_algorithm: "MD5",
        },
        Row {
            case: "a full-object type under XXHASH64",
            created_algorithm: "CRC32C",
            created_type: Some(FULL_OBJECT),
            stated_type: FULL_OBJECT,
            named_algorithm: "XXHASH64",
        },
        Row {
            case: "a composite type under the always-full-object algorithm",
            created_algorithm: "SHA256",
            created_type: Some(COMPOSITE),
            stated_type: COMPOSITE,
            named_algorithm: "CRC64NVME",
        },
    ]
}

/// RULE: a completion pairing a checksum type with an algorithm that has no checksum of that
/// type is refused 400 `InvalidRequest` naming the header family, and stores nothing.
#[tokio::test]
async fn a_type_paired_with_an_algorithm_that_has_no_such_checksum_is_refused() {
    let router = router();
    let name = "mpu-algorithm-type-bucket";
    bucket(&router, name).await;

    for (index, row) in unsettled_pairs().iter().enumerate() {
        let key = format!("algorithm-type/{index}.bin");
        let upload_id = initiate(
            &router,
            name,
            &key,
            row.created_algorithm,
            row.created_type,
        )
        .await;
        let etag = upload_part(&router, name, &key, &upload_id).await;
        // A digest of the width the named algorithm's digest really has, so what the row is
        // about is the PAIR rather than a value the header could not carry.
        let header = checksum_header(row.named_algorithm);
        let answered = complete(
            &router,
            name,
            &key,
            &upload_id,
            Stated {
                mode: Some(row.stated_type),
                object_digest: Some((header, digest(row.named_algorithm, PART))),
                // A composed upload requires every part's own digest; stating it keeps the
                // composition requirement out of the way of the pair under test.
                part_element: (row.stated_type == COMPOSITE).then(|| {
                    (
                        format!("Checksum{}", row.created_algorithm),
                        digest(row.created_algorithm, PART),
                    )
                }),
            },
            &etag,
        )
        .await;
        let body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {:?}: expected the completion to be refused 400, got {} with body {body:?}",
            row.case, answered.status
        );
        assert_eq!(
            answered.error_code(),
            INVALID_REQUEST,
            "case {:?}: expected the code {INVALID_REQUEST}, got {:?} in body {body:?}",
            row.case,
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            INVALID_ALGORITHM_TYPE_MESSAGE,
            "case {:?}: expected the sentence naming the header family, got {:?}",
            row.case,
            answered.error_message()
        );
        // Nothing was stored and the upload is still in progress, so the caller can re-send
        // the completion with a header the request can carry.
        let read = send(&router, "HEAD", &format!("/{name}/{key}"), &[], "").await;
        assert_eq!(
            read.status, 404,
            "case {:?}: a refused completion must store no object, got {} for the read",
            row.case, read.status
        );
        let parts = send(
            &router,
            "GET",
            &format!("/{name}/{key}?uploadId={upload_id}&x-id=ListParts"),
            &[],
            "",
        )
        .await;
        assert_eq!(
            parts.status, 200,
            "case {:?}: a refused completion must leave the upload in progress, got {} with \
             body {:?}",
            row.case,
            parts.status,
            text(&parts)
        );
    }
}

/// RULE, the order half: the pair is a property of the REQUEST, so it is answered before the
/// parts list is matched against the upload — a completion that pairs a type with an algorithm
/// that has no such checksum is told about the header even when its list names a part the
/// upload holds nothing for, which on its own would be `InvalidPart`.
///
/// The rows differ along HOW the list fails to name a part of the upload: a number the upload
/// holds no part under, and the right number under a tag that is not that part's.
#[tokio::test]
async fn the_pair_is_answered_before_the_parts_list_is_matched() {
    let router = router();
    let name = "mpu-algorithm-type-order-bucket";
    bucket(&router, name).await;

    // (case, the part number the list names, the tag it names it by — `None` for the tag the
    // part really has)
    let rows: [(&str, i32, Option<&str>); 2] = [
        ("a part number the upload holds nothing for", 7, None),
        (
            "the right part under a tag that is not its own",
            1,
            Some("\"00000000000000000000000000000000\""),
        ),
    ];

    for (index, (case, number, named_etag)) in rows.iter().enumerate() {
        let key = format!("algorithm-type-order/{index}.bin");
        let upload_id = initiate(&router, name, &key, "CRC32", Some(FULL_OBJECT)).await;
        let etag = upload_part(&router, name, &key, &upload_id).await;
        let names = named_etag.map(str::to_string).unwrap_or(etag);
        let payload = format!(
            "<CompleteMultipartUpload><Part><PartNumber>{number}</PartNumber>\
             <ETag>{names}</ETag></Part></CompleteMultipartUpload>"
        );
        let header = checksum_header("SHA256");
        let value = digest("SHA256", PART);
        let answered = send(
            &router,
            "POST",
            &format!("/{name}/{key}?uploadId={upload_id}"),
            &[
                ("x-amz-checksum-type", FULL_OBJECT),
                (header.as_str(), value.as_str()),
            ],
            &payload,
        )
        .await;
        let body = text(&answered);
        assert_eq!(
            answered.error_code(),
            INVALID_REQUEST,
            "case {case:?}: expected the header refusal rather than a part refusal, got {:?} in \
             body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            INVALID_ALGORITHM_TYPE_MESSAGE,
            "case {case:?}: expected the sentence naming the header family, got {:?}",
            answered.error_message()
        );
    }
}

/// One CONTROL row: a pair S3 settles, and the completion that states it.
struct Control {
    case: &'static str,
    /// The algorithm the INITIATION names.
    created_algorithm: &'static str,
    /// The `x-amz-checksum-type` the initiation asks for, if any.
    created_type: Option<&'static str>,
    /// The `x-amz-checksum-type` the completion states, if any.
    stated_type: Option<&'static str>,
    /// The algorithm the completion's whole-object checksum header names.
    named_algorithm: &'static str,
}

/// The CONTROL rows: a pair S3 DOES settle says nothing about the request's headers, so what
/// the completion states is judged as the statement about the object it is — the digest the
/// assembly carries — and a completion that states no type at all pairs nothing.
///
/// The rows differ along the pair (each type with an algorithm that has a checksum of it) and
/// along whether a type is stated at all; each states a whole-object digest that is NOT the
/// object's, so the answer that proves the pair was accepted is the digest refusal.
#[tokio::test]
async fn a_pair_s3_settles_is_judged_as_the_statement_about_the_object_it_is() {
    let router = router();
    let name = "mpu-algorithm-type-control-bucket";
    bucket(&router, name).await;

    let rows = [
        Control {
            case: "a full-object type under a CRC algorithm",
            created_algorithm: "CRC32",
            created_type: Some(FULL_OBJECT),
            stated_type: Some(FULL_OBJECT),
            named_algorithm: "CRC32",
        },
        Control {
            case: "a full-object type under another CRC algorithm",
            created_algorithm: "CRC32C",
            created_type: Some(FULL_OBJECT),
            stated_type: Some(FULL_OBJECT),
            named_algorithm: "CRC32C",
        },
        Control {
            case: "a composite type under a hash algorithm",
            created_algorithm: "SHA256",
            created_type: Some(COMPOSITE),
            stated_type: Some(COMPOSITE),
            named_algorithm: "SHA256",
        },
        Control {
            case: "no type stated at all, under a hash algorithm",
            created_algorithm: "CRC32",
            created_type: Some(FULL_OBJECT),
            stated_type: None,
            named_algorithm: "SHA256",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let key = format!("algorithm-type-control/{index}.bin");
        let upload_id = initiate(
            &router,
            name,
            &key,
            row.created_algorithm,
            row.created_type,
        )
        .await;
        let etag = upload_part(&router, name, &key, &upload_id).await;
        // A well-formed digest of the named algorithm's width over OTHER bytes: readable as a
        // digest, and not the object's.
        let other = digest(row.named_algorithm, b"not the bytes this upload assembles");
        let answered = complete(
            &router,
            name,
            &key,
            &upload_id,
            Stated {
                mode: row.stated_type,
                object_digest: Some((checksum_header(row.named_algorithm), other)),
                part_element: (row.created_type == Some(COMPOSITE)).then(|| {
                    (
                        format!("Checksum{}", row.created_algorithm),
                        digest(row.created_algorithm, PART),
                    )
                }),
            },
            &etag,
        )
        .await;
        let body = text(&answered);
        let case = row.case;
        assert_eq!(
            answered.error_code(),
            "BadDigest",
            "case {case:?}: expected the value to be judged rather than the pair refused, got \
             {:?} in body {body:?}",
            answered.error_code()
        );
        assert_ne!(
            answered.error_message(),
            INVALID_ALGORITHM_TYPE_MESSAGE,
            "case {case:?}: a pair S3 settles must not earn the header refusal, got {:?}",
            answered.error_message()
        );
    }
}
