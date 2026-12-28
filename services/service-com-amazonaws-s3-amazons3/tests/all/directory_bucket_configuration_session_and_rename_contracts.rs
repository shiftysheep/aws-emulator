// SPDX-License-Identifier: CC0-1.0

//! S3 Express One Zone: what a directory bucket's CREATE document has to state, what a session
//! on one reports, and what a rename's source names.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and object suites in this crate already own), so what is pinned is the wire
//! behaviour — status, error code, `<Message>`, the members an error document carries and the
//! response headers.
//!
//! The rules under test, with their sources:
//!
//! * a create that places a DIRECTORY bucket states the pair of containers that place it and
//!   the redundancy the bucket is kept with: a configuration missing one of them is refused by
//!   naming the element it is missing, and one that states the Region a bucket is created in
//!   (`CreateBucketConfiguration$LocationConstraint`, whose "functionality is not supported for
//!   directory buckets") BESIDE the `Location` that places it in a zone (which "is only
//!   supported by directory buckets") states two placements for one bucket, which is no
//!   configuration the published schema declares — the document did not validate;
//! * `CreateSession` reports the encryption the session was established under, which for a
//!   directory bucket carrying no encryption configuration of its own is the SSE-S3 default
//!   every directory bucket is encrypted with, and it reads the mode the request names however
//!   the client CASED it ("either `ReadWrite` or `ReadOnly`",
//!   `CreateSessionRequest$SessionMode`);
//! * the `Expiration` a directory bucket reports for an object is the fixed token that class
//!   states a member it does not implement by ("object expiration information is not returned in
//!   directory buckets", `GetObjectOutput$Expiration`) — the answer is the bucket CLASS's, so
//!   every operation whose output documents the member reports it, the writes that store the
//!   object as much as the reads that serve it;
//! * a rename's `x-amz-rename-source` names the KEY of the source object in full, no segment of
//!   which is read as a bucket, and a rename that states no source at all is refused by naming
//!   the header it is missing.

use service_com_amazonaws_s3_amazons3::service::object_write::MISSING_RENAME_SOURCE_MESSAGE;
use service_com_amazonaws_s3_amazons3::state::DIRECTORY_BUCKET_UNIMPLEMENTED_EXPIRATION;

use super::bucket_lifecycle::{router, send, send_bytes};
use super::directory_bucket_sessions_and_appends::{create_directory_bucket, directory_bucket};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_conditional_reads::head_object;

/// The zone every directory bucket in this suite is placed in, and the Region its endpoint
/// serves (the harness signs for `us-east-1`).
const ZONE: &str = "use1-az4";

/// The encryption a directory bucket carrying no configuration of its own protects objects
/// with: "server-side encryption with Amazon S3 managed keys (SSE-S3) … is the default
/// encryption configuration for every bucket" (`ServerSideEncryption`'s own documentation).
const DEFAULT_ENCRYPTION: &str = "AES256";

/// The response header the `Expiration` member travels in.
const EXPIRATION_HEADER: &str = "x-amz-expiration";

/// One create-configuration row: the case, the document, and what the create must answer —
/// `None` for a create that is served, or the code and sentence it is refused with.
type ConfigurationRow = (
    &'static str,
    String,
    Option<(&'static str, &'static str)>,
);

/// A `CreateBucketConfiguration` built from the elements a row states, in the order the model
/// declares the container's members.
fn configuration(
    location_constraint: Option<&str>,
    zone_id: Option<&str>,
    data_redundancy: Option<&str>,
    bucket_type: Option<&str>,
) -> String {
    let element = |name: &str, value: Option<&str>| match value {
        Some(value) => format!("<{name}>{value}</{name}>"),
        None => String::new(),
    };
    let location = zone_id.map_or_else(String::new, |zone_id| {
        format!("<Location><Type>AvailabilityZone</Type><Name>{zone_id}</Name></Location>")
    });
    let bucket_info = match (data_redundancy, bucket_type) {
        (None, None) => String::new(),
        _ => format!(
            "<Bucket>{}{}</Bucket>",
            element("DataRedundancy", data_redundancy),
            element("Type", bucket_type)
        ),
    };
    format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         {}{location}{bucket_info}</CreateBucketConfiguration>",
        element("LocationConstraint", location_constraint)
    )
}

