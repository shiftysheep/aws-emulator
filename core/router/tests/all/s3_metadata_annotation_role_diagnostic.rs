// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule the OWNING crate's own test target
//! already drives, over a wider table.
//!
//! It read the diagnostic `GetBucketMetadataConfiguration` reports for an ANNOTATION table that
//! could not be filled through the IAM role it names: the `ErrorMessage` of a table-provisioning
//! failure being the service's own FIXED diagnostic for that error class, whatever the request
//! named and whatever the emulator holds.
//!
//! `services/service-com-amazonaws-s3-amazons3/tests/all/bucket_metadata_annotation_role_permissions.rs`
//! drives that same rule — over the wire, with IAM mounted beside S3 and every role made by
//! IAM's own `CreateRole`, exactly as this file did — over a SUPERSET of its rows: which
//! principal a trust document names and in which form, which action it names, which effect it
//! states, whether IAM holds the role at all, and both calls that provision the table (the
//! create that names a whole configuration and the update that enables it on one), with the
//! table's `TableStatus`, `ErrorCode` and `ErrorMessage` asserted for each. The one axis that
//! lived here alone — the diagnostic's text spelled out by hand rather than read from the code
//! under test — is pinned in that suite as well, beside the code it already pinned
//! (`the_error_code_of_an_annotation_role_without_the_permissions_is_the_published_one`). So
//! nothing this file asserted is unasserted now.
//!
//! Why it is empty rather than kept: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release, and the gate refuses every fix while it is over. A driving whose services the owning
//! crate's own test target mounts is where that reach is bought most cheaply, which is the trade
//! the other husks of this directory record.
//!
//! `automod` declares it as an empty module, which runs no test, because this target refuses a
//! file it cannot declare and the fixer tool set that wrote this file can write a path but not
//! remove one; the next change able to remove a path should delete it. It asserts nothing, on
//! purpose.
