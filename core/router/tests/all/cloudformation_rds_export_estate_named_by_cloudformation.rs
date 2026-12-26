// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the snapshot-export estate, deployed with the
//! physical names CLOUDFORMATION itself chooses, kept because `automod` declares one module per
//! `.rs` file under `tests/all/`.
//!
//! What it held: the same estate its siblings deploy, declared by a template that NAMES none of
//! its resources — so the bucket, the export role and the DB instance each carried the physical
//! name CloudFormation generated and the client learned them only from the stack's `Outputs` —
//! submitted in both document forms (JSON, and YAML with the short-form tags), with the export
//! then decided on the call.
//!
//! Who holds those rows now: the GENERATED-NAME rule for these resource types, and the YAML
//! short-form document, are pinned by the OWNING crate at
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_generated_resource_names.rs`
//! and `tests/all/generated_physical_names.rs`, each over a wider table of types than the one
//! estate this file deployed; the estate's own deploy, its outputs and the export verdict that
//! follows — including the modelled `InvalidS3BucketFault` and the task a refusal must not record
//! — by that crate's `tests/all/rds_s3_export_estate_stack.rs` and by
//! [`crate::cloudformation_rds_s3_export_estate_chain`], which owns the destination axis and the
//! fault's sentence; and the stack carried to a terminal status with nobody reading it by
//! [`crate::cloudformation_rds_stack_settles_without_being_read`]. So nothing it asserted is
//! unasserted now.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A second
//! driving of a rule the owning crate already pins over a wider table is where that reach is
//! bought most cheaply. What is left is this file, and only because the fixer tool set that wrote
//! it can write a file but not remove one; the next change to touch this directory should delete
//! it.
