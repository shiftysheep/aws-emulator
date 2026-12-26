// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the SUB-RESOURCE a request selects says about the request's own
//! address: the METHOD it was used with, and whether that resource is addressed by a version id
//! at all.
//!
//! Every assertion drives a real HTTP request through the router (the harness and the bucket and
//! object builders are the ones [`super::bucket_lifecycle`], [`super::bucket_replication`] and
//! [`super::object_and_tagging_roundtrip`] already own), so what is pinned is the wire behaviour
//! — status, code, message and the contextual members of the error document — rather than any
//! handler's internals.
//!
//! The rules under test:
//!
//! * a method the selected sub-resource serves NO operation on is refused `MethodNotAllowed`
//!   (405) with the fixed sentence that code publishes and the `<Method>` / `<ResourceType>`
//!   pair naming the method used and the kind of resource it was used against;
//! * a `versionId` stated against a sub-resource no operation of this model addresses by a
//!   version is refused `InvalidArgument` (400) with `This operation does not accept a
//!   version-id.`, naming the `versionId` parameter and echoing the token the request stated;
//! * both are statements about the REQUEST, so they are answered before the bucket, the object
//!   or the version the request names is resolved;
//! * and a malformed `versionId` is likewise judged ahead of the request's own DOCUMENT.
//!
//! Which methods a sub-resource serves and which sub-resources are addressed by a version are
//! read off this model's own route templates, re-derived from the model itself by
//! [`super::subresource_addressing_catalog`]; this suite drives the rule those catalogs state
//! through the wire.

use service_com_amazonaws_s3_amazons3::service::subresource_addressing::resource_type;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::bucket_replication::versioned_bucket;
use super::object_and_tagging_roundtrip::{put_object, text};
use super::object_subresource_version_id::acls_enabled;
use super::object_versioning::delete_object;

/// The bucket the rows that need one are driven against.
const BUCKET: &str = "subresource-addressing";

/// A bucket name this emulator holds NO bucket for, which is what shows the refusals above are
/// answered before the address is resolved.
const ABSENT_BUCKET: &str = "subresource-addressing-absent";

/// The key the object-addressed rows name.
const KEY: &str = "addressed/subject.bin";

/// The bytes the object is written with: neither refusal has anything to do with what the
/// object holds.
const BODY: &[u8] = b"addressed";

/// What a method the resource does not serve answers (Amazon S3 "Error responses":
/// `MethodNotAllowed`, HTTP 405), spelled out here rather than read from the crate's constants
/// so the test pins the wire text a client branches on.
const METHOD_NOT_ALLOWED: (u16, &str, &str) = (
    405,
    "MethodNotAllowed",
    "The specified method is not allowed against this resource.",
);

/// What a `versionId` stated against an operation that takes none answers.
const VERSION_ID_NOT_ACCEPTED: (u16, &str, &str) = (
    400,
    "InvalidArgument",
    "This operation does not accept a version-id.",
);

/// What a `versionId` that is not shaped like a version id answers, wherever it arrives.
const INVALID_VERSION_ID: (u16, &str, &str) =
    (400, "InvalidArgument", "Invalid version id specified");

/// The request field either argument refusal names in `<ArgumentName>`.
const VERSION_ID_ARGUMENT: &str = "versionId";

/// A token of the published version-id shape, which the rows that state one carry: the
/// parameter is refused for being stated at all, not for the token it carries, so one
/// well-formed token serves every row.
const VERSION_ID: &str = "3HL4kqtJlcpXroDTDmJ_RGrmHJ1PyFCY";

/// A token that is NOT shaped like a version id S3 issues (the `.` is written in no alphabet an
/// issued id is written in), which the document-ordering rows carry.
const MALFORMED_VERSION_ID: &str = "3HL4kqtJlcpXroDTDmJ.rmSpXd3dIbrHY";

/// The two headers an answer about a key whose current version is a delete marker carries.
const DELETE_MARKER_HEADER: &str = "x-amz-delete-marker";
/// See [`DELETE_MARKER_HEADER`].
const VERSION_ID_HEADER: &str = "x-amz-version-id";

/// The status and code a key a delete marker hides answers.
const NO_SUCH_KEY: (u16, &str) = (404, "NoSuchKey");

