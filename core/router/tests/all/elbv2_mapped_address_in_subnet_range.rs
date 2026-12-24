// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! binary mounts.
//!
//! It read, end to end, that an address a `SubnetMapping` pins belongs to the SUBNET it pins it
//! in — `CreateLoadBalancer` refusing one outside the subnet's range with `ValidationError` and
//! creating nothing, `SetSubnets` refusing it and leaving the placement alone — and needed
//! Elastic Load Balancing and Amazon EC2 and nothing else, while this crate's one
//! integration-test target links every service crate, whose compiled code has to stay inside the
//! link budget.
//!
//! That rule is now read over the same two services, mounted on one engine by the crate that
//! owns the load balancers, at
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/mapped_address_in_subnet_range_over_ec2.rs`,
//! beside the table of the rule over what EC2 reports
//! (`all/mapped_address_in_subnet_range.rs`).
