// SPDX-License-Identifier: CC0-1.0

//! `RenameObject`: WHICH member a refused rename names, and in WHICH ORDER the refusals are
//! decided.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns) and reads the error document off the wire, so what is
//! pinned is the envelope a client branches on — the status, the `<Code>`, the `<Message>` and
//! the member that names the subject (`<Condition>`, `<Key>`, `<ArgumentName>` /
//! `<ArgumentValue>`) — rather than any handler's internals.
//!
//! The rules under test, each asserted over a SET of inputs:
//!
//! 1. A 412 `PreconditionFailed` names in its `<Condition>` the GENERIC condition the request
//!    stated — `If-Match`, `If-None-Match`, `If-Modified-Since` or `If-Unmodified-Since`, the
//!    four HTTP conditions RFC 9110 §13.1 defines — and never the request header the member is
//!    bound to. A rename states its SOURCE conditions in headers of its own
//!    (`smithy_query(query="operation",operation="RenameObject")` reports `SourceIfMatch:
//!    {httpHeader: "x-amz-rename-source-if-match"}` and the three beside it) and its DESTINATION
//!    conditions in the standard headers (`DestinationIfMatch: {httpHeader: "If-Match"}`, …);
//!    the prefix is how a rename says WHICH representation it means, which is not part of the
//!    condition's own name.
//! 2. Whether the object a condition is about is THERE is decided before the condition is
//!    judged: a rename whose source the bucket does not hold is `NoSuchKey` (404) whatever
//!    conditions the request carries, and a rename whose source IS there is judged on them —
//!    a condition is a condition OF a representation, so there is nothing to judge until the
//!    representation is resolved.
//! 3. A member refused for the VALUE IT CARRIES is refused from the request alone, before any
//!    of that state is read: `InvalidArgument` (400) with the sentence naming what the value
//!    failed to be and the `<ArgumentName>` / `<ArgumentValue>` pair naming the member as the
//!    API publishes it and echoing the value as sent.
//!
//! Every date a row states is built HERE from the object's own `Last-Modified` and from the
//! clock, and every entity tag from the object's own `ETag`, so no row pastes a recorded value.

use std::time::{Duration, SystemTime};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use service_com_amazonaws_s3_amazons3::service::object_write::RENAME_SOURCE_HEADER;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::router;
use super::directory_bucket_renames::{rename_object, stored};
use super::directory_bucket_sessions_and_appends::directory_bucket;
use super::object_and_tagging_roundtrip::{put_object, text};
use super::object_conditional_reads::{head_object, http_date};

/// The zone every directory bucket in this suite is placed in.
const ZONE: &str = "use1-az4";

/// The bytes the object a row renames holds.
const SOURCE_BODY: &[u8] = b"rename-refusal-source-payload";

/// The bytes a destination that already holds an object holds — other bytes, so the two keys
/// carry different entity tags.
const DESTINATION_BODY: &[u8] = b"rename-refusal-destination-payload";

/// An entity tag of the right form that neither key holds: the digest of the EMPTY
/// representation, which no row stores. A row naming it names a representation that is not
/// there.
const OTHER_TAG: &str = "\"d41d8cd98f00b204e9800998ecf8427e\"";

/// The `ETag` and the `Last-Modified` the object at `key` reports, read back through
/// `HeadObject` — so every tag and date a row states comes from the stored object rather than
/// from a constant.
async fn representation(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> (String, SystemTime) {
    let head = head_object(router, bucket, key, "", &[]).await;
    assert_eq!(
        head.status, 200,
        "the object {key:?} must be stored first, got {} for its HEAD",
        head.status
    );
    let etag = head
        .header("etag")
        .unwrap_or_else(|| panic!("the object {key:?} must report an ETag"));
    let rendered = head
        .header("last-modified")
        .unwrap_or_else(|| panic!("the object {key:?} must report a Last-Modified"));
    let date = DateTime::from_str(&rendered, Format::HttpDate)
        .unwrap_or_else(|_| panic!("Last-Modified {rendered:?} must be an HTTP date"));
    (
        etag,
        SystemTime::UNIX_EPOCH + Duration::from_secs(date.secs().unsigned_abs()),
    )
}

/// WHICH representation a row's condition is about — the one whose entity tag and modification
/// instant the value it states is built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum About {
    /// The object being renamed, named by `x-amz-rename-source`.
    Source,
    /// The name the object is being renamed to.
    Destination,
}

/// What a row's conditional header STATES about that representation.
#[derive(Debug, Clone, Copy)]
enum Stated {
    /// An entity tag neither key carries ([`OTHER_TAG`]).
    AnotherTag,
    /// The entity tag the representation itself carries.
    ItsOwnTag,
    /// The wildcard, which "denote[s] a match of any ETag" (`DeleteObjectRequest$IfMatch`).
    AnyTag,
    /// The representation's own modification instant, as an HTTP-date.
    ItsOwnInstant,
    /// A minute before that instant.
    BeforeIt,
}

