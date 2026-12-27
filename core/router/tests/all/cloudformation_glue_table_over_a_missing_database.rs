// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! It drove what AWS Glue answers a client that reads a catalog table back after the stack which
//! was going to create it rolled back — one fixed `EntityNotFoundException` sentence whichever
//! step of the address resolved to nothing and whatever the request spelled, beside the
//! templated sentence the operation addressing the DATABASE itself keeps — over four spellings
//! of the absent database and three request shapes. Both services it reached, AWS CloudFormation
//! and AWS Glue, are mounted on one engine by the Glue crate's own suites, so the whole table is
//! driven there instead, with the same rows and the same reads, as
//! `services/service-com-amazonaws-glue-awsglue/tests/all/cfn_rolled_back_table_lookup_refusal.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
