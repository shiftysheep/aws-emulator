// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rows the OWNING crate already carries.
//!
//! What it held — what a WAFv2 logging configuration in front of a deployed REST stage keeps
//! out of the record it delivers, over the components `RedactedFields` admits — is driven by
//! API Gateway's own crate, which mounts the same three services (the api and its stage, the
//! web ACL and its configuration, and the log group the record lands in) on one engine and
//! reads every record back through CloudWatch Logs' own reader:
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_web_acl_logging.rs`,
//! as `a_blocked_request_leaves_a_record_with_the_declared_fields_redacted`, drives the same
//! rule over a SUPERSET of these rows — nothing redacted, each of the four components on its
//! own, a `SingleHeader` named in another case than it arrived in, a name no header of the
//! request carries, two components at once and all four at once — beside the action the web
//! ACL applied, the rule that applied it and the status the client got. The destination half
//! is `.../stage_web_acl_logging_destination_binding.rs` and the bucket half
//! `.../stage_web_acl_logging_bucket_delivery.rs`. So nothing this file asserted is
//! unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. What is left is this file, because the fixer tool set that
//! wrote it can write a file but not remove one; `automod` declares it as an empty module,
//! which runs no test, and the next change to touch this directory should delete it.
