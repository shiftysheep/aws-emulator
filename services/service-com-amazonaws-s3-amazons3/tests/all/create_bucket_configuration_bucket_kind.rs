// SPDX-License-Identifier: CC0-1.0

//! `CreateBucket` judges the `CreateBucketConfiguration` against the KIND of bucket its name
//! states, and refuses the BODY when the two disagree.
//!
//! The rule under test: every member of a `CreateBucketConfiguration` is scoped to one kind of
//! bucket — the `Location` that places the bucket and the `Bucket` that states what kind it is
//! are both "only supported by directory buckets", and the `LocationConstraint` that names the
//! Region is one where "this functionality is not supported for directory buckets" (each
//! member's own documentation, `smithy_query(query="shape",shape="CreateBucketConfiguration")`).
//! The NAME states that same kind, because the `--x-s3` suffix is reserved to directory buckets
//! (Amazon S3 User Guide, *Directory bucket naming rules*). So a document carrying members
//! scoped to the OTHER kind than the name states is no configuration this API publishes for
//! that request, and the refusal is the one S3 answers a document that did not validate: HTTP
//! 400 `MalformedXML` under that code's own fixed sentence, echoing nothing of the request.
//!
//! It holds in BOTH directions — a directory-shaped name sent with a general purpose
//! `LocationConstraint`, and a general purpose name sent with a directory placement — and it is
//! settled BEFORE either half is judged on its own, so a caller whose NAME is the half it meant
//! is told to fix its body rather than being sent to rename the bucket. A document stating no
//! kind at all leaves the name as the only statement of one, and such a create is still judged
//! by the naming rules: a directory-shaped name no bucket can come into being under keeps
//! `InvalidBucketName`.
//!
//! Why it matters: a client told its name is illegal when the name is legal renames the bucket
//! forever instead of correcting the `CreateBucketConfiguration` it sent, and the two refusal
//! classes — a bad name against a bad body — can no longer be told apart.
//!
//! The rows span what the rule generalises over: each kind of name (general purpose, a
//! well-formed directory bucket's, one carrying the reserved suffix with no zone before it),
//! against each kind of document (absent, a `LocationConstraint`, a full directory placement,
//! and each half of that placement on its own). Every assertion drives a real HTTP request
//! through the router, so what is pinned is the wire document.

use super::bucket_lifecycle::{router, send_in_region, Answer};
use super::object_and_tagging_roundtrip::text;
use smithy_server_runtime::MultiServiceRouter;

/// The Region whose endpoint the creates that NAME a Region are addressed to, and whose zones
/// their directory names state. NOT `us-east-1`: that is the Region
/// `BucketLocationConstraint` publishes no value for — "if you don't specify a Region, the
/// bucket is created in the US East (N. Virginia) Region (us-east-1) by default"
/// (`CreateBucketConfiguration$LocationConstraint`) — so a document naming a Region names
/// another one.
const NAMED_REGION: &str = "us-west-2";

/// A zone of [`NAMED_REGION`] that S3 Express One Zone is offered in — "an example AZ ID value
/// is `usw2-az1`" (`LocationInfo$Name`).
const NAMED_ZONE: &str = "usw2-az1";

/// The Region the UNSPECIFIED constraint stands for, whose endpoint the creates carrying no
/// document at all are addressed to: a region-specific endpoint can place a bucket only in its
/// own Region, so a bodyless create goes to this one.
const DEFAULT_REGION: &str = "us-east-1";

/// A zone of [`DEFAULT_REGION`] that S3 Express One Zone is offered in.
const DEFAULT_ZONE: &str = "use1-az4";

/// The code S3 answers a document that does not validate against the schema this API publishes
/// for it, and that code's own fixed sentence — no part of it comes from the request.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The code S3's published error list states for a name it can hold no bucket under, and the
/// sentence it publishes beside it.
const INVALID_BUCKET_NAME: &str = "InvalidBucketName";
/// See [`INVALID_BUCKET_NAME`].
const INVALID_BUCKET_NAME_MESSAGE: &str = "The specified bucket is not valid.";

/// The code S3 answers a directory create whose document states half a placement, and the two
/// sentences naming the element it left out.
const INVALID_REQUEST: &str = "InvalidRequest";
/// See [`INVALID_REQUEST`].
const MISSING_LOCATION_MESSAGE: &str = "Missing Location element in Bucket Configuration.";
/// See [`INVALID_REQUEST`].
const MISSING_BUCKET_MESSAGE: &str = "Missing Bucket element in Bucket Configuration.";

