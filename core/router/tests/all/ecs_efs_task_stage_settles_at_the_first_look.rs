// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving that needed only services the Amazon ECS crate itself
//! depends on, and now lives in that crate's own test target.
//!
//! What it held, in two halves that together are what makes a client's poll loop terminate:
//! **nothing a settled stage reports arrives later than the status that reports it**, and **a
//! read changes nothing a later caller sees**. Where each half is driven now, named exactly:
//!
//! * the Amazon ECS crate's `tests/all/efs_volume_handover_order_and_teardown.rs`, in
//!   `a_reused_revision_hands_its_volume_over_in_the_order_the_records_state` — every assertion
//!   is made against the FIRST read that reports `STOPPED` (its `stopCode`, its timestamps and
//!   its container's own `lastStatus` and `exitCode`), and the suite then reads the task and its
//!   `awslogs` stream AGAIN and requires exactly the same answers;
//! * the same file's `a_read_only_mount_point_refuses_every_write_and_keeps_the_bytes`, for a
//!   container that exits NON-ZERO (a row exiting 7, whose status the first settled read
//!   carries) and for the standard-error lines already delivered at that first look;
//! * the same file's `the_metered_size_is_the_data_a_task_wrote_through_its_mount`, for
//!   `DescribeFileSystems` re-metering nothing: the size read a second time is the size read
//!   first.
//!
//! What is NOT reproduced there, stated rather than implied: the `awsvpc` placement's
//! `attachments[].details[networkInterfaceId]` being present at the first settled read. The
//! replacement runs on the `EC2` launch path, which attaches no interface at all; that member
//! and the stages it moves through are pinned by the same crate's own
//! `tests/all/awsvpc_attachment_detail_set.rs`, `tests/all/attachment_state_reports.rs` and
//! `tests/all/awsvpc_task_interface_is_one_per_attachment.rs`, which read it off `DescribeTasks`
//! for an `awsvpc` placement.
//!
//! It MOVED rather than being deleted because it needed Amazon EFS, CloudWatch Logs and Amazon
//! ECS alone, all three of which that crate already depends on, so its test target mounts them
//! on one engine and links that crate instead of every service crate of the workspace. This
//! crate's one integration-test target links them all, and the merge gate refuses a fix while
//! that binary's code reaches further than the x86-64 link limit — a binary that does not link
//! blocks every release.
//!
//! What is left is this file, because the tool set that moved it can write a file but not
//! remove one. `automod` declares it as an empty module, which runs no test; the next change
//! able to delete a path should delete it.
