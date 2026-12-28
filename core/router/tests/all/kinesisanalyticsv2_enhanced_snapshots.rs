// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rows the OWNING crate now carries.
//!
//! What it held — both operations that name an Amazon S3 snapshot location resolving that
//! location's bucket where the object store holds it, the held bucket served and the absent one
//! refused with nothing stored — is driven now by that crate's own suite
//! `services/service-com-amazonaws-kinesisanalyticsv2-kinesisanalytics-20180523/src/state/enhanced_snapshots/tests.rs`,
//! as `a_snapshot_location_is_resolved_where_the_object_store_holds_its_bucket`: the same two
//! operations, the bucket the store holds, the bucket it does not AND a `BucketARN` naming no
//! bucket at all, each refusal's own sentence, and the same proof that a refused import stores
//! no snapshot. The export and import legs it served are the same crate's
//! `an_exported_savepoint_is_in_the_bucket_under_the_prefix_the_export_reports` and
//! `an_import_needs_a_savepoint_under_the_source_prefix`. So nothing it asserted is unasserted
//! now, and the rows it did not have are asserted too.
//!
//! The IAM leg it carried decided nothing about the rule: the service execution role is resolved
//! by the create, which every row of the owning crate's suite performs with no IAM mounted, so
//! the rule needs the object store and the owning service alone.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and stands at its link ceiling, so a rule the owning crate can
//! drive belongs in that crate's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
