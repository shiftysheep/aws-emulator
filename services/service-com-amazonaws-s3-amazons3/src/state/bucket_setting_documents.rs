// SPDX-License-Identifier: CC0-1.0

//! The schemas the two SINGLE-MEMBER bucket-setting documents have to validate against before
//! any of them is read: the `RequestPaymentConfiguration` that says who pays for a download and
//! the `AccelerateConfiguration` that says whether Transfer Acceleration is on.
//!
//! Both payloads ARE their container, and each carries one child element. A codec reads an
//! element it does not know by IGNORING it, so a document that misspells, misnests or invents
//! one — or that names the container's single member twice, or that names ANOTHER container of
//! this API as its root — parses to a configuration missing what that element was meant to
//! carry, and the parsed input no longer says the caller spelled it. What S3 answers such a
//! document is that the document did not validate, not that the configuration it parsed to is
//! wrong.
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which is
//! the only place an element the codec ignored still exists, and walked by the one reading of
//! that question this service has ([`super::document_fault`]) — the same walk
//! [`super::ownership_controls_document_is_malformed`] gives the ownership-controls document —
//! so no two documents of this service drift apart on what "validates" means.

use super::*;

/// Every element the published `RequestPaymentConfiguration` schema declares, with the
/// elements each one may contain — the ROOT element first.
///
/// Source: the `RequestPaymentConfiguration` shape closure
/// (`smithy_query(query="shape",shape="RequestPaymentConfiguration",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`):
/// the root is the `@httpPayload` member's own shape and its one member targets the `Payer`
/// enum, so that member is a LEAF — it carries text, not elements.
pub const REQUEST_PAYMENT_DOCUMENT_SCHEMA: &[(&str, &[&str])] =
    &[("RequestPaymentConfiguration", &["Payer"])];

/// The child [`REQUEST_PAYMENT_DOCUMENT_SCHEMA`]'s container REQUIRES.
///
/// Source: the same closure, whose one `required` member is
/// `RequestPaymentConfiguration$Payer`. A container naming none of it does not validate against
/// the published schema, however well spelled anything else in the document is.
pub const REQUEST_PAYMENT_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] =
    &[("RequestPaymentConfiguration", "Payer")];

/// The three tables as the one schema a request-payment document is walked against. Nothing is
/// REPEATABLE: `Payer` is a single member of the container, which a document may state once —
/// restXml writes a single member one element, so a second element of that name is a child the
/// published schema does not declare there a second time.
const REQUEST_PAYMENT_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: REQUEST_PAYMENT_DOCUMENT_SCHEMA,
    required: REQUEST_PAYMENT_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: &[],
    numeric: &[],
    repeats_that_agree: false,
};

/// Whether S3 would refuse the request-payment `document` for its SHAPE: an element the
/// published schema does not declare where it arrived — a root naming another container
/// included — the container's single member named twice, a container naming none of the child
/// it requires, or bytes no XML reader can walk at all.
///
/// The refusal such a document earns is the one S3 answers every document that does not
/// validate ([`MALFORMED_XML_CODE`] at [`MALFORMED_XML_STATUS`], under that code's own FIXED
/// published sentence), so this reports WHETHER the document validates and the handler words
/// the one refusal — exactly as [`ownership_controls_document_is_malformed`] does.
#[must_use]
pub fn request_payment_document_is_malformed(document: &[u8]) -> bool {
    document_fault(&REQUEST_PAYMENT_DOCUMENT, document).is_some()
}

/// Every element the published `AccelerateConfiguration` schema declares, read from that
/// shape's closure the way [`REQUEST_PAYMENT_DOCUMENT_SCHEMA`] is: the root is the
/// `@httpPayload` member's own shape and its one member targets the `BucketAccelerateStatus`
/// enum, so that member is a LEAF.
pub const ACCELERATE_DOCUMENT_SCHEMA: &[(&str, &[&str])] =
    &[("AccelerateConfiguration", &["Status"])];

/// The three tables as the one schema an accelerate document is walked against.
///
/// Nothing is REQUIRED: `AccelerateConfiguration$Status` is not a required member of the
/// published shape, so a container naming none of it still validates against the schema — what
/// such a request asks of the bucket is judged where the member is read, by the operation
/// itself. Nothing is REPEATABLE either, for the reason the request-payment document's member
/// is not.
const ACCELERATE_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: ACCELERATE_DOCUMENT_SCHEMA,
    required: &[],
    repeatable: &[],
    numeric: &[],
    repeats_that_agree: false,
};

/// Whether S3 would refuse the accelerate `document` for its SHAPE — the question
/// [`request_payment_document_is_malformed`] answers for the other single-member document, over
/// this one's own schema.
#[must_use]
pub fn accelerate_document_is_malformed(document: &[u8]) -> bool {
    document_fault(&ACCELERATE_DOCUMENT, document).is_some()
}
