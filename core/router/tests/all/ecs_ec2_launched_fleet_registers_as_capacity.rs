// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts — Amazon EC2 for the machines and the network they sit in, AWS IAM for the
//! role a host runs as, both of them that crate's own dependencies — so both rules it read now
//! live there, over the same tables, as
//! `service-com-amazonaws-ecs-amazonec2containerservicev20141113`'s
//! `tests/all/launched_fleet_registers_as_capacity.rs`: the FLEET a cluster's launches give it
//! (one host, two hosts in two zones, two hosts in one subnet, a host configured for a cluster
//! the account does not hold) and the IAM decision the agent's registration is subject to (the
//! role granting it, the role granting the agent's other actions only, the grant scoped to this
//! cluster and to another, an explicit deny, no document at all, the managed policy AWS
//! publishes, and a host running as no instance profile) — with the profile named by its ARN and
//! by its name.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
