// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove a step scaling policy that keeps stepping while its alarm STANDS in `ALARM` over a load
//! that does not let up, and started the whole assembled router to do it — so it needed every
//! service crate this crate's one integration-test target links, whose compiled code has to stay
//! inside the link budget.
//!
//! The same rule is read in the crate that owns the policy and the ledger: a standing alarm
//! invoking its actions again over a measurement it has not decided on yet at
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/standing_alarm_reinvocation.rs`,
//! and what the wait the policy asks for then does with those invocations — one movement per
//! cooldown, clamped into the registered window, with the `desiredCount` Amazon ECS holds read back
//! through `DescribeServices` — at `.../tests/all/continuing_breach_cooldown_arc.rs` and
//! `.../tests/all/step_scaling_cooldown_netting.rs`.
