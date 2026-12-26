// SPDX-License-Identifier: CC0-1.0

//! An intentionally EMPTY suite: it declares no items.
//!
//! The rule it drove — an Auto Scaling group-backed capacity provider a CloudFormation stack
//! declares IS the cluster's capacity, so the group's machine registers as an `ACTIVE`,
//! agent-connected container instance, a `capacityProviderStrategy` naming the provider places an
//! `EC2` task on it that reaches `RUNNING`, and the stack comes down again once the caller has
//! released that task — is stated and spanned by
//! [`crate::ecs_capacity_provider_estate_on_a_started_emulator`], which drives the very same
//! estate over the STARTED binary: its own TLS front door, request-signature verification and the
//! credentials the process publishes, for both ways a run names the provider and both ways a
//! caller ends. That is this emulator as a client reaches it, so it already covers the assembled
//! router this suite drove.
//!
//! How the estate is DECLARED is spanned beside it by the CloudFormation crate's own ten-row
//! table (`ecs_capacity_provider_stack_registers_its_container_instance.rs`), and the
//! registration itself by the Amazon ECS crate's `asg_backed_provider_capacity_runs_a_task.rs`.
//!
//! Nothing is asserted here on purpose: this crate's one integration-test target links every
//! service crate, and a second driving of a rule a sibling already pins over a wider table — in a
//! weaker environment than that sibling's — buys nothing for the compiled code it would add.