/// What a create must answer: served, or refused with a code and its sentence.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The create is served and the bucket comes into being.
    Served,
    /// The create is refused with this code and this sentence, and nothing is recorded.
    Refused(&'static str, &'static str),
}

/// One row: the case, the Region whose endpoint the create is addressed to, the name it asks
/// for, the `CreateBucketConfiguration` body it carries (the empty string for a create carrying
/// no document at all), and what S3 must answer.
type Row = (&'static str, &'static str, String, String, Expected);

/// The document a GENERAL PURPOSE create carries: the Region the bucket goes in.
fn location_constraint_document(region: &str) -> String {
    format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <LocationConstraint>{region}</LocationConstraint></CreateBucketConfiguration>"
    )
}

/// The document a DIRECTORY create carries: the zone the bucket is placed in and the kind of
/// bucket it is. `location` and `bucket` select which of the two containers the document states,
/// so each half of the placement can be sent on its own.
fn directory_document(zone: &str, location: bool, bucket: bool) -> String {
    let location = match location {
        true => format!("<Location><Type>AvailabilityZone</Type><Name>{zone}</Name></Location>"),
        false => String::new(),
    };
    let bucket = match bucket {
        true => String::from(
            "<Bucket><DataRedundancy>SingleAvailabilityZone</DataRedundancy>\
             <Type>Directory</Type></Bucket>",
        ),
        false => String::new(),
    };
    format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         {location}{bucket}</CreateBucketConfiguration>"
    )
}

/// `PUT /<bucket>` with `document` as the body, addressed to `region`'s own endpoint — the
/// endpoint a create of a bucket in that Region, or of a directory bucket in one of its zones,
/// is sent to.
async fn create(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    document: &str,
) -> Answer {
    send_in_region(router, region, "PUT", &format!("/{name}"), &[], document).await
}

/// `HEAD /<bucket>` at that same endpoint — `HeadBucket`, which is how a create is read back
/// and how a refused one is shown to have recorded nothing.
async fn head(router: &MultiServiceRouter, region: &str, name: &str) -> Answer {
    send_in_region(router, region, "HEAD", &format!("/{name}"), &[], "").await
}

