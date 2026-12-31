// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of rules the owning crates already pin, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: the traffic a client drove through the address an Application Load Balancer
//! published in front of an `awsvpc` Amazon ECS service, and the two metric namespaces that
//! traffic was metered into, with the rows varying how the client addressed the load balancer,
//! which document it asked for and how many requests one batch drove.
//!
//! Who holds those rules now, each over a wider table, as this file's own header already
//! recorded before it was emptied:
//!
//! * the Application Load Balancer's cumulative request series — one `RequestCount` on the
//!   `LoadBalancer` dimension and one on the `TargetGroup` + `LoadBalancer` pair, each status
//!   class counted to the end that produced it, and a positive `TargetResponseTime` — is the
//!   owning crate's own:
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/\
//!   all/alb_request_metrics.rs`;
//! * the `AWS/ECS` half — a running service publishing `CPUUtilization` and
//!   `MemoryUtilization` in `Percent` on the `ClusterName` + `ServiceName` pair that names it —
//!   is [`crate::ecs_service_utilization_metrics`], which still owns the CloudWatch caller and
//!   the names that series carries;
//! * that a client handed `LoadBalancer$DNSName` dials it as it stands and is answered by the
//!   `ip` registration the group's checks found `healthy` is
//!   [`crate::ecs_alb_serves_its_awsvpc_tasks_container`], the suite that owns this topology and
//!   every fixture this file called.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second driving of rules the
//! owning crates already pin, through the HEAVIEST harness in this target (four services, a
//! hand-written raw HTTP/1.1 exchange on a published address and a polled metric store), is
//! where that reach is bought most cheaply. It asserts nothing, on purpose; the fixer tool set
//! that wrote this can write a file but not remove one, so the next change that can delete a
//! path should remove it.
