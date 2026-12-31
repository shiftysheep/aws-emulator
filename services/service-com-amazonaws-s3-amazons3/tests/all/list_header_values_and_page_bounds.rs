// SPDX-License-Identifier: CC0-1.0

//! How a request HEADER whose member is a LIST is read, and what a PAGE BOUND past the member
//! its value is written for asks for.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and object suites in this crate own), so what is pinned is the wire
//! behaviour — status, the answer's own elements — rather than any codec's internals.
//!
//! The two rules under test:
//!
//! 1. **A SEPARATOR at the END of a comma-delimited list field closes the list; an empty
//!    element anywhere else carries a name and names nothing.** A header bound to a list member
//!    carries its values comma-delimited, and the text after the last separator may be empty: a
//!    client whose serializer leaves a stray comma at the end names exactly the entries spelled
//!    before it, and the request is served as the one that spelled them cleanly. An element
//!    BETWEEN two separators, or before the first one, is an element the caller wrote and left
//!    empty, which names no field S3 could report, so the request is refused for it (recorded
//!    behaviour of `x-amz-object-attributes`, whose entries name the fields an attributes read
//!    reports: a value ending in a separator is served, while an empty element among the fields
//!    is refused). What the LISTING's own optional-attributes header does with one is not
//!    recorded, and this emulator serves no functionality off that member, so the spellings are
//!    pinned there only against each other.
//! 2. **A page bound larger than the member it is written for can hold asks for no more than
//!    the ceiling the operation pages at.** "Sets the maximum number of parts to return"
//!    (`GetObjectAttributesRequest$MaxParts`) is a MAXIMUM, and a listing answers at most what
//!    it pages at however much larger a figure the caller asked for — so such a request is
//!    served under that ceiling rather than refused with a report about a number that does not
//!    fit a type.
//!
//! The rows span what each rule generalises over: WHERE the empty element sits (leading,
//! doubled in the middle, trailing, several at once) and how many entries the list holds beside
//! it, which list-valued header carries it (the attributes of an object's own read and the
//! optional attributes of a listing), and — for the bound — how far past the member's range the
//! figure is.
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The bytes the object every row reads holds.
const BODY: &[u8] = b"list-header-subject";

/// The key that object is stored under.
const KEY: &str = "attributes/subject.bin";

/// The header `GetObjectAttributes` names the fields it wants in
/// (`smithy_query(query="operation",operation="GetObjectAttributes")` reports
/// `ObjectAttributes: {httpHeader: "x-amz-object-attributes"}`), and two values its
/// `ObjectAttributes` enum publishes (`smithy_query(query="shape",shape="ObjectAttributes")`
/// lists `ETag`, `Checksum`, `ObjectParts`, `StorageClass`, `ObjectSize`).
const OBJECT_ATTRIBUTES_HEADER: &str = "x-amz-object-attributes";

/// The header a LISTING names its optional fields in
/// (`ListObjectsV2Request$OptionalObjectAttributes`), and the one value that enum publishes
/// (`smithy_query(query="shape",shape="OptionalObjectAttributes")`).
const OPTIONAL_ATTRIBUTES_HEADER: &str = "x-amz-optional-object-attributes";
/// See [`OPTIONAL_ATTRIBUTES_HEADER`].
const RESTORE_STATUS: &str = "RestoreStatus";

/// `GET /<bucket>/<key>?attributes` with the attributes header spelled exactly as `header`
/// says — `GetObjectAttributes`.
async fn attributes(router: &MultiServiceRouter, name: &str, header: &str) -> Answer {
    send_bytes(
        router,
        "GET",
        &format!("/{name}/{KEY}?attributes"),
        &[(OBJECT_ATTRIBUTES_HEADER, header)],
        b"",
    )
    .await
}

/// `GET /<bucket>?list-type=2` with the optional-attributes header spelled exactly as
/// `header` says — `ListObjectsV2`.
async fn listing(router: &MultiServiceRouter, name: &str, header: &str) -> Answer {
    send_bytes(
        router,
        "GET",
        &format!("/{name}?list-type=2"),
        &[(OPTIONAL_ATTRIBUTES_HEADER, header)],
        b"",
    )
    .await
}

