// SPDX-License-Identifier: CC0-1.0

//! A request whose query names MORE THAN ONE sub-resource of the resource it addressed, end to
//! end.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and object suites in this crate own), so what is pinned is the wire
//! behaviour: the status, the error code, the sentence and the argument members.
//!
//! The rule under test, asserted over a SET of queries rather than one call: a sub-resource is
//! selected by the name that follows the `?` of an operation's address, and each such name
//! selects a DIFFERENT resource of that address (`?acl` is the access control list of the
//! object, `?tagging` its tag set). A request naming two of them asks for two resources at once
//! and names no single operation, so S3 refuses it — `InvalidArgument` (400), the sentence
//! listing the resources the request asked for and the `<ArgumentName>` / `<ArgumentValue>` pair
//! naming the resource type and the first of them — rather than serving one of them and
//! dropping the other.
//!
//! The rows differ along WHICH resource the request addresses (an object and a bucket), which
//! sub-resources it names, how many of them (two and three), and the ORDER it states them in —
//! which the answer does not depend on, the names being listed in ascending order (recorded
//! behaviour: a query stating `?torrent` before `partNumber` is refused naming
//! `partNumber, torrent`) — read beside the contrast rows, the queries that name ONE resource
//! and are served: a single
//! sub-resource, a sub-resource beside a modelled query member, and the two names an operation's
//! own address pairs (`?list-type=2` with the SDK's `x-id` call marker, and the Select data
//! plane's `?select&select-type=2`).

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The code such a request is refused with, and that code's status.
const INVALID_ARGUMENT: &str = "InvalidArgument";
const INVALID_ARGUMENT_STATUS: u16 = 400;

/// The request field S3's document reports as the argument it rejected: the KIND of resource the
/// query asked for, which is what two sub-resource names disagree about.
const RESOURCE_TYPE_ARGUMENT: &str = "ResourceType";

/// The object every row of the object table addresses.
const KEY: &str = "conflicting.bin";

/// `GET <path>` through the router.
async fn get(router: &MultiServiceRouter, path: &str) -> Answer {
    send(router, "GET", path, &[], "").await
}

#[tokio::test]
async fn a_query_naming_two_subresources_of_one_address_is_refused_for_those_parameters() {
    let router = router();
    let name = "conflicting-subresources";
    bucket(&router, name).await;
    let written = put_object(&router, name, KEY, b"held", &[]).await;
    assert_eq!(
        written.status, 200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // (case, the request path, the resources the sentence lists, in ascending order)
    let rows: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "an object's acl and its tag set",
            format!("/{name}/{KEY}?acl&tagging"),
            vec!["acl", "tagging"],
        ),
        (
            "the same two the other way round",
            format!("/{name}/{KEY}?tagging&acl"),
            vec!["acl", "tagging"],
        ),
        (
            "three of an object's sub-resources at once",
            format!("/{name}/{KEY}?acl&tagging&torrent"),
            vec!["acl", "tagging", "torrent"],
        ),
        (
            "an object's acl beside the SDK's call marker and its tag set",
            format!("/{name}/{KEY}?acl&x-id=GetObjectAcl&tagging"),
            vec!["acl", "tagging"],
        ),
        (
            "a bucket's acl and its policy",
            format!("/{name}?acl&policy"),
            vec!["acl", "policy"],
        ),
        (
            "a bucket's versioning and its website configuration",
            format!("/{name}?versioning&website"),
            vec!["versioning", "website"],
        ),
    ];

    for (case, path, named) in rows {
        let answer = get(&router, &path).await;
        assert_eq!(
            answer.status,
            INVALID_ARGUMENT_STATUS,
            "case {case:?}: expected HTTP {INVALID_ARGUMENT_STATUS}, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            INVALID_ARGUMENT,
            "case {case:?}: expected the {INVALID_ARGUMENT:?} code, got {:?}",
            answer.error_code()
        );
        let expected = format!("Conflicting query string parameters: {}", named.join(", "));
        assert_eq!(
            answer.error_message(),
            expected,
            "case {case:?}: expected the sentence {expected:?}, got {:?}",
            answer.error_message()
        );
        assert_eq!(
            answer.element("ArgumentName").as_deref(),
            Some(RESOURCE_TYPE_ARGUMENT),
            "case {case:?}: the envelope must name the argument it rejected, got {:?} in {:?}",
            answer.element("ArgumentName"),
            text(&answer)
        );
        assert_eq!(
            answer.element("ArgumentValue").as_deref(),
            named.first().copied(),
            "case {case:?}: the envelope must name the first resource it listed, got \
             {:?} in {:?}",
            answer.element("ArgumentValue"),
            text(&answer)
        );
    }
}

#[tokio::test]
async fn a_query_naming_one_resource_of_its_address_is_served() {
    let router = router();
    let name = "one-subresource-at-a-time";
    bucket(&router, name).await;
    let written = put_object(&router, name, KEY, b"held", &[]).await;
    assert_eq!(
        written.status, 200,
        "the object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // Every one of these names a single resource of its address, so each is served: a lone
    // sub-resource, one beside a modelled query member, one beside the SDK's call marker, the
    // two names a listing's own address carries, and a read with no sub-resource at all.
    let served: Vec<(&str, String)> = vec![
        ("an object's acl alone", format!("/{name}/{KEY}?acl")),
        ("an object's tag set alone", format!("/{name}/{KEY}?tagging")),
        (
            "an object's tag set beside a modelled query member",
            format!("/{name}/{KEY}?tagging&versionId=null"),
        ),
        (
            "an object's acl beside the SDK's call marker",
            format!("/{name}/{KEY}?acl&x-id=GetObjectAcl"),
        ),
        (
            "a listing, whose own address pairs two names",
            format!("/{name}?list-type=2&x-id=ListObjectsV2"),
        ),
        ("the object itself", format!("/{name}/{KEY}")),
        (
            "the object itself, with the SDK's call marker",
            format!("/{name}/{KEY}?x-id=GetObject"),
        ),
    ];
    for (case, path) in served {
        let answer = get(&router, &path).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: a query naming one resource is served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
    }
}
