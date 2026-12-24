// SPDX-License-Identifier: CC0-1.0

//! A HUSK. The rule this file held — **the stack that declared an ECS-on-EC2
//! capacity-provider estate comes down whatever the cluster's workload was when the client
//! asked for it** — is pinned over a wider table of declarations by the CloudFormation crate's
//! own `ecs_capacity_provider_stack_registers_its_container_instance.rs`, whose rows span how
//! the estate is DECLARED as well as what its workload is at the teardown (the task the row
//! placed released first, or still running on the provider's capacity).
//!
//! Why the suite is gone and this file stays: this one test target links every service crate of
//! the workspace, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every release.
//! A suite that needs ONE service's estate belongs in that service's own crate, which is where
//! the table above lives, so nothing of the coverage was lost with it (`zz_array_probe.rs`
//! states the same reason for the probes of this directory).
