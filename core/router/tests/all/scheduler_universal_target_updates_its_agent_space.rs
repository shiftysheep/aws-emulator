// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is read by the siblings that drive it
//! over the SAME assembled router, and each axis its rows differed along is tabled in the crate
//! that owns the schedule.
//!
//! What it held: that a `Target.Arn` of the form
//! `arn:<partition>:scheduler:::aws-sdk:<service>:<operation>` names a CALL rather than a
//! resource, so at each occurrence EventBridge Scheduler acts as `Target.RoleArn` and makes
//! that operation's call with `Target.Input` as its request document — here Security Agent's
//! `UpdateAgentSpace` — that a request the operation refuses has no effect and reaches the
//! queue the schedule names for failed events under the code that operation answered, and that
//! a one-time schedule whose `ActionAfterCompletion` is `DELETE` is gone once its occurrence
//! has been delivered.
//!
//! Where each half is read now:
//!
//! * over this very router, by
//!   [`crate::scheduler_universal_target_invalidates_its_distribution`],
//!   [`crate::scheduler_universal_target_invokes_its_lambda`] and
//!   [`crate::scheduler_universal_target_starts_its_codebuild_build`], which drive the same
//!   universal-target rule for three other services, each reading the invoked service's own
//!   record of the call and the dead-letter event a refused one earns;
//! * in `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/`, by
//!   `universal_target_member_spelling.rs` and `universal_target_request_payload.rs` for WHICH
//!   members the `Input` carries and the spelling they are keyed under, by
//!   `universal_target_refusal_report.rs` and `universal_target_dead_letter.rs` for a refused
//!   call's report, by `universal_target_invocation.rs` and
//!   `signed_universal_target_invocation.rs` for the call itself, and by `occurrence_timing.rs`
//!   for `ActionAfterCompletion` once a series has completed.
//!
//! Why it is empty rather than split out: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. Splitting that target would be the structural answer, and it is not reachable
//! from here (`core/router/Cargo.toml` and the target's root are not editable), so the fourth
//! driving of one rule is where the reach is bought most cheaply. It asserts nothing, on
//! purpose.
