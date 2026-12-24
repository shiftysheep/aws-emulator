// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `versionId` ARGUMENT of every version-addressed object
//! SUB-RESOURCE call — the tag set, the ACL, the Object Lock legal hold and retention, and
//! the restore.
//!
//! Every assertion drives a real HTTP request through the router (the harness, the bucket
//! builders and the payload builders are the ones [`super::bucket_lifecycle`],
//! [`super::object_legal_hold`], [`super::object_retention`] and the suites beside them
//! already own), so what is pinned is the wire behaviour — status, code, message and the
//! contextual members of the error document — rather than any handler's internals.
//!
//! The rule under test: a `versionId` that is not SHAPED like a version id S3 issues names no
//! version of any object in any bucket, so every operation binding that query parameter
//! refuses the ARGUMENT before it looks the version up — HTTP 400 `InvalidArgument` with
//! `Invalid version id specified`, naming the parameter in `<ArgumentName>` and echoing the
//! rejected token in `<ArgumentValue>` — which is what leaves HTTP 404 `NoSuchVersion` for a
//! well-formed id the bucket holds no version for. The shape is the published one: the
//! literal `null`, or a token between `state::VERSION_ID_CHARS` and
//! `state::MAX_VERSION_ID_CHARS` characters, each an ASCII alphanumeric or one of `-`, `_` —
//! the URL-safe Base64 alphabet an issued id is written in — that is neither the one value no
//! issuer mints (the zero token) nor the hexadecimal digest an entity tag is written in.
//!
//! The parameter is the same one on every row:
//! `smithy_query(query="operation",operation="GetObjectTagging,PutObjectTagging,DeleteObjectTagging,GetObjectAcl,PutObjectAcl,GetObjectRetention,PutObjectRetention,GetObjectLegalHold,PutObjectLegalHold,RestoreObject",model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
//! reports `VersionId: {target: "ObjectVersionId", httpQuery: "versionId"}` for each of the
//! ten, so one classification serves all of them. The single-object reads and the delete
//! ([`super::version_id_classification`]) hold the same rule from the other side.

