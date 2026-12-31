// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, over a WIDER table and over
//! the same two services' stores, by the crate that owns the operation.
//!
//! It read how `CreateHealthCheckSource` resolves the `VpcId` it names against the account's own
//! Amazon EC2 inventory — a VPC the account holds is usable, one it does not hold is refused with
//! the modelled `InvalidVPCId` — driven through the production mount.
//!
//! That rule is read by
//! `services/service-com-amazonaws-route53-awsdnsv20130401/tests/all/health_check_sources.rs`,
//! whose rows span a value that is no VPC id at all, a well-formed id the account does not hold
//! and the id it does hold, and whose harness
//! (`hosted_zone_records::router_holding_vpcs`) mounts Route 53 beside Amazon EC2 over ONE
//! engine and puts the VPC in that service's own store — so the fact the refusal rests on lives
//! where this suite put it, and nothing it reported about the refusal is unreported now.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and its compiled code has to stay inside the link budget: a second driving of a
//! rule the owning crate already reads over both stores is where that budget is bought back most
//! cheaply. `automod` declares it as an empty module, which runs no test.