/// RULE: a create that places a directory bucket states the two containers that place it and
/// the redundancy the bucket is kept with; a configuration missing one of those elements is
/// refused by NAMING it, and one that states a Region beside the zone states two placements for
/// one bucket, which is a document that did not validate.
///
/// The rows differ along which element the configuration leaves out and which it states beside
/// the others — the generalisation being WHICH element is missing or contradictory, not one
/// document.
#[tokio::test]
async fn a_directory_create_states_its_placement_and_its_redundancy() {
    let router = router();

    let rows: [ConfigurationRow; 9] = [
        (
            "every element the placement needs",
            configuration(
                None,
                Some(ZONE),
                Some("SingleAvailabilityZone"),
                Some("Directory"),
            ),
            None,
        ),
        (
            "no DataRedundancy",
            configuration(None, Some(ZONE), None, Some("Directory")),
            Some((
                "InvalidRequest",
                "Missing DataRedundancy in Bucket Configuration.",
            )),
        ),
        (
            "no Bucket container at all",
            configuration(None, Some(ZONE), None, None),
            Some((
                "InvalidRequest",
                "Missing Bucket element in Bucket Configuration.",
            )),
        ),
        (
            "no Location container at all",
            configuration(None, None, Some("SingleAvailabilityZone"), Some("Directory")),
            Some((
                "InvalidRequest",
                "Missing Location element in Bucket Configuration.",
            )),
        ),
        (
            "a Region stated beside the zone",
            configuration(
                Some("us-east-1"),
                Some(ZONE),
                Some("SingleAvailabilityZone"),
                Some("Directory"),
            ),
            Some((
                "MalformedXML",
                "The XML you provided was not well-formed or did not validate against our \
                 published schema",
            )),
        ),
        (
            // The same two placements under a Region the model's own enum DOES publish: which
            // Regions that enum names is no part of what a document states, so both are the
            // one document fault. (`us-east-1` above is the Region
            // `BucketLocationConstraint` publishes no value for, whose value is withheld from
            // the codec, so the two rows together pin that the reading is enum-independent.)
            "a published Region stated beside the zone",
            configuration(
                Some("eu-west-1"),
                Some(ZONE),
                Some("SingleAvailabilityZone"),
                Some("Directory"),
            ),
            Some((
                "MalformedXML",
                "The XML you provided was not well-formed or did not validate against our \
                 published schema",
            )),
        ),
        (
            "another Region stated beside the zone",
            configuration(
                Some("us-west-2"),
                Some(ZONE),
                Some("SingleAvailabilityZone"),
                Some("Directory"),
            ),
            Some((
                "MalformedXML",
                "The XML you provided was not well-formed or did not validate against our \
                 published schema",
            )),
        ),
        (
            // The same Region with NO zone beside it: the document then states no placement a
            // directory bucket can have at all, and the member at fault is the `Bucket`
            // container's own `Type` — `BucketType` publishes the one value `Directory`, which
            // is not a kind a create placing its bucket in a Region can make.
            "a Region stated with no zone, beside the bucket kind",
            configuration(
                Some("us-west-2"),
                None,
                Some("SingleAvailabilityZone"),
                Some("Directory"),
            ),
            Some((
                "InvalidRequest",
                "Invalid Bucket Type value for Bucket configuration.",
            )),
        ),
        (
            // And the same with a Region the model publishes no value for, whose value is
            // withheld from the codec: what the caller spelled is still what it is judged by.
            "an unpublished Region stated with no zone, beside the bucket kind",
            configuration(
                Some("us-east-1"),
                None,
                Some("SingleAvailabilityZone"),
                Some("Directory"),
            ),
            Some((
                "InvalidRequest",
                "Invalid Bucket Type value for Bucket configuration.",
            )),
        ),
    ];

    for (index, (case, document, refusal)) in rows.into_iter().enumerate() {
        let name = format!("configstates{index}--{ZONE}--x-s3");
        let created = create_directory_bucket(&router, &name, &document).await;
        match refusal {
            None => {
                assert_eq!(
                    created.status,
                    200,
                    "case {case:?}: the create must be served, got {} with body {:?}",
                    created.status,
                    text(&created)
                );
                // The bucket really came into being: its own read reports the zone it was
                // placed in, which is what makes the create more than a reported success.
                let headed = send(&router, "HEAD", &format!("/{name}"), &[], "").await;
                assert_eq!(
                    (
                        headed.status,
                        headed.header("x-amz-bucket-location-name").as_deref()
                    ),
                    (200, Some(ZONE)),
                    "case {case:?}: the created bucket must report the zone it is placed in, \
                     got {} and {:?}",
                    headed.status,
                    headed.header("x-amz-bucket-location-name")
                );
            }
            Some((code, message)) => {
                assert_eq!(
                    (created.status, created.error_code().as_str()),
                    (400, code),
                    "case {case:?}: expected 400 {code:?}, got {} {:?} with body {:?}",
                    created.status,
                    created.error_code(),
                    text(&created)
                );
                assert_eq!(
                    created.error_message(),
                    message,
                    "case {case:?}: expected the published sentence, got {:?}",
                    created.error_message()
                );
                // A refused create leaves no bucket behind.
                let headed = send(&router, "HEAD", &format!("/{name}"), &[], "").await;
                assert_eq!(
                    headed.status, 404,
                    "case {case:?}: a refused create must leave no bucket, got {}",
                    headed.status
                );
            }
        }
    }
}

