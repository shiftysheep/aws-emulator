// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of how a settled ARRAY job is enumerated and accounted
//! for, which the OWNING crate drives rule by rule.
//!
//! What it held — a `ListJobs$arrayJobId` listing reaching every child of a settled array for the
//! `JobStatus` each one is in and for no other, page by page under `maxResults` until no
//! `nextToken` comes back; each listed child reporting its own `ArrayPropertiesDetail$index`; the
//! parent's `ArrayPropertiesDetail$statusSummary` accounting for every modelled status, zero
//! included; the parent recording no `AttemptDetail` of its own; and the `awslogs` group holding
//! exactly the streams those children own — is driven by the Batch crate's own suites, whose
//! fixtures mount Batch, Amazon ECS, Amazon EC2, CloudWatch Logs, IAM and Amazon S3 on one engine:
//!
//! * the child listing under `arrayJobId`, which statuses it answers and the per-index dependency
//!   each array form inherits, by `tests/all/list_jobs_by_array_parent.rs` and
//!   `tests/all/list_jobs_default_status_narrowing.rs`; the `maxResults`/`nextToken` paging rule
//!   itself — every item seen exactly once — by `tests/all/job_lifecycle.rs`, which drives it over
//!   this service's listings;
//! * the per-child `index`, exit status, terminal status and own log stream, and the parent's
//!   `statusSummary` counting those real outcomes with zero in every status no child is in, by
//!   `tests/all/array_child_index_drives_its_own_run.rs` and
//!   `tests/all/sequential_array_children_run_in_index_order.rs` (over more rows than this suite
//!   carried: the array's size, the shape of each child's program, and the no-`dependsOn`
//!   contrast);
//! * the parent recording no attempt of its own, and the summary of a twenty-four wide array that
//!   settles with no client call at all, by
//!   `tests/all/wide_array_settles_while_the_client_makes_no_call.rs`.
//!
//! So nothing it asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every service
//! crate and every router suite, and the merge gate refuses a fix while that binary's code reaches
//! further than the x86-64 link limit — a binary that does not link blocks every release. A suite
//! driving rules the crate which OWNS them already drives, over the services that crate's own test
//! target mounts, is where that reach is bought without losing coverage, exactly as the sibling
//! husks of this directory were bought. It asserts nothing, on purpose.
//!
//! What is left is this file, because the tool set that retired it can write a file but not remove
//! one. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it.
