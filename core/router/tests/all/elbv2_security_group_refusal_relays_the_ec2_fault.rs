// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! binary mounts.
//!
//! It read the REFUSAL Elastic Load Balancing states when the security groups a request names
//! cannot be resolved — the modelled `InvalidSecurityGroup` stating the whole fault the EC2 read
//! ran into, under the clause an SDK renders around a failed call — and needed this service and
//! Amazon EC2 and nothing else, while this crate's one integration-test target links every
//! service crate, whose compiled code has to stay inside the link budget.
//!
//! That rule is now read over the same two services, mounted on one engine by the crate that
//! owns the load balancers, at
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/relayed_ec2_security_group_fault.rs`,
//! beside the two suites that read WHICH class each named group earns
//! (`all/create_load_balancer_security_group_refusals.rs`) and the words of the configuration
//! class (`all/security_group_refusal_wording.rs`).