#[tokio::test]
async fn a_trailing_separator_closes_a_list_header_and_an_empty_element_names_nothing() {
    let router = router();
    let name = "list-header-empty-elements";
    bucket(&router, name).await;
    let stored = put_object(&router, name, KEY, BODY, &[]).await;
    assert_eq!(
        stored.status, 200,
        "the subject object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // Every row names the same two fields, each spelling the list a different way: the clean
    // one, the ones whose stray separator closes the list, and the ones carrying an element the
    // caller wrote and left empty.
    // (case, the header as sent, whether the two fields are what it names)
    let rows: [(&str, &str, bool); 7] = [
        ("the two fields, cleanly", "ETag,ObjectSize", true),
        (
            "the two fields with the space a client writes",
            "ETag, ObjectSize",
            true,
        ),
        ("a trailing comma", "ETag,ObjectSize,", true),
        ("a trailing comma and a space", "ETag, ObjectSize, ", true),
        ("a leading comma", ",ETag,ObjectSize", false),
        ("a doubled comma between them", "ETag,,ObjectSize", false),
        (
            "empty elements at both ends and in the middle",
            ",ETag,,ObjectSize,",
            false,
        ),
    ];

    for (case, header, names_the_fields) in rows {
        let answer = attributes(&router, name, header).await;
        if !names_the_fields {
            assert_eq!(
                answer.status, 400,
                "case {case:?}: an element the caller wrote and left empty names no field, so \
                 the read is refused, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            continue;
        }
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a list naming two published fields is served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        // "Fields that you do not specify are not returned" (`…Request$ObjectAttributes`), so
        // the answer carries exactly the two the list named — which is what says the entries
        // around the empty elements were read.
        assert!(
            answer.element("ETag").is_some(),
            "case {case:?}: the answer must carry the ETag the list named, got body {:?}",
            text(&answer)
        );
        assert_eq!(
            answer.element("ObjectSize").as_deref(),
            Some(BODY.len().to_string().as_str()),
            "case {case:?}: the answer must carry the object's size, got {:?} in body {:?}",
            answer.element("ObjectSize"),
            text(&answer)
        );
        assert_eq!(
            answer.element("StorageClass"),
            None,
            "case {case:?}: a field the list did not name is not returned, got {:?}",
            answer.element("StorageClass")
        );
    }

    // The control, which is what keeps the rule from swallowing a value that is really wrong: a
    // list whose only elements are EMPTY names no field at all, and one naming a field outside
    // the published set names no field S3 could report — each refused rather than served.
    for (case, header) in [
        ("a list carrying nothing at all", ""),
        ("a list of empty elements alone", ",,"),
        ("a field outside the published set", "ETag,Nonesuch"),
    ] {
        let refused = attributes(&router, name, header).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
    }

    // And the OTHER list-valued header of this service, which a listing reads its optional
    // fields from: whatever the listing answers the published field with, the spellings
    // carrying a stray comma answer exactly the same. (This emulator does not serve that
    // member's own functionality yet, and no recording says what S3 answers an empty element
    // there, so what the rows share is the answer about the MEMBER rather than one about an
    // attribute name that is not one.)
    let cleanly = listing(&router, name, RESTORE_STATUS).await;
    for (case, header) in [
        ("a trailing comma", format!("{RESTORE_STATUS},")),
        ("a leading comma", format!(",{RESTORE_STATUS}")),
        ("a doubled comma", format!("{RESTORE_STATUS},,{RESTORE_STATUS}")),
    ] {
        let answer = listing(&router, name, &header).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (cleanly.status, cleanly.error_code()),
            "case {case:?}: the spelling {header:?} must be answered exactly as the clean one, \
             got {} / {:?} against {} / {:?}",
            answer.status,
            answer.error_code(),
            cleanly.status,
            cleanly.error_code()
        );
    }
}

#[tokio::test]
async fn a_page_bound_past_the_members_range_is_served_at_the_ceiling() {
    let router = router();
    let name = "page-bound-past-the-range";
    bucket(&router, name).await;
    let stored = put_object(&router, name, KEY, BODY, &[]).await;
    assert_eq!(
        stored.status, 200,
        "the subject object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // The rows differ along how large the bound is: inside the member's range, at the largest
    // figure it holds, one past it, and far past it. Every one of them asks for at most the
    // parts the answer pages at, so every one is served.
    let past_the_range = (i64::from(i32::MAX) + 1).to_string();
    let rows: [(&str, &str); 5] = [
        ("a bound inside the range", "1"),
        ("the ceiling a page of parts carries", "1000"),
        ("the largest figure the member holds", "2147483647"),
        ("one past the largest figure it holds", past_the_range.as_str()),
        ("far past it", "99999999999999999999"),
    ];

    for (case, bound) in rows {
        let answer = send_bytes(
            &router,
            "GET",
            &format!("/{name}/{KEY}?attributes"),
            &[
                (OBJECT_ATTRIBUTES_HEADER, "ETag,ObjectSize"),
                ("x-amz-max-parts", bound),
            ],
            b"",
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a page bound is a maximum, so the read is served, got {} with body \
             {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.element("ObjectSize").as_deref(),
            Some(BODY.len().to_string().as_str()),
            "case {case:?}: the answer must carry the fields the read asked for, got body {:?}",
            text(&answer)
        );
    }
}
