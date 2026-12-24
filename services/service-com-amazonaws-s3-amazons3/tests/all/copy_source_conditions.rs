// SPDX-License-Identifier: CC0-1.0

//! The four COPY-SOURCE conditions a copy states — `x-amz-copy-source-if-match`,
//! `-if-none-match`, `-if-modified-since` and `-if-unmodified-since` — and which header a
//! refusal names.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns), so what is pinned is the wire behaviour — the status, the
//! `<Condition>` the refusal names and whether the copy really ran — rather than any handler's
//! internals. Both operations that bind those four members, `CopyObject` and `UploadPartCopy`,
//! drive every row, so one rule cannot be judged two ways.
//!
//! The rules under test, asserted over a SET of inputs rather than one request:
//!
//! 1. The four conditions are evaluated in the precedence HTTP states for them (RFC 9110
//!    §13.2.2: `If-Match`, then `If-Unmodified-Since` when the request carries no `If-Match`,
//!    then `If-None-Match`, then `If-Modified-Since` when it carries no `If-None-Match`), and
//!    the refusal names the FIRST evaluated condition that did not hold — so a tag member
//!    decides the date member it pairs with, and a request mixing the two pairs is refused on
//!    the earlier condition. Both documented combinations are decided that way: "if both the
//!    x-amz-copy-source-if-match and x-amz-copy-source-if-unmodified-since headers are present
//!    … x-amz-copy-source-if-match condition evaluates to true [and]
//!    x-amz-copy-source-if-unmodified-since condition evaluates to false" answers "200 OK and
//!    copies the data" (`CopyObjectRequest$CopySourceIfUnmodifiedSince`), while
//!    "x-amz-copy-source-if-none-match condition evaluates to false [and]
//!    x-amz-copy-source-if-modified-since condition evaluates to true" answers "412
//!    Precondition Failed" (`$CopySourceIfModifiedSince`).
//! 2. A `-if-modified-since` naming an instant LATER than the server's current time states no
//!    condition at all and is IGNORED, so the copy RUNS: "a date which is later than the
//!    server's current time is invalid" (RFC 2616 §14.25, *If-Modified-Since*) and an invalid
//!    date is one "a recipient MUST ignore" (RFC 7232 §3.3) — the same reading a read's own
//!    `If-Modified-Since` gets ([`super::object_conditional_reads`] pins that one).
//! 3. A copy refused for a condition is refused with HTTP 412, `PreconditionFailed` and that
//!    code's fixed sentence, and takes nothing: the destination key still holds nothing.
//!
//! The dates are HTTP-dates compared at the one-second resolution such a date carries (RFC 9110
//! §5.6.7), and every one of them is built HERE from the source object's own `Last-Modified`
//! and from the clock, so no row pastes a recorded value.

