// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty and carries no test; `automod` declares it as a
//! module of this target with nothing in it.
//!
//! What it held — that a supply chain tag write MERGES into the tags the addressed resource
//! already holds and never leaves one holding more tags than the model admits in a single
//! write (`TagMap`'s own `@length` max), refusing a write past that bound with the modelled
//! `ValidationException` (400) and persisting nothing, and that the call is decided against
//! the identity-based documents in force on the principal its credential speaks for, on the
//! resource it ADDRESSED, before anything is read or written — moved unchanged, assertion for
//! assertion, into
//! `services/service-com-amazonaws-supplychain-galaxypublicapigateway/tests/all/tag_writes_are_bounded_and_iam_decided.rs`.
//!
//! Nothing it asserted is unasserted now, and nothing about it is weakened: that crate's own
//! test target mounts IAM and STS beside the supply chain service on ONE engine exactly as
//! `core/router/src/lib.rs` mounts them — as its sibling `tests/all/resource_tagging.rs`
//! already does — so the session is still minted by a real `sts:AssumeRole` of a role a real
//! `iam:CreateRole` holds, under a document a real `iam:PutRolePolicy` stored.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a suite whose services one crate's own test binary already mounts
//! belongs in that binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; the next change able to delete a file should delete it.
