// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and the fixer tool set that wrote this file can write a file but not remove one.
//!
//! What it was written to drive: an accepted AWS Backup restore of an Amazon EFS recovery point
//! being PERFORMED by the call that accepts it, so the first read a client makes after the start
//! reports the terminal status with the ARN of the file system it created, and Amazon EFS already
//! reports that file system `available` — with the backup's tags on it exactly when
//! `CopySourceTagsToRestoredResource` asked for them.
//!
//! Who holds that rule: the AWS Backup crate's own test target, which links that crate alone,
//! mounts Amazon EFS beside it on one engine and drives the whole table —
//! `services/service-com-amazonaws-backup-cryocontrollerusermanager/tests/all/efs_backup_restore_round_trip.rs`,
//! `a_restore_and_the_file_system_it_created_are_settled_when_its_client_first_looks`.
//!
//! Why it is empty rather than a second driving of that table here: this crate's one
//! integration-test target links every service crate of the workspace, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures.
//! A rule the owning crate pins over a wider table is where that reach is bought most cheaply —
//! the same reason `efs_backup_job_lifecycle` beside it is a husk. The next change able to delete
//! a file should delete this one.
