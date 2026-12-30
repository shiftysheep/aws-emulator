// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! The Container Insights UTILIZATION a cluster publishes — what the containers of its running
//! tasks are measured USING (`CpuUtilized`, `MemoryUtilized`) beside what their definitions
//! RESERVE (`CpuReserved`, `MemoryReserved`), on the cluster's dimension and on its
//! cluster-and-service pair, for the `enabled`, `enhanced` and `disabled` values of the setting,
//! with the computing container measured above the waiting one — is driven unchanged by
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/insights_utilization_measures_its_containers.rs`,
//! row for row and assertion for assertion.
//!
//! Why it moved: Amazon ECS publishes that series into CloudWatch's own metric store through the
//! SHARED ENGINE, and the owning crate's harness already mounts CloudWatch (and CloudWatch Logs)
//! beside this service on one engine for the suites that read a published series back
//! (`tests/all/ecs_wire.rs`), so nothing in the reading needs the assembled router. This crate's
//! one integration-test target links every service crate of the workspace, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite that performs containers
//! and polls for their series carries one of the largest bodies in this target, so a rule that
//! can be driven in the owning crate is reach bought cheaply here.
//!
//! The file is left without items because `automod` declares one module per `.rs` file under
//! `tests/all/`. The next change that can delete a path should remove it.