impl Stated {
    /// The value the header carries, built from the representation the condition is about.
    fn rendered(self, etag: &str, last_modified: SystemTime) -> String {
        match self {
            Self::AnotherTag => OTHER_TAG.to_string(),
            Self::ItsOwnTag => etag.to_string(),
            Self::AnyTag => "*".to_string(),
            Self::ItsOwnInstant => http_date(last_modified),
            Self::BeforeIt => http_date(last_modified - Duration::from_secs(60)),
        }
    }
}

/// One row of the condition table.
struct ConditionRow {
    case: &'static str,
    /// The header the condition arrives on.
    header: &'static str,
    about: About,
    stated: Stated,
    /// Whether the destination key already holds an object when the rename is sent.
    destination_held: bool,
    /// The `<Condition>` the refusal must name.
    condition: &'static str,
}

/// RULE 1: a rename refused for a condition answers 412 `PreconditionFailed` naming in its
/// `<Condition>` the generic HTTP condition the request stated, whichever representation the
/// condition was about — so a source condition, which arrives in a header of this operation's
/// own, is reported by the same name a destination condition in the standard header is.
///
/// RULE 2, in its other direction: a source the bucket DOES hold is judged on the conditions
/// the request states about it, so such a rename is the 412 and not a not-found.
///
/// The rows differ along which representation the condition is about (source and destination),
/// which of the four conditions it is, what the value states (another tag, the representation's
/// own tag, the wildcard, its own instant, an earlier one) and whether the destination holds an
/// object at all.
#[tokio::test]
async fn a_refused_rename_names_the_generic_condition_that_did_not_hold() {
    let router = router();
    let name = format!("renameconditionmembers--{ZONE}--x-s3");
    directory_bucket(&router, &name, ZONE).await;

    let rows: [ConditionRow; 10] = [
        ConditionRow {
            case: "a source tag the object does not carry",
            header: "x-amz-rename-source-if-match",
            about: About::Source,
            stated: Stated::AnotherTag,
            destination_held: false,
            condition: "If-Match",
        },
        ConditionRow {
            case: "a source if-none-match naming the object's own tag",
            header: "x-amz-rename-source-if-none-match",
            about: About::Source,
            stated: Stated::ItsOwnTag,
            destination_held: false,
            condition: "If-None-Match",
        },
        ConditionRow {
            case: "a source if-none-match naming any tag",
            header: "x-amz-rename-source-if-none-match",
            about: About::Source,
            stated: Stated::AnyTag,
            destination_held: false,
            condition: "If-None-Match",
        },
        ConditionRow {
            // The object was last modified AT that instant, so it has not been modified SINCE
            // it.
            case: "a source if-modified-since at the object's own instant",
            header: "x-amz-rename-source-if-modified-since",
            about: About::Source,
            stated: Stated::ItsOwnInstant,
            destination_held: false,
            condition: "If-Modified-Since",
        },
        ConditionRow {
            case: "a source if-unmodified-since before the object's own instant",
            header: "x-amz-rename-source-if-unmodified-since",
            about: About::Source,
            stated: Stated::BeforeIt,
            destination_held: false,
            condition: "If-Unmodified-Since",
        },
        ConditionRow {
            case: "a destination tag the held object does not carry",
            header: "If-Match",
            about: About::Destination,
            stated: Stated::AnotherTag,
            destination_held: true,
            condition: "If-Match",
        },
        ConditionRow {
            // "If the object does exist when you send a request with If-None-Match:*, the S3
            // API will return a 412 Precondition Failed error"
            // (`RenameObjectRequest$DestinationIfNoneMatch`).
            case: "a destination if-none-match onto a name that is taken",
            header: "If-None-Match",
            about: About::Destination,
            stated: Stated::AnyTag,
            destination_held: true,
            condition: "If-None-Match",
        },
        ConditionRow {
            case: "a destination if-modified-since at the held object's own instant",
            header: "If-Modified-Since",
            about: About::Destination,
            stated: Stated::ItsOwnInstant,
            destination_held: true,
            condition: "If-Modified-Since",
        },
        ConditionRow {
            case: "a destination if-unmodified-since before the held object's own instant",
            header: "If-Unmodified-Since",
            about: About::Destination,
            stated: Stated::BeforeIt,
            destination_held: true,
            condition: "If-Unmodified-Since",
        },
        ConditionRow {
            // A tag is the tag OF a representation, and the destination holds none — which
            // RFC 9110 §13.1.1 gives the same 412 as a tag that does not match.
            case: "a destination tag onto a name holding nothing",
            header: "If-Match",
            about: About::Destination,
            stated: Stated::AnyTag,
            destination_held: false,
            condition: "If-Match",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let source_key = format!("conditions/{index}/source.txt");
        let destination_key = format!("conditions/{index}/destination.txt");
        let put = put_object(&router, &name, &source_key, SOURCE_BODY, &[]).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: the source must be stored first, got {} with body {:?}",
            put.status,
            text(&put)
        );
        if row.destination_held {
            let held = put_object(&router, &name, &destination_key, DESTINATION_BODY, &[]).await;
            assert_eq!(
                held.status, 200,
                "case {case:?}: the destination must be stored first, got {} with body {:?}",
                held.status,
                text(&held)
            );
        }

        // The representation the condition is about: the destination's own when it holds one,
        // and otherwise the source's (a wildcard, which is what such a row states, names no
        // representation of its own).
        let read = match row.about {
            About::Destination if row.destination_held => &destination_key,
            _ => &source_key,
        };
        let (etag, last_modified) = representation(&router, &name, read).await;
        let value = row.stated.rendered(&etag, last_modified);

        let refused = rename_object(
            &router,
            &name,
            &destination_key,
            &source_key,
            &[(row.header, value.as_str())],
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (412, "PreconditionFailed"),
            "case {case:?}: expected 412 PreconditionFailed, got {} {:?} with body {:?}",
            refused.status,
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            "At least one of the pre-conditions you specified did not hold",
            "case {case:?}: expected the sentence that code publishes, got {:?}",
            refused.error_message()
        );
        assert_eq!(
            refused.element("Condition").as_deref(),
            Some(row.condition),
            "case {case:?}: expected <Condition> {:?}, got {:?} with body {:?}",
            row.condition,
            refused.element("Condition"),
            text(&refused)
        );

        // A refused rename moves nothing: the source is where it was and the destination holds
        // exactly what it held before.
        assert_eq!(
            stored(&router, &name, &source_key).await.as_deref(),
            Some(String::from_utf8_lossy(SOURCE_BODY).as_ref()),
            "case {case:?}: the source must still hold its bytes, got {:?}",
            stored(&router, &name, &source_key).await
        );
        let expected_destination = row
            .destination_held
            .then(|| String::from_utf8_lossy(DESTINATION_BODY).to_string());
        assert_eq!(
            stored(&router, &name, &destination_key).await,
            expected_destination,
            "case {case:?}: the destination must be left as it was, got {:?}",
            stored(&router, &name, &destination_key).await
        );
    }
}