use std::time::{Duration, SystemTime};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use service_com_amazonaws_s3_amazons3::state::{
    COPY_SOURCE_IF_MATCH_CONDITION, COPY_SOURCE_IF_MODIFIED_SINCE_CONDITION,
    COPY_SOURCE_IF_NONE_MATCH_CONDITION, COPY_SOURCE_IF_UNMODIFIED_SINCE_CONDITION,
    PRECONDITION_FAILED_CODE, PRECONDITION_FAILED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::multipart_part_copy::upload_part_copy;
use super::multipart_upload_completion::initiate;
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_conditional_reads::{head_object, http_date};

/// The bytes the source object of every row holds.
const BODY: &[u8] = b"copy-source-condition-payload";

/// An entity tag of the right form that is NOT the source's: the digest of other bytes,
/// so a row naming it names a representation the source does not carry.
const OTHER_TAG: &str = "\"d41d8cd98f00b204e9800998ecf8427e\"";

/// What a copy stating a row's conditions must answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answered {
    /// The copy runs: HTTP 200 with the copy's own result document.
    Copied,
    /// HTTP 412 `PreconditionFailed`, naming this header in `<Condition>`.
    Refused(&'static str),
}

/// One row of the table: the case, the copy-source conditions it states, and the answer.
struct Row {
    case: &'static str,
    conditions: Vec<(&'static str, String)>,
    answered: Answered,
}

/// The instant an HTTP-date names.
fn instant_of(rendered: &str) -> SystemTime {
    let date = DateTime::from_str(rendered, Format::HttpDate)
        .expect("the response's Last-Modified must be an HTTP date");
    SystemTime::UNIX_EPOCH + Duration::from_secs(date.secs().unsigned_abs())
}

/// The rows: every one of the four members on its own, in both senses, and the combinations
/// where a tag member and a date member disagree about the same source.
fn rows(etag: &str, last_modified: SystemTime) -> Vec<Row> {
    // Three instants the dates are built from: the source's own modification instant, one a
    // minute before it, and one well after the server's clock — a date no copy can be judged
    // against, because the instant has not happened.
    let at_the_source = http_date(last_modified);
    let before_the_source = http_date(last_modified - Duration::from_secs(60));
    let after_the_clock = http_date(SystemTime::now() + Duration::from_secs(3_600));
    let unquoted = etag.trim_matches('"').to_string();
    vec![
        Row {
            case: "if-match naming the source's own tag",
            conditions: vec![("x-amz-copy-source-if-match", etag.to_string())],
            answered: Answered::Copied,
        },
        Row {
            case: "if-match naming another representation",
            conditions: vec![("x-amz-copy-source-if-match", OTHER_TAG.to_string())],
            answered: Answered::Refused(COPY_SOURCE_IF_MATCH_CONDITION),
        },
        Row {
            case: "if-none-match naming the source's own tag",
            conditions: vec![("x-amz-copy-source-if-none-match", etag.to_string())],
            answered: Answered::Refused(COPY_SOURCE_IF_NONE_MATCH_CONDITION),
        },
        Row {
            case: "if-none-match naming another representation",
            conditions: vec![("x-amz-copy-source-if-none-match", OTHER_TAG.to_string())],
            answered: Answered::Copied,
        },
        Row {
            case: "if-unmodified-since at the source's own instant",
            conditions: vec![(
                "x-amz-copy-source-if-unmodified-since",
                at_the_source.clone(),
            )],
            answered: Answered::Copied,
        },
        Row {
            case: "if-unmodified-since before the source was written",
            conditions: vec![(
                "x-amz-copy-source-if-unmodified-since",
                before_the_source.clone(),
            )],
            answered: Answered::Refused(COPY_SOURCE_IF_UNMODIFIED_SINCE_CONDITION),
        },
        Row {
            case: "if-unmodified-since later than the server's clock",
            conditions: vec![(
                "x-amz-copy-source-if-unmodified-since",
                after_the_clock.clone(),
            )],
            answered: Answered::Copied,
        },
        Row {
            case: "if-modified-since before the source was written",
            conditions: vec![(
                "x-amz-copy-source-if-modified-since",
                before_the_source.clone(),
            )],
            answered: Answered::Copied,
        },
        Row {
            case: "if-modified-since at the source's own instant",
            conditions: vec![("x-amz-copy-source-if-modified-since", at_the_source.clone())],
            answered: Answered::Refused(COPY_SOURCE_IF_MODIFIED_SINCE_CONDITION),
        },
        // Rule 2: the date has not happened, so it states no condition and the copy runs.
        Row {
            case: "if-modified-since later than the server's clock",
            conditions: vec![(
                "x-amz-copy-source-if-modified-since",
                after_the_clock.clone(),
            )],
            answered: Answered::Copied,
        },
        Row {
            case: "both dates later than the server's clock",
            conditions: vec![
                (
                    "x-amz-copy-source-if-modified-since",
                    after_the_clock.clone(),
                ),
                (
                    "x-amz-copy-source-if-unmodified-since",
                    after_the_clock.clone(),
                ),
            ],
            answered: Answered::Copied,
        },
        // The first documented combination: the tag holds, so the date beside it decides
        // nothing and the copy runs.
        Row {
            case: "if-match holding beside an if-unmodified-since that does not",
            conditions: vec![
                ("x-amz-copy-source-if-match", etag.to_string()),
                (
                    "x-amz-copy-source-if-unmodified-since",
                    before_the_source.clone(),
                ),
            ],
            answered: Answered::Copied,
        },
        // The second: the tag matches (so the condition is false) while the date condition
        // holds, and the refusal is the tag member's.
        Row {
            case: "if-none-match matching beside an if-modified-since that holds",
            conditions: vec![
                ("x-amz-copy-source-if-none-match", etag.to_string()),
                (
                    "x-amz-copy-source-if-modified-since",
                    before_the_source.clone(),
                ),
            ],
            answered: Answered::Refused(COPY_SOURCE_IF_NONE_MATCH_CONDITION),
        },
        // Rule 1 where the two PAIRS are mixed and both fail: `-if-unmodified-since` is
        // evaluated ahead of `-if-none-match` (no `-if-match` is present to decide it), so it
        // is the one the refusal names — and the tag may be written without the quotes a client
        // read it inside.
        Row {
            case: "an unquoted if-none-match matching beside a failing if-unmodified-since",
            conditions: vec![
                ("x-amz-copy-source-if-none-match", unquoted),
                (
                    "x-amz-copy-source-if-unmodified-since",
                    before_the_source.clone(),
                ),
            ],
            answered: Answered::Refused(COPY_SOURCE_IF_UNMODIFIED_SINCE_CONDITION),
        },
        // The same pair with the DATE condition holding: the tag member is then the first
        // evaluated condition that does not hold, so it is the one the refusal names.
        Row {
            case: "an if-none-match matching beside an if-unmodified-since that holds",
            conditions: vec![
                ("x-amz-copy-source-if-none-match", etag.to_string()),
                (
                    "x-amz-copy-source-if-unmodified-since",
                    at_the_source.clone(),
                ),
            ],
            answered: Answered::Refused(COPY_SOURCE_IF_NONE_MATCH_CONDITION),
        },
        // And with an `-if-match` present, the date it pairs with is not evaluated at all, so
        // the tag member that does not hold is still the one the refusal names.
        Row {
            case: "a failing if-match beside a failing if-unmodified-since",
            conditions: vec![
                ("x-amz-copy-source-if-match", OTHER_TAG.to_string()),
                (
                    "x-amz-copy-source-if-unmodified-since",
                    before_the_source.clone(),
                ),
            ],
            answered: Answered::Refused(COPY_SOURCE_IF_MATCH_CONDITION),
        },
        Row {
            case: "a failing if-match beside a failing if-none-match",
            conditions: vec![
                ("x-amz-copy-source-if-match", OTHER_TAG.to_string()),
                ("x-amz-copy-source-if-none-match", etag.to_string()),
            ],
            answered: Answered::Refused(COPY_SOURCE_IF_MATCH_CONDITION),
        },
        Row {
            case: "a failing if-none-match beside a failing if-modified-since",
            conditions: vec![
                ("x-amz-copy-source-if-none-match", etag.to_string()),
                ("x-amz-copy-source-if-modified-since", at_the_source),
            ],
            answered: Answered::Refused(COPY_SOURCE_IF_NONE_MATCH_CONDITION),
        },
    ]
}

/// `PUT /<bucket>/<key>` carrying `x-amz-copy-source` — `CopyObject`.
async fn copy_object(
    router: &MultiServiceRouter,
    bucket_name: &str,
    key: &str,
    copy_source: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let mut all: Vec<(&str, &str)> = vec![("x-amz-copy-source", copy_source)];
    all.extend_from_slice(headers);
    send_bytes(
        router,
        "PUT",
        &format!("/{bucket_name}/{key}"),
        &all,
        b"",
    )
    .await
}

/// RULE: the copy-source conditions are evaluated in HTTP's own precedence order and the
/// refusal names the first evaluated condition that did not hold; a `-if-modified-since` later
/// than the server's clock states no condition at all.
#[tokio::test]
async fn a_copy_source_condition_is_judged_by_the_member_that_states_it() {
    let router = router();
    let name = "copy-source-conditions";
    bucket(&router, name).await;

    let source_key = "source.bin";
    let written = put_object(&router, name, source_key, BODY, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the copy source must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let etag = written
        .header("etag")
        .expect("a write must report the entity tag of what it stored");
    // The source's own modification instant, read off the metadata read rather than from this
    // test's clock, so every date below is built from what the store recorded.
    let headed = head_object(&router, name, source_key, "", &[]).await;
    let last_modified = instant_of(
        &headed
            .header("last-modified")
            .expect("a metadata read must report when the version was written"),
    );
    let copy_source = format!("/{name}/{source_key}");

    for (index, row) in rows(&etag, last_modified).into_iter().enumerate() {
        let Row {
            case,
            conditions,
            answered,
        } = row;
        let headers: Vec<(&str, &str)> = conditions
            .iter()
            .map(|(header, value)| (*header, value.as_str()))
            .collect();

        // `CopyObject`: the whole source, under a key of this row's own.
        let destination = format!("copies/{index}.bin");
        let copied = copy_object(&router, name, &destination, &copy_source, &headers).await;

        // `UploadPartCopy`: the same four members, on the copy that records a PART.
        let part_key = format!("parts/{index}.bin");
        let upload_id = initiate(&router, name, &part_key).await;
        let part = upload_part_copy(
            &router,
            name,
            &part_key,
            &upload_id,
            1,
            &copy_source,
            &headers,
        )
        .await;

        for (operation, answer, result) in [
            ("CopyObject", &copied, "CopyObjectResult"),
            ("UploadPartCopy", &part, "CopyPartResult"),
        ] {
            match answered {
                Answered::Copied => {
                    assert_eq!(
                        answer.status,
                        200,
                        "case {case:?} on {operation}: expected HTTP 200, got {} with body {:?}",
                        answer.status,
                        text(answer)
                    );
                    assert!(
                        text(answer).contains(result),
                        "case {case:?} on {operation}: a copy that ran answers its {result}, got \
                         {:?}",
                        text(answer)
                    );
                }
                Answered::Refused(condition) => {
                    assert_eq!(
                        answer.status,
                        412,
                        "case {case:?} on {operation}: expected HTTP 412, got {} with body {:?}",
                        answer.status,
                        text(answer)
                    );
                    assert_eq!(
                        answer.error_code(),
                        PRECONDITION_FAILED_CODE,
                        "case {case:?} on {operation}: expected the code \
                         {PRECONDITION_FAILED_CODE:?}, got {:?}",
                        answer.error_code()
                    );
                    assert_eq!(
                        answer.error_message(),
                        PRECONDITION_FAILED_MESSAGE,
                        "case {case:?} on {operation}: expected the sentence \
                         {PRECONDITION_FAILED_MESSAGE:?}, got {:?}",
                        answer.error_message()
                    );
                    assert_eq!(
                        answer.element("Condition").as_deref(),
                        Some(condition),
                        "case {case:?} on {operation}: expected <Condition> {condition:?}, got {:?}",
                        answer.element("Condition")
                    );
                }
            }
        }

        // Rule 3: a refused copy takes nothing, so the destination key holds an object only
        // where the copy ran.
        let read = get_object(&router, name, &destination, "", &[]).await;
        let expected = match answered {
            Answered::Copied => 200,
            Answered::Refused(_) => 404,
        };
        assert_eq!(
            read.status,
            expected,
            "case {case:?}: expected a read of the destination to answer {expected}, got {} with \
             body {:?}",
            read.status,
            text(&read)
        );
    }
}