/// Drive one request and report what it answered.
async fn drive(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answer {
    send(router, method, path, headers, body).await
}

#[tokio::test]
async fn a_method_the_subresource_does_not_serve_is_refused_naming_the_method_and_the_resource() {
    let router = router();
    versioned_bucket(&router, BUCKET).await;

    // The rows differ along what the rule generalises over: WHICH sub-resource is selected (a
    // bucket's and an object's, one spelled in one word and one in two), which METHOD it is used
    // with (each of the four this model binds an operation under), whether the sub-resource
    // serves that method at all, and whether the bucket the request addresses exists — which the
    // refusal does not depend on.
    //
    // (case, method, path, refused)
    let rows: [(&str, &str, String, bool); 12] = [
        (
            "a DELETE of a bucket's versioning state",
            "DELETE",
            format!("/{BUCKET}?versioning"),
            true,
        ),
        (
            "the same against a bucket nothing holds",
            "DELETE",
            format!("/{ABSENT_BUCKET}?versioning"),
            true,
        ),
        (
            "a DELETE of a bucket's access control list",
            "DELETE",
            format!("/{BUCKET}?acl"),
            true,
        ),
        (
            "a DELETE of an object's access control list",
            "DELETE",
            format!("/{BUCKET}/{KEY}?acl"),
            true,
        ),
        (
            "a DELETE of a bucket's location",
            "DELETE",
            format!("/{BUCKET}?location"),
            true,
        ),
        (
            "a DELETE of an object's Object Lock retention",
            "DELETE",
            format!("/{BUCKET}/{KEY}?retention"),
            true,
        ),
        (
            "a PUT of a bucket's policy status",
            "PUT",
            format!("/{BUCKET}?policyStatus"),
            true,
        ),
        (
            "a GET of an object's restore, which only POST serves",
            "GET",
            format!("/{BUCKET}/{KEY}?restore"),
            true,
        ),
        // And the methods each of those sub-resources DOES serve, which this refusal must leave
        // alone: a request there is answered about the resource rather than about its method.
        (
            "a GET of the same versioning state",
            "GET",
            format!("/{BUCKET}?versioning"),
            false,
        ),
        (
            "a GET of the same access control list",
            "GET",
            format!("/{BUCKET}?acl"),
            false,
        ),
        (
            "a GET of the same location",
            "GET",
            format!("/{BUCKET}?location"),
            false,
        ),
        (
            "a HEAD of a sub-resource GET serves",
            "HEAD",
            format!("/{BUCKET}?acl"),
            false,
        ),
    ];

    for (case, method, path, refused) in rows {
        let answer = drive(&router, method, &path, &[], "").await;
        if !refused {
            assert_ne!(
                answer.status, METHOD_NOT_ALLOWED.0,
                "case {case:?}: a method the resource serves must not be refused for the \
                 method, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            continue;
        }
        let (status, code, message) = METHOD_NOT_ALLOWED;
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (status, code.to_string(), message.to_string()),
            "case {case:?}: expected HTTP {status} {code:?} {message:?}, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        // The sentence names neither the method nor the resource, so the pair is the whole of
        // what tells a client which of the two to change.
        let subresource = path
            .split_once('?')
            .map(|(_, query)| query)
            .expect("every row of this table selects a sub-resource");
        let expected = (
            Some(method.to_string()),
            Some(resource_type(subresource)),
        );
        assert_eq!(
            (answer.element("Method"), answer.element("ResourceType")),
            expected,
            "case {case:?}: expected the pair {expected:?}, got {:?}/{:?}",
            answer.element("Method"),
            answer.element("ResourceType")
        );
    }
}

#[tokio::test]
async fn a_version_id_an_operation_does_not_accept_is_refused_naming_the_parameter() {
    let router = router();
    versioned_bucket(&router, BUCKET).await;
    let written = put_object(&router, BUCKET, KEY, BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // The rows differ along what the rule generalises over: WHICH sub-resource the version id is
    // stated against (an object's and a bucket's, one that takes no version id and ones that do),
    // the METHOD of the request, where in the query the parameter sits, and whether the bucket
    // exists — which the refusal does not depend on.
    //
    // (case, method, path, refused)
    let rows: [(&str, &str, String, bool); 8] = [
        (
            "a version id on an object's torrent",
            "GET",
            format!("/{BUCKET}/{KEY}?torrent&versionId={VERSION_ID}"),
            true,
        ),
        (
            "the same against a bucket nothing holds",
            "GET",
            format!("/{ABSENT_BUCKET}/{KEY}?torrent&versionId={VERSION_ID}"),
            true,
        ),
        (
            "the same with the parameter stated first",
            "GET",
            format!("/{BUCKET}/{KEY}?versionId={VERSION_ID}&torrent"),
            true,
        ),
        (
            "a version id on a bucket's versioning state",
            "GET",
            format!("/{BUCKET}?versioning&versionId={VERSION_ID}"),
            true,
        ),
        (
            "a version id on a bucket's multipart uploads",
            "GET",
            format!("/{BUCKET}?uploads&versionId={VERSION_ID}"),
            true,
        ),
        // And the sub-resources an operation DOES address by a version, where the same parameter
        // is the address rather than an argument the call cannot take.
        (
            "a version id on an object's access control list",
            "GET",
            format!("/{BUCKET}/{KEY}?acl&versionId={VERSION_ID}"),
            false,
        ),
        (
            "a version id on an object's tag set",
            "GET",
            format!("/{BUCKET}/{KEY}?tagging&versionId={VERSION_ID}"),
            false,
        ),
        (
            "a version id on an object's attributes",
            "GET",
            format!("/{BUCKET}/{KEY}?attributes&versionId={VERSION_ID}"),
            false,
        ),
    ];

    for (case, method, path, refused) in rows {
        let headers: Vec<(&str, &str)> = match path.contains("attributes") {
            true => vec![("x-amz-object-attributes", "ETag")],
            false => Vec::new(),
        };
        let answer = drive(&router, method, &path, &headers, "").await;
        let (status, code, message) = VERSION_ID_NOT_ACCEPTED;
        if !refused {
            assert_ne!(
                (answer.error_code(), answer.error_message()),
                (code.to_string(), message.to_string()),
                "case {case:?}: an operation that takes a version id must not be refused for \
                 stating one, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            continue;
        }
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (status, code.to_string(), message.to_string()),
            "case {case:?}: expected HTTP {status} {code:?} {message:?}, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        let expected = (
            Some(VERSION_ID_ARGUMENT.to_string()),
            Some(VERSION_ID.to_string()),
        );
        assert_eq!(
            (answer.element("ArgumentName"), answer.element("ArgumentValue")),
            expected,
            "case {case:?}: expected the pair {expected:?}, got {:?}/{:?}",
            answer.element("ArgumentName"),
            answer.element("ArgumentValue")
        );
    }
}

#[tokio::test]
async fn a_malformed_version_id_is_refused_ahead_of_the_requests_document() {
    let router = router();
    versioned_bucket(&router, BUCKET).await;
    let written = put_object(&router, BUCKET, KEY, BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // The rows differ along which operation carries both a `versionId` and a DOCUMENT, and along
    // what is wrong with that document: one the published schema cannot READ at all (a boolean,
    // and a number, spelled outside their lexical space) and one it reads and refuses (a target
    // key ARN outside the form its member publishes). Either way the parameter is judged first.
    //
    // (case, method, subresource, document)
    let rows: [(&str, &str, &str, &str); 3] = [
        (
            "a re-encryption whose document states no boolean",
            "PUT",
            "encryption",
            "<ObjectEncryption><SSE-KMS>\
             <KMSKeyArn>arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000</KMSKeyArn>\
             <BucketKeyEnabled>maybe</BucketKeyEnabled></SSE-KMS></ObjectEncryption>",
        ),
        (
            "a re-encryption whose target key names no full KMS key",
            "PUT",
            "encryption",
            "<ObjectEncryption><SSE-KMS><KMSKeyArn>not-an-arn</KMSKeyArn></SSE-KMS>\
             </ObjectEncryption>",
        ),
        (
            "a restore whose document states no number",
            "POST",
            "restore",
            "<RestoreRequest><Days>many</Days></RestoreRequest>",
        ),
    ];

    for (case, method, subresource, document) in rows {
        let answer = drive(
            &router,
            method,
            &format!("/{BUCKET}/{KEY}?{subresource}&versionId={MALFORMED_VERSION_ID}"),
            &[],
            document,
        )
        .await;
        let (status, code, message) = INVALID_VERSION_ID;
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (status, code.to_string(), message.to_string()),
            "case {case:?}: expected HTTP {status} {code:?} {message:?}, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        let expected = (
            Some(VERSION_ID_ARGUMENT.to_string()),
            Some(MALFORMED_VERSION_ID.to_string()),
        );
        assert_eq!(
            (answer.element("ArgumentName"), answer.element("ArgumentValue")),
            expected,
            "case {case:?}: expected the pair {expected:?}, got {:?}/{:?}",
            answer.element("ArgumentName"),
            answer.element("ArgumentValue")
        );
    }
}

/// RULE: a re-encryption of an address the bucket holds no object for names that address in the
/// `<Key>` its `NoSuchKey` document carries — the BUCKET-QUALIFIED path on this operation
/// (recorded behaviour, pinned over a table of key forms by
/// [`super::contextual_refusal_members`]).
#[tokio::test]
async fn a_re_encryption_of_a_key_the_bucket_does_not_hold_names_that_key() {
    let router = router();
    versioned_bucket(&router, BUCKET).await;
    let answer = drive(
        &router,
        "PUT",
        &format!("/{BUCKET}/absent/subject.bin?encryption"),
        &[],
        "<ObjectEncryption><SSE-KMS>\
         <KMSKeyArn>arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000</KMSKeyArn>\
         </SSE-KMS></ObjectEncryption>",
    )
    .await;
    assert_eq!(
        (answer.status, answer.error_code(), answer.element("Key")),
        (
            404,
            "NoSuchKey".to_string(),
            Some(format!("{BUCKET}/absent/subject.bin"))
        ),
        "a re-encryption of an absent key is refused naming the key, got {} with body {:?}",
        answer.status,
        text(&answer)
    );
}

/// One row of the delete-marker table: the case name, the method, and the headers a
/// well-formed request of that half carries.
type MarkerRow = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

#[tokio::test]
async fn a_key_a_delete_marker_hides_names_that_marker_on_the_acl_404() {
    let router = router();
    versioned_bucket(&router, BUCKET).await;
    acls_enabled(&router, BUCKET).await;
    let written = put_object(&router, BUCKET, KEY, BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let removed = delete_object(&router, BUCKET, KEY, "").await;
    assert_eq!(
        removed.status, 204,
        "the delete must lay a marker, got {} with body {:?}",
        removed.status,
        text(&removed)
    );
    let marker = removed
        .header(VERSION_ID_HEADER)
        .expect("a delete on a versioning-enabled bucket reports the marker's own version id");

    // Both halves of the sub-resource: the key holds no object either way, and either answer
    // names the marker that makes it so.
    //
    // (case, method, headers)
    let rows: [MarkerRow; 2] = [
        ("the read of the acl", "GET", &[]),
        ("the write of the acl", "PUT", &[("x-amz-acl", "private")]),
    ];
    for (case, method, headers) in rows {
        let answer = drive(
            &router,
            method,
            &format!("/{BUCKET}/{KEY}?acl"),
            headers,
            "",
        )
        .await;
        let (status, code) = NO_SUCH_KEY;
        assert_eq!(
            (answer.status, answer.error_code()),
            (status, code.to_string()),
            "case {case:?}: expected HTTP {status} {code:?}, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        let expected = (Some("true".to_string()), Some(marker.clone()));
        assert_eq!(
            (
                answer.header(DELETE_MARKER_HEADER),
                answer.header(VERSION_ID_HEADER)
            ),
            expected,
            "case {case:?}: expected the marker headers {expected:?}, got {:?}/{:?}",
            answer.header(DELETE_MARKER_HEADER),
            answer.header(VERSION_ID_HEADER)
        );
    }

    // The version the marker HIDES is still addressable by its own id, so the 404 above is about
    // the key's current version and not about the object being gone.
    let served = drive(
        &router,
        "GET",
        &format!(
            "/{BUCKET}/{KEY}?acl&versionId={}",
            written
                .header(VERSION_ID_HEADER)
                .expect("the write reports the version id it minted")
        ),
        &[],
        "",
    )
    .await;
    assert_eq!(
        served.status, 200,
        "the hidden version must still be addressable, got {} with body {:?}",
        served.status,
        text(&served)
    );
}
