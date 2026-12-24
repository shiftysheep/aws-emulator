// SPDX-License-Identifier: CC0-1.0

//! What a read answered `304 Not Modified` reports for the HEADERS THIS REQUEST asked about:
//! the `response-*` overrides in its query, and the part count of a part-scoped read.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns), so what is pinned is the wire behaviour rather than any
//! handler's internals. `HeadObject` "has the same options as a GET operation on an object", so
//! every row is driven through both reads.
//!
//! The rule under test, asserted over a SET of inputs rather than one request, and the
//! companion of the one [`super::not_modified_object_metadata`] pins about the object's own
//! stored metadata:
//!
//! > A 304 answers the same REQUEST the matching 200 would, so it reports the same headers that
//! > 200 would report — the `response-*` overrides this request carried ("Sets the
//! > `Content-Disposition` header of the response", and so on for each,
//! > `GetObjectRequest$ResponseContentDisposition` and its siblings) and the part count of a
//! > part-scoped read ("this value is only returned if you specify `partNumber` in your request
//! > and the object was uploaded as a multipart upload", `$PartsCount`) included — minus the
//! > fields that describe the content it does not send.
//!
//! Its sources: a 304 "MUST NOT generate content" while the server "MUST generate any of the
//! following header fields that would have been sent in a 200 (OK) response to the same
//! request" (RFC 9110 §15.4.5), because a cache that receives one "updates the stored response
//! with the new field values" (RFC 9111 §4.3.4); the members and their bindings are
//! `smithy_query(query="operation",operation="GetObject,HeadObject")`.
//!
//! No expected value is pasted: every row compares what the 304 carried with what a SERVED read
//! of the SAME request carries, so what is pinned is that the two agree.

use super::bucket_lifecycle::{router, Answer};
use super::multipart_upload_completion::{completion_payload, complete, initiate, upload_part};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_conditional_reads::head_object;

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"revalidated-overridden-representation";

/// The headers a 304 reports for the request that asked about them, each named by the output
/// member that binds it.
const REPORTED: [&str; 5] = [
    "cache-control",
    "content-disposition",
    "content-encoding",
    "content-language",
    "expires",
];

/// The header the part count travels on (`PartsCount: {httpHeader:
/// "x-amz-mp-parts-count"}`).
const PARTS_COUNT: &str = "x-amz-mp-parts-count";

/// The header a 304 must NOT report: it describes the representation the answer carries none of.
const WITHHELD: &str = "content-type";

/// The `response-*` query a row sends, and the headers it overrides. Each parameter is spelled
/// as the model binds it (`ResponseCacheControl: {httpQuery: "response-cache-control"}` and its
/// siblings).
const OVERRIDES: &str = "?response-cache-control=max-age%3D600\
                         &response-content-disposition=attachment%3B%20filename%3D%22r.txt%22\
                         &response-content-encoding=gzip\
                         &response-content-language=fr-CA\
                         &response-expires=Thu%2C%2031%20Dec%202037%2023%3A59%3A59%20GMT";

/// One row: the case, the key the read is of, and the query it carries.
type Row = (&'static str, String, &'static str);

