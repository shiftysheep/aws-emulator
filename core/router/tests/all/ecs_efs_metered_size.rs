// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving that needed only services the Amazon ECS crate itself
//! depends on, and now lives in that crate's own test target.
//!
//! What it held — `FileSystemSize$Value` being "the latest known metered size (in bytes) of
//! data stored in the file system", so the size Amazon EFS reports is a metering of the data it
//! HOLDS whichever client stored it: the bytes a container wrote through its
//! `efsVolumeConfiguration` mount are metered, with the `Timestamp` the metering determined
//! them at, and a write the mount REFUSED stores nothing and moves that size not at all — is
//! driven by `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`
//! `efs_volume_handover_order_and_teardown.rs`, in
//! `the_metered_size_is_the_data_a_task_wrote_through_its_mount`: the same two arms, one
//! revision mounting the file system read-write and one read-only, each run's program arriving
//! as the launch's container override and every value read back through `GetLogEvents` and
//! `DescribeFileSystems`.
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
