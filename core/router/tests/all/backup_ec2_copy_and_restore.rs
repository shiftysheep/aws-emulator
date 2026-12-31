// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of two rules the sibling beside it already
//! drives, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the AMI a COPY of an Amazon EC2 INSTANCE backup mints, and the user data a
//! RESTORE of such a point does not carry — the instance halves of the two rules
//! [`crate::backup_ec2_restore_and_copy`] drives over an Amazon EBS volume (a copy of a
//! recovery point that IS a resource of the owning service mints an INDEPENDENT resource of
//! the same kind, which that service resolves and the destination vault holds; a restore
//! creates a resource from the backup's own artefact and carries nothing the backup captured
//! none of), plus that suite's own instance-restore configuration rows.
//!
//! Who holds those rules now: [`crate::backup_ec2_restore_and_copy`], which drives both of them
//! end to end with Amazon EC2 mounted beside AWS Backup — including an instance restore — and
//! [`crate::backup_ec2_recovery_point_is_its_native_artefact`], which pins that a recovery
//! point of an EC2 resource IS the artefact Amazon EC2 holds, for the AMI as well as the
//! snapshot. What a copy job stores and reports, over every protected-resource type, is the
//! AWS Backup crate's own `.../copy_job.rs`.
//!
//! What is knowingly given up: the second AMI an instance-backup copy mints being resolvable in
//! Amazon EC2 under an id of its own, and the user data a restored instance does not inherit.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of rules a sibling already drives is where that reach is bought most cheaply.
//! It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
