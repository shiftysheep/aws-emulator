// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of the DECLARATION
//! [`crate::cloudformation_rds_export_estate_named_by_cloudformation`] deployed, kept because
//! `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the snapshot-export estate with every physical name left to CloudFormation, in
//! the two document forms a template is submitted in. It called the emulator from nowhere — it
//! was the document the suite beside it deployed — so it is retired with that suite, whose own
//! husk names the sibling and owning-crate suites that hold its rows now.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures. What is left is this file, and only because the fixer tool set
//! that wrote it can write a file but not remove one; the next change to touch this directory
//! should delete it.
