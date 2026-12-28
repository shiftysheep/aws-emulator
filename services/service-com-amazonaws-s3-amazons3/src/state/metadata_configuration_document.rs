// SPDX-License-Identifier: CC0-1.0

//! The schemas the four documents of the S3 METADATA CONFIGURATION family are judged against
//! before any of them is read.
//!
//! A codec reads an element it does not know by IGNORING it, so a document that misspells,
//! misnests or invents one parses to a record MISSING what that element was meant to carry, and
//! the parsed input no longer says the caller spelled it. Recorded behaviour of this family is
//! that such a document is refused as a request S3 cannot carry out as given — the family's own
//! code and its terse sentence ([`METADATA_CONFIGURATION_INVALID_REQUEST_MESSAGE`]) — rather than
//! acted on as whatever remained after the drop, which would answer the caller about a rule its
//! REMAINDER breaks instead of about the document it sent.
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which is
//! the only place an element the codec ignored still exists, and walked by the one reading of that
//! question this service has ([`super::document_contents_fault`]) — the same walk every other
//! document of this service is judged by, so no two of them drift apart on what "validates" means.
//!
//! The container's own NAME is not part of it: recorded behaviour for these payloads is that S3
//! reads the body as the container the call carries whatever the document called it and answers
//! about what the body STATES, which is why this is the contents walk rather than the rooted one.
//!
//! One table PER DOCUMENT, not one for the family: the three table updates carry the `*Updates`
//! shapes, whose members are not the members of the create's identically named containers, so a
//! member of one document written inside the other's container is an element the published schema
//! does not declare there.

use super::*;

/// Every element the published `MetadataConfiguration` schema declares, with the elements each one
/// may contain — the container FIRST.
///
/// Source: the payload's closure (`smithy_query(query="shape",
/// shape="MetadataConfiguration,JournalTableConfiguration,InventoryTableConfiguration,AnnotationTableConfiguration,RecordExpiration,MetadataTableEncryptionConfiguration")`),
/// each member under the name restXml writes it with (its own name; the model renames none of
/// them). A LEAF — a member targeting a string, an enum or an integer — has no row: it carries
/// text, not elements.
pub const METADATA_CONFIGURATION_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    (
        "MetadataConfiguration",
        &[
            "JournalTableConfiguration",
            "InventoryTableConfiguration",
            "AnnotationTableConfiguration",
        ],
    ),
    (
        "JournalTableConfiguration",
        &["RecordExpiration", "EncryptionConfiguration"],
    ),
    (
        "InventoryTableConfiguration",
        &["ConfigurationState", "EncryptionConfiguration"],
    ),
    (
        "AnnotationTableConfiguration",
        &["ConfigurationState", "EncryptionConfiguration", "Role"],
    ),
    ("RecordExpiration", &["Expiration", "Days"]),
    ("EncryptionConfiguration", &["SseAlgorithm", "KmsKeyArn"]),
];

/// The children [`METADATA_CONFIGURATION_DOCUMENT_SCHEMA`]'s containers REQUIRE.
///
/// Source: the same closure's `required` members — the journal table a configuration is settled
/// with, that table's record expiration and its own state, the state each of the other two tables
/// is in, and the algorithm an encryption container names.
pub const METADATA_CONFIGURATION_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("MetadataConfiguration", "JournalTableConfiguration"),
    ("JournalTableConfiguration", "RecordExpiration"),
    ("RecordExpiration", "Expiration"),
    ("InventoryTableConfiguration", "ConfigurationState"),
    ("AnnotationTableConfiguration", "ConfigurationState"),
    ("EncryptionConfiguration", "SseAlgorithm"),
];

/// Every element the published `JournalTableConfigurationUpdates` schema declares — the one
/// setting that update changes and the pair it is stated with.
///
/// Source: `smithy_query(query="shape",shape="JournalTableConfigurationUpdates,RecordExpiration")`:
/// the container's ONE member is the record expiration, so an encryption container inside it is an
/// element the published schema does not declare there, however well the create's journal table
/// declares one.
pub const METADATA_JOURNAL_TABLE_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    ("JournalTableConfiguration", &["RecordExpiration"]),
    ("RecordExpiration", &["Expiration", "Days"]),
];

/// The children [`METADATA_JOURNAL_TABLE_DOCUMENT_SCHEMA`]'s containers REQUIRE: the same
/// `required` members of the same shapes.
pub const METADATA_JOURNAL_TABLE_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("JournalTableConfiguration", "RecordExpiration"),
    ("RecordExpiration", "Expiration"),
];

