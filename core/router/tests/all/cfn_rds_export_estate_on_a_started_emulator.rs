// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a chain its siblings
//! already pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the snapshot-export estate — a stack declaring the destination bucket, the
//! export role, the key and the DB instance, the manual snapshot of that instance, and
//! `StartExportTask` decided on the call — driven against the built binary over TLS with signed
//! calls.
//!
//! Who holds that chain now: the OWNING crate, at
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_s3_export_estate_stack.rs`,
//! which owns the declaration and the fault's own sentence and drives the rows in process; and
//! [`crate::cloudformation_rds_stack_settles_without_being_read`], which drives the DEPLOY of the
//! same estate on the started binary and — since a deploy whose decision is unreachable over that
//! front door leaves a client exactly where an unsettled stack does — the refusal leg crossing it.
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of rows a
//! sibling already pins is where that reach is bought most cheaply. It asserts nothing, on
//! purpose; what is left is this file, and only because the fixer tool set can write a file but
//! not remove one; the next change that can delete a path should remove it.
