// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a MEASUREMENT, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare, and because the
//! tool set that wrote it can write a file but not remove one; the next change able to delete a
//! path should delete it.
//!
//! It walked the Amazon ECS Managed Instances admission scenario against the WHOLE assembled
//! emulator — every service crate on one engine — to find where that scenario diverges: a
//! `MANAGED`/`ECS_MANAGED_INSTANCES` compute environment created over a network Amazon EC2 minted
//! and an instance profile and infrastructure role IAM holds, settling to `VALID` with its backing
//! Amazon ECS cluster, its queue settling over it, an `EC2`-capability definition refused on that
//! queue, and an `ecsProperties`/`MANAGED_INSTANCES` definition accepted and run. Everything it
//! measured is asserted, over wider tables, by the crate that OWNS the behaviour:
//! `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/managed_instances_queue_admission.rs`
//! (the settle, the refusal and the negative space) and that crate's
//! `tests/all/managed_instances_capacity_registers.rs` (the machines the provider's own launch
//! configuration places behind such an environment, and their registration into its cluster).
//!
//! It asserts nothing, on purpose: this crate's one integration-test target links every service
//! crate and every suite in this directory, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit, so a suite whose services the owning crate's
//! own target already mounts is where that reach is bought without losing coverage.