/// Every element the published `InventoryTableConfigurationUpdates` schema declares.
///
/// Source:
/// `smithy_query(query="shape",shape="InventoryTableConfigurationUpdates,MetadataTableEncryptionConfiguration")`.
pub const METADATA_INVENTORY_TABLE_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    (
        "InventoryTableConfiguration",
        &["ConfigurationState", "EncryptionConfiguration"],
    ),
    ("EncryptionConfiguration", &["SseAlgorithm", "KmsKeyArn"]),
];

/// The children [`METADATA_INVENTORY_TABLE_DOCUMENT_SCHEMA`]'s containers REQUIRE.
pub const METADATA_INVENTORY_TABLE_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("InventoryTableConfiguration", "ConfigurationState"),
    ("EncryptionConfiguration", "SseAlgorithm"),
];

/// Every element the published `AnnotationTableConfigurationUpdates` schema declares.
///
/// Source:
/// `smithy_query(query="shape",shape="AnnotationTableConfigurationUpdates,MetadataTableEncryptionConfiguration")`
/// — the state, the encryption container and the IAM role, which is this document's own member and
/// no other's.
pub const METADATA_ANNOTATION_TABLE_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    (
        "AnnotationTableConfiguration",
        &["ConfigurationState", "EncryptionConfiguration", "Role"],
    ),
    ("EncryptionConfiguration", &["SseAlgorithm", "KmsKeyArn"]),
];

/// The children [`METADATA_ANNOTATION_TABLE_DOCUMENT_SCHEMA`]'s containers REQUIRE.
pub const METADATA_ANNOTATION_TABLE_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("AnnotationTableConfiguration", "ConfigurationState"),
    ("EncryptionConfiguration", "SseAlgorithm"),
];

/// The schema the document the input member `container` carries is walked against, or `None` for a
/// member that carries no document of this family.
///
/// Keyed by the INPUT MEMBER rather than by the element a document spells, which is what tells the
/// create's journal table from the journal table's own update: both are written
/// `<JournalTableConfiguration>` and they declare different members.
///
/// No child of any of them is a LIST member, so a document naming a declared child twice does not
/// validate; and none of their leaves needs a NUMBER row, because the model types `Days` an
/// `integer` ([`DocumentSchema::numeric`] states when a row is owed), so text outside that lexical
/// space is refused where the member is read rather than here.
#[must_use]
pub fn metadata_configuration_document(container: &str) -> Option<DocumentSchema> {
    let (elements, required) = match container {
        "MetadataConfiguration" => (
            METADATA_CONFIGURATION_DOCUMENT_SCHEMA,
            METADATA_CONFIGURATION_DOCUMENT_REQUIRED_ELEMENTS,
        ),
        "JournalTableConfiguration" => (
            METADATA_JOURNAL_TABLE_DOCUMENT_SCHEMA,
            METADATA_JOURNAL_TABLE_DOCUMENT_REQUIRED_ELEMENTS,
        ),
        "InventoryTableConfiguration" => (
            METADATA_INVENTORY_TABLE_DOCUMENT_SCHEMA,
            METADATA_INVENTORY_TABLE_DOCUMENT_REQUIRED_ELEMENTS,
        ),
        "AnnotationTableConfiguration" => (
            METADATA_ANNOTATION_TABLE_DOCUMENT_SCHEMA,
            METADATA_ANNOTATION_TABLE_DOCUMENT_REQUIRED_ELEMENTS,
        ),
        _ => return None,
    };
    Some(DocumentSchema {
        elements,
        required,
        repeatable: &[],
        numeric: &[],
        repeats_that_agree: false,
    })
}

/// Whether S3 would refuse the document the input member `container` carried for its SHAPE: an
/// element the published schema does not declare where it arrived, a member named twice, a
/// container naming none of a child it requires, or bytes no XML reader can walk at all.
///
/// The refusal such a document earns is the one this family answers every request it cannot carry
/// out as given ([`INVALID_REQUEST_CODE`] at [`INVALID_REQUEST_STATUS`], under the terse fixed
/// sentence [`METADATA_CONFIGURATION_INVALID_REQUEST_MESSAGE`]), so this reports WHETHER the
/// document validates and the caller words the one refusal — exactly as
/// [`object_encryption_document_is_malformed`] does for a re-encryption's payload.
#[must_use]
pub fn metadata_configuration_document_is_malformed(container: &str, document: &[u8]) -> bool {
    metadata_configuration_document(container)
        .is_some_and(|schema| document_contents_fault(&schema, document).is_some())
}
