// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the sibling that already pins every rule it
//! read.
//!
//! It drove the replacement of an `AWS::Glue::Job` whose declared `Name` an update changes, under
//! each value `UpdateReplacePolicy` takes. That rule is CloudFormation's own — an update that
//! asks a resource for a value one of its create-only properties cannot take replaces it INSIDE
//! the update, and the old physical resource's cleanup follows its own `UpdateReplacePolicy` —
//! and it is pinned, over the same rows (each published value of the attribute, a declaration
//! stating none, and a replacement following an in-place update), by
//! `cloudformation_retained_glue_database_outlives_its_replacement`, and beside it by
//! `cloudformation_retained_bucket_outlives_its_replacement`,
//! `cloudformation_retained_events_rule_outlives_its_replacement` and
//! `cloudformation_retained_resources_and_rollback_reporting`. That a stack provisions an AWS
//! Glue job at all, and that AWS Glue answers `GetJob` for the one it created, is read by
//! `cloudformation_provisions_glue_jobs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
