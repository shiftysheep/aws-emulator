// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove an alarm whose ACTION SWITCH was off over an Application Auto Scaling step policy and
//! then switched the actions back on, and started the whole assembled router to do it — so it
//! needed every service crate this crate's one integration-test target links, whose compiled code
//! has to stay inside the link budget.
//!
//! The same rule is read over the same three stores, in the crates that own them: the switch
//! withholding the policy and the next transition executing it exactly once at
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/muted_alarm_activity_log.rs`,
//! over more rows than this suite carried (how the switch came to be off, how the transition made
//! with the actions back on is raised, the scalable dimension and the direction of the step), with
//! the `desiredCount` Amazon ECS then holds read through `DescribeServices` there too; the alarm's
//! own side of it — that a muted alarm still evaluates, still transitions and invokes nothing, and
//! that its history gains the `Action` item only once the actions are on — at
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/actions_disabled_evaluation_delivery.rs`
//! and `.../tests/all/alarm_action_dispatch.rs`.
