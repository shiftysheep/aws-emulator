// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a chain its two siblings already pin, kept
//! because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the least-privilege contract for `backup:StartBackupJob` watched through two
//! further readings — a client's own call made with an `sts:AssumeRole` session minted through
//! the router, and the execution an EventBridge rule started looked up through `ListExecutions`
//! scoped by `statusFilter` beside `ListBackupJobs` scoped `ByResourceArn`. Its own header said
//! what it added to the suites beside it: the OBSERVABILITY the same contract is checked
//! through, not the contract itself.
//!
//! Who holds that contract now:
//! [`crate::backup_event_rule_target_runs_its_backup_task`], which pins the whole handover
//! under a role that may make the call, and
//! [`crate::backup_event_rule_target_permission_decides_its_backup_task`], which drives what the
//! execution role's documents decide about the task's call over a WIDER row set — nothing about
//! the service, another action of it, the action over the ARN the request addresses, and every
//! action by wildcard — each with AWS Backup's own holding read after it. The access-denied
//! class AWS Backup's front door answers an unauthorized caller with is pinned where that gate
//! lives, in
//! `services/service-com-amazonaws-backup-cryocontrollerusermanager/tests/all/caller_authorization.rs`,
//! and the principal a refusal names for a session STS minted is pinned by the IAM and STS
//! suites of this target.
//!
//! What is knowingly given up: reading those two outcomes through `ListExecutions`'
//! `statusFilter` rather than through `DescribeExecution`, and the client-side half of the same
//! decision made with a session credential.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of a rule a sibling already pins over a wider table is where that reach is
//! bought most cheaply. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
