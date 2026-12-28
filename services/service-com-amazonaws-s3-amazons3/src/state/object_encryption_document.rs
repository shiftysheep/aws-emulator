// SPDX-License-Identifier: CC0-1.0

//! The schema the `ObjectEncryption` payload of a re-encryption has to validate against before
//! any of it is read.
//!
//! The payload IS its container, and a codec reads an element it does not know by IGNORING it,
//! so a document that misspells, misnests or invents one parses to a record MISSING what that
//! element was meant to carry and the parsed input no longer says the caller spelled it. What S3
//! answers such a document is that the document did not validate, not that the record it parsed
//! to is wrong.
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which is
//! the only place an element the codec ignored still exists, and walked by the one reading of
//! that question this service has ([`super::document_contents_fault`]) — the same walk every
//! other document of this service is judged by, so no two of them drift apart on what
//! "validates" means.
//!
//! The container's own NAME is not part of it: recorded behaviour for this payload is that S3
//! reads the body as this container whatever the document called it and answers about what the
//! body STATES, which is why this is the contents walk rather than the rooted one.

use super::*;

/// Every element the published `ObjectEncryption` schema declares, with the elements each one
/// may contain — the container FIRST.
///
/// Source: the payload's closure (`smithy_query(query="shape",
/// shape="ObjectEncryption,SSEKMSEncryption",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`):
/// the container is the `@httpPayload` member's own shape, whose one declared member is spelled
/// with that member's `xmlName` (`SSE-KMS`) and carries the target key ARN and the S3 Bucket Key
/// flag, both LEAVES — they carry text, not elements.
///
/// The OTHER target encryption type the container publishes is declared beside it: server-side
/// encryption with S3 managed keys, which its own documentation names as a value of this payload
/// ("Valid Values: `SSES3` | `SSEKMS`") and the operation states outright it will not take. A
/// document stating it is one S3 READS and refuses as the type it asked for
/// (`crate::service::ahead_of_the_document`), so it is an element the schema declares, and it
/// carries nothing. Those TWO are the whole published vocabulary of this container: recorded
/// behaviour is that a container stating any other encryption type — the dual-layer and
/// customer-key ones among them — is a document that did not validate, so none of them is
/// declared here.
pub const OBJECT_ENCRYPTION_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    ("ObjectEncryption", &["SSE-KMS", "SSE-S3"]),
    ("SSE-KMS", &["KMSKeyArn", "BucketKeyEnabled"]),
];

/// The children [`OBJECT_ENCRYPTION_DOCUMENT_SCHEMA`]'s containers REQUIRE.
///
/// Source: the same closure, whose one `required` member is `SSEKMSEncryption$KMSKeyArn`
/// ("required if `ObjectEncryption` specifies `SSEKMS`"). The container itself requires none: a
/// union's member is what a document STATES, and a container stating none states no union rather
/// than one owing a child.
pub const OBJECT_ENCRYPTION_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] =
    &[("SSE-KMS", "KMSKeyArn")];

/// The tables above as the one schema a re-encryption payload is walked against. No child of it
/// is a LIST member, so a document naming any declared child twice does not validate, and none of
/// its leaves is typed a NUMBER.
const OBJECT_ENCRYPTION_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: OBJECT_ENCRYPTION_DOCUMENT_SCHEMA,
    required: OBJECT_ENCRYPTION_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: &[],
    numeric: &[],
    repeats_that_agree: false,
};

/// Whether S3 would refuse the re-encryption `document` for its SHAPE: an element the published
/// schema does not declare where it arrived, a member named twice, a container naming none of a
/// child it requires, bytes no XML reader can walk at all — or a container stating no MEMBER of
/// the union it is, which is a container stating none and one stating two alike
/// ([`document_union_member_element`]: a union carries exactly one member, so two elements beside
/// each other state no union however well the schema declares each of them).
///
/// The refusal such a document earns is the one S3 answers every document that does not validate
/// ([`MALFORMED_XML_CODE`] at [`MALFORMED_XML_STATUS`], under that code's own FIXED published
/// sentence [`MALFORMED_XML_MESSAGE`], with nothing of the request in it), so this reports
/// WHETHER the document validates and the caller words the one refusal — exactly as
/// [`encryption_document_is_malformed`] does for a bucket's default encryption.
#[must_use]
pub fn object_encryption_document_is_malformed(document: &[u8]) -> bool {
    document_contents_fault(&OBJECT_ENCRYPTION_DOCUMENT, document).is_some()
        || document_union_member_element(document).is_none()
}
