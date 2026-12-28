// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, over the assembled router, of a pin the OWNING
//! crate's own suite asserts whole.
//!
//! What it held: an add-on the control plane reports `ACTIVE` at a pinned `addonVersion` IS a
//! workload in the served cluster — its `kube-system` DaemonSet runs a container whose image is
//! tagged with exactly that version, and the rollout has converged over the nodes carrying the
//! node group's label by the time that status is reported.
//!
//! Where that rule is asserted now: the version an install PINS, and the workload the cluster then
//! runs for it, are pinned by the owning crate's
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/addon_version_pin_in_cluster.rs`
//! (with `addon_install_settles_its_in_cluster_workload.rs` beside it for the install's own
//! settling), and the build the pin is taken from by `published_addon_build_compatibilities.rs` /
//! `addon_version_lines.rs` in that same crate. The cross-service half this file shared with its
//! siblings — that the nodes a DaemonSet converges over are Amazon EC2 Auto Scaling instances the
//! node group created and the cluster's API registered — stays pinned HERE by
//! [`crate::eks_nodegroup_nodes_join_the_cluster_api`] and [`crate::eks_nodegroup_capacity`].
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A driving of a rule the owning crate pins, whose cross-service half
//! two siblings keep, is where that reach is bought most cheaply. The file stays because
//! `automod` declares one module per `.rs` file beside it and the tooling that emptied this one
//! cannot remove a file; the next change to touch this directory should delete it.
