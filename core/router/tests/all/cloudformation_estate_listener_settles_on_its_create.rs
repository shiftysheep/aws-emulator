// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of the ESTATE-LEVEL leg of "a stack's
//! `AWS::ElasticLoadBalancingV2::Listener` settles on its create", kept because `automod`
//! declares one module per `.rs` file under `tests/all/` and this target refuses a file it
//! cannot declare.
//!
//! What it held: three estates deployed as stacks — an internal Application Load Balancer with
//! two `ip` HTTPS target groups, an internet-facing one carrying two listeners (one forwarding,
//! one answering a fixed response) and an internal Network Load Balancer with a TCP listener —
//! each held to its listener reaching `CREATE_COMPLETE` on the create's own answer rather than on
//! a wait, with two of them declaring an Amazon OpenSearch Service domain inside the stack's own
//! VPC and a CloudWatch alarm over the load balancer beside it.
//!
//! Who holds those legs now, each in the crate that links the services it needs:
//!
//! * the RULE and its rows — a listener reaching `CREATE_COMPLETE` on the create's answer across
//!   the load balancer's family and scheme, the listener's own protocol and port, a default
//!   action that forwards and one that answers a fixed response, one listener and two, and a
//!   resource still coming up beside it — by
//!   `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//!   elbv2_listener_create_settles.rs`, which drives them over that service's own wire and adds
//!   the complement this suite never had: a pairing Elastic Load Balancing REFUSES, failed with
//!   that service's own modelled refusal rather than with a wait;
//! * the FIVE-SERVICE estate the two search rows added — a listener created in the same
//!   deployment walk as a VPC search domain and an alarm over the load balancer, reaching
//!   `CREATE_COMPLETE` and publishing its outputs — by
//!   [`crate::cloudformation_monitored_alb_search_estate`], which deploys that very estate and
//!   reads it back from the services that own each resource.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A suite
//! whose every leg is pinned in a crate that links the services that leg needs is where that
//! reach is bought back without losing coverage. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the tool set that wrote it can write a file but
//! not remove one; the next change to touch this directory should delete it.
