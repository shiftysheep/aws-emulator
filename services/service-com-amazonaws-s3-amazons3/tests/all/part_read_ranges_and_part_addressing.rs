// SPDX-License-Identifier: CC0-1.0

//! What `GetPart` answers for the `Range` it was asked for, and WHICH part of a completed
//! upload a part number addresses.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour (status, bound headers, body bytes, error code and message) rather than any
//! handler's internals.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! 1. A response advertises the checksum recorded for the part exactly when it CARRIES every
//!    byte that checksum describes: a read naming no range at all, and a range that names all of
//!    the part's bytes however it is spelled (both ends, an open end, a suffix, an end past the
//!    part). A range narrowed to fewer bytes advertises none, because the digest describes a body
//!    such a response does not carry.
//! 2. A `Range` header that states no ONE span of the part — several ranges at once, a unit
//!    other than `bytes`, a specifier that is no range at all — is REFUSED `InvalidArgument`
//!    (400) with the sentence that condition publishes, rather than served as a whole-part read:
//!    a client that sent a multi-range by mistake must not be handed the whole part to treat as
//!    the slice it asked for.
//! 3. A COMPLETED upload is read part-wise only where the numbers it was assembled from ARE the
//!    positions of the object's parts: "a part number uniquely identifies a part and also defines
//!    its position within the object being created", so a completion that left a number out
//!    assembled an object that is not part-addressable at all, and every number of such an upload
//!    is refused `UnsupportedOperation` (405) with the sentence naming that condition and the call
//!    to use instead. Where the numbers are the positions, each addresses its own part, and a
//!    number the object holds no part under is `NoSuchPart` (404) with the sentence S3 words that
//!    class with and the upload and part the request addressed in the document's own members.
//!    While the upload is still IN PROGRESS the part is the one `UploadPart` recorded under that
//!    number, whatever the numbering looks like.

use service_com_amazonaws_s3_amazons3::state::MIN_MULTIPART_PART_BYTES;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::multipart_part_checksums::initiate;
use super::object_and_tagging_roundtrip::{bucket, text};

/// The two `MultipartUploadStatus` values the model declares
/// (`smithy_query(query="shape",shape="MultipartUploadStatus")` reports
/// `values: ["IN_PROGRESS", "COMPLETED"]`).
const IN_PROGRESS: &str = "IN_PROGRESS";
/// See [`IN_PROGRESS`].
const COMPLETED: &str = "COMPLETED";

/// The code S3 answers a request field carrying a value it cannot accept with, and the status
/// its entry in Amazon S3's "Error responses" list publishes.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The sentence S3 sends beside that code for a `Range` that states no single span of what the
/// read addresses — fixed text, with nothing of the request in it (recorded behaviour).
const UNREADABLE_RANGE: &str = "The requested range is not valid.";

/// The code and the sentence S3 answers a part number that reaches no part of the upload with.
const NO_SUCH_PART: &str = "NoSuchPart";
/// See [`NO_SUCH_PART`] — fixed text stating the condition alone (recorded behaviour).
const NO_SUCH_PART_MESSAGE: &str = "The specified part does not exist.";

/// The code S3 answers a `GetPart` of an object that is not part-addressable at all with, and the
/// status that refusal carries: the call is not allowed against THIS object, which is the 405
/// class (recorded behaviour).
const UNSUPPORTED_OPERATION: &str = "UnsupportedOperation";
/// See [`UNSUPPORTED_OPERATION`].
const UNSUPPORTED_OPERATION_STATUS: u16 = 405;
/// See [`UNSUPPORTED_OPERATION`] — fixed text naming the condition and the call that does serve
/// such an object, with nothing of the request in it (recorded behaviour).
const NOT_PART_ADDRESSABLE_MESSAGE: &str = "GetPart is not supported for this object because its \
                                            multipart upload was completed with non-consecutive \
                                            part numbers. Use GetObject instead.";