/// RULE: a session on a directory bucket is established in the mode the request names, read
/// however the client cased it, and reports the encryption the session was established under.
///
/// The rows differ along the CASE the published mode is spelled in, and along which of the two
/// modes it is — the request naming no mode at all being the row that takes "the maximum
/// allowable privilege".
#[tokio::test]
async fn a_session_reads_its_mode_in_any_case_and_reports_its_encryption() {
    let router = router();
    let name = format!("sessionmodes--{ZONE}--x-s3");
    directory_bucket(&router, &name, ZONE).await;

    // (case, the value the mode header carries, or None for a request that sends no header)
    let rows: [(&str, Option<&str>); 6] = [
        ("no mode at all", None),
        ("the published read-write spelling", Some("ReadWrite")),
        ("the published read-only spelling", Some("ReadOnly")),
        ("a read-write mode in lower case", Some("readwrite")),
        ("a read-only mode in upper case", Some("READONLY")),
        ("a read-write mode in mixed case", Some("rEaDwRiTe")),
    ];

    for (case, mode) in rows {
        let headers: Vec<(&str, &str)> = mode
            .into_iter()
            .map(|mode| ("x-amz-create-session-mode", mode))
            .collect();
        let vended = send(&router, "GET", &format!("/{name}?session"), &headers, "").await;
        assert_eq!(
            vended.status,
            200,
            "case {case:?}: the session must be vended, got {} with body {:?}",
            vended.status,
            text(&vended)
        );
        assert_eq!(
            vended.header("x-amz-server-side-encryption").as_deref(),
            Some(DEFAULT_ENCRYPTION),
            "case {case:?}: the session must report the encryption it was established under, \
             got {:?}",
            vended.header("x-amz-server-side-encryption")
        );
        // The credentials the session hands back are what a client signs its Zonal endpoint
        // calls with, so each is reported.
        for member in ["AccessKeyId", "SecretAccessKey", "SessionToken", "Expiration"] {
            assert!(
                vended.element(member).is_some_and(|value| !value.is_empty()),
                "case {case:?}: the session must report {member}, got {:?}",
                text(&vended)
            );
        }
    }
}

/// RULE: the `Expiration` an object in a DIRECTORY bucket is reported with is the fixed token
/// that bucket class states an unimplemented member by, from every operation whose output
/// documents the member — and nothing at all for an object in a general purpose bucket that no
/// lifecycle rule expires.
///
/// The rows differ along the OPERATION that reports it: the write that stores the object, the
/// copy that stores another, and the two reads that serve it.
#[tokio::test]
async fn every_operation_reports_the_expiration_the_bucket_class_states() {
    let router = router();
    let directory = format!("expirationclass--{ZONE}--x-s3");
    let general_purpose = "expiration-class-general-purpose";
    directory_bucket(&router, &directory, ZONE).await;
    bucket(&router, general_purpose).await;

    // (case, the bucket, what every operation reporting the member must answer for its objects)
    let rows: [(&str, &str, Option<&str>); 2] = [
        (
            "a directory bucket",
            directory.as_str(),
            Some(DIRECTORY_BUCKET_UNIMPLEMENTED_EXPIRATION),
        ),
        (
            "a general purpose bucket with no lifecycle configuration",
            general_purpose,
            None,
        ),
    ];

    for (case, name, expected) in rows {
        let key = "reports/quarter.bin";
        let written = put_object(&router, name, key, b"expiration-by-class", &[]).await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: the object must be written, got {} with body {:?}",
            written.status,
            text(&written)
        );
        let copied = send_bytes(
            &router,
            "PUT",
            &format!("/{name}/reports/copy.bin"),
            &[("x-amz-copy-source", &format!("{name}/{key}"))],
            b"",
        )
        .await;
        assert_eq!(
            copied.status,
            200,
            "case {case:?}: the copy must be served, got {} with body {:?}",
            copied.status,
            text(&copied)
        );
        let read = get_object(&router, name, key, "", &[]).await;
        let headed = head_object(&router, name, key, "", &[]).await;

        for (operation, answer) in [
            ("PutObject", &written),
            ("CopyObject", &copied),
            ("GetObject", &read),
            ("HeadObject", &headed),
        ] {
            assert_eq!(
                answer.header(EXPIRATION_HEADER).as_deref(),
                expected,
                "case {case:?}/{operation}: expected {expected:?} for the expiration member, \
                 got {:?}",
                answer.header(EXPIRATION_HEADER)
            );
        }
    }
}

