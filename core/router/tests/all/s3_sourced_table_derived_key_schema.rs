// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the crate that owns the
//! rule it reads.
//!
//! What it held — that a single-item write giving no value to a key attribute the table's
//! `KeySchema` declares is refused `400 ValidationException` naming that attribute, walked over
//! the WIRE PATH a client keying a table per uploaded object takes (the object stored and served
//! over Amazon S3's own REST surface, the table driven over DynamoDB's JSON surface, both
//! mounted on one router over one shared engine) — needs DynamoDB and Amazon S3, and nothing
//! else. Amazon S3 is already a dependency of the DynamoDB crate, so the suite moved unchanged,
//! assertion for assertion, into
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/s3_sourced_derived_key_schema_wire_path.rs`,
//! beside the sibling that spans the class the rule generalises over — so nothing it asserted is
//! unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a suite whose services the OWNING
//! crate's own test target already mounts belongs in that crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
