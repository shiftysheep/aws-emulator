// SPDX-License-Identifier: CC0-1.0

//! The schema an `AccessControlPolicy` DOCUMENT has to validate against before any of it is
//! read, and how S3 refuses one that does not.
//!
//! `PutBucketAcl` and `PutObjectAcl` carry it as their payload, and what it names becomes the
//! resource's whole access control list — WHO holds WHICH permission. A codec reads an element
//! it does not know by IGNORING it, so a document that misspells, misnests or invents one, or
//! that names a single member of a grant twice, parses to an ACL missing the grant that
//! element was meant to carry or carrying one of the several values it named: the resource
//! would be left granting something the caller never wrote, and a later read would report that
//! back. S3 answers instead that the document did not validate against the published schema.
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which
//! is the only place an element the codec ignored still exists, and walked by the one reading
//! of that question this service has ([`super::document_fault`]), so this document and every
//! other document of this service cannot drift apart on what "validates" means.

use super::*;

/// Every element the published `AccessControlPolicy` schema declares, with the elements each
/// one may contain — the ROOT element first.
///
/// Source: the `AccessControlPolicy` shape closure
/// (`smithy_query(query="shape",shape="AccessControlPolicy,Grants,Grant,Grantee,Owner",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`):
/// the grants arrive in the container the list member's `xmlName` spells
/// (`AccessControlList`), each entry under the list member's own `xmlName` (`Grant`), and the
/// grantee and owner carry their four and two string members. `Grantee$Type` is NOT among them:
/// the model marks it `@xmlAttribute` with the `xmlName` `xsi:type`, so a document states the
/// kind of grantee as an ATTRIBUTE of `<Grantee>` rather than as an element inside it
/// (`crate::service::wire` normalizes the two for the codec).
pub const ACL_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    ("AccessControlPolicy", &["AccessControlList", "Owner"]),
    ("AccessControlList", &["Grant"]),
    ("Grant", &["Grantee", "Permission"]),
    ("Grantee", &["DisplayName", "EmailAddress", "ID", "URI"]),
    ("Owner", &["DisplayName", "ID"]),
];

/// The one child of [`ACL_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE: the grants of
/// the access control list, which are the closure's one LIST member ("a list of grants",
/// `AccessControlPolicy$Grants`). Every other declared child is a single member of the
/// structure it arrives in, so a document naming one of them twice does not validate against
/// the published schema.
pub const ACL_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] = &[("AccessControlList", "Grant")];

/// The children of [`ACL_DOCUMENT_SCHEMA`]'s containers the published ACL REQUIRES.
///
/// Two: the `<Owner>` container and the `<AccessControlList>` the grants arrive in. An access
/// control list states who holds which permission on a resource whose OWNER it names — the
/// document S3's API reference prints for one carries both containers — so a document leaving
/// either out describes no ACL S3 could hold, however well spelled what it does carry is. The
/// model marks no member of this closure `@required`
/// (`smithy_query(query="shape",shape="AccessControlPolicy")` reports every member optional), so
/// this is the schema's own requirement rather than one the request walk can state, and the
/// owner's is the same rule [`validate_acl_policy_owner`] states for an `<Owner>` that is there
/// and names no account.
///
/// The GRANTS themselves are not required: a list naming no grant leaves the resource reachable
/// through its owner's own permissions alone, which is an ACL S3 holds (recorded behaviour of
/// such a put: the modelled 200 with an empty body).
pub const ACL_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("AccessControlPolicy", "Owner"),
    ("AccessControlPolicy", "AccessControlList"),
];

/// The three tables above as the one schema an ACL document is walked against.
///
/// What a container owes is [`ACL_DOCUMENT_REQUIRED_ELEMENTS`]. What the ACL itself owes beyond
/// that — a grant that names both a grantee and a permission, and an owner that is the
/// resource's — is a rule about the ACL rather than about the shape of the document, which the
/// operations judge through [`AclRejection`] and answer under the same code.
const ACL_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: ACL_DOCUMENT_SCHEMA,
    required: ACL_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: ACL_DOCUMENT_REPEATABLE_ELEMENTS,
    numeric: &[],
    repeats_that_agree: false,
};

/// Whether S3 would refuse the ACL `document` for its SHAPE: an element the published schema
/// does not declare where it arrived, a single member named twice, a container that names none
/// of a child the published ACL requires inside it
/// ([`ACL_DOCUMENT_REQUIRED_ELEMENTS`]), or bytes no XML reader can walk.
///
/// The refusal such a document earns is the one S3 answers an ACL that does not validate —
/// [`MALFORMED_ACL_CODE`] at [`ACL_REFUSAL_STATUS`], under that code's own FIXED published
/// sentence ([`MALFORMED_ACL_MESSAGE`]) — so this reports WHETHER the document validates and
/// each ACL write words the one refusal, the same one it answers a grant naming no grantee or
/// no permission with.
///
/// `false` for a body carrying NO document at all: the ACL of these two writes may be named in
/// the request's HEADERS instead ("you can choose to set the ACL on an object using either the
/// request body or the headers", `PutObjectAcl`'s own documentation), so such a request sent
/// no document to validate — whether one was owed is the question its own operation answers.
#[must_use]
pub fn acl_document_is_malformed(document: &[u8]) -> bool {
    if document.iter().all(u8::is_ascii_whitespace) {
        return false;
    }
    document_fault(&ACL_DOCUMENT, document).is_some()
}
