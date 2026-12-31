// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the crate that owns the
//! data stores it drove.
//!
//! What it held — that `CreateDatastore$kmsKeyArn` is resolved against the service that OWNS
//! keys before a data store is minted, over every form the member's pattern admits, each
//! endpoint and account an identifier can name, and the read that keeps reporting a key after
//! its deletion was scheduled — needs AWS HealthImaging and AWS KMS, and nothing else. So the
//! suite moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-medicalimaging-ahigatewayservice/tests/all/datastore_kms_key.rs`,
//! where both services are mounted on one shared engine exactly as `core/router/src/lib.rs`
//! mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a binary that does not link blocks
//! every release, and a driving the OWNING crate's own test target can mount belongs in that
//! crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
