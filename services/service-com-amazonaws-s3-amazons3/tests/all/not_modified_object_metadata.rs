// SPDX-License-Identifier: CC0-1.0

//! What a `304 Not Modified` answer reports ABOUT the version it resolved, beside the validators
//! of the representation the caller already holds.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`], [`super::object_and_tagging_roundtrip`] and
//! [`super::object_conditional_reads`] already own), so what is pinned is the wire behaviour
//! rather than any handler's internals. `HeadObject` "has the same options as a GET operation on
//! an object", so every row is driven through both reads.
//!
//! The rule under test, asserted over a SET of inputs rather than one request:
//!
//! > A read answered 304 reports the same METADATA about the version it resolved as the matching
//! > 200 would, minus the fields that describe the content it does not send. Which headers those
//! > are comes from the output members the reads bind: `CacheControl` (`Cache-Control`),
//! > `Expires`, `Metadata` (`httpPrefixHeaders "x-amz-meta-"`) and `TagCount`
//! > (`x-amz-tagging-count`) state properties of the stored VERSION, while `ContentType`,
//! > `ContentLength` and `ContentRange` describe a representation this answer carries none of.
//!
//! Its sources: a 304 "MUST NOT generate content" and the server "MUST generate any of the
//! following header fields that would have been sent in a 200 (OK) response to the same request:
//! Content-Location, Date, ETag, and Vary; Cache-Control and Expires" (RFC 9110 §15.4.5), because
//! a cache that receives one "updates the stored response with the new field values" (RFC 9111
//! §4.3.4) — so a client revalidating with `If-None-Match` refreshes the object's metadata from
//! this answer rather than losing it; the members and their bindings are
//! `smithy_query(query="operation",operation="GetObject,HeadObject")`; and "Return the object
//! only if its entity tag (ETag) is different from the one specified in this header; otherwise,
//! return a 304 Not Modified error" (`GetObjectRequest$IfNoneMatch`).
//!
//! The values themselves are never pasted: every row compares what the 304 carried with what a
//! SERVED read of the same object carries, so what is pinned is that the two agree.

use std::time::{Duration, SystemTime};

