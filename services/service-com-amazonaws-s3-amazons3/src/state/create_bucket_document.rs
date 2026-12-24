// SPDX-License-Identifier: CC0-1.0

//! The schema a `CreateBucketConfiguration` DOCUMENT has to validate against before any of it
//! is read.
//!
//! `CreateBucket`'s payload IS the container, and what it names decides where the bucket is
//! placed, which KIND of bucket it is and which tags it comes into being with. A codec reads an
//! element it does not know by IGNORING it, so a document that misspells, misnests or invents
//! one — or that names a single member of a container twice, or that names another container
//! of this API as its root — parses to a configuration MISSING what that element was meant to
//! carry, and the parsed input no longer says the caller spelled it. What S3 answers such a
//! document is that the document did not validate, not that the configuration it parsed to
//! places the bucket wrongly: a client told its placement is invalid re-sends the same
//! misspelled element forever.
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which is
//! the only place an element the codec ignored still exists, and walked by the one reading of
//! that question this service has ([`super::document_fault`]) — the same walk every other
//! document of this service is judged by, so none of them drift apart on what "validates"
//! means.

use super::*;

/// Every element the published `CreateBucketConfiguration` schema declares, with the elements
/// each one may contain — the ROOT element FIRST.
///
/// Source: the `CreateBucketConfiguration` shape closure
/// (`smithy_query(query="closure",operation="CreateBucket",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`).
/// Each structure's children are its members under the element name restXml spells them with:
/// the four members of the container, the two of `LocationInfo` (`Location`) and the two of
/// `BucketInfo` (`Bucket`), the tag list's entries under its member's `xmlName` (`Tag`), and
/// the two members of a tag. A member whose target is an enum or a plain string is a LEAF, so
/// it declares no child element. The ORDER children arrive in is no part of this reading:
/// recorded behaviour serves a create whose `Bucket` states its two members either way round.
pub const CREATE_BUCKET_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    (
        "CreateBucketConfiguration",
        &["LocationConstraint", "Location", "Bucket", "Tags"],
    ),
    ("Location", &["Type", "Name"]),
    ("Bucket", &["DataRedundancy", "Type"]),
    ("Tags", &["Tag"]),
    ("Tag", &["Key", "Value"]),
];

/// The children [`CREATE_BUCKET_DOCUMENT_SCHEMA`]'s containers REQUIRE.
///
/// `Tag$Key` and `Tag$Value` are the `required` members of a tag in the closure above: a tag
/// naming neither of them states no key-value pair at all. The `Bucket` container's `Type` is
/// required by the PUBLISHED schema rather than by the model — recorded behaviour refuses a
/// configuration whose `Bucket` states no type as a document that did not validate, where one
/// that does state it and leaves the `Location` out is told which element is missing instead
/// (`crate::ops::create_bucket`) — and it is the member that says what kind of bucket the
/// configuration asks for, which nothing else in the document states.
pub const CREATE_BUCKET_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] =
    &[("Bucket", "Type"), ("Tag", "Key"), ("Tag", "Value")];

/// The one child of [`CREATE_BUCKET_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE: the
/// tags of the tag list, which are its one LIST member.
///
/// Every other child is a single member of the structure it arrives in, which a document may
/// state once — restXml writes a single member one element, so a second element of that name is
/// a child the published schema does not declare there a second time.
pub const CREATE_BUCKET_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] = &[("Tags", "Tag")];

/// The three tables above as the one schema a create's configuration document is walked
/// against.
const CREATE_BUCKET_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: CREATE_BUCKET_DOCUMENT_SCHEMA,
    required: CREATE_BUCKET_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: CREATE_BUCKET_DOCUMENT_REPEATABLE_ELEMENTS,
    numeric: &[],
};

/// Whether S3 would refuse the create's configuration `document` for its SHAPE: an element the
/// published schema does not declare where it arrived — a root naming another container
/// included — a single member named twice, a container naming none of a child it requires, or
/// bytes no XML reader can walk at all.
///
/// The refusal such a document earns is the one S3 answers every document that does not
/// validate ([`MALFORMED_XML_CODE`] at [`MALFORMED_XML_STATUS`], under that code's own FIXED
/// published sentence), so this reports WHETHER the document validates and the handler words
/// the one refusal — exactly as [`ownership_controls_document_is_malformed`] does.
#[must_use]
pub fn create_bucket_document_is_malformed(document: &[u8]) -> bool {
    document_fault(&CREATE_BUCKET_DOCUMENT, document).is_some()
}
