// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every row it drove is driven, on a router that verifies
//! every request signature, by the sibling that drives them on the STARTED emulator.
//!
//! It deployed the snapshot-export estate `cloudformation_rds_s3_export_estate_chain` declares —
//! destination bucket, export role, key, DB instance — through an in-process router with request
//! authentication ON, and then read the export leg: the terminal stack status with every output
//! resolved, the DB instance Amazon RDS reports available, the snapshot settling, and
//! `StartExportTask` refused with `InvalidS3BucketFault` for a destination the object store holds
//! no bucket under while the stack's own bucket is accepted.
//!
//! The axis it added — the emulator deciding the same chain while it VERIFIES signatures, so a
//! provisioning call made through the emulator's own callback has to land — is read by
//! `cfn_rds_export_estate_on_a_started_emulator`, which drives the same rows against the built
//! binary in its own process, with request authentication on and every call signed and verified
//! over TLS; and the rows themselves are read with authentication off by
//! `cloudformation_rds_s3_export_estate_chain`, which writes the declaration and the fault's
//! sentence both of those suites take.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget; the module stays so
//! the suites that name it in their own headers keep naming something.
