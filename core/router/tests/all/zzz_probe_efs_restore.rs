// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and the fixer tool set that wrote this file can write a file but not remove one.
//!
//! It holds no test and asserts nothing: the rule it was written to drive — that an accepted AWS
//! Backup restore of an Amazon EFS recovery point is already performed when the start answers, so
//! the first read of the job and of the file system it created both report settled resources — is
//! pinned in the crate that owns it, over the whole table of restores:
//! `services/service-com-amazonaws-backup-cryocontrollerusermanager/tests/all/efs_backup_restore_round_trip.rs`,
//! `a_restore_and_the_file_system_it_created_are_settled_when_its_client_first_looks`. See the
//! husk beside it, `backup_efs_restore_settles_and_copies_source_tags`, for why that is where it
//! lives. The next change able to delete a file should delete this one.
