// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of rules the owning crate and two siblings
//! already pin, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare. The next change able to delete a file
//! should delete it.
//!
//! What it held: a Neptune cluster created through the control plane, a MEMBER instance created
//! into it, both read back, and the graph API dialled at the pair the member's read reported.
//!
//! Where each of those rules is asserted now, each over a wider table:
//!
//! * the MEMBER's own `Endpoint$Address` and `Endpoint$Port` being the pair its CLUSTER
//!   publishes, and `DescribeDBClusters`/`DescribeDBInstances` reporting the pair the creates
//!   published, are graded in the crate that owns the control plane —
//!   `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/api_plane_cluster_endpoint.rs`,
//!   whose table spans the address the client is talking to (loopback by number and by name,
//!   with a port and without), the port the create asks for, an engine served a native wire and
//!   one served no plane at all, and which reads every row back through the describe;
//! * the VALUE the published pair must carry and the in-process dial of it are graded by
//!   `neptune_cluster_endpoint_serves_the_graph_api.rs`, over that same table of addresses and
//!   ports;
//! * that a connection to the published pair is ACCEPTED on a real socket is graded by
//!   `neptunedata_published_cluster_endpoint_is_served.rs`;
//! * the member instance's own lifecycle, and the cluster reporting it as its writer beside the
//!   connection endpoint a client dials, are graded by
//!   `neptune_writer_instance_reaches_available.rs`.
//!
//! So nothing this file asserted is unasserted now.
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving, through the heaviest harness in this target, of
//! rules the owning crate pins over a wider table is the first thing to go.
