// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the two values a `CompleteMultipartUpload` states about the object it
//! assembles that are neither a checksum nor a part's identity: the SIZE it declares the
//! assembly with, and the NUMBER each entry of its parts list addresses a part by.
//!
//! Every assertion drives a real HTTP request through the router (the harness and the multipart
//! helpers are the ones [`super::bucket_lifecycle`] and [`super::multipart_upload_completion`]
//! already own), so what is pinned is the wire behaviour — status, error code, the error
//! document's sentence and members, and what the bucket holds afterwards — rather than any
//! handler's internals.
//!
//! The rule under test, the same one every field of this service is read by: a field is read for
//! the value it NAMES before anything is matched against state — a size header that is no count
//! of bytes, and one naming a count below zero, each describe no object that could be assembled,
//! and a `PartNumber` that is not positive is no part number at all — so each is answered as that
//! field, with S3's own sentence for it, before the parts the list names are resolved and before
//! the size the assembly comes to is compared.
//!
//! The rows differ along what the rule generalises over: HOW the size fails to be one (text that
//! is no integer, text that is an integer below zero), and HOW the number fails to be positive
//! (zero, negative), each beside the control that shows the row is about the value — a size that
//! IS a count and is not the assembly's is answered for the comparison, a size that is the
//! assembly's completes, and a number that IS positive and addresses no part of the upload is
//! answered for the part.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::multipart_upload_completion::complete;
use super::object_and_tagging_roundtrip::{bucket, text};

/// The bucket every row of this suite addresses.
const BUCKET: &str = "completion-request-values-bucket";

/// The bytes the one part of every upload in this suite holds, and what they come to.
const PART_BODY: &[u8] = b"the bytes one part of this upload holds";

/// The header a completion declares the assembled object's size on.
const SIZE_HEADER: &str = "x-amz-mp-object-size";

/// The code S3 answers "a parameter or header in your request isn't valid" with.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The code S3 answers a value that is not valid for the field carrying it with.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The element of the parts list a refused number is reported against, and the sentence S3
/// refuses a number that is not positive with.
const PART_NUMBER_ELEMENT: &str = "PartNumber";
/// See [`PART_NUMBER_ELEMENT`].
const PART_NUMBER_NOT_POSITIVE_MESSAGE: &str = "PartNumber must be >= 1";

/// The sentence S3 refuses a size header whose text is no count of bytes with: the header and
/// the text it carried.
fn unreadable_size_message(value: &str) -> String {
    format!("Value for {SIZE_HEADER} header is invalid: '{value}'")
}

/// The sentence S3 refuses a size header whose count is below zero with.
fn negative_size_message(value: &str) -> String {
    format!("Value for {SIZE_HEADER} header is less than zero: '{value}'")
}

/// The sentence S3 refuses a size that IS a count and is not the one the parts come to with.
fn size_mismatch_message(declared: i64, computed: usize) -> String {
    format!(
        "The provided '{SIZE_HEADER}' header value {declared} does not match what was computed: \
         {computed}"
    )
}

/// One upload of this suite: the key it is initiated under, its id and the entity tag its one
/// part answered.
struct Staged {
    key: String,
    upload_id: String,
    etag: String,
}

/// Initiate an upload at `key` and upload its one part.
async fn staged(router: &MultiServiceRouter, key: &str) -> Staged {
    let initiated = send(router, "POST", &format!("/{BUCKET}/{key}?uploads"), &[], "").await;
    assert_eq!(
        initiated.status,
        200,
        "case {key:?}: the initiation must answer HTTP 200, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    let upload_id = initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId");
    let uploaded = send_bytes(
        router,
        "PUT",
        &format!("/{BUCKET}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        PART_BODY,
    )
    .await;
    assert_eq!(
        uploaded.status,
        200,
        "case {key:?}: the part upload must answer HTTP 200, got {} with body {:?}",
        uploaded.status,
        text(&uploaded)
    );
    Staged {
        key: key.to_string(),
        upload_id,
        etag: uploaded
            .header("etag")
            .expect("a part upload must report an ETag header"),
    }
}

/// The parts list naming one part by `number` and `etag`.
fn parts_list(number: i32, etag: &str) -> String {
    format!(
        "<CompleteMultipartUpload><Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag>\
         </Part></CompleteMultipartUpload>"
    )
}

/// Assert the status, the code and the sentence `answer` carries, and that `key` holds no object
/// afterwards.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    answer: &Answer,
    code: &str,
    message: &str,
    key: &str,
) {
    let body = text(answer);
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {body:?}",
        answer.status
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the code {code:?}, got {:?} in body {body:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.error_message()
    );
    let read = send(router, "HEAD", &format!("/{BUCKET}/{key}"), &[], "").await;
    assert_eq!(
        read.status, 404,
        "case {case:?}: a refused completion must store nothing, got {} for the read",
        read.status
    );
}

