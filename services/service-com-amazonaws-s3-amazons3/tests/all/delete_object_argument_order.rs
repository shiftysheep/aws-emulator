// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER `DeleteObject` judges a request in: the SHAPE of the
//! arguments it carries before the address those arguments name is resolved.
//!
//! The rule under test, stated over the class rather than over one request: an operation reads
//! the arguments of a request before it resolves the resource they address, so a `versionId`
//! that is not shaped like a version id S3 issues is reported as the malformed ARGUMENT it is —
//! HTTP 400 `InvalidArgument`, naming the `versionId` parameter and echoing the token — whatever
//! the address would have resolved to and whatever else the request asks of it. A delete that
//! carries a conditional `If-Match` is the case that tells the two apart: the condition is
//! judged against the version the request addresses, so a request whose version id cannot be
//! read has nothing to judge it against, and answering "that key is not there" would tell a
//! caller deleting "if present" that there was nothing to delete when what it sent was a
//! programming error.
//!
//! What is NOT changed by that order is asserted beside it: a version id of the published shape
//! IS an address, so a conditional delete naming one the bucket holds no version of still
//! answers the absence, and an unconditional one still answers the delete's own no-op success.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour a client sees.

use service_com_amazonaws_s3_amazons3::state::{MAX_VERSION_ID_CHARS, VERSION_ID_CHARS};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_versioning::set_versioning;

/// The key the stored object is written under, and one no write ever addressed.
const HELD_KEY: &str = "held.bin";
const ABSENT_KEY: &str = "never-written.bin";

/// The sentence S3 refuses a token that is not shaped like a version id with.
const INVALID_VERSION_ID: &str = "Invalid version id specified";

/// The sentence it refuses a `versionId` stated with no text at all with: a parameter that
/// names nothing is a different fault from one that names something that is no version id.
const EMPTY_VERSION_ID: &str = "Version id cannot be the empty string";

/// `DELETE /<bucket>/<key>?versionId=<id>` with `headers` — the request whose judgement order
/// this suite is about.
async fn delete_version(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    version_id: &str,
    headers: &[(&str, &str)],
) -> Answer {
    super::bucket_lifecycle::send_bytes(
        router,
        "DELETE",
        &format!("/{bucket}/{key}?versionId={version_id}"),
        headers,
        b"",
    )
    .await
}

/// The conditions a delete may carry beside its `versionId`, each one a reason the handler
/// would otherwise resolve the address before reading the argument.
///
/// Source: `smithy_query(query="operation",operation="DeleteObject")`, whose conditional member
/// `IfMatch` binds the `If-Match` header; the rows differ along the forms an entity tag is
/// stated in (quoted, as the header publishes it, and bare) and along whether any object
/// carries the tag at all — none of which is reached, the version the condition would be
/// judged against being named by an argument that cannot be read.
const CONDITIONS: &[(&str, &[(&str, &str)])] = &[
    ("no condition at all", &[]),
    (
        "an If-Match naming a quoted entity tag",
        &[("if-match", "\"0123456789abcdef0123456789abcdef\"")],
    ),
    (
        "an If-Match naming a bare entity tag",
        &[("if-match", "0123456789abcdef0123456789abcdef")],
    ),
    (
        "an If-Match naming a tag no object carries",
        &[("if-match", "\"ffffffffffffffffffffffffffffffff\"")],
    ),
];

/// The tokens that are not shaped like a version id, with the sentence each earns.
///
/// The rows differ along what the shape rule generalises over: WIDTH outside the published
/// range at both ends (a single character, one past the maximum), the ALPHABET (a character the
/// URL-safe Base64 alphabet an issued id is written in does not hold), the one VALUE no issuer
/// mints (the zero token) and the token of another published FORM (an object's entity tag) —
/// and the parameter stated with no text at all, which names nothing rather than something
/// wrong.
fn malformed_tokens() -> Vec<(&'static str, String, &'static str)> {
    vec![
        ("a single character", "x".to_string(), INVALID_VERSION_ID),
        (
            "one character past the maximum width",
            "v".repeat(MAX_VERSION_ID_CHARS + 1),
            INVALID_VERSION_ID,
        ),
        (
            "a character outside the alphabet",
            format!("{}!", "z".repeat(VERSION_ID_CHARS - 1)),
            INVALID_VERSION_ID,
        ),
        (
            "the zero token",
            "A".repeat(VERSION_ID_CHARS),
            INVALID_VERSION_ID,
        ),
        (
            "an entity tag's digest",
            "0123456789abcdef0123456789abcdef".to_string(),
            INVALID_VERSION_ID,
        ),
        ("stated with no text at all", String::new(), EMPTY_VERSION_ID),
    ]
}

#[tokio::test]
async fn a_version_id_that_is_no_version_id_is_refused_before_the_address_is_resolved() {
    let router = router();
    let name = "delete-object-argument-order";
    bucket(&router, name).await;
    set_versioning(&router, name, "Enabled").await;
    let written = put_object(&router, name, HELD_KEY, b"held", &[]).await;
    assert_eq!(
        written.status,
        200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    for (token_case, version_id, message) in malformed_tokens() {
        for (condition_case, headers) in CONDITIONS {
            // Both addresses: the key a write stored and one no write ever addressed. Neither
            // is resolved, because the argument that names the version cannot be read.
            for key in [HELD_KEY, ABSENT_KEY] {
                let case = format!("{token_case} / {condition_case} / key {key:?}");
                let answer = delete_version(&router, name, key, &version_id, headers).await;
                let body = text(&answer);
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} with body {body:?}",
                    answer.status
                );
                assert_eq!(
                    answer.error_code(),
                    "InvalidArgument",
                    "case {case:?}: expected the code \"InvalidArgument\", got {:?} in {body:?}",
                    answer.error_code()
                );
                assert_eq!(
                    answer.error_message(),
                    message,
                    "case {case:?}: expected the sentence {message:?}, got {:?}",
                    answer.error_message()
                );
                assert_eq!(
                    answer.element("ArgumentName").as_deref(),
                    Some("versionId"),
                    "case {case:?}: expected the refusal to name the versionId parameter, got \
                     {:?} in {body:?}",
                    answer.element("ArgumentName")
                );
                assert_eq!(
                    answer.element("ArgumentValue").as_deref(),
                    Some(version_id.as_str()),
                    "case {case:?}: expected the refusal to echo the token as sent, got {:?} in \
                     {body:?}",
                    answer.element("ArgumentValue")
                );
            }
        }
    }

    // And the other side of the order: a token of the published shape IS an address, so what
    // the delete answers is about the version it names — the absence a CONDITIONAL delete
    // reports, and the no-op success an unconditional one answers.
    let well_formed = "z".repeat(VERSION_ID_CHARS);
    let conditional = delete_version(
        &router,
        name,
        ABSENT_KEY,
        &well_formed,
        &[("if-match", "\"0123456789abcdef0123456789abcdef\"")],
    )
    .await;
    assert_eq!(
        conditional.status,
        404,
        "a readable version id naming no version is still answered about the address, got {} \
         with body {:?}",
        conditional.status,
        text(&conditional)
    );
    assert_eq!(
        conditional.error_code(),
        "NoSuchKey",
        "that absence is the key's own, got {:?} in {:?}",
        conditional.error_code(),
        text(&conditional)
    );
    let unconditional = delete_version(&router, name, ABSENT_KEY, &well_formed, &[]).await;
    assert_eq!(
        unconditional.status,
        204,
        "an unconditional delete of an address holding nothing is this operation's own success, \
         got {} with body {:?}",
        unconditional.status,
        text(&unconditional)
    );
}
