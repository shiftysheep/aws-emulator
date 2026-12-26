// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove the one row its sibling's rows did not cross — the DIRECTION the movement goes — through
//! that sibling's runner, and started the whole assembled router to do it, so it needed every
//! service crate this crate's one integration-test target links, whose compiled code has to stay
//! inside the link budget.
//!
//! A scale in is one more input to the one rule, and that rule is read over a table of them in the
//! crate that owns the ledger: scale in and scale out, by one task and by several, under a
//! registration, a step policy and a target-tracking policy, at
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/movement_fulfilment.rs`,
//! where the count Amazon ECS holds and the tasks it runs for it are read through
//! `DescribeServices` beside the activity.
