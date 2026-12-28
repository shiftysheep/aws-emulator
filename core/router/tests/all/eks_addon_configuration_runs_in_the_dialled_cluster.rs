// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, over the assembled router, of a rule the
//! OWNING crate's own suites pin whole.
//!
//! What it held: an add-on the control plane reports `ACTIVE` IS a workload of the cluster it was
//! installed on, so the replica count its `configurationValues` names is the count that
//! workload's `spec.replicas` reports and converges to in `status.readyReplicas`; an
//! `UpdateAddon` carrying another count MOVES both; and a `DeleteAddon` that preserves nothing
//! takes the workload off the cluster, after which a read of that object answers the Kubernetes
//! not-found and a further `UpdateAddon` is refused `ResourceNotFoundException` — over a table of
//! the installed count, the reconfigured count and whether the install pinned a build.
//!
//! Where that rule is asserted now: the owning crate's own suites, over the same rows and against
//! the same cluster API —
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/addon_configuration_reaches_the_workload.rs`
//! (the configured count reaching the workload, the reconfiguration moving it, and the removal
//! taking it away) and `addon_install_settles_its_in_cluster_workload.rs` beside it. That the
//! nodes such a workload converges over are really Amazon EC2 Auto Scaling instances the node
//! group created, read back from EC2 and registered in the cluster's API, stays pinned HERE by
//! [`crate::eks_nodegroup_nodes_join_the_cluster_api`] and [`crate::eks_nodegroup_capacity`],
//! which is the cross-service half this file shared with them; the started-binary driving of the
//! same rows was already retired beside it
//! ([`crate::eks_addon_configuration_on_a_started_emulator`]).
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A driving of a rule the owning crate pins over the same rows, whose
//! cross-service half two siblings keep, is where that reach is bought most cheaply. The file
//! stays because `automod` declares one module per `.rs` file beside it and the tooling that
//! emptied this one cannot remove a file; the next change to touch this directory should delete
//! it.
