// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty.
//!
//! This file held a diagnostic that drove the whole add-on flow — a cluster in the
//! caller's own VPC, its node group's instances registering as Ready nodes, an
//! autoscaler over a workload a client applied — against the assembled emulator while
//! the stall this fix is for was being located. Every rule it exercised is pinned where
//! it belongs: the autoscaler's own in
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/autoscaler_scale_in_stabilization.rs`,
//! and the assembled-emulator prefix it needed by
//! `eks_addon_configuration_runs_in_the_dialled_cluster.rs` and
//! `eks_nodegroup_nodes_join_the_cluster_api.rs` beside it.
//!
//! This test binary links every service crate and every suite of this directory and
//! stands at its link ceiling, so no further suite is added to it here.