/// RULE: the size a completion declares the assembly with is read for the COUNT it names before
/// it is compared with anything — text that is no integer and a count below zero each describe
/// no object that could be assembled, and are answered as that header with the text as sent.
#[tokio::test]
async fn a_declared_object_size_that_is_no_count_of_bytes_is_refused_as_that_header() {
    let router = router();
    bucket(&router, BUCKET).await;

    // (the text the header carries, the sentence it earns)
    let rows: [(&str, String); 5] = [
        ("abc", unreadable_size_message("abc")),
        ("", unreadable_size_message("")),
        ("12.5", unreadable_size_message("12.5")),
        ("-1", negative_size_message("-1")),
        ("-4096", negative_size_message("-4096")),
    ];
    for (index, (stated, message)) in rows.into_iter().enumerate() {
        let case = format!("{SIZE_HEADER}: {stated:?}");
        let staged = staged(&router, &format!("object-size/{index}.txt")).await;
        let answered = complete(
            &router,
            BUCKET,
            &staged.key,
            &staged.upload_id,
            &parts_list(1, &staged.etag),
            &[(SIZE_HEADER, stated)],
        )
        .await;
        assert_refused(
            &router,
            &case,
            &answered,
            INVALID_REQUEST,
            &message,
            &staged.key,
        )
        .await;
    }

    // The control: a size that IS a count and is not the one the parts come to is answered for
    // the COMPARISON, so the rows above are about the value naming no count at all.
    let mismatched = staged(&router, "object-size/mismatched.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &mismatched.key,
        &mismatched.upload_id,
        &parts_list(1, &mismatched.etag),
        &[(SIZE_HEADER, "999999")],
    )
    .await;
    assert_refused(
        &router,
        "a count that is not the assembly's",
        &answered,
        INVALID_REQUEST,
        &size_mismatch_message(999_999, PART_BODY.len()),
        &mismatched.key,
    )
    .await;

    // And the other side of it: the count the parts really come to completes.
    let matched = staged(&router, "object-size/matched.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &matched.key,
        &matched.upload_id,
        &parts_list(1, &matched.etag),
        &[(SIZE_HEADER, &PART_BODY.len().to_string())],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case \"the count the parts come to\": expected the completion to be served, got {} with \
         body {:?}",
        answered.status,
        text(&answered)
    );
}

/// RULE: a part of a multipart upload is addressed by a positive integer, so a `PartNumber` that
/// is not positive is no part number at all: it is answered as that element, with the number as
/// the list stated it, before the parts the list names are resolved against the upload.
#[tokio::test]
async fn a_part_number_that_is_not_positive_is_refused_as_that_element() {
    let router = router();
    bucket(&router, BUCKET).await;

    for (index, number) in [0, -1, -10_000].into_iter().enumerate() {
        let case = format!("PartNumber {number}");
        let staged = staged(&router, &format!("part-number/{index}.txt")).await;
        let answered = complete(
            &router,
            BUCKET,
            &staged.key,
            &staged.upload_id,
            &parts_list(number, &staged.etag),
            &[],
        )
        .await;
        assert_refused(
            &router,
            &case,
            &answered,
            INVALID_ARGUMENT,
            PART_NUMBER_NOT_POSITIVE_MESSAGE,
            &staged.key,
        )
        .await;
        assert_eq!(
            answered.element("ArgumentName").as_deref(),
            Some(PART_NUMBER_ELEMENT),
            "case {case:?}: the document must name the element at fault, got {:?}",
            answered.element("ArgumentName")
        );
        assert_eq!(
            answered.element("ArgumentValue").as_deref(),
            Some(number.to_string().as_str()),
            "case {case:?}: the document must echo the number as stated, got {:?}",
            answered.element("ArgumentValue")
        );
    }

    // The control: a number that IS positive and that the upload holds no part under is a part
    // number, one naming no part of THIS upload, so it is answered for the part instead.
    let unheld = staged(&router, "part-number/unheld.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &unheld.key,
        &unheld.upload_id,
        &parts_list(7, &unheld.etag),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a positive number the upload holds no part under",
        &answered,
        "InvalidPart",
        "One or more of the specified parts could not be found.  The part may not have been \
         uploaded, or the specified entity tag may not match the part's entity tag.",
        &unheld.key,
    )
    .await;
}
