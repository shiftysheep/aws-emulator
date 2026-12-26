// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the in-process driving of the snapshot-export ESTATE and the
//! export it exists to run, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a stack declaring the destination bucket, the export role, the key and the DB
//! instance reaching a TERMINAL status with every declared output resolved, the manual snapshot
//! of that instance leaving `creating` for `available`, and `StartExportTask` decided on the
//! call — refused with the modelled `InvalidS3BucketFault` (HTTP 400), recording no task, for
//! destinations the object store holds nothing under (two absent names, and one the stack had
//! created and the client then deleted), and accepted for the bucket the stack created, with the
//! key named by its ARN and by its bare key ID.
//!
//! Who holds those rows now:
//!
//! * the ESTATE's deploy, its published outputs, the snapshot that follows it and the export
//!   verdict for an absent destination and for the bucket the stack created — with the fault's
//!   own sentence, built from the name the request carried — are pinned by the OWNING crate,
//!   over the same five services mounted on one engine, at
//!   `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_s3_export_estate_stack.rs`
//!   (six declaration rows, the rollback a refused resource earns, and the whole chain in three
//!   Regions);
//! * the destination the object store HELD and the client then DELETED, which is the row that
//!   says the verdict follows what the service owning buckets holds at the INSTANT of the call,
//!   by the Amazon RDS crate's
//!   `tests/all/export_identifier_free_after_a_refusal.rs` (its deleted-destination row, driven
//!   through Amazon S3's own `DeleteBucket` and `HeadBucket`);
//! * the KEY named by each spelling `KmsKeyId` admits by that crate's
//!   `tests/all/export_key_reference_forms_precede_the_source.rs`;
//! * what a refused export leaves behind — no task under the identifier, and the same answer on
//!   every attempt — by that crate's `tests/all/export_refusal_repeats_identically.rs`;
//! * and the stack carried to its terminal status with nobody reading it, including on the
//!   binary a client starts, by [`crate::cloudformation_rds_stack_settles_without_being_read`].
//!
//! So nothing it asserted is unasserted now; what is knowingly given up is the SECOND driving of
//! those rows through this crate's assembled router.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A second
//! driving of rows the owning crates already pin is where that reach is bought most cheaply. What
//! is left is this file, and only because the fixer tool set that wrote it can write a file but
//! not remove one; the next change to touch this directory should delete it.
