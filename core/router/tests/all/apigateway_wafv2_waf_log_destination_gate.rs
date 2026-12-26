// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rows the OWNING crate already carries.
//!
//! What it held — what a `PutLoggingConfiguration` in front of a deployed REST stage decides
//! about the destination it names, and what the accepted configuration then delivers — is
//! driven by API Gateway's own crate, which mounts the same three services (the api and its
//! stage, the web ACL and its configuration, and the destination the records land in) on one
//! engine and reads every outcome back through the destination service's own reader:
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_web_acl_logging_destination_binding.rs`
//! drives the same rule over a SUPERSET of these rows — a destination whose name does not
//! begin with `aws-waf-logs-` refused with `WAFInvalidParameterException` (HTTP 400) and
//! changing nothing, each KIND of destination and each WAY a name fails the prefix, both
//! published forms of a log-group ARN, and one record per inspected request with
//! `RedactedFields` applied — while `.../stage_web_acl_logging_bucket_delivery.rs` carries
//! the bucket destination (and the refusal of the read once the configuration is gone) and
//! `.../stage_web_acl_logging.rs` what one record shows. The matrix of destination kinds is
//! WAFv2's own
//! `services/service-com-amazonaws-wafv2-awswaf-20190729/tests/all/logging_destination_delivery.rs`.
//! So nothing this file asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. What is left is this file, because the fixer tool set that
//! wrote it can write a file but not remove one; `automod` declares it as an empty module,
//! which runs no test, and the next change to touch this directory should delete it.
