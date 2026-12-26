// SPDX-License-Identifier: CC0-1.0

//! Retired scratch suite, intentionally item-free.
//!
//! It was used, while tracing the Amazon ECS Managed Instances admission scenario, to walk the
//! whole sequence in one pass (a `MANAGED`/`ECS_MANAGED_INSTANCES` compute environment and its
//! queue settling, an `EC2` definition refused on that queue, and an `ecsProperties` definition
//! accepted on it). Everything it observed is now asserted, in tables, by the suites that own
//! each half: [`super::ecs_task_job_round_trip`] for the submit of an Amazon ECS task
//! definition and the job it is read back as, and
//! [`super::refused_before_anything_is_created`] for the capability refusal that keeps a
//! definition of another capability off such a queue.
//!
//! The file is left without items because this crate's integration tests are one target: a
//! suite with no items compiles to nothing and costs the target no code.
