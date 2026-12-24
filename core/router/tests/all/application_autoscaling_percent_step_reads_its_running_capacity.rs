// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove a `PercentChangeInCapacity` step over the capacity an ECS service is RUNNING and
//! watched the movement settle, and started the whole assembled router to do it — so it needed
//! every service crate this crate's one integration-test target links, whose compiled code has to
//! stay inside the link budget.
//!
//! The same rule is read over the same stores in the crates that own its two halves, whose own test
//! harnesses mount the services it needs on one engine: a Fargate service converging on the count
//! it was created with at
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`, and the
//! arithmetic a percentage step reads that running capacity with — the adjustment taken toward
//! zero, raised to `MinAdjustmentMagnitude`, clamped into the registered window — at
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/step_scaling_execution.rs`
//! and `.../tests/all/fargate_step_delivery.rs`, with the activity settling so a cooldown window
//! can be computed from its `EndTime` at `.../tests/all/movement_fulfilment.rs` and
//! `.../tests/all/step_scaling_cooldown_netting.rs`.