/// One row of the absent-source table: the case, the source as the request states it, and the
/// conditions it carries.
type AbsentRow<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>);

/// One row of the refused-argument table: the case, the headers carried beside the empty
/// source, and whether the destination key already holds an object.
type ArgumentRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, bool);

/// RULE 2: a rename whose source the bucket does not hold is `NoSuchKey` (404) — naming the
/// source as the request stated it in `<Key>` — whatever conditions the request carries about
/// either representation, because a condition is a condition OF a representation and there is
/// none to judge.
///
/// The rows differ along the conditions carried (each of the four source members, one that
/// would hold against an object and one that would not, a destination condition, and none at
/// all) and along the FORM the source value takes (the bare name, a bucket-qualified name, a
/// name with a leading slash, a name with directories in it) — each of which names a key this
/// bucket does not hold.
#[tokio::test]
async fn an_absent_source_is_not_found_whatever_conditions_the_rename_states() {
    let router = router();
    let name = format!("renameabsentsource--{ZONE}--x-s3");
    directory_bucket(&router, &name, ZONE).await;

    // Dates built from the clock alone: no object is there to date them against.
    let now = http_date(SystemTime::now());
    let an_hour_ago = http_date(SystemTime::now() - Duration::from_secs(3_600));
    let qualified = format!("{name}/absent-qualified.txt");

    // (case, the source as the request states it, the conditions it carries)
    let rows: [AbsentRow<'_>; 7] = [
        ("no condition at all", "absent.txt", vec![]),
        (
            "a source tag, which no absent object can carry",
            &qualified,
            vec![("x-amz-rename-source-if-match", OTHER_TAG)],
        ),
        (
            // A condition that HOLDS against any representation is still judged against none.
            "a source if-none-match, which holds wherever nothing is held",
            "/absent-slashed.txt",
            vec![("x-amz-rename-source-if-none-match", OTHER_TAG)],
        ),
        (
            "a source if-modified-since",
            "logs/2026/absent.log",
            vec![("x-amz-rename-source-if-modified-since", now.as_str())],
        ),
        (
            "a source if-unmodified-since",
            "absent.txt",
            vec![("x-amz-rename-source-if-unmodified-since", an_hour_ago.as_str())],
        ),
        (
            "a destination condition beside a source tag",
            "logs/2026/absent.log",
            vec![
                ("x-amz-rename-source-if-match", OTHER_TAG),
                ("If-None-Match", "*"),
            ],
        ),
        (
            "every source condition at once",
            "/absent-slashed.txt",
            vec![
                ("x-amz-rename-source-if-match", OTHER_TAG),
                ("x-amz-rename-source-if-none-match", OTHER_TAG),
                ("x-amz-rename-source-if-modified-since", now.as_str()),
                ("x-amz-rename-source-if-unmodified-since", an_hour_ago.as_str()),
            ],
        ),
    ];

    for (index, (case, source, headers)) in rows.iter().enumerate() {
        let destination_key = format!("absent/{index}/destination.txt");
        let refused = rename_object(&router, &name, &destination_key, source, headers).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (404, "NoSuchKey"),
            "case {case:?}: expected 404 NoSuchKey, got {} {:?} with body {:?}",
            refused.status,
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            "The specified key does not exist.",
            "case {case:?}: expected the sentence that code publishes, got {:?}",
            refused.error_message()
        );
        assert_eq!(
            refused.element("Key").as_deref(),
            Some(*source),
            "case {case:?}: expected <Key> to name the source as sent, got {:?} with body {:?}",
            refused.element("Key"),
            text(&refused)
        );
        assert_eq!(
            stored(&router, &name, &destination_key).await,
            None,
            "case {case:?}: a refused rename must store nothing at the destination, got {:?}",
            stored(&router, &name, &destination_key).await
        );
    }
}

