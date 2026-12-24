// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of two rules the owning crates pin, each over
//! a wider table, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! What it drove, on the assembled emulator:
//!
//! * a Glue job run executing AS its `Role`, so a trust document that admits the Glue service
//!   principal runs to `SUCCEEDED` and one that admits only another principal leaves the run
//!   `FAILED` with a `JobRun$ErrorMessage` naming the role — pinned over a wider table of trust
//!   documents by the Glue crate's own
//!   `services/service-com-amazonaws-glue-awsglue/tests/all/job_run_positive_control.rs` and
//!   `.../job_run_execution_role.rs`;
//! * a settled run published once onto the default EventBridge bus and handed to the targets of
//!   each matching rule, but received by a queue target only where that queue's own resource
//!   policy admits `sqs:SendMessage` to the EventBridge service principal — pinned by
//!   `services/service-com-amazonaws-glue-awsglue/tests/all/cfn_deployed_job_state_rule_to_sqs.rs`
//!   and by the EventBridge crate's own
//!   `services/service-com-amazonaws-eventbridge-awsevents/tests/all/queue_target_policy_authorization.rs`.
//!
//! The axis this file alone added was BOTH rules over the WHOLE mounted service set, in one
//! process on one engine. That composition is not kept by another suite, and this is what
//! retiring the file costs: what stays is each rule over the services it needs
//! (the owning crates above), beside the suites that hold the assembled, authenticating
//! emulator for work of this shape — [`crate::alarm_state_change_reaches_its_queue_on_the_assembled_router`]
//! for a publication made through the emulator's own callback with every signature verified,
//! [`crate::s3control_account_prefixed_endpoint_jobs`] for work that settles by the trust
//! document its role carries, and [`crate::boot_serve`] for the served front door itself.
//!
//! Why that cost is paid here: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release, so no fix of any service lands while it is over. A further driving of rules the
//! owning crates already pin, through the heaviest harness in this target, is the coverage
//! that costs that binary the most and buys the least, which is why this file is the one that
//! gave way. Restoring it belongs with a structural fix for the ceiling (the one `tests/all`
//! target split, which a fixer may not do), and the next change that can delete a path should
//! remove this file.