/// `length` bytes from a fixed seed, so a part is byte-varied without anything random: a 32-bit
/// LCG (the "ANSI C" multiplier and increment), taking the high byte of each step.
fn filler(length: usize, seed: u32) -> Vec<u8> {
    let mut state = seed;
    (0..length)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) as u8
        })
        .collect()
}

/// `PUT /<bucket>/<key>?partNumber=<n>&uploadId=<id>` — `UploadPart`, asserted accepted.
async fn upload_part(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    part_number: i32,
    body: &[u8],
) -> Answer {
    let uploaded = send_bytes(
        router,
        "PUT",
        &format!("/{name}/{key}?partNumber={part_number}&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        body,
    )
    .await;
    assert_eq!(
        uploaded.status, 200,
        "uploading part {part_number} must answer HTTP 200, got {} with body {:?}",
        uploaded.status,
        text(&uploaded)
    );
    uploaded
}

/// One part a completion's list names: its number, the entity tag the part upload answered, and
/// the per-part checksum element the list carries for it as `(element name, value)` — `None` for
/// a part the list states no checksum of.
type NamedPart = (i32, String, Option<(String, String)>);

/// `POST /<bucket>/<key>?uploadId=<id>` — `CompleteMultipartUpload` over the parts given, each
/// named by its number, the entity tag its upload answered and, where the upload was initiated
/// under a checksum algorithm, that part's own digest in the element the algorithm names.
async fn complete(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    parts: &[NamedPart],
) {
    let mut payload = String::from("<CompleteMultipartUpload>");
    for (part_number, etag, checksum) in parts {
        payload.push_str(&format!(
            "<Part><PartNumber>{part_number}</PartNumber><ETag>{etag}</ETag>"
        ));
        if let Some((element, value)) = checksum {
            payload.push_str(&format!("<{element}>{value}</{element}>"));
        }
        payload.push_str("</Part>");
    }
    payload.push_str("</CompleteMultipartUpload>");
    let completed = send_bytes(
        router,
        "POST",
        &format!("/{name}/{key}?uploadId={upload_id}"),
        &[("content-type", "application/xml")],
        payload.as_bytes(),
    )
    .await;
    assert_eq!(
        completed.status, 200,
        "the completion must answer HTTP 200, got {} with body {:?}",
        completed.status,
        text(&completed)
    );
}

/// `GET /<bucket>/<key>?part&partNumber=<n>&uploadId=<id>` — `GetPart`. The `part` literal is
/// the one the model binds this operation under
/// (`smithy_query(query="operation",operation="GetPart")` reports `uri: /{Bucket}/{Key+}?part`).
async fn get_part(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    part_number: i32,
    headers: &[(&str, &str)],
) -> Answer {
    send_bytes(
        router,
        "GET",
        &format!("/{name}/{key}?part&partNumber={part_number}&uploadId={upload_id}"),
        headers,
        b"",
    )
    .await
}

/// One row of the checksum table: the case, the `Range` the read carries (`None` for a read
/// naming none), the status the answer must carry, and whether the part's digest must be
/// advertised on it.
struct ChecksumRow {
    case: String,
    range: Option<String>,
    status: u16,
    reports_the_digest: bool,
}

/// The rows for a part of `length` bytes: every spelling of a range that names ALL of them, and
/// the narrowings of each spelling that name fewer.
fn checksum_rows(length: usize) -> Vec<ChecksumRow> {
    let last = length - 1;
    let mut rows = vec![
        ChecksumRow {
            case: format!("{length} bytes, no range at all"),
            range: None,
            status: 200,
            reports_the_digest: true,
        },
        ChecksumRow {
            case: format!("{length} bytes, every byte spelled as a span"),
            range: Some(format!("bytes=0-{last}")),
            status: 206,
            reports_the_digest: true,
        },
        ChecksumRow {
            case: format!("{length} bytes, an open end from the first byte"),
            range: Some("bytes=0-".to_string()),
            status: 206,
            reports_the_digest: true,
        },
        ChecksumRow {
            case: format!("{length} bytes, a suffix of exactly the part"),
            range: Some(format!("bytes=-{length}")),
            status: 206,
            reports_the_digest: true,
        },
        ChecksumRow {
            case: format!("{length} bytes, a suffix longer than the part"),
            range: Some(format!("bytes=-{}", length * 2 + 7)),
            status: 206,
            reports_the_digest: true,
        },
        ChecksumRow {
            case: format!("{length} bytes, a last byte past the end of the part"),
            range: Some(format!("bytes=0-{}", length + 50)),
            status: 206,
            reports_the_digest: true,
        },
    ];
    if length > 1 {
        rows.extend([
            ChecksumRow {
                case: format!("{length} bytes, all but the last byte"),
                range: Some(format!("bytes=0-{}", last - 1)),
                status: 206,
                reports_the_digest: false,
            },
            ChecksumRow {
                case: format!("{length} bytes, all but the first byte"),
                range: Some("bytes=1-".to_string()),
                status: 206,
                reports_the_digest: false,
            },
            ChecksumRow {
                case: format!("{length} bytes, the last byte alone"),
                range: Some("bytes=-1".to_string()),
                status: 206,
                reports_the_digest: false,
            },
        ]);
    }
    rows
}

#[tokio::test]
async fn the_parts_digest_is_advertised_to_a_read_that_carries_every_byte_of_it() {
    let router = router();
    let name = "part-range-checksum";
    bucket(&router, name).await;

    // The algorithm the upload is initiated under, and the member its digest is reported in:
    // `x-amz-checksum-` followed by the algorithm in lowercase, which is what every `Checksum*`
    // member of this model binds (`smithy_query(query="operation",operation="GetPart")`).
    let algorithm = "CRC32C";
    let checksum_header = "x-amz-checksum-crc32c";

    // Two part sizes, so "the whole part" is not pinned to one length: a part of a single byte,
    // where every range that names anything names all of it, and a longer one that can be
    // narrowed at either end.
    for length in [1usize, 600] {
        let key = format!("ranged/{length}.bin");
        let body = filler(length, 19);
        let upload_id = initiate(
            &router,
            name,
            &key,
            &[("x-amz-checksum-algorithm", algorithm)],
        )
        .await;
        // The digest the part write itself answered for these bytes, so every row below is
        // judged against the value the WRITE recorded rather than one computed twice here.
        let written = upload_part(&router, name, &key, &upload_id, 1, &body).await;
        let etag = written
            .header("etag")
            .expect("a part upload must report an ETag header");
        let expected = written.header(checksum_header).unwrap_or_else(|| {
            panic!("case {length}: the part write must report {checksum_header}")
        });

        for state in [IN_PROGRESS, COMPLETED] {
            if state == COMPLETED {
                complete(
                    &router,
                    name,
                    &key,
                    &upload_id,
                    &[(
                        1,
                        etag.clone(),
                        Some((format!("Checksum{algorithm}"), expected.clone())),
                    )],
                )
                .await;
            }
            for row in checksum_rows(length) {
                let case = format!("{state}/{}", row.case);
                let headers: Vec<(&str, &str)> = match &row.range {
                    Some(range) => vec![("x-amz-checksum-mode", "ENABLED"), ("range", range)],
                    None => vec![("x-amz-checksum-mode", "ENABLED")],
                };
                let answer = get_part(&router, name, &key, &upload_id, 1, &headers).await;
                assert_eq!(
                    answer.status, row.status,
                    "case {case:?}: expected HTTP {}, got {} with body {:?}",
                    row.status,
                    answer.status,
                    text(&answer)
                );
                let reported = answer.header(checksum_header);
                match row.reports_the_digest {
                    true => assert_eq!(
                        reported.as_deref(),
                        Some(expected.as_str()),
                        "case {case:?}: a response carrying every byte of the part advertises \
                         its digest {expected:?}, got {reported:?}"
                    ),
                    false => assert_eq!(
                        reported, None,
                        "case {case:?}: a response carrying fewer bytes than the part \
                         advertises no digest, got {reported:?}"
                    ),
                }
            }
        }
    }
}

#[tokio::test]
async fn a_range_that_states_no_single_span_of_the_part_is_refused() {
    let router = router();
    let name = "part-range-refusals";
    bucket(&router, name).await;
    let key = "ranged/unreadable.bin";
    let body = filler(512, 23);
    let upload_id = initiate(&router, name, key, &[]).await;
    let written = upload_part(&router, name, key, &upload_id, 1, &body).await;
    let etag = written
        .header("etag")
        .expect("a part upload must report an ETag header");

    // The rows differ along HOW the header fails to state one span of the part: several ranges
    // at once (two and three of them, adjacent and apart), a unit other than `bytes`, a
    // specifier that is no range at all, one whose positions are not numbers, one whose last
    // byte is below its first, whitespace the byte-range grammar admits nowhere, and a
    // specifier with no unit in front of it.
    let rows: [(&str, &str); 11] = [
        ("two byte ranges", "bytes=0-9,20-29"),
        ("two adjacent byte ranges", "bytes=0-9,10-19"),
        ("three byte ranges", "bytes=0-1,2-3,4-5"),
        ("a unit that is not bytes", "items=0-9"),
        ("a specifier that is not a range at all", "bytes=abc"),
        ("a unit with no specifier", "bytes="),
        ("a hyphen with no positions", "bytes=-"),
        ("a last position that is not a number", "bytes=1-x"),
        ("a last byte below the first", "bytes=9-2"),
        ("whitespace inside the specifier", "bytes=0 - 9"),
        ("no unit in front of the specifier", "0-9"),
    ];
    for state in [IN_PROGRESS, COMPLETED] {
        if state == COMPLETED {
            complete(&router, name, key, &upload_id, &[(1, etag.clone(), None)]).await;
        }
        for (row, range) in rows {
            let case = format!("{state}/{row}");
            let answer = get_part(&router, name, key, &upload_id, 1, &[("range", range)]).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            assert_eq!(
                answer.error_code(),
                INVALID_ARGUMENT,
                "case {case:?}: expected the code {INVALID_ARGUMENT:?}, got {:?}",
                answer.error_code()
            );
            assert_eq!(
                answer.error_message(),
                UNREADABLE_RANGE,
                "case {case:?}: expected the sentence {UNREADABLE_RANGE:?}, got {:?}",
                answer.error_message()
            );
            assert!(
                answer.body != body,
                "case {case:?}: a refused range must not serve the part's bytes"
            );
            assert_eq!(
                answer.header("content-range"),
                None,
                "case {case:?}: a refusal states no portion, got {:?}",
                answer.header("content-range")
            );
        }

        // The control beside them: a range the grammar DOES state is still served, so every
        // refusal above is about the header's own form and not about ranges as such.
        let served = get_part(
            &router,
            name,
            key,
            &upload_id,
            1,
            &[("range", "bytes=10-19")],
        )
        .await;
        assert_eq!(
            served.status, 206,
            "case {state:?}: a well-formed range is served, got {} with body {:?}",
            served.status,
            text(&served)
        );
        assert_eq!(
            served.body,
            body[10..=19].to_vec(),
            "case {state:?}: expected the bytes 10..=19 of the part, got {} bytes",
            served.body.len()
        );
    }
}

#[tokio::test]
async fn a_completed_upload_is_read_part_wise_only_where_its_numbers_are_the_positions() {
    let router = router();
    let name = "part-addressing-positions";
    bucket(&router, name).await;

    // The part numbers an upload is COMPLETED from need not be consecutive — the completion
    // assembles "all the parts in ascending order by part number" and nothing requires them to
    // be adjacent. "Part size: 5 MiB to 5 GiB. There is no minimum size limit on the last part"
    // (Amazon S3 User Guide, *Amazon S3 multipart upload limits*), so every part but the last
    // carries that floor.
    //
    // The rows differ along WHERE the numbering departs from the positions: a gap in the middle,
    // several gaps, a first number above one, the highest number there is — beside the CONTROL
    // row, whose numbers ARE the positions, which is what keeps the rule from being "a completed
    // upload serves no part at all".
    //
    // (case, the numbers the parts are uploaded and completed under, whether those numbers are
    // the positions of the object's parts)
    let rows: [(&str, &[i32], bool); 5] = [
        ("the numbers are the positions", &[1, 2, 3], true),
        ("one part, under the lowest number", &[1], true),
        ("a gap in the middle", &[1, 4], false),
        ("three numbers with gaps between them", &[2, 5, 9], false),
        ("the highest number there is as the last part", &[1, 10_000], false),
    ];
    for (index, (case, numbers, numbered_by_position)) in rows.iter().enumerate() {
        let key = format!("sparse/{index}.bin");
        let upload_id = initiate(&router, name, &key, &[]).await;
        let bodies: Vec<Vec<u8>> = numbers
            .iter()
            .enumerate()
            .map(|(at, number)| match at + 1 == numbers.len() {
                // The LAST part has no floor; every other one carries it.
                true => format!("the last part, uploaded as {number}").into_bytes(),
                false => filler(MIN_MULTIPART_PART_BYTES, 7 + *number as u32),
            })
            .collect();
        let mut named: Vec<NamedPart> = Vec::new();
        for (number, body) in numbers.iter().zip(&bodies) {
            let written = upload_part(&router, name, &key, &upload_id, *number, body).await;
            let etag = written
                .header("etag")
                .expect("a part upload must report an ETag");
            named.push((*number, etag, None));
        }

        // While the upload is IN PROGRESS a part is the one `UploadPart` recorded under its own
        // number, whatever the numbering looks like: the numbers the uploads used answer their
        // bytes, and a number between or beyond them reaches no part at all.
        for (number, body) in numbers.iter().zip(&bodies) {
            let answer = get_part(&router, name, &key, &upload_id, *number, &[]).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}/in progress/part {number}: expected HTTP 200, got {} with body \
                 {:?}",
                answer.status,
                text(&answer)
            );
            assert!(
                answer.body == *body,
                "case {case:?}/in progress/part {number}: expected the {} bytes uploaded under \
                 it, got {}",
                body.len(),
                answer.body.len()
            );
            assert_eq!(
                answer.header("x-amz-multipart-upload-status").as_deref(),
                Some(IN_PROGRESS),
                "case {case:?}/in progress/part {number}: expected the upload status \
                 {IN_PROGRESS:?}, got {:?}",
                answer.header("x-amz-multipart-upload-status")
            );
        }
        let unused = (1..=10_000)
            .find(|number| !numbers.contains(number))
            .expect("the row leaves part numbers of the published range unused");
        assert_refuses_the_part(
            &get_part(&router, name, &key, &upload_id, unused, &[]).await,
            &format!("{case}/in progress/part {unused}"),
            &upload_id,
            unused,
        );

        complete(&router, name, &key, &upload_id, &named).await;

        // Once COMPLETED, every number the row's upload carried a part under is read back — or
        // refused, for an object whose numbers are not its parts' positions, where no number
        // addresses a part at all.
        for (number, body) in numbers.iter().zip(&bodies) {
            let answer = get_part(&router, name, &key, &upload_id, *number, &[]).await;
            match numbered_by_position {
                true => {
                    assert_eq!(
                        answer.status, 200,
                        "case {case:?}/completed/part {number}: expected HTTP 200, got {} with \
                         body {:?}",
                        answer.status,
                        text(&answer)
                    );
                    assert!(
                        answer.body == *body,
                        "case {case:?}/completed/part {number}: expected the {} bytes that part \
                         became, got {}",
                        body.len(),
                        answer.body.len()
                    );
                    assert_eq!(
                        answer.header("x-amz-multipart-upload-status").as_deref(),
                        Some(COMPLETED),
                        "case {case:?}/completed/part {number}: expected the upload status \
                         {COMPLETED:?}, got {:?}",
                        answer.header("x-amz-multipart-upload-status")
                    );
                }
                false => assert_refuses_the_object(
                    &answer,
                    &format!("{case}/completed/part {number}"),
                ),
            }
        }

        // And every number the object holds no part under: the gaps the completion left, and the
        // numbers past the count of parts it assembled, which "exceed the number of parts in the
        // completed object".
        let count = i32::try_from(numbers.len()).expect("a part count fits");
        let mut absent: Vec<i32> = vec![count + 1, count + 2, 10_000, unused];
        absent.sort_unstable();
        absent.dedup();
        for number in absent {
            if *numbered_by_position && numbers.contains(&number) {
                continue;
            }
            let answer = get_part(&router, name, &key, &upload_id, number, &[]).await;
            let case = format!("{case}/completed/part {number}");
            match numbered_by_position {
                // An object the numbers ARE the positions of holds no part under these numbers.
                true => assert_refuses_the_part(&answer, &case, &upload_id, number),
                // An object they are not is not part-addressable under any number at all.
                false => assert_refuses_the_object(&answer, &case),
            }
        }

        // The object itself is the parts concatenated in ascending part-number order whichever
        // numbers they carry, and the part reads above changed nothing about it: what the
        // numbering decides is the PART-level read, not the object.
        let object = send_bytes(&router, "GET", &format!("/{name}/{key}"), &[], b"").await;
        assert_eq!(
            object.status, 200,
            "case {case:?}: the completed object must be readable, got {} with body {:?}",
            object.status,
            text(&object)
        );
        let assembled: Vec<u8> = bodies.concat();
        assert!(
            object.body == assembled,
            "case {case:?}: expected the {} assembled bytes, got {}",
            assembled.len(),
            object.body.len()
        );
    }
}

