// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, over a WIDER table, by the
//! crate that owns the answer.
//!
//! It read what a query at an ALIAS record set whose target is a load balancer of this emulator
//! is answered with: the addresses the owning service reports for that load balancer's nodes, in
//! the family the question asked about, rather than any address of the emulator serving the
//! alias — with a Classic Load Balancer as the target and its nodes' interfaces read out of
//! Amazon EC2.
//!
//! That rule is read by
//! `services/service-com-amazonaws-route53-awsdnsv20130401/tests/all/alias_to_a_load_balancer_published_at_a_served_address.rs`,
//! whose rows span how many nodes the resource holds, which families their addresses are in
//! against the family the query asks about, which of the two published values the target names,
//! the spelling of the target and a served address no service published a name for — and which
//! drives the answers both through this service's HTTP surface and off the wire of the zone's own
//! delegated name servers. The two registers a resource is published in are another service's to
//! write either way, which that suite writes itself.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and its compiled code has to stay inside the link budget: a second driving of a
//! rule the owning crate already reads over a wider set of inputs is where that budget is bought
//! back most cheaply. `automod` declares it as an empty module, which runs no test.
