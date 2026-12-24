// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It stood up two twin ECS services — one whose alarm was fed a breaching datapoint and one whose
//! alarm nothing ever published for — and asserted that only the fed twin's step moved a task
//! count, and it started the whole assembled router to do it, so it needed every service crate this
//! crate's one integration-test target links, whose compiled code has to stay inside the link
//! budget.
//!
//! The same rule is read in the crates that own its two halves: a service whose placement is
//! satisfiable running the tasks it was asked for at
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`, and an alarm
//! no datapoint was ever published to applying no step — over each `TreatMissingData` arm that
//! substitutes no breach, with the registered capacity and the empty activity ledger read back — at
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/unfed_alarm_missing_data_arms.rs`,
//! beside the fed control in `.../tests/all/step_scaling_execution.rs`.
