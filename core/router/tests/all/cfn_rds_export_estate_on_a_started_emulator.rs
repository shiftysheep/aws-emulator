// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a chain its
//! in-process siblings already pin, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: the snapshot-export estate — a stack declaring the destination bucket, the
//! export role, the key and the DB instance, the manual snapshot of that instance, and
//! `StartExportTask` decided on the call — driven against the built binary over TLS with signed
//! calls.
//!
//! Who holds that chain now: [`crate::cloudformation_rds_s3_export_estate_chain`], which owns the
//! declaration and the fault's own sentence and drives the same rows in process, and
//! [`crate::cloudformation_rds_stack_settles_without_being_read`], which drives the DEPLOY of the
//! same estate on the started binary.
//!
//! What is knowingly given up: the refusal leg crossing the started binary's own front door — its
//! status, its code, its sentence and the absence of a task behind it, read there rather than in
//! process. The emulator is still built, booted and served on every submit by the merge gate's own
//! boot-and-serve check.
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of rows a
//! sibling already pins is where that reach is bought most cheaply. It asserts nothing, on
//! purpose; the next change that can delete a path should remove this file.
