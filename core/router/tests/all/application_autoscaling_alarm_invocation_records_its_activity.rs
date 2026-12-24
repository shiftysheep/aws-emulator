// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read back the scaling ACTIVITY an alarm-driven policy invocation leaves behind, and started
//! the whole assembled router to do it — so it needed every service crate this crate's one
//! integration-test target links, whose compiled code has to stay inside the link budget.
//!
//! The same rule is read over the same stores in the crate that owns the ledger, whose own test
//! harness mounts CloudWatch and Amazon ECS on one engine beside it: the one record a movement
//! appends, its `Description`, `Cause` and `StartTime`, and the terminal status and `EndTime` it
//! settles with once the owning service holds the capacity, at
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/movement_fulfilment.rs`,
//! `.../tests/all/step_scaling_execution.rs` and
//! `.../tests/all/ecs_step_scaling_activity_record.rs`; the record that names the trigger instead
//! of a capacity, which belongs to an activity that moved nothing, at
//! `.../tests/all/not_scaled_activities.rs`.
