// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the crate that provisions
//! the resources it reads.
//!
//! What it held — that the journal and inventory tables of a V2 metadata configuration exist in
//! the store of the service that OWNS tables, so `GetTable`, `ListTables`, `DeleteTable` and
//! `DeleteNamespace` answer about them by the identifiers `GetBucketMetadataConfiguration`
//! publishes — needs Amazon S3 and Amazon S3 Tables, and nothing else. Amazon S3 Tables is
//! already a dependency of the Amazon S3 crate, so the suite moved unchanged, assertion for
//! assertion, into
//! `services/service-com-amazonaws-s3-amazons3/tests/all/metadata_tables_live_in_s3tables.rs`,
//! where both are mounted on one shared engine exactly as `core/router/src/lib.rs` mounts them —
//! so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a suite whose services the OWNING
//! crate's own test target already mounts belongs in that crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
