// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It was added under a diagnostic name while the report-export write of a build whose
//! destination bucket is locked to ONE principal ARN was being traced against the emulator a
//! customer starts. The rule it established — that every document in force on a build's call is
//! decided against the ARN of the role the build runs as, so a bucket policy denying every
//! principal whose `aws:PrincipalArn` is not the project's service role still takes the build's
//! own export — is pinned by the owning crate's
//! `tests/all/report_export_under_a_principal_scoped_bucket_policy.rs`, which drives the whole
//! table of clause shapes over the five services that rule needs.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
