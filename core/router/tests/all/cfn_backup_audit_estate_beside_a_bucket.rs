// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's test of a Backup audit/restore-testing estate
//! declared beside an `AWS::S3::Bucket`, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! What it held: a stack declaring a plain bucket beside an audit report plan, and one declaring a
//! vault with a restore testing plan and its selection, deployed in three Regions with request
//! authentication ON — the rule that CloudFormation calls each owning service at the endpoint of
//! the stack's own Region, so every declared resource reaches `CREATE_COMPLETE` and reads back
//! there.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further than
//! the limit it may link. The suite mounted CloudFormation, Amazon S3 and AWS Backup on one engine
//! itself rather than through `core/router/src/lib.rs`, which is the same assembly the
//! CloudFormation crate's own harness makes — so it lives there instead, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/backup_audit_estate_beside_a_bucket.rs`,
//! where it costs this binary nothing. Nothing else in this directory reads anything from this
//! file.
