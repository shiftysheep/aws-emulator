// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite whose rows the OWNING crate now carries.
//!
//! It drove, over the assembled router, the ADDRESSES a load balancer's own nodes carry against
//! the value it publishes: one service-managed network interface per subnet, each with a private
//! address out of that subnet and a public one exactly where the load balancer's `Scheme` gives
//! its nodes one ("the nodes of an Internet-facing load balancer have public IP addresses. … The
//! nodes of an internal load balancer have only private IP addresses",
//! `CreateLoadBalancerInput$Scheme`), with the address this emulator serves the load balancer at
//! dialled for real.
//!
//! Every row of it is now a row of the ELBv2 crate's own
//! `tests/all/node_interface_public_address.rs`, which mounts Amazon EC2 beside Elastic Load
//! Balancing on one engine — so it reads the very same inventory through EC2's own
//! `DescribeNetworkInterfaces` — and spans the same dimensions over more of them: every family
//! against both schemes and a request naming none, one and two zones and a third added by a later
//! `SetSubnets`, each node's subnet and private range, the public addresses the nodes announce
//! against the set the published value resolves to, and a real connection to the address this
//! emulator serves the load balancer at. The one check this file held that the crate suite did
//! not — that a node's private address comes out of its own subnet's block — moved there with
//! this change.
//!
//! Why it is empty rather than deleted: `automod` declares one module per `.rs` file under
//! `tests/all/`, so the file stays while the module does. Why it is empty at all: this one test
//! target links every service crate of the workspace, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that does
//! not link blocks every release. A second driving of a rule the owning crate pins over a wider
//! table is where that reach is bought most cheaply.
//!
//! It asserts nothing, on purpose.
