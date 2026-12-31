// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary driving of a rule the OWNING crate pins over a
//! wider table, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! What it held: one build producing a run for two report groups that export into the same
//! bucket, whose service role may write one group's destination and not its twin's — the build
//! settling with its `UPLOAD_ARTIFACTS` phase FAILED, nothing under the withheld path, the granted
//! twin's raw data at its own, the withheld group's run still readable with the case its result
//! file declared, and the next build succeeding once the second path is granted — driven against
//! the emulator a customer STARTS.
//!
//! Who holds that rule now, over the whole table of arrangements of the grant rather than the one
//! arrangement this file drove:
//! `services/service-com-amazonaws-codebuild-codebuild-20161006/tests/all/`
//! `report_export_permission_differential.rs`, in the crate that owns the build — which mounts
//! IAM, Amazon S3 and CloudWatch Logs beside CodeBuild on one engine the way the assembled
//! emulator does, varies WHICH of the two destinations the grant covers (the first, the second,
//! both, neither) in `each_export_destination_is_written_only_where_the_role_may_write_it`, and
//! pins the re-grant in `granting_the_withheld_destination_exports_the_next_builds_run`.
//!
//! What is knowingly given up, stated plainly: that differential driven over a real socket with
//! the front door's request authentication and TLS in front of it. The emulator is still built,
//! booted and served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so it is where that reach is bought most cheaply, which is
//! exactly the trade the sibling husks of this directory already made
//! (`ecs_asg_capacity_provider_estate_on_the_started_binary`,
//! `codebuild_report_export_permission_differential`). It asserts nothing, on purpose; the next
//! change that can delete a path should remove the file.
