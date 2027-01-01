// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving that needed only the services the Amazon ECS crate
//! itself depends on, and now lives in that crate's own test target.
//!
//! What it held — a `mountPoints` entry whose `readOnly` is `true` giving the container
//! read-only access to the volume, so the kernel refuses every write through it with EROFS
//! (`Read-only file system`), the volume keeps exactly what it held (a truncating write
//! included), the diagnostic goes where that command's standard error is directed, and the task
//! still reaches `STOPPED` with `EssentialContainerExited` — is driven by
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`
//! `efs_volume_handover_order_and_teardown.rs`, in
//! `a_read_only_mount_point_refuses_every_write_and_keeps_the_bytes`: the same volume mounted
//! TWICE into one container (read-write at `/data`, read-only at `/readonly`), over the write
//! forms this file spanned — an append and a truncation — with the destination of the
//! diagnostic asserted PER ROW (delivered beside the container's output where nothing redirects
//! it, and read back out of the file a `2> path` names, each row requiring that it is not in
//! the other place), the read-write mount of the same volume as the CONTROL for both forms
//! (where the write is served, the redirected file holds nothing and no diagnostic is
//! delivered), and a row whose program exits non-zero. The EROFS wording itself is pinned again
//! by that crate's `container_runtime.rs` and `container_image_session.rs`.
//!
//! It MOVED rather than being deleted because it needed Amazon ECS and CloudWatch Logs alone,
//! both of which that crate already depends on, so its test target mounts them on one engine
//! and links that crate instead of every service crate of the workspace. This crate's one
//! integration-test target links them all, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit — a binary that does not link blocks every
//! release.
//!
//! What is left is this file, because the tool set that moved it can write a file but not
//! remove one. `automod` declares it as an empty module, which runs no test; the next change
//! able to delete a path should delete it.