/// RULE 3: a rename whose `x-amz-rename-source` carries a value that names no object key at all
/// is `InvalidArgument` (400) with the sentence naming what the value failed to be, the
/// `<ArgumentName>` naming the header the member arrives on and the `<ArgumentValue>` echoing
/// the value as sent — decided from the request alone, so nothing about the bucket, the keys or
/// the conditions changes it.
///
/// The rows differ along the rest of the request the refusal is decided ahead of: the
/// conditions it carries, the idempotency token, and whether the destination key already holds
/// an object.
#[tokio::test]
async fn a_source_naming_no_key_names_the_header_and_the_value_as_sent() {
    let router = router();
    let name = format!("renamesourceargument--{ZONE}--x-s3");
    directory_bucket(&router, &name, ZONE).await;

    // (case, the conditions and tokens carried beside the empty source, whether the
    // destination key already holds an object)
    let rows: [ArgumentRow<'_>; 5] = [
        ("the source alone", vec![], false),
        (
            "a source condition beside it",
            vec![("x-amz-rename-source-if-match", OTHER_TAG)],
            false,
        ),
        (
            "a destination condition beside it",
            vec![("If-None-Match", "*")],
            true,
        ),
        (
            "a client token beside it",
            vec![("x-amz-client-token", "token-for-a-sourceless-rename")],
            false,
        ),
        (
            "a destination that already holds an object",
            vec![("x-amz-rename-source-if-none-match", OTHER_TAG)],
            true,
        ),
    ];

    for (index, (case, headers, destination_held)) in rows.iter().enumerate() {
        let destination_key = format!("argument/{index}/destination.txt");
        if *destination_held {
            let held = put_object(&router, &name, &destination_key, DESTINATION_BODY, &[]).await;
            assert_eq!(
                held.status, 200,
                "case {case:?}: the destination must be stored first, got {} with body {:?}",
                held.status,
                text(&held)
            );
        }

        let refused = rename_object(&router, &name, &destination_key, "", headers).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "InvalidArgument"),
            "case {case:?}: expected 400 InvalidArgument, got {} {:?} with body {:?}",
            refused.status,
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            "Invalid rename source object key",
            "case {case:?}: expected the sentence naming what the value failed to be, got {:?}",
            refused.error_message()
        );
        assert_eq!(
            refused.element("ArgumentName").as_deref(),
            Some(RENAME_SOURCE_HEADER),
            "case {case:?}: expected <ArgumentName> to name the source header, got {:?} with \
             body {:?}",
            refused.element("ArgumentName"),
            text(&refused)
        );
        assert_eq!(
            refused.element("ArgumentValue").as_deref(),
            Some(""),
            "case {case:?}: expected <ArgumentValue> to echo the value as sent, got {:?} with \
             body {:?}",
            refused.element("ArgumentValue"),
            text(&refused)
        );

        // Nothing was written and nothing was taken: the destination is exactly as it was.
        let expected_destination =
            destination_held.then(|| String::from_utf8_lossy(DESTINATION_BODY).to_string());
        assert_eq!(
            stored(&router, &name, &destination_key).await,
            expected_destination,
            "case {case:?}: the destination must be left as it was, got {:?}",
            stored(&router, &name, &destination_key).await
        );
    }
}
