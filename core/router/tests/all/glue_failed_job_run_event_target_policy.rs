// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the crate that owns what it tested already holds it.
//!
//! It drove the FAILURE path of a Glue job run's `Glue Job State Change` publication over the
//! whole assembled emulator with request authentication ON — four `pythonshell` runs started
//! together, each coming to rest a different way, their events narrowed by a rule on
//! `detail.jobName` and `detail.state` and delivered to the one target queue whose policy
//! admits the events principal.
//!
//! Every rule it pinned is pinned by the Glue crate's own suites, which mount EventBridge,
//! Amazon SQS, IAM and Amazon S3 beside Glue on one engine:
//! `services/service-com-amazonaws-glue-awsglue/tests/all/job_run_state_change_events.rs` owns
//! the publication itself — the envelope, the `detail`, the severity of each terminal state and
//! the run's own `ErrorMessage` verbatim; `tests/all/job_run_refusal_event_reasons.rs` owns the
//! reasons a refused run reports; `tests/all/job_run_event_target_permission.rs` owns the
//! per-target permission boundary over the states a run comes to rest in; and
//! `tests/all/job_run_event_queue_policy_forms.rs` owns which policy FORMS admit the delivery.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite beside it, and its compiled code has to stay inside the link
//! budget the merge gate measures. What is not kept is the leg that drove the same chain with
//! request authentication on, for that reason alone.
