// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — what it read MOVED, in full, into the crate that owns the operation, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! It read what an ACCEPTED export leaves behind on its KMS key and on the objects it delivered:
//! the `kms:CreateGrant` AWS KMS holds for the export principal, constrained to the source, and
//! the SSE-KMS encryption every delivered object is stored under — over each spelling `KmsKeyId`
//! publishes for one key. Every row of that table now runs in
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/export_key_grant_and_object_encryption.rs`,
//! which mounts Amazon S3, IAM and AWS KMS beside Amazon RDS on ONE engine "exactly as the
//! assembled router mounts them" and reads the grant and the objects back through those services'
//! own operations (`ListGrants`, `ListObjectsV2`, `HeadObject`) — the same four services this
//! file drove, so nothing it asserted is unasserted now.
//!
//! Why it is empty: this one integration-test target links every service crate of the workspace,
//! and the x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A suite needing only
//! services the OWNING crate's own test target already mounts is the first thing to move out of
//! it. The file is left without items because this fixer's tool set can write a file but not
//! remove one; the next change able to delete a file should delete it.
