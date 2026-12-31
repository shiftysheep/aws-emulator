// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary LEG of a rule the OWNING crate pins over a
//! table, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: the documented bring-up of a graph DB cluster and its writer — a VPC, two zonal
//! subnets, a security group admitting the graph port, a DB subnet group, the cluster and its
//! writer — performed once against the emulator a customer STARTS, with the one assertion that a
//! client polling nothing but `DescribeDBInstances` sees the instance reach `available` inside its
//! first few reads while the cluster still publishes a well-formed address.
//!
//! Who holds that rule now, over a table spanning the engines, the classes, the member counts,
//! the orders the creates arrive in and what the convergence costs the client — which is where
//! this file's own header already pointed:
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/available_within_a_clients_first_reads.rs`,
//! in the crate whose handler owns the lifecycle. The routing half this leg also exercised — that
//! an SDK graph client signing the shared `rds` name is resolved to this service — is
//! [`crate::rds_docdb_neptune_signing_name_routing`], and what a graph cluster PUBLISHES as its
//! address is [`crate::neptune_cluster_endpoint_serves_the_graph_api`].
//!
//! What is knowingly given up, stated plainly: that one bring-up driven over a real socket with
//! the front door's request authentication and TLS in front of it. The emulator is still built,
//! booted and served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so a leg whose rule the owning crate already holds over a
//! wider table is where that reach is bought most cheaply, which is exactly the trade the sibling
//! husks of this directory already made. It asserts nothing, on purpose; the next change that can
//! delete a path should remove the file.
