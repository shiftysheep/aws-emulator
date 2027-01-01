// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, so it now lives there as
//! `service-com-amazonaws-ecs-amazonec2containerservicev20141113`'s
//! `tests/all/capacity_counts_from_its_machines_start.rs`, which drives the same four stores
//! (Amazon ECS, Amazon EC2, Amazon EC2 Auto Scaling and Parameter Store, all of them that
//! crate's own dependencies) over the same rows and the same capacity-provider flow.
//!
//! The rule moved with it, in the form the recorded behaviour of a launched host holds it:
//! capacity counts from the LAUNCH that created the machine, so the cluster reports every host
//! a group's capacity change or a `RunInstances` created on the FIRST read after it, with no
//! span of Amazon ECS's own on top of Amazon EC2's bring-up. The first-read half is also read,
//! over its own rows, by that crate's `launched_capacity_promptness`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
