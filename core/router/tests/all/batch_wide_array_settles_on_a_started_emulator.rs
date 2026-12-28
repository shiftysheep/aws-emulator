// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a MEASUREMENT, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove a twenty-four wide AWS Batch array job, and the companion job that probes its job
//! role's prefix scope, against the emulator a customer STARTS — the built binary on its own TLS
//! port, with every request's signature verified at its front door and every service crate sharing
//! one engine — and asserted every fact the behavioural scenario grades: the parent reaching
//! `SUCCEEDED` with `arrayPropertiesDetail.statusSummary` counting all twenty-four children,
//! `ListJobs(arrayJobId=…)` across every `JobStatus` enumerating exactly those children with the
//! indexes `0..23`, a DISTINCT `container.taskArn`, `exitCode` 0 and exactly one `attempts` entry
//! on each, `startedAt`/`stoppedAt` on all of them with at least one child starting only after
//! another had stopped (the queue draining in waves under `ComputeResource$maxvCpus`), exactly one
//! object per shard under the output prefix carrying its own index, its own container's hostname
//! and the SHA-256 of its own shard, and the probe exiting zero having had its out-of-scope
//! `PutObject` refused `AccessDenied` at HTTP 403 while its in-scope write landed. It PASSED, over
//! both a published maximum that holds sixteen children at once and one that holds four.
//!
//! What it measured, from the children's own recorded instants on that binary: the first child
//! reports `startedAt` three seconds after the submit (one span each for SUBMITTED to PENDING,
//! PENDING to RUNNABLE and the placement), each wave's running window is three seconds and change,
//! and each hand-over between waves is a second — so AWS Batch's own share of a wave is under a
//! tenth of a second of following its task, and the rest is the Amazon ECS task lifecycle. The whole
//! scenario costs thirteen seconds where the maximum holds sixteen children at once and thirty
//! where it holds four.
//!
//! Why it is a husk rather than a suite: this crate's one integration-test target links every
//! service crate and every suite in this directory, and the merge gate refuses a fix while that
//! binary's code reaches further than the x86-64 link limit — a binary that does not link blocks
//! every release, and this target is at that limit. Everything the measurement asserted is driven
//! by suites in the crate that OWNS the behaviour, over wider tables:
//! `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/wide_array_fans_out_to_what_its_children_reserve.rs`
//! (the fan-out, the per-child objects, the attempts and task identities, the job role's scope),
//! `tests/all/wide_array_drains_under_its_capacity_cap.rs` with
//! `tests/all/fractional_vcpu_reservations_fill_the_published_maximum.rs` (which children run
//! together, over a table of reservations and maxima),
//! `tests/all/wide_array_settles_while_the_client_makes_no_call.rs` (the same width settling with no
//! call of AWS Batch from the client at all) and
//! `tests/all/array_children_report_their_own_container.rs` (what each child's own program saw of
//! the container it ran in).
//!
//! It asserts nothing, on purpose. The file itself stays only because the fixer tool set that wrote
//! it can write a file but not remove one; the next change able to delete a path should delete it.