/// Assert `answer` is the refusal S3 answers a part number that reaches no part of the upload
/// with: `NoSuchPart` (404) carrying the sentence that class publishes, and the upload and the
/// part the REQUEST addressed in the two members the document names them by.
fn assert_refuses_the_part(answer: &Answer, case: &str, upload_id: &str, part_number: i32) {
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected HTTP 404, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        NO_SUCH_PART,
        "case {case:?}: expected {NO_SUCH_PART:?}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        NO_SUCH_PART_MESSAGE,
        "case {case:?}: expected the sentence {NO_SUCH_PART_MESSAGE:?}, got {:?}",
        answer.error_message()
    );
    assert_eq!(
        answer.element("UploadId").as_deref(),
        Some(upload_id),
        "case {case:?}: the document names the upload the request addressed, got {:?}",
        text(answer)
    );
    assert_eq!(
        answer.element("PartNumber").as_deref(),
        Some(part_number.to_string().as_str()),
        "case {case:?}: the document names the part the request addressed, got {:?}",
        text(answer)
    );
}

/// Assert `answer` is the refusal S3 answers a `GetPart` of an object that is not part-addressable
/// at all with: `UnsupportedOperation` at HTTP 405, carrying the whole sentence that condition
/// publishes — the condition and the call to use instead, with nothing of the request in it.
fn assert_refuses_the_object(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, UNSUPPORTED_OPERATION_STATUS,
        "case {case:?}: expected HTTP {UNSUPPORTED_OPERATION_STATUS}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        UNSUPPORTED_OPERATION,
        "case {case:?}: expected {UNSUPPORTED_OPERATION:?}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        NOT_PART_ADDRESSABLE_MESSAGE,
        "case {case:?}: expected the sentence {NOT_PART_ADDRESSABLE_MESSAGE:?}, got {:?}",
        answer.error_message()
    );
}