/// RULE: a rename's `x-amz-rename-source` names the KEY of the source object in full — no
/// segment of it is read as a bucket — and a rename that states no source at all is refused by
/// naming the header it is missing, whose `<Key>` (where the source is simply not there) carries
/// the value exactly as the request sent it.
///
/// The rows differ along the FORM the value takes: the key alone, a key whose own first segment
/// is shaped like a bucket name, the same key with the bucket really in front of it (which names
/// another key, and so no object), a key with a leading slash, and no header at all.
#[tokio::test]
async fn a_rename_resolves_the_source_key_its_value_spells() {
    let router = router();
    let name = format!("sourceforms--{ZONE}--x-s3");
    directory_bucket(&router, &name, ZONE).await;

    // (case, the key the source object is stored at, the value the header carries — None for a
    // request that sends no header — whether the rename is served)
    let rows: [(&str, &str, Option<String>, bool); 5] = [
        (
            "the object's own key",
            "flat-source.txt",
            Some(String::from("flat-source.txt")),
            true,
        ),
        (
            "a key whose first segment is shaped like a bucket name",
            "sourceforms--use1-az4--x-s3/nested-source.txt",
            Some(String::from("sourceforms--use1-az4--x-s3/nested-source.txt")),
            true,
        ),
        (
            "the bucket in front of the key, which names another key",
            "qualified-source.txt",
            Some(format!("{name}/qualified-source.txt")),
            false,
        ),
        (
            "a leading slash in front of the key, which names another key",
            "slashed-source.txt",
            Some(String::from("/slashed-source.txt")),
            false,
        ),
        ("no source header at all", "headerless-source.txt", None, false),
    ];

    for (index, (case, source_key, source, served)) in rows.into_iter().enumerate() {
        let destination = format!("renamed/{index}.txt");
        let body = format!("the bytes of {source_key}");
        let stored = put_object(&router, &name, source_key, body.as_bytes(), &[]).await;
        assert_eq!(
            stored.status,
            200,
            "case {case:?}: the source must be stored first, got {} with body {:?}",
            stored.status,
            text(&stored)
        );

        let headers: Vec<(&str, &str)> = source
            .iter()
            .map(|source| ("x-amz-rename-source", source.as_str()))
            .collect();
        let renamed = send_bytes(
            &router,
            "PUT",
            &format!("/{name}/{destination}?renameObject"),
            &headers,
            b"",
        )
        .await;

        if served {
            assert_eq!(
                renamed.status,
                200,
                "case {case:?}: the rename must be served, got {} with body {:?}",
                renamed.status,
                text(&renamed)
            );
            let moved = get_object(&router, &name, &destination, "", &[]).await;
            assert_eq!(
                (moved.status, text(&moved).as_str()),
                (200, body.as_str()),
                "case {case:?}: the destination must hold the source's bytes, got {} with body \
                 {:?}",
                moved.status,
                text(&moved)
            );
            let left = get_object(&router, &name, source_key, "", &[]).await;
            assert_eq!(
                left.status,
                404,
                "case {case:?}: the source must hold nothing after the rename, got {}",
                left.status
            );
            continue;
        }

        match source {
            // A value that names a key the bucket does not hold: the refusal is about the
            // SOURCE, which it names as the request stated it.
            Some(source) => {
                assert_eq!(
                    (renamed.status, renamed.error_code().as_str()),
                    (404, "NoSuchKey"),
                    "case {case:?}: expected 404 NoSuchKey, got {} {:?} with body {:?}",
                    renamed.status,
                    renamed.error_code(),
                    text(&renamed)
                );
                assert_eq!(
                    renamed.element("Key").as_deref(),
                    Some(source.as_str()),
                    "case {case:?}: the refusal must name the source as sent, got {:?}",
                    renamed.element("Key")
                );
            }
            // A request that asks for a rename and states no source at all.
            None => {
                assert_eq!(
                    (renamed.status, renamed.error_code().as_str()),
                    (400, "InvalidRequest"),
                    "case {case:?}: expected 400 InvalidRequest, got {} {:?} with body {:?}",
                    renamed.status,
                    renamed.error_code(),
                    text(&renamed)
                );
                assert_eq!(
                    renamed.error_message(),
                    MISSING_RENAME_SOURCE_MESSAGE,
                    "case {case:?}: expected the sentence naming the missing header, got {:?}",
                    renamed.error_message()
                );
            }
        }
        // A refused rename moves nothing: the source is where it was and the destination holds
        // nothing.
        let left = get_object(&router, &name, source_key, "", &[]).await;
        assert_eq!(
            (left.status, text(&left).as_str()),
            (200, body.as_str()),
            "case {case:?}: a refused rename must leave the source where it was, got {} with \
             body {:?}",
            left.status,
            text(&left)
        );
        let unwritten = get_object(&router, &name, &destination, "", &[]).await;
        assert_eq!(
            unwritten.status,
            404,
            "case {case:?}: a refused rename must store nothing at the destination, got {}",
            unwritten.status
        );
    }
}
