// SPDX-License-Identifier: CC0-1.0

//! RETIRED, intentionally empty — the way the husks beside it are
//! (`eventbridge_ecs_target_launch_on_a_started_emulator`,
//! `eventbridge_ecs_target_pass_role_logs_on_a_started_emulator`): `automod` declares it as a
//! module of this target with nothing in it.
//!
//! What it held: the `iam:PassRole` LAUNCH DIFFERENTIAL of two Amazon ECS task targets of one
//! EventBridge rule, driven against the assembled router with request authentication switched
//! on in process.
//!
//! Who holds that rule now: [`crate::events_ecs_target_launch_on_the_started_binary`], which
//! drives the SAME differential — the same two roles differing in one statement, the same
//! per-event launch, the same per-task stream and the same repair — against the emulator a
//! client STARTS. That driving subsumes this one: the started binary verifies every request's
//! signature at its own front door and mounts every service crate, so both axes this suite
//! existed for are covered, and it additionally crosses the boot path a client reaches the
//! emulator through.
//!
//! Why it is empty rather than kept beside its successor: this crate's one integration-test
//! target links every service crate and every suite of this directory, and its compiled code
//! has to stay inside the link budget the merge gate may link. Two drivings of one rule are
//! that budget spent twice, so the rule is driven once, where it is driven most strictly.