/// Every row of the table: each kind of name against each kind of document.
fn rows() -> Vec<Row> {
    let general = |base: &str| format!("{base}-plain");
    let named_zone = |base: &str| format!("{base}--{NAMED_ZONE}--x-s3");
    let default_zone = |base: &str| format!("{base}--{DEFAULT_ZONE}--x-s3");
    let zoneless = |base: &str| format!("{base}--x-s3");
    vec![
        // The two halves agree: a general purpose name with a general purpose document, and
        // with no document at all.
        (
            "a general purpose name with the Region its document names",
            NAMED_REGION,
            general("kindmatch-constraint"),
            location_constraint_document(NAMED_REGION),
            Expected::Served,
        ),
        (
            "a general purpose name with no document at all",
            DEFAULT_REGION,
            general("kindmatch-bodyless"),
            String::new(),
            Expected::Served,
        ),
        // And a directory bucket's name with the placement only such a bucket's document may
        // state.
        (
            "a directory name with the zone its document places it in",
            NAMED_REGION,
            named_zone("kindmatch-placed"),
            directory_document(NAMED_ZONE, true, true),
            Expected::Served,
        ),
        // They disagree, with the DOCUMENT stating the directory kind under a general purpose
        // name — whichever of the two directory containers it carries.
        (
            "a general purpose name with a full directory placement",
            NAMED_REGION,
            general("kindclash-placement"),
            directory_document(NAMED_ZONE, true, true),
            Expected::Refused(MALFORMED_XML, MALFORMED_XML_MESSAGE),
        ),
        (
            "a general purpose name with a Location alone",
            NAMED_REGION,
            general("kindclash-location"),
            directory_document(NAMED_ZONE, true, false),
            Expected::Refused(MALFORMED_XML, MALFORMED_XML_MESSAGE),
        ),
        (
            "a general purpose name with a Bucket alone",
            NAMED_REGION,
            general("kindclash-bucket"),
            directory_document(NAMED_ZONE, false, true),
            Expected::Refused(MALFORMED_XML, MALFORMED_XML_MESSAGE),
        ),
        // And the other direction: a directory bucket's name with the Region a general purpose
        // document names, both for a name those naming rules admit and for one they do not —
        // the body is judged against the kind the name states before the name is judged at all.
        (
            "a well-formed directory name with a general purpose LocationConstraint",
            NAMED_REGION,
            named_zone("kindclash-constraint"),
            location_constraint_document(NAMED_REGION),
            Expected::Refused(MALFORMED_XML, MALFORMED_XML_MESSAGE),
        ),
        (
            "a directory-suffixed name stating no zone, with a general purpose \
             LocationConstraint",
            NAMED_REGION,
            zoneless("kindclash-zoneless"),
            location_constraint_document(NAMED_REGION),
            Expected::Refused(MALFORMED_XML, MALFORMED_XML_MESSAGE),
        ),
        // A document stating NO kind leaves the name as the only statement of one, so the
        // naming rules decide: the `--x-s3` suffix is reserved to directory buckets and S3
        // creates one only from a document that places it, so such a create is refused for the
        // NAME.
        (
            "a well-formed directory name with no document at all",
            DEFAULT_REGION,
            default_zone("kindunstated-placed"),
            String::new(),
            Expected::Refused(INVALID_BUCKET_NAME, INVALID_BUCKET_NAME_MESSAGE),
        ),
        (
            "a directory-suffixed name stating no zone, with no document at all",
            DEFAULT_REGION,
            zoneless("kindunstated-zoneless"),
            String::new(),
            Expected::Refused(INVALID_BUCKET_NAME, INVALID_BUCKET_NAME_MESSAGE),
        ),
        // The kinds AGREE and the document states half a placement: the caller is told which
        // element to add rather than to re-write its document, which is the refusal class the
        // rule above must not swallow.
        (
            "a directory name with a Bucket and no Location",
            NAMED_REGION,
            named_zone("kindhalf-bucket"),
            directory_document(NAMED_ZONE, false, true),
            Expected::Refused(INVALID_REQUEST, MISSING_LOCATION_MESSAGE),
        ),
        (
            "a directory name with a Location and no Bucket",
            NAMED_REGION,
            named_zone("kindhalf-location"),
            directory_document(NAMED_ZONE, true, false),
            Expected::Refused(INVALID_REQUEST, MISSING_BUCKET_MESSAGE),
        ),
    ]
}

/// RULE: a `CreateBucketConfiguration` whose members are scoped to another KIND of bucket than
/// the requested name states is refused `MalformedXML`, in both directions and before either
/// half of the request is judged on its own.
#[tokio::test]
async fn a_configuration_scoped_to_another_kind_of_bucket_than_the_name_is_refused() {
    let router = router();

    for (case, region, name, document, expected) in rows() {
        let answered = create(&router, region, &name, &document).await;
        let body = text(&answered);
        let Expected::Refused(code, message) = expected else {
            assert_eq!(
                answered.status, 200,
                "case {case:?} ({name:?}): the name and the document state the same kind of \
                 bucket, expected HTTP 200, got {} with body {body:?}",
                answered.status
            );
            let read = head(&router, region, &name).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the created bucket must read back, got HTTP {}",
                read.status
            );
            continue;
        };
        assert_eq!(
            answered.status, 400,
            "case {case:?} ({name:?}): expected HTTP 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            code,
            "case {case:?} ({name:?}): expected the error code {code:?}, got {:?} in body \
             {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            message,
            "case {case:?} ({name:?}): expected the message {message:?}, got {:?}",
            answered.error_message()
        );
        // The document refusal is about the BODY, so it echoes nothing of the request — no
        // `<BucketName>` naming a name that is not what did not validate; the name refusal is
        // the one that names it.
        let named = answered.element("BucketName");
        match code {
            MALFORMED_XML => assert_eq!(
                named, None,
                "case {case:?}: a document refusal must echo nothing of the request, got \
                 {named:?} in {body:?}"
            ),
            INVALID_BUCKET_NAME => assert_eq!(
                named.as_deref(),
                Some(name.as_str()),
                "case {case:?}: the name refusal must name the rejected bucket, got {named:?} \
                 in {body:?}"
            ),
            _ => {}
        }
        // Nothing was recorded: the name holds no bucket afterwards.
        let read = head(&router, region, &name).await;
        assert_ne!(
            read.status, 200,
            "case {case:?}: a refused create must leave no bucket behind, got HTTP {} from the \
             read",
            read.status
        );
    }
}
