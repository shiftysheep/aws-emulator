// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite whose rows the OWNING crate already
//! carries.
//!
//! What it held — that a refusal quoting the syntax of
//! `DescribeAssessmentRequest$AssessmentIdentifier` publishes the SERVICE's own fixed text
//! (two separately anchored alternatives, no account segment in the ARN branch) rather than
//! the shape's modelled `@pattern`, and that an identifier inside either published form
//! reaches the store and is reported missing instead — needs the Marketplace Catalog service
//! and nothing else. That crate's own suites drive the same rule over a SUPERSET of these
//! rows:
//! `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/tests/all/validation_refusal_class.rs`
//! (`an_assessment_identifier_of_neither_published_form_is_the_services_own_422`),
//! `.../assessment_identifier_arn_fields.rs` and `.../assessment_identifier_length.rs` (every
//! ARN field class and every length bound, each with the same published sentence, and a
//! well-formed identifier reported missing), `.../request_validation.rs` and
//! `.../shared_service_arn_fields.rs`. So nothing it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget: a suite that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
