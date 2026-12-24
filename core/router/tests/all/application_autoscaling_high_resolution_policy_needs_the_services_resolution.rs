// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove the precondition a HIGH-RESOLUTION target-tracking policy carries — that the ECS
//! service is collecting the metric at that resolution — and started the whole assembled router to
//! do it, so it needed every service crate this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! The same rule is read over the same two stores in the crate that owns the policy, whose own test
//! harness mounts Amazon ECS beside it on one engine and states the resolution a service collects
//! at (`given_ecs_metric_resolution`): the precondition, the period the policy's alarms are
//! evaluated at and the refusal a service on the default resolution is answered with, at
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/target_tracking_alarms.rs`.
