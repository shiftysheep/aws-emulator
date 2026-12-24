// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts.
//!
//! What it held — a mount target placed in the subnet the request names, with the `VpcId`,
//! the `AvailabilityZoneName`, the `AvailabilityZoneId` and the address read off the record
//! Amazon EC2 answers for that subnet, the per-Availability-Zone `MountTargetConflict`, the
//! `FileSystemInUse` of a file system that has mount targets, the `SubnetNotFound` of an
//! identifier EC2 holds no subnet for, and the `ModifyMountTargetSecurityGroups` replacement
//! with the `MountTargetNotFound` of a mount target that is gone — needs Amazon EFS and
//! Amazon EC2, which is exactly what
//! `services/service-com-amazonaws-efs-magnolioapiservice-v20150201/tests/all/harness.rs`
//! mounts on one engine. So every rule it read is read in that crate, over an equal or wider
//! row set:
//!
//! * the placement facts and their persistence, and the refusal of an unresolvable
//!   `SubnetId`, by `tests/all/mount_target_subnet_resolution.rs`
//!   (`a_mount_target_reports_and_keeps_the_placement_of_its_subnet` over the default VPC's
//!   subnets in two zones and subnets of two VPCs of the account's own, and
//!   `a_subnet_the_account_does_not_have_is_refused_and_writes_nothing` over four forms of an
//!   identifier that resolves to nothing, against this suite's four);
//! * the per-Availability-Zone restriction, keyed on the ZONE rather than on the subnet, by
//!   that suite's `a_second_mount_target_in_an_occupied_zone_is_refused_whichever_subnet_it_names`
//!   and by `tests/all/file_system_lifecycle.rs`;
//! * `FileSystemInUse` and its sentence by
//!   `only_a_mount_target_that_exists_makes_a_file_system_in_use` and by
//!   `tests/all/file_system_lifecycle.rs`;
//! * the security-group replacement, its 204 and the matching read, and the
//!   `MountTargetNotFound` of a deleted mount target, by
//!   `tests/all/mount_target_security_group_quota.rs`,
//!   `tests/all/file_system_lifecycle.rs` and `tests/all/error_message_construction.rs`.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget: a suite that needs only the services the owning crate's harness already has
//! belongs in that crate's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