use service_com_amazonaws_s3_amazons3::state::{
    GOVERNANCE_RETENTION_MODE, LEGAL_HOLD_ON_STATUS, MAX_VERSION_ID_CHARS, VERSION_ID_CHARS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::bucket_tagging::{tag, tagging_payload};
use super::object_and_tagging_roundtrip::{put_object, text};
use super::object_legal_hold::{legal_hold_payload, lock_enabled_bucket};
use super::object_retention::{now_seconds, retention_payload, ONE_HOUR};
use super::object_subresource_version_id::acls_enabled;
use super::restore_and_retention_event_bus_details::restore_payload;

/// The bucket every row is driven against: Object Lock enabled, which is what a legal hold
/// and a retention need and which enables the versioning every `versionId` addresses a
/// version in.
const BUCKET: &str = "version-addressed-subresource-arguments";

/// The key every row addresses.
const KEY: &str = "addressed/subject.bin";

/// The bytes the object is written with: the classification of a `versionId` has nothing to
/// do with what the version holds, so one payload serves every row.
const BODY: &[u8] = b"addressed";

/// What a refused ARGUMENT answers (Amazon S3 "Error responses": `InvalidArgument`, HTTP
/// 400), spelled out here rather than read from the crate's constants so the test pins the
/// wire text a client branches on.
const INVALID_ARGUMENT: (u16, &str, &str) = (400, "InvalidArgument", "Invalid version id specified");

/// What a well-formed id naming no stored version answers instead: the version's own 404.
const NO_SUCH_VERSION: (u16, &str, &str) = (
    404,
    "NoSuchVersion",
    "The specified version does not exist.",
);

/// The request field the refusal names in `<ArgumentName>`: the query parameter each of the
/// ten operations binds its `VersionId` from.
const VERSION_ID_ARGUMENT: &str = "versionId";

/// One version-addressed sub-resource call: the operation's name, the method and
/// sub-resource of its route, and the headers and body a well-formed request of it carries.
struct Call {
    operation: &'static str,
    method: &'static str,
    subresource: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    body: String,
}

/// The ten operations that bind one `versionId` query parameter and address a sub-resource
/// of an object with it: both halves of the ACL, all three of the tag set, both halves of
/// each Object Lock control, and the restore.
///
/// Every row carries a request that would be SERVED were the version it names a stored one,
/// so what each answer reports is the `versionId` and nothing else about the request.
fn calls() -> Vec<Call> {
    let retention = retention_payload(
        Some(GOVERNANCE_RETENTION_MODE),
        Some(now_seconds() + 48 * ONE_HOUR),
    );
    vec![
        Call {
            operation: "GetObjectTagging",
            method: "GET",
            subresource: "tagging",
            headers: Vec::new(),
            body: String::new(),
        },
        Call {
            operation: "PutObjectTagging",
            method: "PUT",
            subresource: "tagging",
            headers: Vec::new(),
            body: tagging_payload(&[tag("owner", "argument-suite")]),
        },
        Call {
            operation: "DeleteObjectTagging",
            method: "DELETE",
            subresource: "tagging",
            headers: Vec::new(),
            body: String::new(),
        },
        Call {
            operation: "GetObjectAcl",
            method: "GET",
            subresource: "acl",
            headers: Vec::new(),
            body: String::new(),
        },
        Call {
            operation: "PutObjectAcl",
            method: "PUT",
            subresource: "acl",
            headers: vec![("x-amz-acl", "private")],
            body: String::new(),
        },
        Call {
            operation: "GetObjectRetention",
            method: "GET",
            subresource: "retention",
            headers: Vec::new(),
            body: String::new(),
        },
        Call {
            operation: "PutObjectRetention",
            method: "PUT",
            subresource: "retention",
            headers: Vec::new(),
            body: retention,
        },
        Call {
            operation: "GetObjectLegalHold",
            method: "GET",
            subresource: "legal-hold",
            headers: Vec::new(),
            body: String::new(),
        },
        Call {
            operation: "PutObjectLegalHold",
            method: "PUT",
            subresource: "legal-hold",
            headers: Vec::new(),
            body: legal_hold_payload(Some(LEGAL_HOLD_ON_STATUS)),
        },
        Call {
            operation: "RestoreObject",
            method: "POST",
            subresource: "restore",
            headers: Vec::new(),
            body: restore_payload(1, None),
        },
    ]
}

/// Drive `call` at the version `version_id` names.
async fn drive(router: &MultiServiceRouter, call: &Call, version_id: &str) -> Answer {
    send(
        router,
        call.method,
        &format!(
            "/{BUCKET}/{KEY}?{}&versionId={version_id}",
            call.subresource
        ),
        &call.headers,
        &call.body,
    )
    .await
}

/// One row of the classification table: the case name, the token the request carries, and
/// whether that token is one a version id may be written as.
type Row = (String, String, bool);

/// `version_id` with ONE of its characters changed for another of the same class, so the
/// token keeps the width and the alphabet it had and is no longer the one that was issued.
fn altered(version_id: &str) -> String {
    version_id
        .chars()
        .enumerate()
        .map(|(position, character)| match (position, character) {
            (5, 'q') => 'r',
            (5, _) => 'q',
            (_, character) => character,
        })
        .collect()
}

/// The tokens every call is driven with, paired with whether the shape rule holds them.
///
/// The rows differ along what the rule generalises over: LENGTH inside the published range
/// (its minimum, a width between the bounds, its maximum) and outside it at both ends (one
/// character, one short of the minimum, one past the maximum), the ALPHABET at a width inside
/// the range (the alphanumerics and the `-`, `_` the shape holds, against an ASCII
/// punctuation mark and the `.` it does not), the one token whose VALUE no issuer mints — the
/// zero one,
/// written as nothing but the alphabet's zero digit — the tokens of another FORM this
/// service publishes (an object's entity tag, as a hexadecimal digest and as the multipart
/// digest with the part count appended), and a token of the ISSUER's own form carrying a
/// character it was not handed out with, which `minted` is altered into.
fn rows(minted: &str) -> Vec<Row> {
    let min = VERSION_ID_CHARS;
    let max = MAX_VERSION_ID_CHARS;
    let between = min + 4;
    let mut rows: Vec<Row> = Vec::new();

    for (case, id) in [
        ("at the minimum width", "z".repeat(min)),
        ("between the published widths", "y".repeat(between)),
        ("at the maximum width", "x".repeat(max)),
        (
            "carrying each character the shape holds beside the alphanumerics",
            format!("{}-_", "w".repeat(min - 2)),
        ),
        (
            // The published example of a version id, which is what a client that stored one
            // against the real service hands back.
            "the published example of an issued id",
            "3HL4kqtJlcpXroDTDmJ_RGrmHJ1PyFCY".to_string(),
        ),
    ] {
        let width = id.chars().count();
        assert!(
            (min..=max).contains(&width),
            "case {case:?}: every well-formed row must be within the published widths, got \
             {width}"
        );
        rows.push((format!("well formed, {case}"), id, true));
    }

    for (case, id) in [
        ("a single character", "x".to_string()),
        (
            "one character short of the minimum",
            "z".repeat(min - 1),
        ),
        ("one character past the maximum", "v".repeat(max + 1)),
        ("a word that is no id", "not-a-version".to_string()),
        (
            "an exclamation mark, at a width the shape holds",
            format!("{}!", "z".repeat(min - 1)),
        ),
        (
            // The one character of the UNRESERVED set the URL-safe Base64 alphabet an issued
            // id is written in does not hold.
            "a full stop, at a width the shape holds",
            format!("{}.", "z".repeat(min - 1)),
        ),
        ("the zero token, at the minimum width", "A".repeat(min)),
        ("the zero token, wider", "A".repeat(between)),
        (
            // The entity tag of an object one write stored: the hexadecimal digest form,
            // which identifies the object's DATA and names no version of it.
            "an entity tag's digest",
            "0123456789abcdef0123456789abcdef".to_string(),
        ),
        (
            // The tag of an object a multipart upload assembled: the same digest with the
            // part count S3 appends to it.
            "a multipart entity tag",
            "0123456789abcdef0123456789abcdef-3".to_string(),
        ),
        (
            // An id this store really minted with ONE of its characters changed: a token of
            // the issuer's own form that the issuer never handed out, which is a request to
            // correct rather than a version that is gone.
            "an altered copy of an id this store minted",
            altered(minted),
        ),
    ] {
        rows.push((format!("malformed, {case}"), id, false));
    }

    rows
}

#[tokio::test]
async fn a_version_addressed_subresource_refuses_a_malformed_version_id_before_looking_it_up() {
    let router = router();
    lock_enabled_bucket(&router, BUCKET).await;
    // Without this the bucket's Object Ownership setting refuses the ACL rows before
    // anything about the version they addressed can be observed.
    acls_enabled(&router, BUCKET).await;
    let written = put_object(&router, BUCKET, KEY, BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let minted = written
        .header("x-amz-version-id")
        .expect("a versioning-enabled bucket reports the version id it minted");

    let calls = calls();
    for (case, version_id, well_formed) in rows(&minted) {
        assert_ne!(
            version_id, minted,
            "case {case:?}: no row may name the id the store actually minted"
        );
        let (status, code, message) = match well_formed {
            true => NO_SUCH_VERSION,
            false => INVALID_ARGUMENT,
        };

        for call in &calls {
            let operation = call.operation;
            let answer = drive(&router, call, &version_id).await;
            assert_eq!(
                (answer.status, answer.error_code(), answer.error_message()),
                (status, code.to_string(), message.to_string()),
                "case {case:?}/{operation}: expected HTTP {status} {code:?} {message:?} for \
                 {version_id:?}, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            // The refused ARGUMENT names the field the caller has to correct and echoes the
            // token it rejected; the absent VERSION is about a resource, so it names neither.
            let expected_argument = match well_formed {
                true => (None, None),
                false => (
                    Some(VERSION_ID_ARGUMENT.to_string()),
                    Some(version_id.clone()),
                ),
            };
            assert_eq!(
                (answer.element("ArgumentName"), answer.element("ArgumentValue")),
                expected_argument,
                "case {case:?}/{operation}: expected the pair {expected_argument:?}, got \
                 {:?}/{:?}",
                answer.element("ArgumentName"),
                answer.element("ArgumentValue")
            );
        }
    }

    // The id the store DID mint is served throughout, so every row above failed on the token
    // it carried rather than on the `versionId` parameter being refused outright.
    for (operation, subresource) in [("GetObjectTagging", "tagging"), ("GetObjectAcl", "acl")] {
        let served = send(
            &router,
            "GET",
            &format!("/{BUCKET}/{KEY}?{subresource}&versionId={minted}"),
            &[],
            "",
        )
        .await;
        assert_eq!(
            served.status, 200,
            "{operation}: the minted version must still be addressable, got {} with body {:?}",
            served.status,
            text(&served)
        );
    }
}