#[tokio::test]
async fn a_not_modified_read_reports_the_headers_its_own_request_asked_about() {
    let router = router();
    let name = "revalidate-response-headers";
    bucket(&router, name).await;

    // An object carrying every descriptor the rule covers, so a row can be answered off the
    // STORED value...
    let stored_key = "described.bin";
    let described = put_object(
        &router,
        name,
        stored_key,
        BODY,
        &[
            ("cache-control", "max-age=120, must-revalidate"),
            ("content-disposition", "inline; filename=\"q1.txt\""),
            ("content-encoding", "identity"),
            ("content-language", "en-GB"),
            ("content-type", "text/plain"),
        ],
    )
    .await;
    // ...and one carrying none of them, so an override is answered off the REQUEST alone.
    let bare_key = "bare.bin";
    let bare = put_object(&router, name, bare_key, BODY, &[]).await;
    for (what, written) in [("the described object", &described), ("the bare object", &bare)] {
        assert_eq!(
            written.status,
            200,
            "case {what:?}: the object must be stored first, got {} with body {:?}",
            written.status,
            text(written)
        );
    }

    // And a MULTIPART object, the only kind a read reports a part count of: one part, assembled
    // through the upload the parts were recorded into.
    let multipart_key = "assembled.bin";
    let upload_id = initiate(&router, name, multipart_key).await;
    let part = upload_part(&router, name, multipart_key, &upload_id, 1, BODY).await;
    let assembled = complete(
        &router,
        name,
        multipart_key,
        &upload_id,
        &completion_payload(&[(1, part)]),
        &[],
    )
    .await;
    assert_eq!(
        assembled.status,
        200,
        "the multipart object must be assembled first, got {} with body {:?}",
        assembled.status,
        text(&assembled)
    );

    // The rows differ along the object the read is of and the query it carries: the stored
    // descriptors alone, the overrides over an object that carries them, the overrides over an
    // object that carries none, and the part-scoped read of the assembled object.
    let rows: Vec<Row> = vec![
        ("the stored descriptors", stored_key.to_string(), ""),
        ("the overrides over them", stored_key.to_string(), OVERRIDES),
        (
            "the overrides over an object carrying none",
            bare_key.to_string(),
            OVERRIDES,
        ),
        (
            "a part-scoped read of a multipart object",
            multipart_key.to_string(),
            "?partNumber=1",
        ),
    ];

    for (case, key, query) in rows {
        // What a SERVED read of the SAME request reports, which is what the 304 has to agree
        // with. Its entity tag is what makes the next read a 304.
        let served = get_object(&router, name, &key, query, &[]).await;
        assert!(
            (200..300).contains(&served.status),
            "case {case:?}: a read with no condition must be served, got {} with body {:?}",
            served.status,
            text(&served)
        );
        let etag = served
            .header("etag")
            .expect("a served read must report the entity tag of the representation");
        let conditions = [("if-none-match", etag.as_str())];

        let read = get_object(&router, name, &key, query, &conditions).await;
        let headed = head_object(&router, name, &key, query, &conditions).await;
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
            for header in REPORTED.iter().chain([&PARTS_COUNT]) {
                assert_eq!(
                    answer.header(header),
                    served.header(header),
                    "case {case:?} on {operation}: a 304 must report {header} as the served read \
                     does ({:?}), got {:?}",
                    served.header(header),
                    answer.header(header)
                );
            }
            assert_eq!(
                answer.header(WITHHELD),
                None,
                "case {case:?} on {operation}: a 304 describes no representation, so it carries \
                 no {WITHHELD}, got {:?}",
                answer.header(WITHHELD)
            );
        }
    }

    // And what those headers hold where the request overrode them: the values the query asked
    // for, which is what a cache refreshing its copy takes away.
    let refreshed: Answer = {
        let served = get_object(&router, name, stored_key, OVERRIDES, &[]).await;
        let etag = served
            .header("etag")
            .expect("a served read must report the entity tag of the representation");
        get_object(
            &router,
            name,
            stored_key,
            OVERRIDES,
            &[("if-none-match", etag.as_str())],
        )
        .await
    };
    for (header, expected) in [
        ("cache-control", "max-age=600"),
        ("content-disposition", "attachment; filename=\"r.txt\""),
        ("content-encoding", "gzip"),
        ("content-language", "fr-CA"),
        ("expires", "Thu, 31 Dec 2037 23:59:59 GMT"),
    ] {
        assert_eq!(
            refreshed.header(header).as_deref(),
            Some(expected),
            "case \"the headers a 304 refreshes\": expected {header} = {expected:?}, got {:?}",
            refreshed.header(header)
        );
    }
    // The part count is reported for the read that asked about a part and for no other, exactly
    // as it is on the served read: the assembled object has one part, so that is what a
    // revalidation of a part-scoped read refreshes.
    let part_scoped = get_object(&router, name, multipart_key, "?partNumber=1", &[]).await;
    let part_etag = part_scoped
        .header("etag")
        .expect("a served read must report the entity tag of the representation");
    let part_revalidated = get_object(
        &router,
        name,
        multipart_key,
        "?partNumber=1",
        &[("if-none-match", part_etag.as_str())],
    )
    .await;
    assert_eq!(
        part_revalidated.header(PARTS_COUNT).as_deref(),
        Some("1"),
        "case \"a part-scoped read of a multipart object\": expected {PARTS_COUNT} = \"1\", got \
         {:?}",
        part_revalidated.header(PARTS_COUNT)
    );
    let whole = get_object(&router, name, multipart_key, "", &[]).await;
    let whole_etag = whole
        .header("etag")
        .expect("a served read must report the entity tag of the representation");
    let revalidated = get_object(
        &router,
        name,
        multipart_key,
        "",
        &[("if-none-match", whole_etag.as_str())],
    )
    .await;
    assert_eq!(
        revalidated.header(PARTS_COUNT),
        None,
        "case \"a whole-object read of a multipart object\": no part was asked about, so no \
         {PARTS_COUNT} is reported, got {:?}",
        revalidated.header(PARTS_COUNT)
    );
}
