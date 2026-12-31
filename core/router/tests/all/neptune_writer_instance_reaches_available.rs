// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the documented bring-up of a graph DB cluster and its members over a router
//! assembled inside the test process — a VPC, two zonal subnets, a security group, a DB subnet
//! group, `CreateDBCluster`, `CreateDBInstance` — and asserted that each create is answered in
//! the transient `creating` status and that every member then converges to `available` with
//! nothing but `DescribeDBInstances` reports called after it, somewhere inside a 120 s deadline.
//!
//! That bound says nothing about what the convergence COSTS the client waiting for it, which is
//! what a provisioning client actually has to spend, so the rule and its bounds now live beside
//! the handler that owns the lifecycle, in
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/available_within_a_clients_first_reads.rs`:
//! the reads a client spends before the resource reports its terminal status, the wall clock
//! that convergence may take from the create, and the wall clock the control-plane calls ahead
//! of the wait may cost — over a table spanning the engines, the classes, the orders the two
//! creates arrive in and the member counts. Keeping this copy as well would be two drifting
//! copies of one 450-line bring-up, and this crate's one integration-test target links every
//! service crate, so its compiled code has to stay inside the link budget.
//!
//! What needed this crate — that a graph cluster's PUBLISHED address and port reach a graph API
//! a client can dial — is pinned by [`crate::neptune_cluster_endpoint_serves_the_graph_api`] and
//! [`crate::neptune_graph_endpoint_is_dialable`], which still drive the assembled emulator.
//!
//! The started-binary leg of the bring-up that stood beside this one is a husk now for the same
//! reason ([`crate::neptune_writer_converges_on_a_started_emulator`]): the rule and its bounds are
//! the owning crate's, and the routing half it also exercised — that an SDK graph client signing
//! the shared `rds` name is resolved to this service — is
//! [`crate::rds_docdb_neptune_signing_name_routing`].
