// SPDX-License-Identifier: CC0-1.0

//! Retired scratch suite, intentionally item-free.
//!
//! It was used, while tracing the Amazon ECS Managed Instances admission scenario, to drive
//! that scenario across the services that own its facts — the VPC subnet and security group the
//! environment's capacity provider names, the instance profile and infrastructure role behind
//! it, the compute environment and queue over them, the refused submit, and the Amazon EC2 and
//! Amazon ECS reads that show a refused submit launched no instance and registered no container
//! instance. Each of those reads answered for the empty negative space, so nothing here was
//! left to pin that the owning crate's own suites do not: the submit and the job it is read
//! back as are asserted by
//! `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/ecs_task_job_round_trip.rs`
//! and the capability refusal (with and without overrides, and over a DISABLED environment) by
//! that crate's `refused_before_anything_is_created.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the x86-64 release is
//! measured against; a suite with no items compiles to nothing.
