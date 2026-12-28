// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the crate that owns what it tested already holds it.
//!
//! It drove WHICH SQS target of an EventBridge rule the `Glue Job State Change` event of a job
//! run reaches — a row per policy form a target queue carries (an unconditioned grant, grants
//! scoped by `aws:SourceArn` and by `aws:SourceAccount` holding and not holding, no policy at
//! all, an explicit deny beside a grant, and a grant of another action only) — over the whole
//! assembled emulator with request authentication ON, through the harness
//! `glue_failed_job_run_event_target_policy.rs` held.
//!
//! That table now lives beside the services it spans, in the Glue crate's
//! `services/service-com-amazonaws-glue-awsglue/tests/all/job_run_event_queue_policy_forms.rs`,
//! which mounts EventBridge, Amazon SQS, IAM and Amazon S3 beside Glue on one engine and drives
//! the same forms over one run; the per-target boundary over the states a run comes to rest in
//! is that crate's `tests/all/job_run_event_target_permission.rs`, and the publication itself
//! its `tests/all/job_run_state_change_events.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite beside it, and its compiled code has to stay inside the link
//! budget the merge gate measures.