use super::bucket_lifecycle::{router, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_conditional_reads::{head_object, http_date};

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"revalidated-representation";

/// The headers a 304 must report about the version it resolved — the metadata of the object
/// itself, each named by the output member that binds it.
const REPORTED: [&str; 5] = [
    "cache-control",
    "expires",
    "x-amz-tagging-count",
    "x-amz-meta-color",
    "x-amz-meta-note",
];

/// The headers it must NOT report: they describe the representation a 304 carries none of.
const WITHHELD: [&str; 2] = ["content-type", "content-range"];

/// One row of the table: the case, the object the read is of, and the conditional headers that
/// make the answer a 304.
type Row = (&'static str, &'static str, Vec<(&'static str, String)>);

#[tokio::test]
async fn a_not_modified_read_reports_the_metadata_of_the_version_it_resolved() {
    let router = router();
    let name = "revalidate-metadata";
    bucket(&router, name).await;

    // An object carrying every kind of metadata the rule covers: the two caching directives, two
    // user-defined pairs (one of them an encoded word, the form a client states text outside
    // US-ASCII in) and a tag set of two tags — beside the content type a 304 must withhold.
    let expires = http_date(SystemTime::now() + Duration::from_secs(3_600));
    let rich = put_object(
        &router,
        name,
        "rich.bin",
        BODY,
        &[
            ("cache-control", "max-age=120, must-revalidate"),
            ("expires", expires.as_str()),
            ("content-type", "text/plain"),
            ("x-amz-meta-color", "blue"),
            ("x-amz-meta-note", "=?UTF-8?Q?caf=C3=A9?="),
            ("x-amz-tagging", "team=storage&tier=hot"),
        ],
    )
    .await;
    // And one carrying none of it, so what the answer reports is read off the OBJECT rather than
    // written for every 304 alike.
    let bare = put_object(&router, name, "bare.bin", BODY, &[]).await;
    for (what, written) in [("the object with metadata", &rich), ("the bare object", &bare)] {
        assert_eq!(
            written.status,
            200,
            "case {what:?}: the object must be stored first, got {} with body {:?}",
            written.status,
            text(written)
        );
    }

    // The rows differ along the object the read is of and the CONDITION that makes the answer a
    // 304: the entity tag of the representation the caller holds, the wildcard that names any
    // representation, and a date the version was not modified after.
    let at_this_read = http_date(SystemTime::now());
    let etag = rich
        .header("etag")
        .expect("a write must report the entity tag of what it stored");
    let bare_etag = bare
        .header("etag")
        .expect("a write must report the entity tag of what it stored");
    let rows: Vec<Row> = vec![
        (
            "If-None-Match naming the representation's own tag",
            "rich.bin",
            vec![("if-none-match", etag.clone())],
        ),
        (
            "If-None-Match as the wildcard",
            "rich.bin",
            vec![("if-none-match", "*".to_string())],
        ),
        (
            "If-Modified-Since at the instant of this read",
            "rich.bin",
            vec![("if-modified-since", at_this_read.clone())],
        ),
        (
            "an object carrying none of this metadata",
            "bare.bin",
            vec![("if-none-match", bare_etag.clone())],
        ),
    ];

    for (case, key, conditions) in rows {
        let headers: Vec<(&str, &str)> = conditions
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        // What a SERVED read of the same object reports, which is what the 304 has to agree with.
        let served = get_object(&router, name, key, "", &[]).await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: a read with no condition must be served, got {} with body {:?}",
            served.status,
            text(&served)
        );

        let read = get_object(&router, name, key, "", &headers).await;
        let headed = head_object(&router, name, key, "", &headers).await;
        for (operation, answer) in [("GetObject", &read), ("HeadObject", &headed)] {
            assert_eq!(
                answer.status,
                304,
                "case {case:?} on {operation}: expected HTTP 304, got {} with body {:?}",
                answer.status,
                text(answer)
            );
            assert!(
                answer.body.is_empty(),
                "case {case:?} on {operation}: a 304 carries no content, got {:?}",
                text(answer)
            );
            for header in REPORTED {
                assert_eq!(
                    answer.header(header),
                    served.header(header),
                    "case {case:?} on {operation}: a 304 must report {header} as the served read \
                     does ({:?}), got {:?}",
                    served.header(header),
                    answer.header(header)
                );
            }
            for header in WITHHELD {
                assert_eq!(
                    answer.header(header),
                    None,
                    "case {case:?} on {operation}: a 304 describes no representation, so it \
                     carries no {header}, got {:?}",
                    answer.header(header)
                );
            }
        }
    }

    // And what those headers hold for the object that has them: the metadata as the write stored
    // it, which is what a cache refreshing its copy takes away.
    let refreshed = get_object(
        &router,
        name,
        "rich.bin",
        "",
        &[("if-none-match", etag.as_str())],
    )
    .await;
    for (header, expected) in [
        ("cache-control", "max-age=120, must-revalidate"),
        ("expires", expires.as_str()),
        // "The number of tags, if any, on the object" (`GetObjectOutput$TagCount`) — the two the
        // write's `x-amz-tagging` carried.
        ("x-amz-tagging-count", "2"),
        ("x-amz-meta-color", "blue"),
        // The pair's value as a read states it: the word's own text is what the object holds, and
        // a response field cannot carry that text, so what comes back is the `Q` word of it —
        // which is the very word this write sent, the canonical spelling of that text.
        ("x-amz-meta-note", "=?UTF-8?Q?caf=C3=A9?="),
    ] {
        assert_eq!(
            refreshed.header(header).as_deref(),
            Some(expected),
            "case \"the metadata a 304 refreshes\": expected {header} = {expected:?}, got {:?}",
            refreshed.header(header)
        );
    }
    // The bare object's answer carries none of them, so none of this is a constant of the status.
    let bare_answer: Answer = get_object(
        &router,
        name,
        "bare.bin",
        "",
        &[("if-none-match", bare_etag.as_str())],
    )
    .await;
    for header in REPORTED {
        assert_eq!(
            bare_answer.header(header),
            None,
            "case \"an object carrying none of this metadata\": expected no {header}, got {:?}",
            bare_answer.header(header)
        );
    }
    // What RFC 9110 requires of every 304 is still there: the validators of the representation.
    assert_eq!(
        bare_answer.header("etag").as_deref(),
        Some(bare_etag.as_str()),
        "case \"an object carrying none of this metadata\": a 304 reports the entity tag, got {:?}",
        bare_answer.header("etag")
    );
    assert!(
        bare_answer.header("last-modified").is_some(),
        "case \"an object carrying none of this metadata\": a 304 reports when the representation \
         was written, got {:?}",
        bare_answer.header("last-modified")
    );
}
